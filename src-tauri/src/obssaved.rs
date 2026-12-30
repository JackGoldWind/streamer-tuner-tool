//! Ajustes de calidad guardados: los predeterminados del usuario (`game` vacío) y los de cada juego.
//! Solo lo que cambia la app (vídeo y códecs): nunca claves, servidores, escenas ni carpetas.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::changes::write_atomic;
use crate::obsapply::{bytes, ini_del, ini_put, read_value, ObsFiles};
use crate::obscfg::{self, ini_get, multi_path, plain_name, profile_path, read_active, vertical_path, video, ObsSetup};

const INI_KEYS: [(&str, &str); 12] = [
    ("Video", "OutputCX"),
    ("Video", "OutputCY"),
    ("Video", "FPSType"),
    ("Video", "FPSCommon"),
    ("Video", "FPSInt"),
    ("Video", "FPSNum"),
    ("Video", "FPSDen"),
    ("Video", "ScaleType"),
    ("AdvOut", "Encoder"),
    ("AdvOut", "Rescale"),
    ("AdvOut", "RescaleFilter"),
    ("AdvOut", "RescaleRes"),
];
const VERTICAL_KEYS: [&str; 3] = ["stream_encoder", "stream_encoder_settings", "streaming_video_bitrate"];
const MULTI_KEYS: [&str; 2] = ["video_encoder", "video_encoder_settings"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Quality {
    base: (u32, u32),
    /// `None`: la clave no estaba (OBS usa su valor por defecto).
    ini: BTreeMap<String, Option<String>>,
    stream: Value,
    vertical: Option<Map<String, Value>>,
    multi: BTreeMap<String, Map<String, Value>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Saved {
    game: String,
    at: String,
    setup: Option<ObsSetup>,
    quality: Quality,
}

#[derive(Serialize, Clone, Debug)]
pub struct SavedInfo {
    /// Vacío: los predeterminados.
    pub game: String,
    pub at: String,
    pub setup: Option<ObsSetup>,
    /// ¿Son los que tiene OBS ahora?
    pub current: bool,
}

fn pick(v: &Value, keys: &[&str]) -> Map<String, Value> {
    keys.iter().filter_map(|k| Some((k.to_string(), v.get(*k)?.clone()))).collect()
}

fn multi_list<'a>(v: &'a mut Value, profile: &str) -> Option<&'a mut Vec<Value>> {
    let ps = v.get_mut("profiles")?.as_array_mut()?;
    let p = ps.iter_mut().find(|p| p.get("name").and_then(Value::as_str) == Some(profile))?;
    p.get_mut("outputs")?.as_array_mut()
}

impl ObsFiles {
    fn saved_path(&self) -> std::path::PathBuf {
        self.backups.with_file_name("obs-saved.json")
    }

