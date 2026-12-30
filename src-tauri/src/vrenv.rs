//! Sondeo (solo lectura) del entorno VR del equipo: runtimes OpenXR, red, programas.
use serde::Serialize;

use crate::headset::RuntimeKind;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum NetKind {
    Ethernet,
    Wifi,
    Other,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct NetInfo {
    pub kind: NetKind,
    pub link_mbps: Option<u64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct OpenXrRuntime {
    pub path: String,
    pub kind: RuntimeKind,
}

#[derive(Serialize, Clone, Debug)]
pub struct VrEnv {
    pub virtual_desktop: bool,
    pub meta_link: bool,
    pub steamvr: bool,
    pub openxr_active: Option<OpenXrRuntime>,
    pub openxr_available: Vec<OpenXrRuntime>,
    pub network: Option<NetInfo>,
    /// exe en minúsculas, solo los de `KNOWN_VR_EXES`
    pub running: Vec<String>,
    /// Conexión real según el registro de SteamVR; `None` si SteamVR está cerrado o no se pudo leer.
    #[serde(default)]
    pub connection: Option<crate::vrconn::DetectedConnection>,
}

pub const KNOWN_VR_EXES: &[&str] = &[
    "virtualdesktop.streamer.exe",
    "oculusclient.exe",
    "ovrserver_x64.exe",
    "vrserver.exe",
    "vrcompositor.exe",
    "vrmonitor.exe",
];

/// Tipo de runtime según el nombre del manifiesto (sin distinguir mayúsculas).
pub fn runtime_kind(manifest_path: &str) -> RuntimeKind {
    let name = manifest_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.starts_with("virtualdesktop-openxr") && name.ends_with(".json") {
        RuntimeKind::VirtualDesktop
    } else if name.starts_with("oculus_openxr") && name.ends_with(".json") {
        RuntimeKind::Meta
    } else if name.starts_with("steamxr") && name.ends_with(".json") {
        RuntimeKind::SteamVr
    } else {
        RuntimeKind::Other
    }
}

pub struct AdapterRow {
    pub if_type: u32,
    pub up: bool,
    pub has_gateway: bool,
    pub tx_bps: u64,
}

/// Adaptador principal: activo y con puerta de enlace; Ethernet antes que Wi-Fi.
pub fn pick_primary(rows: &[AdapterRow]) -> Option<NetInfo> {
    let candidates = || rows.iter().filter(|r| r.up && r.has_gateway);
    let best = candidates()
        .find(|r| r.if_type == 6)
        .or_else(|| candidates().find(|r| r.if_type == 71))
        .or_else(|| candidates().next())?;
    let kind = match best.if_type {
        6 => NetKind::Ethernet,
        71 => NetKind::Wifi,
        _ => NetKind::Other,
    };
    // 0 y u64::MAX (velocidad desconocida) no son datos: quedan en `None`.
    let link_mbps = match best.tx_bps {
        0 | u64::MAX => None,
        bps => Some(bps / 1_000_000).filter(|m| *m > 0),
    };
    Some(NetInfo { kind, link_mbps })
}

pub(crate) const OPENXR_KEY: &str = r"SOFTWARE\Khronos\OpenXR\1";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lee `ActiveRuntime` (solo lectura); ausente → `None`.
fn read_active_runtime() -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key = wide(OPENXR_KEY);
    let name = wide("ActiveRuntime");
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    if rc.0 != 0 {
        return None;
    }
    let len = (bytes as usize / 2).saturating_sub(1).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    if s.is_empty() { None } else { Some(s) }
}

/// Nombre de valor en UTF-16; si no es válido se descarta (nunca se convierte con pérdida).
fn decode_value_name(units: &[u16]) -> Option<String> {
    String::from_utf16(units).ok()
}

/// Nombres de valor de `AvailableRuntimes` (cada nombre es una ruta de manifiesto).
pub(crate) fn read_available_runtimes() -> Vec<String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };
    let key = wide(&format!("{OPENXR_KEY}\\AvailableRuntimes"));
    let mut hkey = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), None, KEY_READ, &mut hkey)
    };
    if rc.0 != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut index = 0u32;
    loop {
        let mut name = vec![0u16; 1024];
        let mut len = name.len() as u32;
        let rc = unsafe {
            RegEnumValueW(hkey, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None)
        };
        if rc.0 != 0 {
            break;
        }
        out.extend(decode_value_name(&name[..len as usize]));
        index += 1;
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

fn read_adapters() -> Vec<AdapterRow> {
    use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::AF_UNSPEC;
    let mut size = 0u32;
    // Primera llamada: pide el tamaño; luego reintenta si el tamaño crece (acotado).
    unsafe {
        GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, None, &mut size);
    }
    if size == 0 {
        return Vec::new();
    }
    // u64 para alinear el búfer a 8 bytes.
    let mut buf: Vec<u64> = Vec::new();
    let mut ok = false;
    for _ in 0..3 {
        buf = vec![0u64; (size as usize).div_ceil(8)];
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                GAA_FLAG_INCLUDE_GATEWAYS,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            )
        };
        if rc == 0 {
            ok = true;
            break;
        }
        if rc != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
    }
    if !ok {
        return Vec::new();
    }
    let first = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    let mut rows = Vec::new();
    let mut cur = first;
    while !cur.is_null() {
        let a = unsafe { &*cur };
        rows.push(AdapterRow {
            if_type: a.IfType,
            up: a.OperStatus == IfOperStatusUp,
            has_gateway: !a.FirstGatewayAddress.is_null(),
            tx_bps: a.TransmitLinkSpeed,
        });
        cur = a.Next;
    }
    rows
}

