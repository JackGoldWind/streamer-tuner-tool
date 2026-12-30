use serde::{Deserialize, Serialize};

/// Papel de un proceso dentro del directo VR.
#[derive(Serialize, Deserialize, Hash, Eq, PartialEq, Clone, Copy, Debug)]
pub enum Role {
    Obs,
    Game,
    VrStreamer,
    VrRuntime,
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProcUsage {
    pub role: Role,
    pub exe: String,
    pub gpu_3d_pct: f32,
    pub gpu_encode_pct: f32,
    pub vram_mb: f32,
    pub cpu_pct: f32,
    pub ram_mb: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GpuGlobal {
    pub vram_used_mb: f32,
    pub vram_total_mb: f32,
    /// `None` en AMD e Intel: Windows no la da.
    pub temp_c: Option<f32>,
    /// `None` si Windows no enseña el motor de codificar.
    pub encoder_pct: Option<f32>,
    pub gpu_pct: f32,
}

/// Estado del directo vertical (plugin Aitum Vertical), leído por su vendor de obs-websocket.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct VerticalStatus {
    pub streaming: bool,
    pub recording: bool,
    pub backtrack: bool,
    pub virtual_camera: bool,
}

impl VerticalStatus {
    /// ¿Usa el codificador ahora? (la cámara virtual no codifica)
    pub fn active(&self) -> bool {
        self.streaming || self.recording || self.backtrack
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ObsStats {
    pub output_skipped_frames: u64,
    pub output_total_frames: u64,
    pub render_skipped_frames: u64,
    pub render_total_frames: u64,
    pub stream_dropped_frames: Option<u64>,
    pub stream_total_frames: Option<u64>,
    pub active_fps: f32,
    pub output_fps: f32,
    /// Milisegundos que tarda OBS en dibujar un frame.
    #[serde(default)]
    pub render_ms: Option<f32>,
    pub streaming: bool,
    pub recording: bool,
    /// Búfer de repetición. `None` si OBS no lo tiene activado en sus ajustes o no respondió.
    #[serde(default)]
    pub replay_buffer: Option<bool>,
    pub encoder: Option<String>,
    pub scene: Option<String>,
    /// `None` si el plugin vertical no está o no respondió.
    #[serde(default)]
    pub vertical: Option<VerticalStatus>,
    /// Salidas de Aitum Multistream en marcha, por su nombre.
    #[serde(default)]
    pub multi: Vec<String>,
    /// Directos de Aitum Vertical en marcha, por su nombre.
    #[serde(default)]
    pub vertical_streams: Vec<String>,
}

impl ObsStats {
    /// Salidas de OBS en marcha, en orden fijo. Vacío = OBS parado. Las `v_*` son de Aitum
    /// Vertical, que tiene su propio búfer y su propio codificador.
    pub fn outputs(&self) -> Vec<&'static str> {
        let v = |f: fn(&VerticalStatus) -> bool| self.vertical.as_ref().is_some_and(f);
        [
            ("stream", self.streaming),
            ("record", self.recording),
            ("replay", self.replay_buffer == Some(true)),
            ("multi", !self.multi.is_empty()),
            ("v_stream", v(|v| v.streaming)),
            ("v_record", v(|v| v.recording)),
            ("v_replay", v(|v| v.backtrack)),
        ]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(id, _)| id)
        .collect()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HeadsetStats {
    pub fps: f32,
    pub dropped_pct: f32,
    pub reprojected_pct: f32,
}

/// CPU y RAM de todo el equipo.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SystemStats {
    pub cpu_pct: f32,
    /// El núcleo más ocupado.
    pub cpu_core_pct: f32,
    pub ram_used_mb: f32,
    pub ram_total_mb: f32,
}

/// Una muestra de todo lo medido en un instante. Un dato sin fuente es `None`, nunca 0.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Snapshot {
    pub t_ms: u64,
    pub procs: Vec<ProcUsage>,
    pub gpu: Option<GpuGlobal>,
    pub obs: Option<ObsStats>,
    pub game_fps: Option<f32>,
    pub game_frametime_ms: Option<f32>,
    pub headset: Option<HeadsetStats>,
    #[serde(default)]
    pub system: Option<SystemStats>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_roundtrip_keeps_none() {
        let s = Snapshot {
            t_ms: 1000,
            procs: vec![],
            gpu: None,
            obs: None,
            game_fps: None,
            game_frametime_ms: None,
            headset: None,
            system: None,
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"obs\":null"));
        let back: Snapshot = serde_json::from_str(&json).unwrap();
        assert!(back.obs.is_none() && back.game_fps.is_none());
    }

    #[test]
    fn old_obs_stats_without_vertical_loads() {
        let json = r#"{"output_skipped_frames":0,"output_total_frames":0,"render_skipped_frames":0,"render_total_frames":0,"stream_dropped_frames":null,"stream_total_frames":null,"active_fps":60.0,"output_fps":60.0,"streaming":false,"recording":false,"encoder":null,"scene":null}"#;
        let s: ObsStats = serde_json::from_str(json).unwrap();
        assert_eq!(s.vertical, None);
        assert_eq!(s.replay_buffer, None);
    }
}
