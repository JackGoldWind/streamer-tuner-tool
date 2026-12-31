//! Cambios en los códecs de OBS y copias recuperables. Reglas:
//! - solo con OBS cerrado (al cerrarse reescribe sus archivos y pisaría el cambio);
//! - antes de cada cambio y de cada recuperación se guarda una copia completa;
//! - solo se tocan los archivos de `files()`, nunca rutas que lleguen de la interfaz.
//! Las copias incluyen las claves de Aitum (van dentro de sus archivos): se quedan en este equipo.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::changes::{valid_id, write_atomic, write_synced};
use crate::obscfg::{
    family, ini_get, multi_path, plain_name, preset_key, profile_path, read_active, vertical_path, video, Family,
};

const BITRATE: std::ops::RangeInclusive<u32> = 1000..=20000;
const MAX_NAME: usize = 60;

#[derive(Deserialize, Clone, Debug)]
pub struct CodecChange {
    pub target: String,
    /// `nvenc`, `amf`, `qsv` o `x264`.
    pub encoder: String,
    pub preset: String,
    pub bitrate_kbps: u32,
}

/// Plan del asistente: vídeo, códec principal y, si se usa, el vertical.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StreamPlan {
    /// Codificador de la gráfica: `nvenc`, `amf` o `qsv`.
    pub encoder: String,
    pub height: u32,
    pub fps: u32,
    pub preset: String,
    pub bitrate_kbps: u32,
    /// `hq` (calidad) o `ll` (baja latencia).
    pub tune: String,
    pub vertical: Option<VerticalPlan>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VerticalPlan {
    pub preset: String,
    pub bitrate_kbps: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Backup {
    pub id: String,
    /// Vacío en las copias automáticas.
    pub name: String,
    pub profile: String,
    pub profile_dir: String,
    pub at: String,
}

/// Archivos que entran en una copia: (nombre dentro de la copia, ruta real).
fn files(root: &Path, profile_dir: &str) -> Vec<(&'static str, PathBuf)> {
    let p = profile_path(root, profile_dir);
    vec![
        ("basic.ini", p.join("basic.ini")),
        ("streamEncoder.json", p.join("streamEncoder.json")),
        ("recordEncoder.json", p.join("recordEncoder.json")),
        ("vertical.json", vertical_path(root)),
        ("multistream.json", multi_path(root)),
    ]
}

/// Cambia `key` en una sección, respetando el resto del archivo byte a byte.
fn ini_set(text: &str, section: &str, key: &str, value: &str) -> Option<String> {
    let mut inside = false;
    let mut done = false;
    let out: String = text
        .split_inclusive('\n')
        .map(|line| {
            let body = line.trim_start_matches('\u{feff}').trim();
            if let Some(s) = body.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                inside = s == section;
            } else if inside && !done && body.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
                done = true;
                let eol = &line[line.trim_end_matches(['\r', '\n']).len()..];
                return format!("{key}={value}{eol}");
            }
            line.to_string()
        })
        .collect();
    done.then_some(out)
}

/// Ajustes nuevos del codificador y su id. Al cambiar de familia se quitan los valores que la otra no entiende.
fn new_settings(
    old: &Map<String, Value>,
    old_encoder: &str,
    c: &CodecChange,
    extra: &Map<String, Value>,
) -> Result<(String, Map<String, Value>), &'static str> {
    let to = match c.encoder.as_str() {
        "nvenc" => Family::Nvenc,
        "amf" => Family::Amf,
        "qsv" => Family::Qsv,
        "x264" => Family::X264,
        _ => return Err("invalid_value"),
    };
    if !to.presets().contains(&c.preset.as_str()) || !BITRATE.contains(&c.bitrate_kbps) {
        return Err("invalid_value");
    }
    let mut s = old.clone();
    let encoder = if family(old_encoder) == to {
        old_encoder.to_string()
    } else {
        s.insert("rate_control".into(), json!("CBR"));
        match to {
            Family::Nvenc => {
                s.insert("tune".into(), json!("hq"));
                s.insert("multipass".into(), json!("disabled"));
                "obs_nvenc_h264_tex".into()
            }
            Family::Amf => {
                s.insert("profile".into(), json!("high"));
                s.insert("pre_analysis".into(), json!(false));
                "h264_texture_amf".into()
            }
            Family::Qsv => {
                s.insert("profile".into(), json!("high"));
                "obs_qsv11_v2".into()
            }
            _ => {
                s.insert("tune".into(), json!(""));
                "obs_x264".to_string()
            }
        }
    };
    s.insert(preset_key(&encoder).into(), json!(c.preset));
    s.insert("bitrate".into(), json!(c.bitrate_kbps));
    let profile = s.get("profile").cloned();
    s.extend(extra.clone());
    // El perfil `high` es de H.264: en HEVC y AV1 se deja el que hubiera.
    if ["hevc", "h265", "av1"].iter().any(|c| encoder.contains(c)) {
        match profile {
            Some(p) => s.insert("profile".into(), p),
            None => s.remove("profile"),
        };
    }
    Ok((encoder, s))
}

