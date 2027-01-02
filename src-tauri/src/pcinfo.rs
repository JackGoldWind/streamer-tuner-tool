//! Ficha del PC y consejos que dependen de él.

use serde::Serialize;
use windows::core::GUID;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::System::Power::PowerGetActiveScheme;

const POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const HIGH: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
const EVENT_DAYS: u32 = 30;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DiskInfo {
    pub name: String,
    pub free_gb: f64,
    pub total_gb: f64,
}

/// `None` = dato no disponible.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct PcInfo {
    pub cpu: Option<String>,
    pub cores: Option<u32>,
    pub threads: Option<u32>,
    pub ram_gb: Option<f64>,
    pub gpu: Option<String>,
    pub vram_gb: Option<f64>,
    pub driver: Option<String>,
    /// Líneas PCIe en uso y máximas de la tarjeta.
    pub pcie: Option<(u32, u32)>,
    pub game_mode: Option<bool>,
    /// Programación de GPU acelerada por hardware, según el último registro de OBS.
    pub hags: Option<bool>,
    /// `saver`, `balanced`, `high` u `other`.
    pub plan: Option<&'static str>,
    pub disks: Vec<DiskInfo>,
    /// Fallos del controlador de la gráfica en los últimos 30 días, y cuándo fue el último.
    pub gpu_errors: Option<u32>,
    pub gpu_error_last: Option<String>,
    /// Veces que OBS se colgó o falló en los últimos 30 días.
    pub obs_failures: u32,
}

/// Consejo; el texto sale de `pca.<id>`, con `{v}` y `{w}` = `value` partido por `|`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Advice {
    pub id: &'static str,
    pub warn: bool,
    pub value: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PcReport {
    pub info: PcInfo,
    pub advice: Vec<Advice>,
}

/// Ryzen X3D con dos bloques de núcleos y la caché grande solo en uno.
pub(crate) fn split_x3d(cpu: &str) -> bool {
    ["7900X3D", "7950X3D", "9900X3D", "9950X3D"].iter().any(|m| cpu.contains(m))
}

pub fn advise(p: &PcInfo) -> Vec<Advice> {
    let mut out = Vec::new();
    let mut add = |id, warn, value: String| out.push(Advice { id, warn, value });
    if let Some(n) = p.gpu_errors.filter(|n| *n > 0) {
        add("gpu_errors", true, n.to_string());
    }
    if p.obs_failures > 0 {
        add("obs_failures", true, p.obs_failures.to_string());
    }
    if p.game_mode == Some(false) {
        let x3d = p.cpu.as_deref().is_some_and(split_x3d);
        add(if x3d { "game_mode_x3d" } else { "game_mode" }, x3d, String::new());
    }
    if p.plan == Some("saver") {
        add("power_saver", true, String::new());
    }
    for d in p.disks.iter().filter(|d| d.free_gb < 20.0 || d.free_gb < d.total_gb * 0.05) {
        add("disk", true, format!("{}|{:.0}", d.name, d.free_gb));
    }
    if let Some((now, max)) = p.pcie.filter(|(now, max)| now < max) {
        add("pcie", true, format!("x{now}|x{max}"));
    }
    if let Some(v) = p.vram_gb.filter(|v| *v < 10.0) {
        add("vram", false, format!("{v:.0}"));
    }
    if p.ram_gb.is_some_and(|r| r < 15.0) {
        add("ram", true, String::new());
    }
    if p.hags == Some(true) {
        add("hags", false, String::new());
    }
    out
}

pub(crate) fn active_plan() -> Option<GUID> {
    let mut g: *mut GUID = std::ptr::null_mut();
    let rc = unsafe { PowerGetActiveScheme(None, &mut g) };
    if rc.0 != 0 || g.is_null() {
        return None;
    }
    let plan = unsafe { *g };
    unsafe { LocalFree(Some(HLOCAL(g.cast()))) };
    Some(plan)
}

fn power_plan() -> Option<&'static str> {
    Some(match active_plan()? {
        POWER_SAVER => "saver",
        BALANCED => "balanced",
        HIGH => "high",
        _ => "other",
    })
}

