use crate::model::{ProcUsage, Role};
use std::collections::HashMap;

/// Clasifica un ejecutable por su papel en el directo. Sin distinguir mayúsculas.
pub fn classify(exe: &str, game_exe: Option<&str>) -> Role {
    let exe = exe.to_ascii_lowercase();
    if let Some(game) = game_exe {
        if exe == game.to_ascii_lowercase() {
            return Role::Game;
        }
    }
    match exe.as_str() {
        "obs64.exe" => Role::Obs,
        "virtualdesktop.streamer.exe" | "ovrserver_x64.exe" | "ovrredir.exe" => Role::VrStreamer,
        "vrserver.exe" | "vrcompositor.exe" => Role::VrRuntime,
        _ => Role::Other,
    }
}

/// Suma las filas por `(role, exe)` (exe sin distinguir mayúsculas, se conserva
/// la primera escritura vista) y descarta `Other` ocioso tras sumar.
pub fn aggregate(rows: Vec<ProcUsage>) -> Vec<ProcUsage> {
    let mut out: Vec<ProcUsage> = Vec::new();
    let mut index: HashMap<(Role, String), usize> = HashMap::new();

    for row in rows {
        let key = (row.role, row.exe.to_ascii_lowercase());
        match index.get(&key) {
            Some(&i) => {
                let acc = &mut out[i];
                acc.gpu_3d_pct += row.gpu_3d_pct;
                acc.gpu_encode_pct += row.gpu_encode_pct;
                acc.vram_mb += row.vram_mb;
                acc.cpu_pct += row.cpu_pct;
                acc.ram_mb += row.ram_mb;
            }
            None => {
                index.insert(key, out.len());
                out.push(row);
            }
        }
    }

    out.retain(|r| {
        !(r.role == Role::Other
            && r.gpu_3d_pct + r.gpu_encode_pct < 1.0
            && r.vram_mb < 200.0)
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(role: Role, exe: &str, enc: f32, vram: f32) -> ProcUsage {
        ProcUsage {
            role,
            exe: exe.to_string(),
            gpu_3d_pct: 0.0,
            gpu_encode_pct: enc,
            vram_mb: vram,
            cpu_pct: 0.0,
            ram_mb: 0.0,
        }
    }

    #[test]
    fn classify_known() {
        assert_eq!(classify("obs64.exe", None), Role::Obs);
        assert_eq!(classify("OBS64.EXE", None), Role::Obs);
        assert_eq!(classify("VirtualDesktop.Streamer.exe", None), Role::VrStreamer);
        assert_eq!(classify("OVRServer_x64.exe", None), Role::VrStreamer);
        assert_eq!(classify("OVRRedir.exe", None), Role::VrStreamer);
        assert_eq!(classify("vrserver.exe", None), Role::VrRuntime);
        assert_eq!(classify("vrcompositor.exe", None), Role::VrRuntime);
        assert_eq!(classify("chrome.exe", None), Role::Other);
    }

    #[test]
    fn classify_game() {
        assert_eq!(classify("re2.exe", Some("RE2.exe")), Role::Game);
        assert_eq!(classify("re2.exe", None), Role::Other);
    }

    #[test]
    fn aggregate_merges_two_pids() {
        let rows = vec![
            row(Role::Obs, "obs64.exe", 10.0, 500.0),
            row(Role::Obs, "OBS64.EXE", 15.0, 300.0),
        ];
        let out = aggregate(rows);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].exe, "obs64.exe");
        assert_eq!(out[0].gpu_encode_pct, 25.0);
        assert_eq!(out[0].vram_mb, 800.0);
    }

    #[test]
    fn aggregate_drops_idle_other() {
        let rows = vec![
            row(Role::Other, "idle.exe", 0.2, 100.0),
            row(Role::Other, "busy.exe", 0.5, 300.0),
            row(Role::Other, "gpu.exe", 2.0, 100.0),
        ];
        let out = aggregate(rows);
        let names: Vec<&str> = out.iter().map(|r| r.exe.as_str()).collect();
        assert_eq!(names, vec!["busy.exe", "gpu.exe"]);
    }
}