pub(crate) fn read_value(path: &Path) -> Result<Value, &'static str> {
    let t = std::fs::read_to_string(path).map_err(|_| "not_found")?;
    serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|_| "io")
}

pub(crate) fn bytes(v: &Value) -> Result<Vec<u8>, &'static str> {
    serde_json::to_vec_pretty(v).map_err(|_| "io")
}

/// Calcula los archivos nuevos sin escribir nada. `extra`: más ajustes del codificador.
fn plan(root: &Path, c: &CodecChange, extra: &Map<String, Value>) -> Result<Vec<(PathBuf, Vec<u8>)>, &'static str> {
    let active = read_active(root).ok_or("not_found")?;
    let dir = profile_path(root, &active.profile_dir);
    // Cambia `encoder_key` y `settings_key` de un objeto de Aitum.
    let edit = |o: &mut Value, encoder_key: &str, settings_key: &str| -> Result<(), &'static str> {
        let old = o.get(encoder_key).and_then(Value::as_str).filter(|e| !e.is_empty()).ok_or("not_allowed")?;
        let settings = o.get(settings_key).and_then(Value::as_object).ok_or("not_allowed")?;
        let (enc, new) = new_settings(settings, old, c, extra)?;
        o[encoder_key] = json!(enc);
        o[settings_key] = Value::Object(new);
        Ok(())
    };
    if c.target == "main" {
        let ini_path = dir.join("basic.ini");
        let ini = std::fs::read_to_string(&ini_path).map_err(|_| "not_found")?;
        if ini_get(&ini, "Output", "Mode") != Some("Advanced") {
            return Err("not_allowed");
        }
        let old = ini_get(&ini, "AdvOut", "Encoder").ok_or("not_allowed")?;
        let path = dir.join("streamEncoder.json");
        let settings = read_value(&path)?;
        let (enc, new) = new_settings(settings.as_object().ok_or("io")?, old, c, extra)?;
        let mut out = vec![(path, bytes(&Value::Object(new))?)];
        if enc != old {
            out.push((ini_path, ini_set(&ini, "AdvOut", "Encoder", &enc).ok_or("io")?.into_bytes()));
        }
        Ok(out)
    } else if c.target == "vertical" {
        let path = vertical_path(root);
        let mut v = read_value(&path)?;
        let canvas = v.pointer_mut("/canvas/0").ok_or("not_found")?;
        if canvas.get("stream_advanced_settings") != Some(&json!(true)) {
            return Err("not_allowed");
        }
        edit(canvas, "stream_encoder", "stream_encoder_settings")?;
        canvas["streaming_video_bitrate"] = json!(c.bitrate_kbps);
        Ok(vec![(path, bytes(&v)?)])
    } else if let Some(i) = c.target.strip_prefix("multi:").and_then(|n| n.parse::<usize>().ok()) {
        let path = multi_path(root);
        let mut v = read_value(&path)?;
        let output = v
            .get_mut("profiles")
            .and_then(Value::as_array_mut)
            .and_then(|ps| ps.iter_mut().find(|p| p.get("name").and_then(Value::as_str) == Some(&active.profile)))
            .and_then(|p| p.get_mut("outputs")?.get_mut(i))
            .ok_or("not_found")?;
        edit(output, "video_encoder", "video_encoder_settings")?;
        Ok(vec![(path, bytes(&v)?)])
    } else {
        Err("not_found")
    }
}

/// Quita una clave de una sección.
pub(crate) fn ini_del(text: &str, section: &str, key: &str) -> String {
    let mut inside = false;
    text.split_inclusive('\n')
        .filter(|line| {
            let body = line.trim_start_matches('\u{feff}').trim();
            if let Some(s) = body.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                inside = s == section;
            }
            !(inside && body.split_once('=').is_some_and(|(k, _)| k.trim() == key))
        })
        .collect()
}

