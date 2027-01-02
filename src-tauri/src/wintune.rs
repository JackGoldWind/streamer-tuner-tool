//! Ajustes de Windows que notan los juegos. Solo los del usuario, sin permiso de administrador:
//! antes de cambiar uno se guarda cómo estaba. Lo demás se enseña y se abre su página de Windows.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE};
use windows::Win32::System::Power::{PowerEnumerate, PowerReadFriendlyName, PowerSetActiveScheme, ACCESS_SCHEME};
use windows::Win32::System::Registry::{RegCloseKey, RegDeleteKeyValueW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, REG_BINARY, REG_DWORD, REG_SZ, RRF_RT_ANY};
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
use windows::Win32::UI::WindowsAndMessaging::{SendNotifyMessageW, SystemParametersInfoW, HWND_BROADCAST, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETMOUSE, SPI_SETMOUSE, WM_SETTINGCHANGE};

const GAME_BAR: &str = r"Software\Microsoft\GameBar";
const DIRECTX: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const LOOK: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

/// Páginas de Windows que se pueden abrir, por su nombre.
const PAGES: &[(&str, &str)] = &[
    ("screen", "ms-settings:display-advanced"),
    ("graphics", "ms-settings:display-advancedgraphics"),
    ("startup", "ms-settings:startupapps"),
    ("power", "ms-settings:powersleep"),
    ("storage", "ms-settings:storagesense"),
    ("quiet", "ms-settings:quiethours"),
    ("update", "ms-settings:windowsupdate-optionalupdates"),
];

pub fn page(id: &str) -> Option<&'static str> {
    PAGES.iter().find(|p| p.0 == id).map(|p| p.1)
}

// ---------- Registro ----------

fn get(root: HKEY, key: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    let (mut data, mut kind, mut size) = (vec![0u8; 4096], REG_SZ, 4096u32);
    // SAFETY: las cadenas y el espacio viven durante la llamada, y se dice su tamaño.
    let rc = unsafe { RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_ANY, Some(&mut kind), Some(data.as_mut_ptr().cast()), Some(&mut size)) };
    data.truncate(size as usize);
    (rc == ERROR_SUCCESS).then_some((kind.0, data))
}

fn number(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (_, d) = get(root, key, name).filter(|v| v.0 == REG_DWORD.0)?;
    Some(u32::from_le_bytes(d.try_into().ok()?))
}

fn text(key: &str, name: &str) -> Option<String> {
    let (_, d) = get(HKEY_CURRENT_USER, key, name).filter(|v| v.0 == REG_SZ.0)?;
    let units: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16(&units).ok()
}

/// `None` borra el valor.
fn put(key: &str, name: &str, value: Option<(u32, &[u8])>) -> Result<(), &'static str> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: las cadenas y los datos viven durante la llamada.
    let rc = unsafe {
        match value {
            Some((kind, d)) => RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, kind, Some(d.as_ptr().cast()), d.len() as u32),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name),
        }
    };
    if rc == ERROR_SUCCESS || (value.is_none() && rc == ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err("tune_write") }
}

fn put_text(key: &str, name: &str, v: &str) -> Result<(), &'static str> {
    let d: Vec<u8> = v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    put(key, name, Some((REG_SZ.0, &d)))
}

