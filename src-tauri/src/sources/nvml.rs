use super::Source;
use crate::model::GpuGlobal;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::Nvml;

/// Lectura global de la GPU NVIDIA 0 vía NVML.
pub struct NvmlSource {
    nvml: Nvml,
}

impl NvmlSource {
    /// `None` si NVML no carga (sin driver NVIDIA).
    pub fn new() -> Option<Self> {
        let nvml = Nvml::init().ok()?;
        nvml.device_by_index(0).ok()?;
        Some(Self { nvml })
    }
}

impl Source<GpuGlobal> for NvmlSource {
    fn read(&mut self) -> Option<GpuGlobal> {
        let dev = self.nvml.device_by_index(0).ok()?;
        let mem = dev.memory_info().ok()?;
        let temp = dev.temperature(TemperatureSensor::Gpu).ok()?;
        let enc = dev.encoder_utilization().ok()?;
        let util = dev.utilization_rates().ok()?;
        Some(GpuGlobal {
            vram_used_mb: (mem.used as f64 / 1_048_576.0) as f32,
            vram_total_mb: (mem.total as f64 / 1_048_576.0) as f32,
            temp_c: Some(temp as f32),
            encoder_pct: Some(enc.utilization as f32),
            gpu_pct: util.gpu as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_nvml_reads_gpu() {
        let mut src = NvmlSource::new().expect("NVML no carga");
        println!("{:?}", src.read());
    }
}