/// Como `ini_set`, pero añade la clave al principio de la sección si falta.
pub(crate) fn ini_put(text: &str, section: &str, key: &str, value: &str) -> Option<String> {
    ini_set(text, section, key, value).or_else(|| {
        let head = format!("[{section}]");
        let line = text.split_inclusive('\n').find(|l| l.trim_start_matches('\u{feff}').trim() == head)?;
        let eol = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
        Some(text.replacen(line, &format!("{line}{key}={value}{eol}"), 1))
    })
}

/// Archivos del plan completo: resolución y FPS, códec principal y vertical.
fn plan_stream(root: &Path, p: &StreamPlan) -> Result<Vec<(PathBuf, Vec<u8>)>, &'static str> {
    if !matches!(p.fps, 30 | 60) || !matches!(p.tune.as_str(), "hq" | "ll") {
        return Err("invalid_value");
    }
    // keyint 2 es lo que piden las plataformas; `high` comprime mejor que `main` o `baseline`.
    let mut extra = Map::new();
    for (k, v) in [("rate_control", json!("CBR")), ("keyint_sec", json!(2)), ("profile", json!("high"))] {
        extra.insert(k.into(), v);
    }
    // Extras propios de cada marca que gastan gráfica.
    let own: &[(&str, Value)] = match p.encoder.as_str() {
        "nvenc" => &[("multipass", json!("disabled")), ("lookahead", json!(false)), ("tune", json!(p.tune))],
        "amf" => &[("pre_analysis", json!(false))],
        "qsv" => &[],
        _ => return Err("invalid_value"),
    };
    extra.extend(own.iter().map(|(k, v)| (k.to_string(), v.clone())));
    let codec = |target: &str, preset: &str, bitrate_kbps| CodecChange {
        target: target.into(),
        encoder: p.encoder.clone(),
        preset: preset.into(),
        bitrate_kbps,
    };
    let mut out = plan(root, &codec("main", &p.preset, p.bitrate_kbps), &extra)?;
    let active = read_active(root).ok_or("not_found")?;
    let path = profile_path(root, &active.profile_dir).join("basic.ini");
    // Si cambiar de codificador ya tocó el .ini, se sigue desde ahí.
    let mut ini = match out.iter().position(|(f, _)| *f == path) {
        Some(i) => String::from_utf8(out.remove(i).1).map_err(|_| "io")?,
        None => std::fs::read_to_string(&path).map_err(|_| "not_found")?,
    };
    let (bw, bh) = video(&ini).ok_or("not_allowed")?.base;
    if p.height % 2 != 0 || !(480..=bh).contains(&p.height) {
        return Err("invalid_value");
    }
    // Misma proporción que el lienzo, con ancho par.
    let width = (bw as f64 * p.height as f64 / bh as f64 / 2.0).round() as u32 * 2;
    let mut sets = vec![
        ("Video", "OutputCX", width.to_string()),
        ("Video", "OutputCY", p.height.to_string()),
        ("Video", "FPSType", "0".into()),
        ("Video", "FPSCommon", p.fps.to_string()),
        // Un reescalado propio del directo anularía la resolución elegida.
        ("AdvOut", "RescaleFilter", "0".into()),
    ];
    if p.height != bh {
        sets.push(("Video", "ScaleType", "bicubic".into()));
    }
    if ini_get(&ini, "AdvOut", "Rescale").is_some() {
        sets.push(("AdvOut", "Rescale", "false".into()));
    }
    for (section, key, value) in sets {
        ini = ini_put(&ini, section, key, &value).ok_or("io")?;
    }
    out.push((path, ini.into_bytes()));
    if let Some(v) = &p.vertical {
        out.extend(plan(root, &codec("vertical", &v.preset, v.bitrate_kbps), &extra)?);
    }
    Ok(out)
}

/// Escribe todos o ninguno: si uno falla, devuelve los anteriores a como estaban.
fn write_all(writes: &[(PathBuf, Vec<u8>)]) -> Result<(), &'static str> {
    let mut done: Vec<(&PathBuf, Option<Vec<u8>>)> = Vec::new();
    for (path, new) in writes {
        let before = std::fs::read(path).ok();
        if write_atomic(path, new).is_err() {
            for (p, old) in done {
                if let Some(old) = old {
                    let _ = write_atomic(p, &old);
                }
            }
            return Err("io");
        }
        done.push((path, before));
    }
    Ok(())
}

