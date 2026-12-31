//! Almacenamiento local en `%APPDATA%/VRStreamTuner/`: ajustes, línea base y sesiones de prueba.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conntest::ConnBook;
use crate::headset::ConnectionMode;
use crate::model::ProcUsage;
use crate::rules::{Mode, Recommendation, SessionSummary};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Baseline {
    pub taken_at: String,
    pub scene: Option<String>,
    pub encoder: Option<String>,
    pub obs_usage: ProcUsage,
    pub samples: usize,
    /// ¿Estaba activo el vertical durante la línea base? `None` si no se sabe o en
    /// líneas base de fase 1.
    #[serde(default)]
    pub vertical_active: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GameSession {
    pub id: String,
    pub game_exe: String,
    pub mode: Mode,
    pub started_at: String,
    pub duration_s: u32,
    pub incomplete: bool,
    pub summary: SessionSummary,
    pub recommendations: Vec<Recommendation>,
    /// Ajustes de OBS durante la prueba; falta en las anteriores a la 0.5.0.
    #[serde(default)]
    pub obs_setup: Option<crate::obscfg::ObsSetup>,
    /// Ajustes del juego durante la prueba; falta en las anteriores a la 0.16.
    #[serde(default)]
    pub played: Option<crate::profiles::Played>,
}

/// Dónde está obs-websocket. La contraseña nunca va aquí (va al almacén de credenciales).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ObsSettings {
    pub host: String,
    pub port: u16,
}

impl Default for ObsSettings {
    /// Valores por defecto de obs-websocket.
    fn default() -> Self {
        Self { host: "localhost".into(), port: 4455 }
    }
}

