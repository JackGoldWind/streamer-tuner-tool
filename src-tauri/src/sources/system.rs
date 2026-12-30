//! CPU y RAM de todo el equipo.

use super::Source;
use crate::model::SystemStats;
use sysinfo::System;

pub struct SystemSource {
    sys: System,
    /// La primera lectura de CPU no vale: se mide entre dos lecturas.
    primed: bool,
}

impl SystemSource {
    pub fn new() -> Option<Self> {
        Some(Self { sys: System::new().ok()?, primed: false })
    }
}

/// `None` si falta algún dato (sin núcleos o sin RAM total no hay medida).
pub fn system_stats(cores: &[f32], used: u64, total: u64) -> Option<SystemStats> {
    if cores.is_empty() || total == 0 {
        return None;
    }
    const MB: f64 = 1_048_576.0;
    Some(SystemStats {
        cpu_pct: cores.iter().sum::<f32>() / cores.len() as f32,
        cpu_core_pct: cores.iter().copied().fold(0.0, f32::max),
        ram_used_mb: (used as f64 / MB) as f32,
        ram_total_mb: (total as f64 / MB) as f32,
    })
}

impl Source<SystemStats> for SystemSource {
    fn read(&mut self) -> Option<SystemStats> {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        if !std::mem::replace(&mut self.primed, true) {
            return None;
        }
        let cores: Vec<f32> = self.sys.cpus().iter().map(|c| c.usage()).collect();
        system_stats(&cores, self.sys.used_memory(), self.sys.total_memory())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_cores_and_keeps_the_busiest() {
        let s = system_stats(&[10.0, 90.0], 8 * 1_048_576, 16 * 1_048_576).unwrap();
        assert_eq!((s.cpu_pct, s.cpu_core_pct, s.ram_used_mb, s.ram_total_mb), (50.0, 90.0, 8.0, 16.0));
    }

    #[test]
    fn missing_data_is_none() {
        assert!(system_stats(&[], 1, 2).is_none());
        assert!(system_stats(&[1.0], 0, 0).is_none());
    }
}
