use super::Source;
use crate::model::ProcUsage;
use crate::roles::classify;
use std::collections::HashMap;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::core::w;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum EngineKind {
    ThreeD,
    VideoEncode,
    Other,
}

/// Extrae el PID de una instancia `pid_<n>_...` de los contadores de GPU.
fn parse_pid(name: &str) -> Option<u32> {
    name.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

/// LUID `(alta, baja)` de una instancia `..._luid_0xAAAA_0xBBBB_...`.
fn parse_luid(name: &str) -> Option<(u32, u32)> {
    let mut parts = name.split("_luid_0x").nth(1)?.split("_0x");
    let high = u32::from_str_radix(parts.next()?, 16).ok()?;
    let low = u32::from_str_radix(parts.next()?.split('_').next()?, 16).ok()?;
    Some((high, low))
}

/// LUID de la primera GPU NVIDIA (VendorId 0x10DE) según DXGI.
fn nvidia_luid() -> Option<(u32, u32)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            let desc = adapter.GetDesc1().ok()?;
            if desc.VendorId == 0x10DE {
                return Some((desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart));
            }
            i += 1;
        }
        None
    }
}

/// Parsea instancias como `pid_1234_luid_..._phys_0_eng_0_engtype_3D`.
pub fn parse_engine_instance(name: &str) -> Option<(u32, EngineKind)> {
    let pid = parse_pid(name)?;
    let kind = match name.rsplit_once("_engtype_")?.1 {
        "3D" => EngineKind::ThreeD,
        "VideoEncode" => EngineKind::VideoEncode,
        _ => EngineKind::Other,
    };
    Some((pid, kind))
}

/// ¿Caben `count` elementos en el búfer? (Un búfer vacío con `count > 0` sería
/// leer memoria que no es nuestra.)
fn items_fit(count: u32, buf: &[u64]) -> bool {
    (count as usize)
        .checked_mul(std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())
        .is_some_and(|need| need <= std::mem::size_of_val(buf))
}

#[derive(Default, Debug, PartialEq)]
struct Acc {
    gpu_3d: f64,
    gpu_encode: f64,
    vram_bytes: f64,
}

pub struct PdhSource {
    luid: (u32, u32),
    query: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    sys: System,
    cores: f32,
    game_exe: Option<String>,
}

// Los manejadores PDH son punteros opacos que solo se usan desde el hilo que posee la fuente.
unsafe impl Send for PdhSource {}

impl PdhSource {
    /// `None` si Windows no ofrece los contadores de GPU (Windows < 10 1709, etc.).
    pub fn new() -> Option<Self> {
        unsafe {
            let luid = nvidia_luid()?;
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut engine = PDH_HCOUNTER::default();
            let mut memory = PDH_HCOUNTER::default();
            let ok = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut engine,
            ) == 0
                && PdhAddEnglishCounterW(
                    query,
                    w!("\\GPU Process Memory(*)\\Dedicated Usage"),
                    0,
                    &mut memory,
                ) == 0;
            if !ok {
                PdhCloseQuery(query);
                return None;
            }
            // Primera muestra: los contadores de tasa necesitan dos para dar valor.
            PdhCollectQueryData(query);
            let cores = std::thread::available_parallelism()
                .map(|n| n.get() as f32)
                .unwrap_or(1.0);
            Some(Self {
                luid,
                query,
                engine,
                memory,
                sys: System::new().ok()?,
                cores,
                game_exe: None,
            })
        }
    }

    /// `None` si el contador no se pudo leer; reintenta si la lista de instancias crece.
    fn read_array(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        unsafe {
            let mut size = 0u32;
            let mut count = 0u32;
            let mut status =
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            // u64 como respaldo para garantizar la alineación de las estructuras.
            let mut buf: Vec<u64> = Vec::new();
            for _ in 0..4 {
                if status != PDH_MORE_DATA {
                    break;
                }
                buf = vec![0u64; (size as usize).div_ceil(8) + 8];
                let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                status = PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    Some(items),
                );
            }
            if status != 0 || !items_fit(count, &buf) {
                return None;
            }
            let items = buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W;
            Some(
                (0..count as usize)
                    .filter_map(|i| {
                        let item = &*items.add(i);
                        // 0 = valid data, 1 = new data
                        if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                            return None;
                        }
                        let name = item.szName.to_string().ok()?;
                        Some((name, item.FmtValue.Anonymous.doubleValue))
                    })
                    .collect(),
            )
        }
    }
}

/// Suma por PID las instancias del adaptador `luid`; ignora las de otros adaptadores.
fn accumulate(
    engine: &[(String, f64)],
    memory: &[(String, f64)],
    luid: (u32, u32),
) -> HashMap<u32, Acc> {
    let mut per_pid: HashMap<u32, Acc> = HashMap::new();
    for (name, value) in engine {
        if parse_luid(name) != Some(luid) {
            continue;
        }
        if let Some((pid, kind)) = parse_engine_instance(name) {
            let acc = per_pid.entry(pid).or_default();
            match kind {
                EngineKind::ThreeD => acc.gpu_3d += value,
                EngineKind::VideoEncode => acc.gpu_encode += value,
                EngineKind::Other => {}
            }
        }
    }
    for (name, value) in memory {
        if parse_luid(name) != Some(luid) {
            continue;
        }
        if let Some(pid) = parse_pid(name) {
            per_pid.entry(pid).or_default().vram_bytes += value;
        }
    }
    per_pid
}
impl Drop for PdhSource {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

impl Source<Vec<ProcUsage>> for PdhSource {
    fn read(&mut self) -> Option<Vec<ProcUsage>> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
        }
        let engine = Self::read_array(self.engine)?;
        let memory = Self::read_array(self.memory)?;
        let per_pid = accumulate(&engine, &memory, self.luid);