fn names(root: HKEY, key: &str, old: bool) -> Vec<String> {
    let mut k = HKEY::default();
    let access = if old { KEY_READ | KEY_WOW64_32KEY } else { KEY_READ };
    let mut out = Vec::new();
    // SAFETY: la clave se cierra aquí y cada espacio se pasa con su tamaño.
    unsafe {
        if RegOpenKeyExW(root, &HSTRING::from(key), None, access, &mut k) != ERROR_SUCCESS {
            return out;
        }
        for i in 0..200 {
            let (mut name, mut n) = ([0u16; 512], 512u32);
            if RegEnumValueW(k, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    out.retain(|n| !n.is_empty());
    out
}

// ---------- Ajustes que se cambian ----------

const IDS: [&str; 6] = ["game_mode", "windowed", "plan", "vrr", "mouse", "transparency"];

/// Una parte de «A=1;B=0;».
fn part<'a>(all: &'a str, name: &str) -> Option<&'a str> {
    all.split(';').filter_map(|p| p.split_once('=')).find(|p| p.0.trim() == name).map(|p| p.1.trim())
}

fn with_part(all: &str, name: &str, v: Option<&str>) -> String {
    let mut out: Vec<String> = all.split(';').filter(|p| !p.trim().is_empty() && p.split('=').next().map(str::trim) != Some(name)).map(str::to_string).collect();
    out.extend(v.map(|v| format!("{name}={v}")));
    out.iter().map(|p| format!("{p};")).collect()
}

fn piece(id: &str) -> Option<&'static str> {
    match id {
        "windowed" => Some("SwapEffectUpgradeEnable"),
        "vrr" => Some("VRROptimizeEnable"),
        _ => None,
    }
}

fn mouse() -> Option<[i32; 3]> {
    let mut m = [0i32; 3];
    // SAFETY: Windows escribe tres enteros.
    unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, Some(m.as_mut_ptr().cast()), Default::default()) }.ok()?;
    Some(m)
}

fn guid(s: &str) -> Option<GUID> {
    Some(GUID::from_u128(u128::from_str_radix(&s.replace('-', ""), 16).ok().filter(|_| s.len() == 36)?))
}

fn guid_text(g: &GUID) -> String {
    let d = g.data4;
    format!("{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{}", g.data1, g.data2, g.data3, d[0], d[1], d[2..].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

fn plans() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for i in 0..40 {
        let (mut g, mut size) = (GUID::zeroed(), 16u32);
        // SAFETY: cada espacio se pasa con su tamaño.
        unsafe {
            if PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some((&raw mut g).cast()), &mut size) != ERROR_SUCCESS {
                break;
            }
            let (mut name, mut n) = ([0u8; 512], 512u32);
            let ok = PowerReadFriendlyName(None, Some(&g), None, None, Some(name.as_mut_ptr()), &mut n) == ERROR_SUCCESS;
            let units: Vec<u16> = name[..if ok { n as usize } else { 0 }].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            let id = guid_text(&g);
            out.push((id.clone(), if units.is_empty() { id } else { String::from_utf16_lossy(&units) }));
        }
    }
    out
}

/// Cómo está de verdad. `None`: Windows no tiene nada apuntado.
fn raw(prefix: &str, id: &str) -> Option<String> {
    let key = |k: &str| format!("{prefix}{k}");
    match id {
        "game_mode" => number(HKEY_CURRENT_USER, &key(GAME_BAR), "AutoGameModeEnabled").map(|n| n.to_string()),
        "transparency" => number(HKEY_CURRENT_USER, &key(LOOK), "EnableTransparency").map(|n| n.to_string()),
        "windowed" | "vrr" => text(&key(DIRECTX), "DirectXUserGlobalSettings").as_deref().and_then(|s| part(s, piece(id)?)).map(str::to_string),
        "mouse" => mouse().map(|m| m.map(|n| n.to_string()).join(",")),
        "plan" => crate::pcinfo::active_plan().map(|g| guid_text(&g)),
        _ => None,
    }
}