    /// Un archivo ilegible es un error: no se trata como vacío para no pisarlo al guardar.
    fn saved(&self) -> Result<Vec<Saved>, &'static str> {
        match std::fs::read(self.saved_path()) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "io"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(_) => Err("io"),
        }
    }

    fn quality(&self) -> Result<Quality, &'static str> {
        let active = read_active(&self.obs).ok_or("not_found")?;
        let dir = profile_path(&self.obs, &active.profile_dir);
        let ini = std::fs::read_to_string(dir.join("basic.ini")).map_err(|_| "not_found")?;
        if ini_get(&ini, "Output", "Mode") != Some("Advanced") {
            return Err("not_allowed");
        }
        let mut multi = read_value(&multi_path(&self.obs)).unwrap_or(Value::Null);
        Ok(Quality {
            base: video(&ini).ok_or("not_allowed")?.base,
            ini: INI_KEYS.iter().map(|(s, k)| (format!("{s}/{k}"), ini_get(&ini, s, k).map(str::to_string))).collect(),
            stream: read_value(&dir.join("streamEncoder.json"))?,
            vertical: read_value(&vertical_path(&self.obs)).ok().and_then(|v| Some(pick(v.pointer("/canvas/0")?, &VERTICAL_KEYS))),
            multi: multi_list(&mut multi, &active.profile)
                .into_iter()
                .flatten()
                .filter_map(|o| Some((o.get("name")?.as_str()?.to_string(), pick(o, &MULTI_KEYS))))
                .collect(),
        })
    }

    pub fn saved_list(&self) -> Result<Vec<SavedInfo>, &'static str> {
        let now = self.quality().ok();
        let info = |s: Saved| SavedInfo { current: now.as_ref() == Some(&s.quality), game: s.game, at: s.at, setup: s.setup };
        Ok(self.saved()?.into_iter().map(info).collect())
    }

    /// Guarda lo que hay ahora en OBS para ese juego (vacío = predeterminados); sustituye lo anterior.
    pub fn save_current(&self, game: &str) -> Result<(), &'static str> {
        if !game.is_empty() && (!plain_name(game) || game.chars().count() > 120 || game.chars().any(char::is_control)) {
            return Err("invalid_value");
        }
        let quality = self.quality()?;
        let mut all = self.saved()?;
        all.retain(|s| !s.game.eq_ignore_ascii_case(game));
        let at = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string();
        all.push(Saved { game: game.into(), at, setup: obscfg::setup(&self.obs), quality });
        self.write_saved(&all)
    }

    pub fn remove_saved(&self, game: &str) -> Result<(), &'static str> {
        let mut all = self.saved()?;
        all.retain(|s| !s.game.eq_ignore_ascii_case(game));
        self.write_saved(&all)
    }

    fn write_saved(&self, all: &[Saved]) -> Result<(), &'static str> {
        let data = serde_json::to_vec_pretty(all).map_err(|_| "io")?;
        std::fs::create_dir_all(&self.backups).map_err(|_| "io")?;
        write_atomic(&self.saved_path(), &data).map_err(|_| "io")
    }

    /// Pone en OBS lo guardado, con copia previa y solo con OBS cerrado.
    pub fn apply_saved(&self, game: &str, running: impl Fn() -> bool) -> Result<(), &'static str> {
        let q = self.saved()?.into_iter().find(|s| s.game.eq_ignore_ascii_case(game)).ok_or("not_found")?.quality;
        let now = self.quality()?;
        if now.base != q.base {
            return Err("canvas_changed"); // otra proporción deformaría la imagen
        }
        let active = read_active(&self.obs).ok_or("not_found")?;
        let dir = profile_path(&self.obs, &active.profile_dir);
        let path = dir.join("basic.ini");
        let mut ini = std::fs::read_to_string(&path).map_err(|_| "not_found")?;
        for (section, key) in INI_KEYS {
            let (want, have) = (q.ini.get(&format!("{section}/{key}")), ini_get(&ini, section, key));
            ini = match want {
                Some(Some(v)) if have != Some(v) => ini_put(&ini, section, key, v).ok_or("io")?,
                Some(None) if have.is_some() => ini_del(&ini, section, key),
                _ => continue,
            };
        }
        let mut writes = vec![(path, ini.into_bytes()), (dir.join("streamEncoder.json"), bytes(&q.stream)?)];
        if let (Some(new), Ok(mut v)) = (q.vertical, read_value(&vertical_path(&self.obs))) {
            if let Some(canvas) = v.pointer_mut("/canvas/0").and_then(Value::as_object_mut) {
                canvas.extend(new);
                writes.push((vertical_path(&self.obs), bytes(&v)?));
            }
        }
        if let Ok(mut v) = read_value(&multi_path(&self.obs)) {
            if let Some(outputs) = multi_list(&mut v, &active.profile) {
                for o in outputs.iter_mut().filter_map(Value::as_object_mut) {
                    let new = o.get("name").and_then(Value::as_str).and_then(|n| q.multi.get(n)).cloned();
                    o.extend(new.unwrap_or_default());
                }
                writes.push((multi_path(&self.obs), bytes(&v)?));
            }
        }
        self.write(writes, running)
    }
}
