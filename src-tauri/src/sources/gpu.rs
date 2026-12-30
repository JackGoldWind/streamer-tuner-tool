//! La gráfica principal del PC y su uso total según Windows, para AMD e Intel.
//! En NVIDIA manda NVML, que además da la temperatura.

use windows::core::{w, Interface};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW, PDH_HCOUNTER, PDH_HQUERY,
};

use super::pdh::{engine_kind, parse_luid, read_array, EngineKind};
use super::Source;
use crate::model::GpuGlobal;

const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;
const INTEL: u32 = 0x8086;
const MB: f64 = 1_048_576.0;
/// Con menos memoria propia que esto, la gráfica va integrada y usa la RAM del PC.
const INTEGRATED_MB: f64 = 1024.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub luid: (u32, u32),
    pub vendor: u32,
    pub name: String,
    pub dedicated_mb: f64,
    pub shared_mb: f64,
    pub driver: Option<String>,
}

impl Adapter {
    fn integrated(&self) -> bool {
        self.dedicated_mb < INTEGRATED_MB
    }

    pub fn total_mb(&self) -> f64 {
        self.dedicated_mb + if self.integrated() { self.shared_mb } else { 0.0 }
    }
}

/// NVIDIA primero (es la que lee NVML); si no hay, la AMD o Intel con más memoria propia.
/// Las pantallas virtuales y el dibujado por software no cuentan.
fn choose(all: Vec<Adapter>) -> Option<Adapter> {
    if let Some(i) = all.iter().position(|a| a.vendor == NVIDIA) {
        return all.into_iter().nth(i);
    }
    all.into_iter()
        .filter(|a| matches!(a.vendor, AMD | INTEL))
        .max_by(|a, b| a.dedicated_mb.total_cmp(&b.dedicated_mb))
}

/// Versión que Windows guarda en un número: `32.0.16.2140`.
fn version(v: i64) -> String {
    let part = |n: u32| (v >> (n * 16)) & 0xFFFF;
    format!("{}.{}.{}.{}", part(3), part(2), part(1), part(0))
}

pub fn main_adapter() -> Option<Adapter> {
    let mut all = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut i = 0;
        while let Ok(a) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let end = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
            all.push(Adapter {
                luid: (d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart),
                vendor: d.VendorId,
                name: String::from_utf16_lossy(&d.Description[..end]).trim().to_string(),
                dedicated_mb: d.DedicatedVideoMemory as f64 / MB,
                shared_mb: d.SharedSystemMemory as f64 / MB,
                driver: a.CheckInterfaceSupport(&IDXGIDevice::IID).ok().map(version),
            });
        }
    }
    choose(all)
}

/// Motor físico de una instancia: `phys_0_eng_3`.
fn engine_id(name: &str) -> Option<&str> {
    let from = name.find("_phys_")?;
    Some(&name[from..name.rfind("_engtype_")?])
}

/// Uso de la gráfica y del codificador, como el Administrador de tareas: se suman los programas de
/// cada motor y manda el motor más ocupado. Sin motor de codificar visible, el codificador es `None`.
fn usage(engines: &[(String, f64)], luid: (u32, u32)) -> (f32, Option<f32>) {
    let mut per: std::collections::HashMap<&str, (EngineKind, f64)> = Default::default();
    for (name, v) in engines.iter().filter(|(n, _)| parse_luid(n) == Some(luid)) {
        if let (Some(id), Some(kind)) = (engine_id(name), engine_kind(name)) {
            per.entry(id).or_insert((kind, 0.0)).1 += v;
        }
    }
    let busiest = |k: EngineKind| {
        per.values().filter(|(kind, _)| *kind == k).map(|(_, v)| v.min(100.0) as f32).reduce(f32::max)
    };
    (busiest(EngineKind::ThreeD).unwrap_or(0.0), busiest(EngineKind::VideoEncode))
}

fn of_adapter(rows: &[(String, f64)], luid: (u32, u32)) -> f64 {
    rows.iter().filter(|(n, _)| parse_luid(n) == Some(luid)).map(|(_, v)| v).sum()
}

