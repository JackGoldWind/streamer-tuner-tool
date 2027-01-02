//! Ajustes de SteamVR y de Steam Link (`config\steamvr.vrsettings`), con SteamVR cerrado: al salir
//! vuelve a escribir su archivo. De cada valor se guarda cómo estaba la primera vez.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const VR_RUNNING: &[&str] = &["vrserver.exe", "vrmonitor.exe", "vrcompositor.exe"];

enum Takes {
    Switch,
    Whole(f64, f64),
    Real(f64, f64),
}
use Takes::{Real, Switch, Whole};

/// Sección, nombre, lo que trae SteamVR de fábrica y qué admite.
struct Key(&'static str, &'static str, f64, Takes);

/// Los valores de fábrica salen de `default.vrsettings`, de SteamVR.
const KEYS: &[Key] = &[
    Key("steamvr", "preferredRefreshRate", 90.0, Whole(60.0, 144.0)),
    Key("steamvr", "supersampleManualOverride", 0.0, Switch),
    Key("steamvr", "supersampleScale", 1.0, Real(0.2, 5.0)),
    Key("steamvr", "motionSmoothing", 1.0, Switch),
    Key("steamvr", "allowSupersampleFiltering", 1.0, Switch),
    Key("steamvr", "enableHomeApp", 0.0, Switch),
    Key("steamvr", "showMirrorView", 0.0, Switch),
    Key("driver_vrlink", "automaticBandwidth", 1.0, Switch),
    Key("driver_vrlink", "targetBandwidth", 200.0, Whole(10.0, 350.0)),
    Key("driver_vrlink", "10bit", 1.0, Switch),
    Key("driver_vrlink", "useSharpening", 0.0, Switch),
    Key("driver_vrlink", "sharpeningStrength", 0.2, Real(0.0, 1.0)),
];
const PER_GAME: Key = Key("", "resolutionScale", 100.0, Whole(20.0, 500.0));

/// La clave de un identificador: «steamvr.motionSmoothing» o «game.620».
fn find(id: &str) -> Option<(String, &'static Key)> {
    if let Some(app) = id.strip_prefix("game.") {
        return (!app.is_empty() && app.len() < 12 && app.bytes().all(|b| b.is_ascii_digit())).then(|| (format!("steam.app.{app}"), &PER_GAME));
    }
    let (section, name) = id.split_once('.')?;
    KEYS.iter().find(|k| k.0 == section && k.1 == name).map(|k| (section.to_string(), k))
}

fn as_number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_bool().map(|b| b as u8 as f64))
}

fn json_of(k: &Key, v: f64) -> Option<Value> {
    match k.3 {
        Switch => (v == 0.0 || v == 1.0).then(|| Value::Bool(v == 1.0)),
        Whole(a, b) => (v >= a && v <= b && v.fract() == 0.0).then(|| Value::from(v as i64)),
        Real(a, b) => (v >= a && v <= b).then(|| Value::from(v)),
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Setting {
    pub id: String,
    pub value: f64,
    pub original: f64,
    pub switch: bool,
    pub min: f64,
    pub max: f64,
    /// La app lo cambió y puede dejarlo como estaba.
    pub changed: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VrGame {
    pub id: String,
    pub name: String,
    pub scale: f64,
    pub changed: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct VrTune {
    pub running: bool,
    pub settings: Vec<Setting>,
    /// Juegos de VR con su resolución propia.
    pub games: Vec<VrGame>,
    /// Resolución que SteamVR pondría sola con esta gráfica, en tanto por uno.
    pub auto_scale: Option<f64>,
    /// Hercios que admiten las gafas elegidas.
    pub refresh: Vec<u32>,
    pub debug_tool: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved(BTreeMap<String, Option<Value>>);

pub struct Files {
    pub settings: PathBuf,
    pub saved: PathBuf,
}

impl Files {
    pub fn real() -> Option<Self> {
        let settings = crate::steam::steam_root()?.join("config").join("steamvr.vrsettings");
        settings.is_file().then(|| Self { settings, saved: crate::store::Store::default_root().join("steamvr.json") })
    }

    fn read(&self) -> Result<Map<String, Value>, &'static str> {
        let text = std::fs::read_to_string(&self.settings).map_err(|_| "vrt_none")?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "vrt_format")
    }

    fn saved(&self) -> Saved {
        std::fs::read(&self.saved).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// `names`: juegos de VR instalados.
    pub fn state(&self, running: bool, names: &[(String, String)]) -> Result<VrTune, &'static str> {
        let (all, saved) = (self.read()?, self.saved());
        let value = |section: &str, k: &Key| all.get(section).and_then(|s| s.get(k.1)).and_then(as_number).unwrap_or(k.2);
        let settings = KEYS
            .iter()
            .map(|k| {
                let id = format!("{}.{}", k.0, k.1);
                let (switch, min, max) = match k.3 {
                    Switch => (true, 0.0, 1.0),
                    Whole(a, b) | Real(a, b) => (false, a, b),
                };
                Setting { value: value(k.0, k), original: k.2, switch, min, max, changed: saved.0.contains_key(&id), id }
            })
            .collect();
        let mut games: Vec<VrGame> = names
            .iter()
            .map(|(app, name)| {
                let id = format!("game.{app}");
                VrGame { scale: value(&format!("steam.app.{app}"), &PER_GAME), changed: saved.0.contains_key(&id), name: name.clone(), id }
            })
            .collect();
        games.sort_by_key(|g| (g.scale == 100.0, g.name.to_lowercase()));
        let auto_scale = all.get("GpuSpeed").and_then(|g| g.get("gpuSpeedRenderTargetScale")).and_then(as_number).filter(|v| *v > 0.0);
        Ok(VrTune { running, settings, games, auto_scale, refresh: vec![], debug_tool: false })
    }

    fn write(&self, all: &Map<String, Value>) -> Result<(), &'static str> {
        let text = serde_json::to_vec_pretty(all).map_err(|_| "vrt_write")?;
        crate::changes::write_atomic(&self.settings, &text).map_err(|_| "vrt_write")
    }

    /// Todos o ninguno.
    pub fn set(&self, values: &BTreeMap<String, f64>, running: bool) -> Result<(), &'static str> {
        if running {
            return Err("vrt_running");
        }
        let (mut all, mut saved) = (self.read()?, self.saved());
        for (id, v) in values {
            let (section, k) = find(id).ok_or("not_found")?;
            let new = json_of(k, *v).ok_or("vrt_value")?;
            let s = all.entry(section).or_insert_with(|| Value::Object(Map::new())).as_object_mut().ok_or("vrt_format")?;
            let before = s.insert(k.1.into(), new);
            saved.0.entry(id.clone()).or_insert(before);
        }
        crate::store::write_json_atomic(&self.saved, &saved).map_err(|_| "vrt_write")?;
        self.write(&all)
    }

    /// Deja como estaba todo lo que cambió la app.
    pub fn back(&self, running: bool) -> Result<(), &'static str> {
        if running {
            return Err("vrt_running");
        }
        let (mut all, saved) = (self.read()?, self.saved());
        if saved.0.is_empty() {
            return Err("not_found");
        }
        for (id, before) in saved.0 {
            let (section, k) = find(&id).ok_or("not_found")?;
            let Some(s) = all.get_mut(&section).and_then(Value::as_object_mut) else { continue };
            match before {
                Some(v) => s.insert(k.1.into(), v),
                None => s.remove(k.1),
            };
            if s.is_empty() {
                all.remove(&section);
            }
        }
        self.write(&all)?;
        std::fs::remove_file(&self.saved).map_err(|_| "vrt_write")
    }
}