/// Elecciones de VR del usuario (visor, modo) y el runtime OpenXR a restaurar.
#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VrSettings {
    #[serde(default)]
    pub headset: Option<String>,
    #[serde(default)]
    pub mode: Option<ConnectionMode>,
    #[serde(default)]
    pub openxr_undo: Option<String>,
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// `%APPDATA%/VRStreamTuner`.
    pub fn default_root() -> PathBuf {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("VRStreamTuner")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn baseline_path(&self) -> PathBuf {
        self.root.join("baseline.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn save_obs_settings(&self, s: &ObsSettings) -> io::Result<()> {
        write_json_atomic(&self.settings_path(), s)
    }

    /// Ajustes guardados; si faltan o no se pueden leer, los de por defecto.
    pub fn load_obs_settings(&self) -> ObsSettings {
        fs::read_to_string(self.settings_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn vr_path(&self) -> PathBuf {
        self.root.join("vr.json")
    }

    pub fn save_vr_settings(&self, s: &VrSettings) -> io::Result<()> {
        write_json_atomic(&self.vr_path(), s)
    }

    /// Ajustes VR guardados; si faltan o no se pueden leer, los de por defecto.
    pub fn load_vr_settings(&self) -> VrSettings {
        fs::read_to_string(self.vr_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn connections_path(&self) -> PathBuf {
        self.root.join("connections.json")
    }

    pub fn save_connections(&self, b: &ConnBook) -> io::Result<()> {
        write_json_atomic(&self.connections_path(), b)
    }

    /// Conexiones probadas por juego; si faltan o no se pueden leer, ninguna.
    pub fn load_connections(&self) -> ConnBook {
        fs::read_to_string(self.connections_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn sessions_dir(&self) -> PathBuf {
        self.root.join("sessions")
    }

    pub fn save_baseline(&self, b: &Baseline) -> io::Result<()> {
        write_json_atomic(&self.baseline_path(), b)
    }

    pub fn load_baseline(&self) -> Option<Baseline> {
        let text = fs::read_to_string(self.baseline_path()).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save_session(&self, s: &GameSession) -> io::Result<()> {
        write_json_atomic(&self.sessions_dir().join(format!("{}.json", s.id)), s)
    }

    /// Sesiones de ese juego (sin distinguir mayúsculas), la más reciente primero.
    pub fn list_sessions(&self, game_exe: &str) -> Vec<GameSession> {
        let mut out = self.all_sessions();
        out.retain(|s| s.game_exe.eq_ignore_ascii_case(game_exe));
        out
    }

    /// Sesiones de todos los juegos, la más reciente primero.
    pub fn all_sessions(&self) -> Vec<GameSession> {
        let Ok(rd) = fs::read_dir(self.sessions_dir()) else { return Vec::new() };
        let mut out: Vec<GameSession> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str::<GameSession>(&t).ok())
            .collect();
        out.sort_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| b.id.cmp(&a.id)));
        out
    }
}

/// Escribe en un archivo temporal vecino y lo renombra sobre el destino.
pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Role;
    use crate::stats::SeriesStats;

    fn summary(mode: Mode) -> SessionSummary {
        SessionSummary {
            mode,
            vram_pct: Some(SeriesStats { avg: 80.0, p95: 87.5, max: 90.0, n: 3 }),
            encoder_pct: None,
            obs_dropped_pct: Some(0.5),
            obs_skipped_pct: None,
            obs_render_lag_pct: None,
            obs_output_fps: Some(60.0),
            obs_encoder: Some("nvenc".into()),
            vr_streamer_encode_pct: None,
            game_fps: None,
            headset: None,
            role_usage: vec![],
            vertical_active: None,
            obs_outputs: None,
            detail: Default::default(),
        }
    }

    fn session(id: &str, exe: &str, started: &str) -> GameSession {
        GameSession {
            id: id.into(),
            game_exe: exe.into(),
            mode: Mode::VrStream,
            started_at: started.into(),
            duration_s: 150,
            incomplete: false,
            summary: summary(Mode::VrStream),
            obs_setup: None,
            played: None,
            recommendations: vec![],
        }
    }

    fn json<T: Serialize>(v: &T) -> serde_json::Value {
        serde_json::to_value(v).unwrap()
    }

    #[test]
    fn old_baseline_without_vertical_loads() {
        // Línea base guardada en fase 1: sin `vertical_active`.
        let old = r#"{"taken_at":"t","scene":null,"encoder":null,
            "obs_usage":{"role":"Obs","exe":"obs64.exe","gpu_3d_pct":1.0,"gpu_encode_pct":1.0,
            "vram_mb":1.0,"cpu_pct":1.0,"ram_mb":1.0},"samples":60}"#;
        let b: Baseline = serde_json::from_str(old).unwrap();
        assert_eq!(b.vertical_active, None);
    }

    #[test]
    fn store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        assert!(store.load_baseline().is_none());

        let b = Baseline {
            taken_at: "2026-12-09T10:00:00+01:00".into(),
            scene: Some("Escena".into()),
            encoder: None,
            obs_usage: ProcUsage {
                role: Role::Obs,
                exe: "obs64.exe".into(),
                gpu_3d_pct: 5.0,
                gpu_encode_pct: 1.0,
                vram_mb: 300.0,
                cpu_pct: 2.0,
                ram_mb: 400.0,
            },
            samples: 60,
            vertical_active: Some(true),
        };
        store.save_baseline(&b).unwrap();
        assert_eq!(json(&store.load_baseline().unwrap()), json(&b));

        let s = session("20261209-100000-game", "Game.exe", "2026-12-09T10:00:00+01:00");
        store.save_session(&s).unwrap();
        let back = store.list_sessions("game.EXE");
        assert_eq!(back.len(), 1);
        assert_eq!(json(&back[0]), json(&s));
        // sin restos del archivo temporal
        let tmp: Vec<_> = fs::read_dir(dir.path().join("sessions"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "tmp"))
            .collect();
        assert!(tmp.is_empty());
    }

    #[test]
    fn obs_settings_default_roundtrip_and_no_password() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        assert_eq!(store.load_obs_settings(), ObsSettings { host: "localhost".into(), port: 4455 });

        let cfg = ObsSettings { host: "192.168.1.20".into(), port: 4460 };
        store.save_obs_settings(&cfg).unwrap();
        assert_eq!(store.load_obs_settings(), cfg);
        let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
        assert!(!text.to_lowercase().contains("password"));

        // Archivo dañado: valores por defecto.
        fs::write(dir.path().join("settings.json"), "{no es json").unwrap();
        assert_eq!(store.load_obs_settings(), ObsSettings::default());
    }

    #[test]
    fn vr_settings_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let cfg = VrSettings {
            headset: Some("quest2".into()),
            mode: Some(ConnectionMode::AirLink),
            openxr_undo: Some("C:/x/oculus_openxr.json".into()),
        };
        store.save_vr_settings(&cfg).unwrap();
        assert_eq!(store.load_vr_settings(), cfg);
    }

    #[test]
    fn vr_settings_missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        assert_eq!(store.load_vr_settings(), VrSettings::default());
        // Campos ausentes: por defecto.
        fs::write(dir.path().join("vr.json"), "{}").unwrap();
        assert_eq!(store.load_vr_settings(), VrSettings::default());
    }

    #[test]
    fn list_sessions_filters_and_sorts_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        store.save_session(&session("a", "g.exe", "2026-12-09T10:00:00+01:00")).unwrap();
        store.save_session(&session("b", "g.exe", "2026-12-09T11:00:00+01:00")).unwrap();
        store.save_session(&session("c", "other.exe", "2026-12-09T12:00:00+01:00")).unwrap();
        let ids: Vec<_> = store.list_sessions("G.exe").into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["b", "a"]);
        assert!(store.list_sessions("none.exe").is_empty());
    }
}