/// Programas de VR en marcha y hora de inicio de `vrserver.exe` (`None` si no está o no se sabe).
fn running_vr() -> (Vec<String>, Option<chrono::DateTime<chrono::Local>>) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut sys) = System::new() else { return (Vec::new(), None) };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut out: Vec<String> = sys
        .processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_ascii_lowercase())
        .filter(|n| KNOWN_VR_EXES.contains(&n.as_str()))
        .collect();
    out.sort();
    out.dedup();
    let start = sys
        .processes()
        .values()
        .filter(|p| p.name().to_string_lossy().eq_ignore_ascii_case("vrserver.exe"))
        .map(|p| p.start_time())
        .max()
        .filter(|s| *s > 0)
        .and_then(|s| chrono::DateTime::from_timestamp(i64::try_from(s).ok()?, 0))
        .map(|t| t.with_timezone(&chrono::Local));
    (out, start)
}

/// Solo la conexión actual (procesos + cola del registro de SteamVR), sin el resto del sondeo.
/// Con SteamVR cerrado es `None`.
pub fn current_connection() -> Option<crate::vrconn::DetectedConnection> {
    crate::vrconn::detect(crate::steam::steam_root().as_deref(), running_vr().1)
}

/// Sondeo completo, solo lectura. Lo que no se pueda leer queda en `None` / vacío.
pub fn probe() -> VrEnv {
    use std::path::PathBuf;
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    // Solo la detección de instalaciones: `detect_environment()` toca GPU/NVML.
    let (_obs, _ws, vd, meta, svr) =
        crate::sampler::detect_installs(&|p| p.exists(), appdata.as_deref(), local.as_deref());
    let to_rt = |path: String| {
        let kind = runtime_kind(&path);
        OpenXrRuntime { path, kind }
    };
    let (running, vrserver_start) = running_vr();
    VrEnv {
        virtual_desktop: vd,
        meta_link: meta,
        steamvr: svr,
        openxr_active: read_active_runtime().map(to_rt),
        openxr_available: read_available_runtimes().into_iter().map(to_rt).collect(),
        network: pick_primary(&read_adapters()),
        connection: crate::vrconn::detect(crate::steam::steam_root().as_deref(), vrserver_start),
        running,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_kind_by_filename() {
        assert_eq!(
            runtime_kind(r"C:\Program Files\Virtual Desktop Streamer\OpenXR\virtualdesktop-openxr.json"),
            RuntimeKind::VirtualDesktop
        );
        assert_eq!(
            runtime_kind(r"C:\Program Files\Meta Horizon\Support\oculus-runtime\oculus_openxr_64.json"),
            RuntimeKind::Meta
        );
        assert_eq!(
            runtime_kind(r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\steamxr_win64.json"),
            RuntimeKind::SteamVr
        );
        assert_eq!(runtime_kind(r"C:\x\foo.json"), RuntimeKind::Other);
    }

    fn row(if_type: u32, up: bool, gw: bool, mbps: u64) -> AdapterRow {
        AdapterRow { if_type, up, has_gateway: gw, tx_bps: mbps * 1_000_000 }
    }

    #[test]
    fn pick_primary_prefers_gateway_ethernet() {
        let rows = [row(6, true, false, 10_000), row(71, true, true, 866), row(6, true, true, 1000)];
        let n = pick_primary(&rows).unwrap();
        assert_eq!(n.kind, NetKind::Ethernet);
        assert_eq!(n.link_mbps, Some(1000));
    }

    #[test]
    fn pick_primary_wifi_only() {
        let n = pick_primary(&[row(71, true, true, 866)]).unwrap();
        assert_eq!(n.kind, NetKind::Wifi);
        assert_eq!(n.link_mbps, Some(866));
    }

    #[test]
    fn pick_primary_none_without_gateway() {
        assert_eq!(pick_primary(&[row(6, true, false, 1000), row(71, false, true, 866)]), None);
        assert_eq!(pick_primary(&[]), None);
    }

    #[test]
    fn pick_primary_unknown_speed_is_none() {
        let unknown = AdapterRow { if_type: 6, up: true, has_gateway: true, tx_bps: u64::MAX };
        let zero = AdapterRow { if_type: 71, up: true, has_gateway: true, tx_bps: 0 };
        assert_eq!(pick_primary(&[unknown]).unwrap().link_mbps, None);
        assert_eq!(pick_primary(&[zero]).unwrap().link_mbps, None);
    }

    #[test]
    fn decode_value_name_skips_invalid_utf16() {
        let ok: Vec<u16> = r"C:\x.json".encode_utf16().collect();
        assert_eq!(decode_value_name(&ok), Some(r"C:\x.json".to_string()));
        assert_eq!(decode_value_name(&[b'C' as u16, 0xD800]), None);
    }

    #[test]
    #[ignore]
    fn probe_live() {
        let env = probe();
        assert!(env.running.iter().all(|r| KNOWN_VR_EXES.contains(&r.as_str())));
        println!("{env:?}");
    }
}
