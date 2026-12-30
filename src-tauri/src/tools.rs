//! Programas abiertos y lo que gastan de procesador y memoria. La gráfica sale de las muestras de 1 Hz.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// Por debajo de esto no merece la pena enseñarlo.
const MIN_CPU_PCT: f32 = 0.3;
const MIN_RAM_MB: f32 = 150.0;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tool {
    pub exe: String,
    /// Procesos abiertos con ese nombre.
    pub count: u32,
    /// Parte de todo el procesador.
    pub cpu_pct: f32,
    pub ram_mb: f32,
}

/// Junta los procesos por nombre y deja los que gastan algo, de más a menos procesador.
fn group(rows: impl Iterator<Item = (String, f32, f32)>) -> Vec<Tool> {
    let mut by_name: HashMap<String, Tool> = HashMap::new();
    for (exe, cpu_pct, ram_mb) in rows {
        let t = by_name.entry(exe.to_lowercase()).or_insert(Tool { exe, count: 0, cpu_pct: 0.0, ram_mb: 0.0 });
        t.count += 1;
        t.cpu_pct += cpu_pct;
        t.ram_mb += ram_mb;
    }
    let mut out: Vec<Tool> =
        by_name.into_values().filter(|t| t.cpu_pct >= MIN_CPU_PCT || t.ram_mb >= MIN_RAM_MB).collect();
    out.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct).then(b.ram_mb.total_cmp(&a.ram_mb)));
    out
}

/// Guarda la lectura anterior: el uso de procesador es la diferencia entre dos.
#[derive(Default)]
pub struct ToolsState(Mutex<Option<System>>);

impl ToolsState {
    /// `None` en la primera lectura, que aún no tiene con qué comparar.
    pub fn read(&self) -> Option<Vec<Tool>> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let first = guard.is_none();
        if first {
            *guard = System::new().ok();
        }
        let sys = guard.as_mut()?;
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        if first {
            return None;
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        Some(group(sys.processes().values().map(|p| {
            (p.name().to_string_lossy().into_owned(), p.cpu_usage() / cores, p.memory() as f32 / 1_048_576.0)
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_name_and_drops_idle_programs() {
        let row = |n: &str, c, r| (n.to_string(), c, r);
        let out = group(
            [row("Discord.exe", 1.0, 100.0), row("discord.exe", 2.0, 80.0), row("quieto.exe", 0.1, 20.0), row("ram.exe", 0.0, 900.0)]
                .into_iter(),
        );
        assert_eq!(out.iter().map(|t| (t.count, t.cpu_pct, t.ram_mb)).collect::<Vec<_>>(), [(2, 3.0, 180.0), (1, 0.0, 900.0)]);
    }

    /// Manual, solo lee: `cargo test live_tools -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_tools() {
        let s = ToolsState::default();
        assert!(s.read().is_none());
        std::thread::sleep(std::time::Duration::from_secs(2));
        for t in s.read().unwrap().iter().take(25) {
            println!("{t:?}");
        }
    }
}