/// Sin el valor, Windows lo tiene encendido.
fn game_mode() -> bool {
    crate::gamedvr::get(r"Software\Microsoft\GameBar", "AutoGameModeEnabled") != Some(0)
}

pub fn read(hags: Option<bool>) -> PcReport {
    const GB: f64 = 1_073_741_824.0;
    let mut p = PcInfo { game_mode: Some(game_mode()), plan: power_plan(), hags, ..Default::default() };
    if let Ok(mut sys) = sysinfo::System::new() {
        sys.refresh_cpu_all();
        sys.refresh_memory();
        p.cpu = sys.cpus().first().map(|c| c.brand().trim().to_string()).filter(|b| !b.is_empty());
        p.threads = Some(sys.cpus().len() as u32).filter(|n| *n > 0);
        p.ram_gb = Some(sys.total_memory() as f64 / GB).filter(|r| *r > 0.0);
    }
    p.cores = sysinfo::System::physical_core_count().ok().map(|n| n as u32);
    if let Ok(nvml) = nvml_wrapper::Nvml::init() {
        p.driver = nvml.sys_driver_version().ok();
        if let Ok(d) = nvml.device_by_index(0) {
            p.gpu = d.name().ok();
            p.vram_gb = d.memory_info().ok().map(|m| m.total as f64 / GB);
            p.pcie = d.current_pcie_link_width().ok().zip(d.max_pcie_link_width().ok());
        }
    }
    if p.gpu.is_none() {
        if let Some(a) = crate::sources::gpu::main_adapter() {
            p.vram_gb = Some(a.total_mb() / 1024.0);
            p.driver = a.driver;
            p.gpu = Some(a.name);
        }
    }
    p.disks = sysinfo::Disks::new_with_refreshed_list().as_ref().map_or(&[][..], |d| &d[..])
        .iter()
        .filter(|d| !d.is_removable() && d.total_space() > 0)
        .map(|d| DiskInfo {
            name: d.mount_point().to_string_lossy().trim_end_matches('\\').to_string(),
            free_gb: d.available_space() as f64 / GB,
            total_gb: d.total_space() as f64 / GB,
        })
        .collect();
    let errors = crate::winlog::gpu_errors(EVENT_DAYS);
    p.gpu_error_last = errors.as_ref().and_then(|e| e.last()).map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string());
    p.gpu_errors = errors.map(|e| e.len() as u32);
    p.obs_failures = crate::winlog::obs_failures(EVENT_DAYS).len() as u32;
    PcReport { advice: advise(&p), info: p }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(p: &PcInfo) -> Vec<&'static str> {
        advise(p).iter().map(|a| a.id).collect()
    }

    #[test]
    fn advises_only_with_data() {
        assert!(advise(&PcInfo::default()).is_empty());
        let mut p = PcInfo { cpu: Some("AMD Ryzen 9 7950X3D 16-Core Processor".into()), game_mode: Some(false), ..Default::default() };
        assert_eq!(ids(&p), ["game_mode_x3d"]);
        p.cpu = Some("AMD Ryzen 7 7800X3D".into());
        assert_eq!(ids(&p), ["game_mode"]);
        p.game_mode = Some(true);
        p.pcie = Some((8, 16));
        p.gpu_errors = Some(3);
        assert_eq!(ids(&p), ["gpu_errors", "pcie"]);
    }

    #[test]
    fn warns_about_nearly_full_disks() {
        let disk = |n: &str, free_gb, total_gb| DiskInfo { name: n.into(), free_gb, total_gb };
        let p = PcInfo { disks: vec![disk("C:", 86.0, 930.0), disk("D:", 12.0, 930.0), disk("J:", 2000.0, 7400.0)], ..Default::default() };
        assert_eq!(advise(&p), [Advice { id: "disk", warn: true, value: "D:|12".into() }]);
    }

    /// Manual, solo lee: `cargo test live_pc -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_pc() {
        println!("{:#?}", read(None));
    }
}