        // CPU y RAM solo de los procesos que aparecen en los contadores de GPU.
        let pids: Vec<Pid> = per_pid.keys().map(|&p| Pid::from_u32(p)).collect();
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&pids),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );

        let rows = per_pid
            .into_iter()
            .filter_map(|(pid, acc)| {
                let proc = self.sys.process(Pid::from_u32(pid))?;
                let exe = proc.name().to_string_lossy().into_owned();
                if exe.is_empty() {
                    return None;
                }
                Some(ProcUsage {
                    role: classify(&exe, self.game_exe.as_deref()),
                    exe,
                    gpu_3d_pct: acc.gpu_3d as f32,
                    gpu_encode_pct: acc.gpu_encode as f32,
                    vram_mb: (acc.vram_bytes / 1_048_576.0) as f32,
                    cpu_pct: proc.cpu_usage() / self.cores,
                    ram_mb: (proc.memory() as f64 / 1_048_576.0) as f32,
                })
            })
            .collect();
        Some(rows)
    }

    fn set_game(&mut self, exe: Option<&str>, _pid: Option<u32>) {
        self.game_exe = exe.map(str::to_owned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Role;

    #[test]
    fn parse_3d() {
        assert_eq!(
            parse_engine_instance("pid_1234_luid_0x00000000_0x0000D1B4_phys_0_eng_0_engtype_3D"),
            Some((1234, EngineKind::ThreeD))
        );
    }

    #[test]
    fn parse_encode() {
        assert_eq!(
            parse_engine_instance("pid_88_luid_0x00000000_0x0000D1B4_phys_0_eng_2_engtype_VideoEncode"),
            Some((88, EngineKind::VideoEncode))
        );
    }

    #[test]
    fn parse_garbage() {
        assert_eq!(parse_engine_instance("_Total"), None);
    }

    #[test]
    fn accumulate_counts_only_nvidia_luid() {
        let nv = (0, 0xD1B4);
        let eng = vec![
            ("pid_10_luid_0x00000000_0x0000D1B4_phys_0_eng_0_engtype_3D".to_string(), 5.0),
            ("pid_10_luid_0x00000000_0x0000D1B4_phys_0_eng_1_engtype_3D".to_string(), 2.0),
            ("pid_10_luid_0x00000000_0x0000D1B4_phys_0_eng_2_engtype_VideoEncode".to_string(), 7.0),
            ("pid_10_luid_0x00000000_0x0000FFFF_phys_0_eng_0_engtype_3D".to_string(), 50.0),
            ("pid_11_luid_0x00000000_0x0000FFFF_phys_0_eng_0_engtype_VideoEncode".to_string(), 9.0),
        ];
        let mem = vec![
            ("pid_10_luid_0x00000000_0x0000D1B4_phys_0".to_string(), 1000.0),
            ("pid_10_luid_0x00000000_0x0000FFFF_phys_0".to_string(), 5000.0),
            ("pid_11_luid_0x00000000_0x0000FFFF_phys_0".to_string(), 300.0),
        ];
        let out = accumulate(&eng, &mem, nv);
        assert_eq!(out.len(), 1);
        assert_eq!(out[&10], Acc { gpu_3d: 7.0, gpu_encode: 7.0, vram_bytes: 1000.0 });
    }

    #[test]
    fn items_fit_rejects_empty_or_short_buffer() {
        let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        assert!(items_fit(0, &[]));
        assert!(!items_fit(1, &[]));
        let buf = vec![0u64; (2 * item).div_ceil(8)];
        assert!(items_fit(2, &buf));
        assert!(!items_fit(3, &buf));
    }

    #[test]
    fn parse_luid_works() {
        assert_eq!(parse_luid("pid_1_luid_0x00000000_0x0000D1B4_phys_0"), Some((0, 0xD1B4)));
        assert_eq!(parse_luid("_Total"), None);
    }

    #[test]
    fn parse_memory_instance_pid() {
        assert_eq!(parse_pid("pid_4321_luid_0x00000000_0x0000D1B4_phys_0"), Some(4321));
    }

    #[test]
    #[ignore]
    fn live_pdh_reads_obs() {
        let mut src = PdhSource::new().expect("PDH no disponible");
        let _ = src.read();
        std::thread::sleep(std::time::Duration::from_millis(1000));
        let mut rows = src.read().expect("lectura PDH");
        rows.sort_by(|a, b| b.gpu_3d_pct.total_cmp(&a.gpu_3d_pct));
        for r in &rows {
            println!("{:?} {} 3d={:.1} enc={:.1} vram={:.0}MB cpu={:.1} ram={:.0}MB",
                r.role, r.exe, r.gpu_3d_pct, r.gpu_encode_pct, r.vram_mb, r.cpu_pct, r.ram_mb);
        }
        println!("dwm vram={:?}", rows.iter().find(|r| r.exe == "dwm.exe").map(|r| r.vram_mb));
        println!("rows={}, obs={}", rows.len(), rows.iter().any(|r| r.role == Role::Obs));
    }
}
