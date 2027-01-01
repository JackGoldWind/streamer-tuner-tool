//! Qué disco hay debajo de una carpeta y si Windows deja crear enlaces.

use serde::Serialize;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{BusTypeNvme, BusTypeUsb, CreateFileW, GetDriveTypeW, GetFileInformationByHandle, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, BY_HANDLE_FILE_INFORMATION, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Ioctl::{PropertyStandardQuery, StorageDeviceProperty, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY};
use windows::Win32::System::IO::DeviceIoControl;

/// De más lento a más rápido.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Network,
    Usb,
    Hdd,
    Ssd,
    Nvme,
}

fn wide(p: &std::ffi::OsStr) -> Vec<u16> {
    p.encode_wide().chain(std::iter::once(0)).collect()
}

fn until_zero(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// Raíz del volumen: «D:\» o la carpeta donde está montado.
fn mount(path: &Path) -> Option<String> {
    let mut out = [0u16; 300];
    // SAFETY: las dos cadenas viven durante la llamada y la primera acaba en cero.
    unsafe { GetVolumePathNameW(PCWSTR(wide(path.as_os_str()).as_ptr()), &mut out) }.ok()?;
    Some(until_zero(&out))
}

/// Nombre único del volumen; si Windows no lo da, su raíz.
pub fn volume(path: &Path) -> Option<String> {
    let root = mount(path)?;
    let mut out = [0u16; 80];
    // SAFETY: igual que arriba.
    let named = unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(wide(root.as_ref()).as_ptr()), &mut out) };
    Some(if named.is_ok() { until_zero(&out) } else { root }.to_lowercase())
}

fn property<T: Default>(disk: HANDLE, id: STORAGE_PROPERTY_ID) -> Option<T> {
    let query = STORAGE_PROPERTY_QUERY { PropertyId: id, QueryType: PropertyStandardQuery, ..Default::default() };
    let (mut out, mut n) = (T::default(), 0u32);
    // SAFETY: los tamaños son los de las estructuras que se pasan.
    unsafe { DeviceIoControl(disk, IOCTL_STORAGE_QUERY_PROPERTY, Some((&raw const query).cast()), size_of_val(&query) as u32, Some((&raw mut out).cast()), size_of::<T>() as u32, Some(&mut n), None) }.ok()?;
    Some(out)
}

/// `None` si el disco no lo dice.
pub fn kind(path: &Path) -> Option<Kind> {
    let root = mount(path)?;
    // SAFETY: la cadena acaba en cero.
    match unsafe { GetDriveTypeW(PCWSTR(wide(root.as_ref()).as_ptr())) } {
        4 => return Some(Kind::Network),
        2 => return Some(Kind::Usb),
        _ => {}
    }
    let name = wide(volume(path)?.trim_end_matches('\\').as_ref());
    // SAFETY: se abre sin permisos de lectura ni de escritura, solo para preguntar, y se cierra aquí.
    unsafe {
        let disk = CreateFileW(PCWSTR(name.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let bus = property::<STORAGE_DEVICE_DESCRIPTOR>(disk, StorageDeviceProperty).map(|d| d.BusType);
        let seeks = property::<DEVICE_SEEK_PENALTY_DESCRIPTOR>(disk, StorageDeviceSeekPenaltyProperty).map(|d| d.IncursSeekPenalty != 0u8);
        let _ = CloseHandle(disk);
        if bus == Some(BusTypeUsb) {
            Some(Kind::Usb)
        } else if bus == Some(BusTypeNvme) {
            Some(Kind::Nvme)
        } else {
            seeks.map(|s| if s { Kind::Hdd } else { Kind::Ssd })
        }
    }
}

fn identity(path: &Path) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    let f = std::fs::File::open(path).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: el archivo sigue abierto durante la llamada.
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i) }.ok()?;
    Some((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
}

/// `path` es un enlace a `to`, aunque el disco de `to` no esté conectado.
pub fn links_to(path: &Path, to: &Path) -> bool {
    match std::fs::read_link(path) {
        Ok(t) => t == to,
        Err(_) => identity(path).is_some_and(|a| identity(to) == Some(a)),
    }
}

/// Enlace simbólico; si Windows no da permiso y es el mismo disco, uno fijo, que no lo necesita.
pub fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::os::windows::fs::symlink_file(from, to) {
        Err(e) if e.raw_os_error() == Some(NO_PRIVILEGE) => std::fs::hard_link(from, to).map_err(|other| if other.raw_os_error() == Some(OTHER_DISK) { e } else { other }),
        r => r,
    }
}

pub const NO_PRIVILEGE: i32 = 1314;
const OTHER_DISK: i32 = 17;

/// Windows deja crear enlaces simbólicos: con el modo de desarrollador o como administrador.
pub fn symlinks_allowed(own: &Path) -> bool {
    let probe = own.join("prueba-de-enlace");
    let _ = std::fs::create_dir_all(own);
    let _ = std::fs::remove_file(&probe);
    let ok = std::os::windows::fs::symlink_file(own.join("nada"), &probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_told_from_copies() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        std::fs::write(p("a"), "1").unwrap();
        link(&p("a"), &p("b")).unwrap();
        std::fs::copy(p("a"), p("c")).unwrap();
        assert!(links_to(&p("b"), &p("a")) && !links_to(&p("c"), &p("a")) && !links_to(&p("d"), &p("a")));
        assert!(volume(&p("a")).is_some() && volume(&p("a")) == volume(&p("no/existe")));
    }

    /// Discos de este PC: solo se pregunta qué son.
    #[test]
    #[ignore]
    fn live_disks() {
        println!("enlaces simbólicos: {}", symlinks_allowed(&std::env::temp_dir()));
        for l in 'A'..='Z' {
            let p = format!("{l}:\\");
            if Path::new(&p).exists() {
                println!("{p} {:?}", kind(Path::new(&p)));
            }
        }
    }
}