fn set_raw(prefix: &str, id: &str, v: Option<&str>) -> Result<(), &'static str> {
    let key = |k: &str| format!("{prefix}{k}");
    let dword = |k: &str, name: &str| {
        let n = v.map(|v| v.parse::<u32>()).transpose().map_err(|_| "tune_value")?;
        put(&key(k), name, n.as_ref().map(|n| n.to_le_bytes()).as_ref().map(|b| (REG_DWORD.0, &b[..])))
    };
    match id {
        "game_mode" => dword(GAME_BAR, "AutoGameModeEnabled"),
        "transparency" => {
            dword(LOOK, "EnableTransparency")?;
            let what = HSTRING::from("ImmersiveColorSet");
            // SAFETY: solo avisa a las ventanas de que cambió el aspecto.
            let _ = unsafe { SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize)) };
            Ok(())
        }
        "windowed" | "vrr" => {
            let now = text(&key(DIRECTX), "DirectXUserGlobalSettings").unwrap_or_default();
            put_text(&key(DIRECTX), "DirectXUserGlobalSettings", &with_part(&now, piece(id).ok_or("tune_value")?, v))
        }
        "mouse" => {
            let n: Vec<i32> = v.unwrap_or_default().split(',').filter_map(|n| n.parse().ok()).collect();
            let mut n: [i32; 3] = n.try_into().map_err(|_| "tune_value")?;
            // SAFETY: Windows lee tres enteros.
            unsafe { SystemParametersInfoW(SPI_SETMOUSE, 0, Some(n.as_mut_ptr().cast()), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }.map_err(|_| "tune_write")
        }
        "plan" => {
            let g = v.and_then(guid).ok_or("tune_value")?;
            // SAFETY: el identificador vive durante la llamada.
            if unsafe { PowerSetActiveScheme(None, Some(&g)) } == ERROR_SUCCESS { Ok(()) } else { Err("tune_write") }
        }
        _ => Err("not_found"),
    }
}

/// Lo que se enseña: «1», «0», el plan o vacío si lo decide Windows.
fn shown(id: &str, raw: Option<&str>) -> String {
    match (id, raw) {
        // Sin apuntar, Windows los tiene encendidos.
        ("game_mode" | "transparency", None) => "1".into(),
        ("mouse", Some(m)) => if m.ends_with(",0") { "0" } else { "1" }.into(),
        (_, r) => r.unwrap_or_default().into(),
    }
}