pub fn running() -> bool {
    VR_RUNNING.iter().any(|e| crate::procs::resolve_pid(e).is_some())
}

/// Herramienta de Meta para Link y Air Link, que viene con su programa.
pub fn debug_tool() -> Option<PathBuf> {
    let base = std::env::var_os("ProgramFiles").map(PathBuf::from)?;
    ["Meta Horizon", "Oculus"].iter().map(|d| base.join(d).join(r"Support\oculus-diagnostics\OculusDebugTool.exe")).find(|p: &PathBuf| Path::is_file(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(text: &str) -> (tempfile::TempDir, Files) {
        let d = tempfile::tempdir().unwrap();
        let f = Files { settings: d.path().join("steamvr.vrsettings"), saved: d.path().join("s.json") };
        std::fs::write(&f.settings, text).unwrap();
        (d, f)
    }

    #[test]
    fn changes_and_goes_back() {
        let text = r#"{"GpuSpeed":{"gpuSpeedRenderTargetScale":1.5},"steamvr":{"installID":"x","preferredRefreshRate":72,"supersampleManualOverride":true},"steam.app.7":{"resolutionScale":80}}"#;
        let (_d, f) = files(text);
        let names = [("7".to_string(), "A".to_string()), ("8".to_string(), "B".to_string())];
        let value = |id: &str| f.state(false, &names).unwrap().settings.into_iter().find(|s| s.id == id).unwrap().value;
        assert_eq!((value("steamvr.preferredRefreshRate"), value("steamvr.supersampleManualOverride"), value("driver_vrlink.targetBandwidth")), (72.0, 1.0, 200.0));
        let s = f.state(false, &names).unwrap();
        assert_eq!((s.auto_scale, s.games[0].scale, s.games[1].scale), (Some(1.5), 80.0, 100.0));
        let set = |l: &[(&str, f64)]| f.set(&l.iter().map(|(k, v)| (k.to_string(), *v)).collect(), false);
        set(&[("steamvr.preferredRefreshRate", 90.0), ("driver_vrlink.automaticBandwidth", 0.0), ("game.8", 70.0)]).unwrap();
        set(&[("steamvr.preferredRefreshRate", 80.0)]).unwrap();
        assert_eq!((value("steamvr.preferredRefreshRate"), value("driver_vrlink.automaticBandwidth")), (80.0, 0.0));
        // Lo que no se entiende no cambia nada.
        assert_eq!(set(&[("game.7", 90.0), ("steamvr.installID", 1.0)]), Err("not_found"));
        assert_eq!(set(&[("steamvr.motionSmoothing", 3.0)]), Err("vrt_value"));
        assert_eq!(f.set(&BTreeMap::new(), true), Err("vrt_running"));
        f.back(false).unwrap();
        let now: Value = serde_json::from_slice(&std::fs::read(&f.settings).unwrap()).unwrap();
        assert_eq!(now, serde_json::from_str::<Value>(text).unwrap());
        assert_eq!(f.back(false), Err("not_found"));
    }

    /// El archivo real, solo en una copia: cambia un valor y vuelve.
    #[test]
    #[ignore]
    fn live_steamvr() {
        let Some(real) = Files::real() else { return println!("sin SteamVR") };
        let (_d, f) = files(&std::fs::read_to_string(&real.settings).unwrap());
        let before = f.read().unwrap();
        println!("{:#?}", f.state(running(), &[]).unwrap());
        f.set(&BTreeMap::from([("steamvr.preferredRefreshRate".into(), 90.0), ("driver_vrlink.targetBandwidth".into(), 120.0)]), false).unwrap();
        f.back(false).unwrap();
        assert_eq!(f.read().unwrap(), before);
        println!("herramienta de Meta: {}", debug_tool().is_some());
    }
}