pub struct WindowsGpu {
    adapter: Adapter,
    query: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

// Los manejadores PDH son punteros opacos que solo se usan desde el hilo que posee la fuente.
unsafe impl Send for WindowsGpu {}

impl WindowsGpu {
    pub fn new() -> Option<Self> {
        let adapter = main_adapter()?;
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut s = Self { adapter, query, engine: Default::default(), dedicated: Default::default(), shared: Default::default() };
            let ok = PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut s.engine) == 0
                && PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut s.dedicated) == 0
                && PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Shared Usage"), 0, &mut s.shared) == 0;
            // Primera muestra: los contadores de tasa necesitan dos para dar valor.
            PdhCollectQueryData(query);
            ok.then_some(s)
        }
    }
}

impl Drop for WindowsGpu {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

impl Source<GpuGlobal> for WindowsGpu {
    fn read(&mut self) -> Option<GpuGlobal> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
        }
        let a = &self.adapter;
        let (gpu_pct, encoder_pct) = usage(&read_array(self.engine)?, a.luid);
        let mut used = of_adapter(&read_array(self.dedicated)?, a.luid);
        if a.integrated() {
            used += of_adapter(&read_array(self.shared)?, a.luid);
        }
        Some(GpuGlobal {
            vram_used_mb: (used / MB) as f32,
            vram_total_mb: a.total_mb() as f32,
            temp_c: None,
            encoder_pct,
            gpu_pct,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(vendor: u32, dedicated_mb: f64) -> Adapter {
        Adapter { luid: (0, 1), vendor, name: String::new(), dedicated_mb, shared_mb: 16_000.0, driver: None }
    }

    #[test]
    fn picks_the_card_that_plays() {
        let v = |list: &[(u32, f64)]| choose(list.iter().map(|(v, m)| adapter(*v, *m)).collect()).map(|a| (a.vendor, a.dedicated_mb));
        // Integrada de Ryzen y Radeon aparte.
        assert_eq!(v(&[(AMD, 512.0), (AMD, 16_000.0)]), Some((AMD, 16_000.0)));
        assert_eq!(v(&[(INTEL, 128.0), (NVIDIA, 8000.0)]), Some((NVIDIA, 8000.0)));
        assert_eq!(v(&[(INTEL, 128.0)]), Some((INTEL, 128.0)));
        // Solo pantallas virtuales.
        assert_eq!(v(&[(0x1414, 0.0), (0x1234, 9000.0)]), None);
    }

    #[test]
    fn integrated_cards_count_shared_memory() {
        assert_eq!(adapter(INTEL, 128.0).total_mb(), 16_128.0);
        assert_eq!(adapter(AMD, 16_000.0).total_mb(), 16_000.0);
    }

    #[test]
    fn busiest_engine_wins_and_encoder_can_be_missing() {
        let row = |pid: u32, luid: &str, eng: u32, kind: &str, v: f64| {
            (format!("pid_{pid}_luid_0x00000000_0x{luid}_phys_0_eng_{eng}_engtype_{kind}"), v)
        };
        let mut rows = vec![
            row(1, "000000AA", 0, "3D", 60.0),
            row(2, "000000AA", 0, "3D", 25.0),
            row(1, "000000AA", 5, "3D", 10.0),
            row(1, "000000BB", 0, "3D", 99.0),
        ];
        assert_eq!(usage(&rows, (0, 0xAA)), (85.0, None));
        rows.push(row(2, "000000AA", 3, "Video Codec 0", 30.0));
        rows.push(row(3, "000000AA", 3, "Video Codec 0", 12.0));
        assert_eq!(usage(&rows, (0, 0xAA)), (85.0, Some(42.0)));
        rows.push(row(4, "000000AA", 0, "3D", 40.0));
        assert_eq!(usage(&rows, (0, 0xAA)).0, 100.0);
    }

    #[test]
    fn driver_version_reads_as_in_windows() {
        assert_eq!(version((32 << 48) | (16 << 16) | 2140), "32.0.16.2140");
    }

    /// En un PC con NVIDIA permite comparar lo que da Windows con lo que da NVML.
    #[test]
    #[ignore]
    fn live_windows_gpu() {
        println!("{:?}", main_adapter());
        let mut win = WindowsGpu::new().unwrap();
        let mut nv = crate::sources::nvml::NvmlSource::new();
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            println!("windows {:?}\nnvml    {:?}", win.read(), nv.as_mut().and_then(|n| n.read()));
        }
    }
}