fn to_raw(id: &str, v: &str, plans: &[(String, String)]) -> Option<String> {
    match (id, v) {
        ("plan", p) => plans.iter().any(|x| x.0 == p).then(|| p.to_string()),
        ("mouse", "1") => Some("6,10,1".into()),
        ("mouse", "0") => Some("0,0,0".into()),
        (_, "0" | "1") => Some(v.into()),
        _ => None,
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tweak {
    pub id: &'static str,
    pub value: String,
    /// Lo que conviene en este PC; `None` si es cuestión de gustos.
    pub best: Option<String>,
    /// La app lo cambió y puede dejarlo como estaba.
    pub changed: bool,
}

fn best(id: &str, value: &str, x3d: bool, plans: &[(String, String)]) -> Option<String> {
    match id {
        "game_mode" | "windowed" => Some("1".into()),
        // Con dos bloques de núcleos, AMD necesita el equilibrado para llevar el juego al de la caché grande.
        "plan" if (x3d || value == SAVER) && plans.iter().any(|p| p.0 == BALANCED) => Some(BALANCED.into()),
        _ => None,
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Saved(BTreeMap<String, Option<String>>);

pub struct Tune {
    /// Vacío en la app; una clave propia en las pruebas.
    prefix: String,
    file: PathBuf,
}

impl Tune {
    pub fn real() -> Self {
        Self { prefix: String::new(), file: crate::store::Store::default_root().join("windows.json") }
    }

    fn saved(&self) -> Saved {
        std::fs::read(&self.file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn tweaks(&self, x3d: bool, plans: &[(String, String)]) -> Vec<Tweak> {
        let saved = self.saved();
        IDS.iter()
            .map(|id| {
                let value = shown(id, raw(&self.prefix, id).as_deref());
                Tweak { id, best: best(id, &value, x3d, plans), changed: saved.0.contains_key(*id), value }
            })
            .collect()
    }

    /// Cambia un ajuste, guardando antes cómo estaba la primera vez.
    pub fn set(&self, id: &str, value: &str) -> Result<(), &'static str> {
        if !IDS.contains(&id) {
            return Err("not_found");
        }
        let new = to_raw(id, value, &if id == "plan" { plans() } else { vec![] }).ok_or("tune_value")?;
        let before = raw(&self.prefix, id);
        let mut saved = self.saved();
        if !saved.0.contains_key(id) {
            saved.0.insert(id.into(), before);
            crate::store::write_json_atomic(&self.file, &saved).map_err(|_| "tune_write")?;
        }
        set_raw(&self.prefix, id, Some(&new))
    }

    pub fn back(&self, id: &str) -> Result<(), &'static str> {
        let mut saved = self.saved();
        let before = saved.0.get(id).ok_or("not_found")?.clone();
        set_raw(&self.prefix, id, before.as_deref())?;
        saved.0.remove(id);
        crate::store::write_json_atomic(&self.file, &saved).map_err(|_| "tune_write")
    }

    // ---------- Programas que se abren con Windows ----------

    fn startup(&self) -> Vec<Startup> {
        let on = |root, sub: &str, name: &str| get(root, &format!("{}{APPROVED}\\{sub}", if root == HKEY_CURRENT_USER { &self.prefix } else { "" }), name).is_none_or(|(_, d)| d.first().is_none_or(|b| b % 2 == 0));
        let run = format!("{}{RUN}", self.prefix);
        let mut out: Vec<Startup> = names(HKEY_CURRENT_USER, &run, false).into_iter().map(|n| Startup { on: on(HKEY_CURRENT_USER, "Run", &n), id: Some(format!("run:{n}")), name: n }).collect();
        for (old, sub) in [(false, "Run"), (true, "Run32")] {
            out.extend(names(HKEY_LOCAL_MACHINE, RUN, old).into_iter().map(|n| Startup { on: on(HKEY_LOCAL_MACHINE, sub, &n), id: None, name: n }));
        }
        for f in folder() {
            out.push(Startup { on: on(HKEY_CURRENT_USER, "StartupFolder", &f), name: f.trim_end_matches(".lnk").into(), id: Some(format!("folder:{f}")) });
        }
        out.sort_by_key(|s| (!s.on, s.name.to_lowercase()));
        out.dedup_by(|a, b| a.id.is_none() && b.id.is_none() && a.name == b.name);
        out
    }

    /// Lo mismo que hace el Administrador de tareas: no borra nada.
    pub fn startup_set(&self, id: &str, on: bool) -> Result<(), &'static str> {
        if !self.startup().iter().any(|s| s.id.as_deref() == Some(id)) {
            return Err("not_found");
        }
        let (kind, name) = id.split_once(':').ok_or("not_found")?;
        let mut d = [0u8; 12];
        d[0] = if on { 2 } else { 3 };
        if !on {
            // Cuándo se apagó, en la cuenta de Windows (desde 1601, de 100 en 100 ns).
            let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos() as u64 / 100);
            d[4..].copy_from_slice(&(since + 116_444_736_000_000_000).to_le_bytes());
        }
        put(&format!("{}{APPROVED}\\{}", self.prefix, if kind == "run" { "Run" } else { "StartupFolder" }), name, Some((REG_BINARY.0, &d)))
    }

    pub fn state(&self, cpu: Option<&str>) -> Windows {
        let plans = plans();
        Windows {
            tweaks: self.tweaks(cpu.is_some_and(crate::pcinfo::split_x3d), &plans),
            plans,
            startup: self.startup(),
            screens: screens(),
            memory: memory(),
            hags: number(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode").map(|n| n == 2),
            isolation: number(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity", "Enabled").map(|n| n == 1),
        }
    }
}

fn folder() -> Vec<String> {
    let Some(dir) = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\Startup")) else { return vec![] };
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.eq_ignore_ascii_case("desktop.ini")).collect()
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Startup {
    /// `None`: es de todos los usuarios y solo lo cambia un administrador.
    pub id: Option<String>,
    pub name: String,
    pub on: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    /// Lo más que admite con esa resolución.
    pub max_hz: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Memory {
    /// 3, 4 o 5.
    pub ddr: Option<u8>,
    pub sticks: u32,
    pub speed: u32,
}

#[derive(Serialize, Clone, Debug)]
pub struct Windows {
    pub tweaks: Vec<Tweak>,
    pub plans: Vec<(String, String)>,
    pub startup: Vec<Startup>,
    pub screens: Vec<Screen>,
    pub memory: Option<Memory>,
    pub hags: Option<bool>,
    /// Integridad de memoria. Solo se enseña: es una protección.
    pub isolation: Option<bool>,
}

fn screens() -> Vec<Screen> {
    let mode = |name: PCWSTR, n| {
        let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        // SAFETY: la estructura lleva su tamaño.
        unsafe { EnumDisplaySettingsW(name, n, &mut m) }.as_bool().then_some(m)
    };
    let mut out = Vec::new();
    for i in 0..16 {
        let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        // SAFETY: igual que arriba.
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut d, 0) }.as_bool() {
            break;
        }
        if (d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP).0 == 0 {
            continue;
        }
        let name = PCWSTR(d.DeviceName.as_ptr());
        let Some(now) = mode(name, ENUM_CURRENT_SETTINGS).filter(|m| m.dmDisplayFrequency > 1) else { continue };
        let max = (0..2000).map_while(|n| mode(name, ENUM_DISPLAY_SETTINGS_MODE(n))).filter(|m| m.dmPelsWidth == now.dmPelsWidth && m.dmPelsHeight == now.dmPelsHeight).map(|m| m.dmDisplayFrequency).max();
        out.push(Screen { width: now.dmPelsWidth, height: now.dmPelsHeight, hz: now.dmDisplayFrequency, max_hz: max.unwrap_or(0).max(now.dmDisplayFrequency) });
    }
    out
}

/// Módulos de memoria según la placa (tabla SMBIOS, estructuras de tipo 17).
fn sticks(t: &[u8]) -> Option<Memory> {
    let (mut at, mut out) = (0, None::<Memory>);
    while at + 4 <= t.len() {
        let (kind, len) = (t[at], t[at + 1] as usize);
        let s = t.get(at..at + len).filter(|_| len >= 4)?;
        let word = |o: usize| s.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u32);
        if kind == 17 && !matches!(word(12), 0 | 0xFFFF) {
            let speed = Some(word(0x20)).filter(|v| !matches!(v, 0 | 0xFFFF)).unwrap_or(word(0x15));
            let ddr = match s.get(0x12) {
                Some(0x18) => Some(3),
                Some(0x1A) => Some(4),
                Some(0x22) => Some(5),
                _ => None,
            };
            let m = out.get_or_insert(Memory { ddr, sticks: 0, speed });
            m.sticks += 1;
            m.speed = m.speed.min(speed);
        }
        // Después van sus textos, hasta dos ceros seguidos.
        at += len;
        at += t.get(at..)?.windows(2).position(|w| w == [0, 0])? + 2;
        if kind == 127 {
            break;
        }
    }
    out.filter(|m| m.speed > 0)
}

fn memory() -> Option<Memory> {
    // SAFETY: primero se pregunta el tamaño y luego se da ese espacio.
    let data = unsafe {
        let n = GetSystemFirmwareTable(RSMB, 0, None);
        let mut b = vec![0u8; n as usize];
        let got = GetSystemFirmwareTable(RSMB, 0, Some(&mut b));
        (got > 8 && got <= n).then_some(b)?
    };
    sticks(&data[8..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn pieces_of_the_directx_line() {
        let s = "SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;";
        assert_eq!((part(s, "VRROptimizeEnable"), part(s, "Otro")), (Some("0"), None));
        assert_eq!(with_part(s, "SwapEffectUpgradeEnable", Some("0")), "VRROptimizeEnable=0;SwapEffectUpgradeEnable=0;");
        assert_eq!(with_part("A=1;", "A", None), "");
        assert_eq!(guid(BALANCED).map(|g| guid_text(&g)).as_deref(), Some(BALANCED));
    }

    #[test]
    fn recommends_only_what_fits() {
        let p = vec![(BALANCED.to_string(), "B".to_string())];
        assert_eq!(best("plan", "otro", true, &p).as_deref(), Some(BALANCED));
        assert_eq!(best("plan", "otro", false, &p), None);
        assert_eq!(best("plan", SAVER, false, &p).as_deref(), Some(BALANCED));
        assert_eq!(best("mouse", "1", true, &p), None);
        assert_eq!(to_raw("plan", "inventado", &p), None);
    }

    #[test]
    fn reads_memory_sticks() {
        let stick = |size: u16, speed: u16| {
            let mut s = vec![0u8; 0x22];
            (s[0], s[1], s[0x12]) = (17, 0x22, 0x22);
            s[12..14].copy_from_slice(&size.to_le_bytes());
            s[0x15..0x17].copy_from_slice(&6000u16.to_le_bytes());
            s[0x20..].copy_from_slice(&speed.to_le_bytes());
            s.extend(b"DIMM\0\0");
            s
        };
        let t = [stick(16384, 4800), stick(0, 0), stick(16384, 4800), vec![127, 4, 0, 0, 0, 0]].concat();
        assert_eq!(sticks(&t), Some(Memory { ddr: Some(5), sticks: 2, speed: 4800 }));
        assert_eq!(sticks(&[17, 2, 0]), None);
    }

    /// En una clave propia de prueba, nunca en los ajustes reales.
    #[test]
    fn changes_and_goes_back() {
        let root = format!(r"Software\VRStreamTunerTestW{}", std::process::id());
        let d = tempfile::tempdir().unwrap();
        let t = Tune { prefix: format!("{root}\\"), file: d.path().join("w.json") };
        let value = |id: &str| t.tweaks(false, &[]).into_iter().find(|x| x.id == id).map(|x| (x.value, x.changed)).unwrap();
        put_text(&format!("{root}\\{DIRECTX}"), "DirectXUserGlobalSettings", "VRROptimizeEnable=1;").unwrap();
        put_text(&format!("{root}\\{RUN}"), "Bot", "bot.exe").unwrap();
        assert_eq!((value("game_mode"), value("windowed")), (("1".into(), false), (String::new(), false)));
        t.set("game_mode", "0").unwrap();
        t.set("windowed", "0").unwrap();
        t.set("windowed", "1").unwrap();
        assert_eq!((value("game_mode"), value("windowed"), value("vrr").0), (("0".into(), true), ("1".into(), true), "1".into()));
        t.back("windowed").unwrap();
        t.back("game_mode").unwrap();
        assert_eq!(text(&format!("{root}\\{DIRECTX}"), "DirectXUserGlobalSettings").as_deref(), Some("VRROptimizeEnable=1;"));
        assert_eq!(number(HKEY_CURRENT_USER, &format!("{root}\\{GAME_BAR}"), "AutoGameModeEnabled"), None);
        assert_eq!((t.back("game_mode"), t.set("otro", "1"), t.set("vrr", "9")), (Err("not_found"), Err("not_found"), Err("tune_value")));
        let bot = || t.startup().into_iter().find(|s| s.id.as_deref() == Some("run:Bot")).unwrap().on;
        assert!(bot());
        t.startup_set("run:Bot", false).unwrap();
        assert!(!bot());
        t.startup_set("run:Bot", true).unwrap();
        assert!(bot() && t.startup_set("run:Nada", false).is_err());
        // SAFETY: es la clave de esta prueba.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(root.as_str())) };
    }

    /// Solo lee este PC.
    #[test]
    #[ignore]
    fn live_windows() {
        let s = Tune::real().state(Some("7950X3D"));
        println!("{:#?}\n{:?}\n{:?} {:?} hags {:?} aislamiento {:?}", s.tweaks, s.plans, s.screens, s.memory, s.hags, s.isolation);
        println!("{} al arrancar, {} encendidos", s.startup.len(), s.startup.iter().filter(|x| x.on).count());
    }
}
