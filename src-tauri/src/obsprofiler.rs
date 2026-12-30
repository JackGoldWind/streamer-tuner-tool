//! Tiempo real de dibujo de cada fuente, con el medidor que OBS trae dentro (el de Source Profiler).
//! OBS solo lo ofrece desde dentro, así que lo lee un script de Lua que el usuario añade una vez.
//! La app escribe la hora en `pedir.txt` mientras quiere datos y el script responde en `fuentes.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store::Store;

const SCRIPT: &str = include_str!("../resources/vr-stream-tuner-fuentes.lua");
const SCRIPT_NAME: &str = "vr-stream-tuner-fuentes.lua";
/// Con más de estos segundos, los datos son de una medición anterior.
const FRESH_S: i64 = 4;

/// Tiempos en nanosegundos por frame. En un filtro, solo lo suyo; en una escena, todo lo que lleva dentro.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Timed {
    pub uid: String,
    pub name: String,
    #[serde(skip_serializing)]
    id: String,
    /// `input`, `filter`, `transition` o `scene`.
    pub kind: String,
    /// Clave de `obskind.<label>`.
    #[serde(default)]
    pub label: String,
    /// `uid` de la fuente a la que pertenece el filtro.
    pub parent: Option<String>,
    pub active: bool,
    pub showing: bool,
    pub tick: f64,
    pub cpu: f64,
    pub gpu: f64,
    /// Veces que se dibuja por frame.
    pub times: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    time: i64,
    pub frame_ns: f64,
    pub sources: Vec<Timed>,
}

fn dir() -> PathBuf {
    Store::default_root().join("obs-script")
}

fn write_script(dir: &Path) -> std::io::Result<PathBuf> {
    let path = dir.join(SCRIPT_NAME);
    std::fs::create_dir_all(dir)?;
    if std::fs::read_to_string(&path).ok().as_deref() != Some(SCRIPT) {
        std::fs::write(&path, SCRIPT)?;
    }
    Ok(path)
}

/// Deja el script listo para añadirlo en OBS y devuelve su ruta.
pub fn setup() -> Result<String, &'static str> {
    write_script(&dir()).map(|p| p.to_string_lossy().into_owned()).map_err(|_| "io")
}

/// Tras actualizar la app, pone al día el script si ya se usaba.
pub fn refresh_script() {
    if dir().join(SCRIPT_NAME).exists() {
        let _ = setup();
    }
}

fn parse(text: &str, now: i64) -> Option<Profile> {
    let mut p: Profile = serde_json::from_str(text).ok()?;
    if (now - p.time).abs() > FRESH_S || p.frame_ns <= 0.0 {
        return None;
    }
    for s in &mut p.sources {
        s.label = crate::obsmeasure::kind_of_id(&s.id).to_string();
    }
    Some(p)
}

fn read_in(dir: &Path, now: i64) -> Result<Option<Profile>, &'static str> {
    if !dir.join(SCRIPT_NAME).exists() {
        return Ok(None);
    }
    std::fs::write(dir.join("pedir.txt"), now.to_string()).map_err(|_| "io")?;
    // Si el script está escribiendo justo ahora, no se entiende y se espera a la siguiente lectura.
    Ok(std::fs::read_to_string(dir.join("fuentes.json")).ok().and_then(|t| parse(&t, now)))
}

/// Pide datos y devuelve los últimos; `None` si el script no contesta (todavía).
pub fn read() -> Result<Option<Profile>, &'static str> {
    read_in(&dir(), chrono::Utc::now().timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Salida real del script en OBS 33.0.3.
    const REAL: &str = include_str!("fixtures/obsprofiler/fuentes.json");

    fn time() -> i64 {
        serde_json::from_str::<Profile>(REAL).unwrap().time
    }

    #[test]
    fn reads_what_the_script_writes() {
        let p = parse(REAL, time() + 1).unwrap();
        let web = p.sources.iter().find(|s| s.name == "Web").unwrap();
        assert_eq!((web.label.as_str(), web.active), ("browser", true));
        let filter = p.sources.iter().find(|s| s.name == "Corrección").unwrap();
        let color = p.sources.iter().find(|s| s.name == "Color ñ \"raro\"").unwrap();
        assert_eq!(filter.parent.as_deref(), Some(color.uid.as_str()));
        assert!(p.sources.iter().any(|s| s.kind == "scene" && s.gpu > 0.0));
    }

    #[test]
    fn old_or_half_written_data_is_ignored() {
        assert_eq!(parse(REAL, time() + 60), None);
        assert_eq!(parse(&REAL[..100], time()), None);
    }

    #[test]
    fn asks_only_once_the_script_is_in_place() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read_in(d.path(), time()), Ok(None));
        assert!(!d.path().join("pedir.txt").exists());
        write_script(d.path()).unwrap();
        std::fs::write(d.path().join("fuentes.json"), REAL).unwrap();
        assert!(read_in(d.path(), time()).unwrap().is_some());
        assert_eq!(std::fs::read_to_string(d.path().join("pedir.txt")).unwrap(), time().to_string());
    }
}