pub struct ObsFiles {
    pub obs: PathBuf,
    pub backups: PathBuf,
}

impl ObsFiles {
    pub fn real() -> Option<Self> {
        Some(Self {
            obs: crate::obscfg::obs_root()?,
            backups: crate::store::Store::default_root().join("obs-backups"),
        })
    }

    /// Copia el perfil activo y los ajustes de Aitum. Vale también con OBS abierto.
    pub fn backup(&self, name: &str) -> Result<Backup, &'static str> {
        let active = read_active(&self.obs).ok_or("not_found")?;
        self.backup_profile(name, &active.profile, &active.profile_dir)
    }

    fn backup_profile(&self, name: &str, profile: &str, profile_dir: &str) -> Result<Backup, &'static str> {
        let name = name.trim();
        if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
            return Err("invalid_value");
        }
        std::fs::create_dir_all(&self.backups).map_err(|_| "io")?;
        let now = chrono::Local::now();
        let stamp = now.format("%Y%m%d-%H%M%S");
        let (id, dir) = (1..1000)
            .map(|n| format!("{stamp}-{n}"))
            .find_map(|id| {
                let dir = self.backups.join(&id);
                std::fs::create_dir(&dir).ok().map(|_| (id, dir))
            })
            .ok_or("io")?;
        let b = Backup {
            id,
            name: name.into(),
            profile: profile.into(),
            profile_dir: profile_dir.into(),
            at: now.format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        };
        let copy = || -> Result<(), &'static str> {
            let mut copied = 0;
            for (file, path) in files(&self.obs, profile_dir) {
                match std::fs::read(&path) {
                    Ok(data) => write_synced(&dir.join(file), &data).map_err(|_| "io")?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(_) => return Err("io"),
                }
                copied += 1;
            }
            if copied == 0 {
                return Err("not_found");
            }
            write_synced(&dir.join("backup.json"), &serde_json::to_vec_pretty(&b).map_err(|_| "io")?).map_err(|_| "io")
        };
        if let Err(e) = copy() {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(b)
    }

    fn load(&self, id: &str) -> Result<Backup, &'static str> {
        if !valid_id(id) {
            return Err("not_found");
        }
        let data = std::fs::read(self.backups.join(id).join("backup.json")).map_err(|_| "not_found")?;
        let b: Backup = serde_json::from_slice(&data).map_err(|_| "not_found")?;
        if b.id != id || !plain_name(&b.profile_dir) {
            return Err("not_found");
        }
        Ok(b)
    }

    /// Copias guardadas, la más reciente primero.
    pub fn list(&self) -> Vec<Backup> {
        let Ok(dir) = std::fs::read_dir(&self.backups) else { return vec![] };
        let mut out: Vec<Backup> =
            dir.filter_map(|e| self.load(e.ok()?.file_name().to_str()?).ok()).collect();
        out.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        out
    }

    /// `running`: ¿está OBS abierto? Se consulta justo antes de escribir.
    pub fn apply(&self, c: &CodecChange, running: impl Fn() -> bool) -> Result<(), &'static str> {
        self.write(plan(&self.obs, c, &Map::new())?, running)
    }

    /// Aplica el plan del asistente con una sola copia previa.
    pub fn apply_stream(&self, p: &StreamPlan, running: impl Fn() -> bool) -> Result<(), &'static str> {
        self.write(plan_stream(&self.obs, p)?, running)
    }

    pub(crate) fn write(&self, writes: Vec<(PathBuf, Vec<u8>)>, running: impl Fn() -> bool) -> Result<(), &'static str> {
        if running() {
            return Err("obs_open");
        }
        self.backup("")?;
        write_all(&writes)
    }

    pub fn restore(&self, id: &str, running: impl Fn() -> bool) -> Result<(), &'static str> {
        let b = self.load(id)?;
        let dir = self.backups.join(id);
        let mut writes = Vec::new();
        for (file, path) in files(&self.obs, &b.profile_dir) {
            if let Ok(data) = std::fs::read(dir.join(file)) {
                if !path.parent().is_some_and(Path::is_dir) {
                    return Err("not_found"); // el perfil o el plugin ya no existe
                }
                writes.push((path, data));
            }
        }
        if running() {
            return Err("obs_open");
        }
        self.backup_profile("", &b.profile, &b.profile_dir)?;
        write_all(&writes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "\u{feff}[Output]\r\nMode=Advanced\r\n\r\n[SimpleOutput]\r\nEncoder=igual\r\n[AdvOut]\r\nEncoder=obs_nvenc_h264_tex\r\nRecRB=true\r\n";

    fn setup() -> (tempfile::TempDir, ObsFiles) {
        let t = tempfile::tempdir().unwrap();
        let obs = t.path().join("obs");
        let w = |rel: &str, s: &str| {
            let p = obs.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        w("user.ini", "[Basic]\nProfile=P\nProfileDir=P_dir\n");
        w("basic/profiles/P_dir/basic.ini", INI);
        w("basic/profiles/P_dir/streamEncoder.json", r#"{"bitrate":8000,"preset":"p4","tune":"ll","otro":1}"#);
        w("basic/profiles/P_dir/service.json", "no se copia");
        w(
            "plugin_config/vertical-canvas/config.json",
            r#"{"canvas":[{"stream_advanced_settings":true,"stream_encoder":"obs_nvenc_h264_tex","streaming_video_bitrate":3000,"stream_encoder_settings":{"bitrate":3000,"preset":"veryfast"},"stream_key":"K"}]}"#,
        );
        w(
            "plugin_config/aitum-multistream/config.json",
            r#"{"profiles":[{"name":"P","outputs":[{"name":"a","video_encoder":""},{"name":"b","video_encoder":"obs_x264","video_encoder_settings":{"bitrate":2000,"preset":"faster"}}]}]}"#,
        );
        let backups = t.path().join("copias");
        (t, ObsFiles { obs, backups })
    }

    fn change(target: &str, encoder: &str, preset: &str, bitrate_kbps: u32) -> CodecChange {
        CodecChange { target: target.into(), encoder: encoder.into(), preset: preset.into(), bitrate_kbps }
    }

    fn json_at(f: &ObsFiles, rel: &str) -> Value {
        read_value(&f.obs.join(rel)).unwrap()
    }

    #[test]
    fn main_change_keeps_the_rest_and_can_be_recovered() {
        let (_t, f) = setup();
        let ini = f.obs.join("basic/profiles/P_dir/basic.ini");
        f.apply(&change("main", "x264", "veryfast", 6000), || false).unwrap();
        let s = json_at(&f, "basic/profiles/P_dir/streamEncoder.json");
        assert_eq!((&s["preset"], &s["bitrate"], &s["tune"], &s["otro"]), (&json!("veryfast"), &json!(6000), &json!(""), &json!(1)));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), INI.replace("Encoder=obs_nvenc_h264_tex", "Encoder=obs_x264"));

        let list = f.list();
        assert_eq!((list.len(), list[0].name.as_str(), list[0].profile.as_str()), (1, "", "P"));
        assert!(!f.backups.join(&list[0].id).join("service.json").exists());
        f.restore(&list[0].id, || false).unwrap();
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), INI);
        assert_eq!(json_at(&f, "basic/profiles/P_dir/streamEncoder.json")["preset"], "p4");
        // Recuperar también deja copia de lo que había.
        assert_eq!(f.list().len(), 2);
    }

    #[test]
    fn same_family_leaves_the_ini_alone() {
        let (_t, f) = setup();
        assert_eq!(plan(&f.obs, &change("main", "nvenc", "p3", 8000), &Map::new()).unwrap().len(), 1);
    }

    #[test]
    fn stream_plan_for_amd_and_intel() {
        for (encoder, preset, id, key) in
            [("amf", "speed", "h264_texture_amf", "preset"), ("qsv", "TU6", "obs_qsv11_v2", "target_usage")]
        {
            let (_t, f) = setup();
            let ini_path = f.obs.join("basic/profiles/P_dir/basic.ini");
            std::fs::write(&ini_path, format!("{INI}[Video]\r\nBaseCX=1920\r\nBaseCY=1080\r\nOutputCX=1920\r\nOutputCY=1080\r\nFPSCommon=30\r\n")).unwrap();
            let p = StreamPlan {
                encoder: encoder.into(),
                height: 720,
                fps: 60,
                preset: preset.into(),
                bitrate_kbps: 5000,
                tune: "hq".into(),
                vertical: None,
            };
            f.apply_stream(&p, || false).unwrap();
            let s = json_at(&f, "basic/profiles/P_dir/streamEncoder.json");
            assert_eq!((&s[key], &s["bitrate"], &s["profile"]), (&json!(preset), &json!(5000), &json!("high")));
            let ini = std::fs::read_to_string(&ini_path).unwrap();
            assert_eq!(ini_get(&ini, "AdvOut", "Encoder"), Some(id));
            // Un preset de otra marca no se escribe.
            assert_eq!(f.apply_stream(&StreamPlan { preset: "p3".into(), ..p }, || false), Err("invalid_value"));
        }
    }

    #[test]
    fn hevc_and_av1_keep_their_profile() {
        let extra: Map<String, Value> = [("profile".to_string(), json!("high"))].into_iter().collect();
        let c = CodecChange { target: "main".into(), encoder: "amf".into(), preset: "speed".into(), bitrate_kbps: 6000 };
        let old = json!({"profile": "main"});
        let set = |old: &Value, id: &str| new_settings(old.as_object().unwrap(), id, &c, &extra).unwrap().1.get("profile").cloned();
        assert_eq!(set(&old, "h265_texture_amf"), Some(json!("main")));
        assert_eq!(set(&json!({}), "av1_texture_amf"), None);
        assert_eq!(set(&old, "h264_texture_amf"), Some(json!("high")));
    }

    #[test]
    fn stream_plan() {
        let (_t, f) = setup();
        let ini_path = f.obs.join("basic/profiles/P_dir/basic.ini");
        let ini = format!("{INI}[Video]\r\nBaseCX=1920\r\nBaseCY=1080\r\nOutputCX=1920\r\nOutputCY=1080\r\nFPSCommon=30\r\n");
        std::fs::write(&ini_path, &ini).unwrap();
        let mut p = StreamPlan {
            encoder: "nvenc".into(),
            height: 936,
            fps: 60,
            preset: "p3".into(),
            bitrate_kbps: 6000,
            tune: "hq".into(),
            vertical: Some(VerticalPlan { preset: "p2".into(), bitrate_kbps: 2500 }),
        };
        f.apply_stream(&p, || false).unwrap();
        let new = std::fs::read_to_string(&ini_path).unwrap();
        let v = video(&new).unwrap();
        assert_eq!((v.base, v.output, v.fps), ((1920, 1080), (1664, 936), Some(60)));
        assert_eq!((ini_get(&new, "Video", "ScaleType"), ini_get(&new, "AdvOut", "RecRB")), (Some("bicubic"), Some("true")));
        assert_eq!(new.matches('\n').count(), new.matches("\r\n").count());
        let s = json_at(&f, "basic/profiles/P_dir/streamEncoder.json");
        assert_eq!((&s["profile"], &s["tune"], &s["bitrate"], &s["otro"]), (&json!("high"), &json!("hq"), &json!(6000), &json!(1)));
        let c = &json_at(&f, "plugin_config/vertical-canvas/config.json")["canvas"][0];
        assert_eq!((&c["stream_encoder_settings"]["preset"], &c["streaming_video_bitrate"]), (&json!("p2"), &json!(2500)));
        // Una sola copia devuelve todo.
        assert_eq!(f.list().len(), 1);
        f.restore(&f.list()[0].id, || false).unwrap();
        assert_eq!(std::fs::read_to_string(&ini_path).unwrap(), ini);
        // No amplía por encima del lienzo.
        p.height = 1440;
        assert_eq!(f.apply_stream(&p, || false), Err("invalid_value"));
        p.height = 1080;
        assert_eq!(f.apply_stream(&p, || true), Err("obs_open"));
    }

    #[test]
    fn saved_settings_come_back_without_touching_keys() {
        let (_t, f) = setup();
        let ini_path = f.obs.join("basic/profiles/P_dir/basic.ini");
        let ini = format!("{INI}[Video]\r\nBaseCX=1920\r\nBaseCY=1080\r\nOutputCX=1920\r\nOutputCY=1080\r\nFPSCommon=60\r\n");
        std::fs::write(&ini_path, &ini).unwrap();
        f.save_current("").unwrap();
        let p = StreamPlan {
            encoder: "nvenc".into(),
            height: 720,
            fps: 30,
            preset: "p2".into(),
            bitrate_kbps: 5000,
            tune: "hq".into(),
            vertical: Some(VerticalPlan { preset: "p1".into(), bitrate_kbps: 2500 }),
        };
        f.apply_stream(&p, || false).unwrap();
        f.apply(&change("multi:1", "nvenc", "p2", 2500), || false).unwrap();
        f.save_current("Juego.exe").unwrap();
        // La clave cambia después de guardar: debe quedarse la nueva.
        let vertical = vertical_path(&f.obs);
        std::fs::write(&vertical, std::fs::read_to_string(&vertical).unwrap().replace("\"K\"", "\"NUEVA\"")).unwrap();

        assert_eq!(f.apply_saved("", || true), Err("obs_open"));
        f.apply_saved("", || false).unwrap();
        assert_eq!(std::fs::read_to_string(&ini_path).unwrap(), ini);
        let s = json_at(&f, "basic/profiles/P_dir/streamEncoder.json");
        assert_eq!((&s["preset"], &s["bitrate"], s.get("profile")), (&json!("p4"), &json!(8000), None));
        let c = &json_at(&f, "plugin_config/vertical-canvas/config.json")["canvas"][0];
        assert_eq!((&c["stream_encoder_settings"]["preset"], &c["stream_key"]), (&json!("veryfast"), &json!("NUEVA")));
        let o = &json_at(&f, "plugin_config/aitum-multistream/config.json")["profiles"][0]["outputs"][1];
        assert_eq!(o["video_encoder"], "obs_x264");
        let now: Vec<_> = f.saved_list().unwrap().into_iter().map(|s| (s.game, s.current)).collect();
        assert_eq!(now, [(String::new(), true), ("Juego.exe".into(), false)]);

        f.apply_saved("juego.EXE", || false).unwrap();
        assert_eq!(json_at(&f, "basic/profiles/P_dir/streamEncoder.json")["preset"], "p2");
        assert!(!std::fs::read_to_string(f.backups.with_file_name("obs-saved.json")).unwrap().contains("stream_key"));
        f.remove_saved("Juego.exe").unwrap();
        assert_eq!(f.apply_saved("Juego.exe", || false), Err("not_found"));
        assert_eq!(f.save_current("..\\x"), Err("invalid_value"));
        // Con otro lienzo no se aplica.
        std::fs::write(&ini_path, ini.replace("BaseCX=1920", "BaseCX=2560")).unwrap();
        assert_eq!(f.apply_saved("", || false), Err("canvas_changed"));
    }

    #[test]
    fn aitum_targets() {
        let (_t, f) = setup();
        f.apply(&change("vertical", "nvenc", "p2", 2500), || false).unwrap();
        let v = json_at(&f, "plugin_config/vertical-canvas/config.json");
        let c = &v["canvas"][0];
        assert_eq!((&c["stream_encoder_settings"]["preset"], &c["streaming_video_bitrate"], &c["stream_key"]), (&json!("p2"), &json!(2500), &json!("K")));
        f.apply(&change("multi:1", "nvenc", "p2", 2000), || false).unwrap();
        let o = &json_at(&f, "plugin_config/aitum-multistream/config.json")["profiles"][0]["outputs"][1];
        assert_eq!((&o["video_encoder"], &o["video_encoder_settings"]["preset"]), (&json!("obs_nvenc_h264_tex"), &json!("p2")));
        // La salida 0 usa el vídeo del directo principal: no tiene códec propio.
        assert_eq!(f.apply(&change("multi:0", "nvenc", "p2", 2000), || false), Err("not_allowed"));
    }

    #[test]
    fn refuses_with_obs_open_and_bad_values() {
        let (_t, f) = setup();
        let before = std::fs::read(f.obs.join("basic/profiles/P_dir/streamEncoder.json")).unwrap();
        assert_eq!(f.apply(&change("main", "nvenc", "p3", 6000), || true), Err("obs_open"));
        for c in [
            change("main", "nvenc", "veryfast", 6000),
            change("main", "x264", "p3", 6000),
            change("main", "av1", "p3", 6000),
            change("main", "nvenc", "p3", 100),
        ] {
            assert_eq!(f.apply(&c, || false), Err("invalid_value"));
        }
        assert_eq!(f.apply(&change("multi:9", "nvenc", "p3", 6000), || false), Err("not_found"));
        assert!(f.list().is_empty());
        assert_eq!(before, std::fs::read(f.obs.join("basic/profiles/P_dir/streamEncoder.json")).unwrap());
        let b = f.backup("mía").unwrap();
        assert_eq!(f.restore(&b.id, || true), Err("obs_open"));
        assert_eq!(f.restore("..\\x", || false), Err("not_found"));
        assert_eq!(f.backup(&"x".repeat(61)), Err("invalid_value"));
    }

    #[test]
    fn tampered_backup_cannot_leave_the_obs_folder() {
        let (_t, f) = setup();
        let mut b = f.backup("x").unwrap();
        b.profile_dir = "..\\..\\fuera".into();
        std::fs::write(f.backups.join(&b.id).join("backup.json"), serde_json::to_vec(&b).unwrap()).unwrap();
        assert_eq!(f.restore(&b.id, || false), Err("not_found"));
    }

    /// Manual: aplica y recupera sobre una copia temporal de la configuración real, que no se toca.
    /// `cargo test live_apply_on_copy -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_apply_on_copy() {
        let real = crate::obscfg::obs_root().unwrap();
        let dir = read_active(&real).unwrap().profile_dir;
        let t = tempfile::tempdir().unwrap();
        let f = ObsFiles { obs: t.path().join("obs"), backups: t.path().join("copias") };
        std::fs::create_dir_all(&f.obs).unwrap();
        std::fs::copy(real.join("user.ini"), f.obs.join("user.ini")).unwrap();
        for ((_, from), (_, to)) in files(&real, &dir).into_iter().zip(files(&f.obs, &dir)) {
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            let _ = std::fs::copy(from, to);
        }
        let all = || -> Vec<_> { files(&f.obs, &dir).into_iter().map(|(_, p)| std::fs::read(p).ok()).collect() };
        // Campos que cambian entre dos JSON, sin sus valores.
        fn diff(a: &Value, b: &Value, at: String, out: &mut Vec<String>) {
            match (a, b) {
                (Value::Object(x), Value::Object(y)) => {
                    for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                        diff(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), format!("{at}/{k}"), out);
                    }
                }
                (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                    for (i, (p, q)) in x.iter().zip(y).enumerate() {
                        diff(p, q, format!("{at}/{i}"), out);
                    }
                }
                _ if a != b => out.push(at),
                _ => {}
            }
        }
        let before = all();
        let old = read_value(&vertical_path(&f.obs)).unwrap();
        f.apply(&change("main", "x264", "veryfast", 6000), || false).unwrap();
        f.apply(&change("vertical", "nvenc", "p2", 2500), || false).unwrap();
        let mut changed = vec![];
        diff(&old, &read_value(&vertical_path(&f.obs)).unwrap(), String::new(), &mut changed);
        println!("vertical: {changed:?}");
        assert_eq!(changed.len(), 3);
        let (a, b) = (String::from_utf8_lossy(before[0].as_ref().unwrap()).into_owned(), String::from_utf8(all()[0].clone().unwrap()).unwrap());
        let lines: Vec<_> = a.lines().zip(b.lines()).filter(|(x, y)| x != y).collect();
        println!("basic.ini: {lines:?}");
        assert_eq!(lines.len(), 1);
        // El plan del asistente, desde la configuración original.
        f.restore(&f.list().pop().unwrap().id, || false).unwrap();
        let p = StreamPlan {
            encoder: "nvenc".into(),
            height: 720,
            fps: 60,
            preset: "p2".into(),
            bitrate_kbps: 5000,
            tune: "ll".into(),
            vertical: Some(VerticalPlan { preset: "p1".into(), bitrate_kbps: 3000 }),
        };
        f.apply_stream(&p, || false).unwrap();
        let b = String::from_utf8(all()[0].clone().unwrap()).unwrap();
        println!("plan basic.ini: {:?}", a.lines().zip(b.lines()).filter(|(x, y)| x != y).collect::<Vec<_>>());
        println!("plan códec: {}", String::from_utf8_lossy(all()[1].as_ref().unwrap()));
        let mut changed = vec![];
        diff(&old, &read_value(&vertical_path(&f.obs)).unwrap(), String::new(), &mut changed);
        println!("plan vertical: {changed:?}");
        let first = f.list().pop().unwrap();
        f.restore(&first.id, || false).unwrap();
        assert!(all() == before, "no volvió byte a byte");
        println!("recuperado byte a byte");
        // Ajustes guardados: vuelven los mismos valores.
        let values = || -> Vec<_> { all().into_iter().skip(1).map(|b| b.and_then(|b| serde_json::from_slice::<Value>(&b).ok())).collect() };
        let old = values();
        f.save_current("").unwrap();
        f.apply_stream(&p, || false).unwrap();
        assert!(!f.saved_list().unwrap()[0].current);
        f.apply_saved("", || false).unwrap();
        assert!(all()[0] == before[0] && values() == old, "los guardados no volvieron igual");
        assert!(f.saved_list().unwrap()[0].current);
        println!("ajustes guardados recuperados");
    }
}
