//! Estado de OBS leído de sus archivos (perfil activo, códecs, Aitum, escenas y registro) y avisos.
//! SOLO LECTURA. Esos archivos contienen claves de emisión: se leen en memoria y solo salen los
//! campos de estas estructuras, que no tienen sitio para claves, servidores ni direcciones.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Presets de NVENC, del más ligero al de más calidad.
pub const NVENC_PRESETS: [&str; 7] = ["p1", "p2", "p3", "p4", "p5", "p6", "p7"];
/// Presets de AMD (AMF) para H.264, del más ligero al de más calidad.
pub const AMF_PRESETS: [&str; 3] = ["speed", "balanced", "quality"];
/// Presets de Intel (QuickSync): TU7 es el más ligero.
pub const QSV_PRESETS: [&str; 7] = ["TU7", "TU6", "TU5", "TU4", "TU3", "TU2", "TU1"];
/// Presets de x264 ofrecidos (los más lentos no sirven para un directo con juego).
pub const X264_PRESETS: [&str; 5] = ["ultrafast", "superfast", "veryfast", "faster", "fast"];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Nvenc,
    Amf,
    Qsv,
    X264,
    Other,
}

impl Family {
    pub fn presets(self) -> &'static [&'static str] {
        match self {
            Family::Nvenc => &NVENC_PRESETS,
            Family::Amf => &AMF_PRESETS,
            Family::Qsv => &QSV_PRESETS,
            Family::X264 => &X264_PRESETS,
            Family::Other => &[],
        }
    }

    /// Codifica con la tarjeta gráfica.
    pub fn hardware(self) -> bool {
        matches!(self, Family::Nvenc | Family::Amf | Family::Qsv)
    }

    fn heavy(self, preset: &str) -> bool {
        match self {
            Family::Nvenc => matches!(preset, "p6" | "p7"),
            Family::Amf => preset == "highQuality",
            Family::Qsv => matches!(preset, "TU1" | "TU2"),
            _ => false,
        }
    }

    /// OBS convierte solo los nombres antiguos de QuickSync, y `highQuality` solo existe en AV1 de AMD.
    fn odd(self, preset: &str) -> bool {
        matches!(self, Family::Nvenc | Family::Amf) && !self.presets().contains(&preset) && !self.heavy(preset)
    }
}

pub fn family(encoder: &str) -> Family {
    let e = encoder.to_ascii_lowercase();
    if e.contains("nvenc") {
        Family::Nvenc
    } else if e.contains("amf") || e.starts_with("amd") {
        Family::Amf
    } else if e.contains("qsv") {
        Family::Qsv
    } else if e.contains("x264") {
        Family::X264
    } else {
        Family::Other
    }
}

/// Un vídeo que OBS codifica por su cuenta.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Encode {
    /// `main`, `vertical` o `multi:<n>`.
    pub target: String,
    pub name: String,
    pub encoder: String,
    pub family: Family,
    pub preset: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub tune: Option<String>,
    pub profile: Option<String>,
    pub multipass: bool,
    pub lookahead: bool,
    /// Salidas que envían este mismo vídeo (cada una gasta su parte de subida).
    pub sends: u32,
    pub editable: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Warn,
    Info,
}

/// Aviso; el texto sale de `obsf.<id>` en es.json, con `{v}` = `value`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Finding {
    pub id: &'static str,
    pub level: Level,
    pub value: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct HeavySource {
    pub name: String,
    /// Clave de `obskind.<kind>`.
    pub kind: &'static str,
    /// Filtros encendidos que cargan la GPU.
    pub heavy_filters: u32,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct SceneReport {
    pub scene: String,
    pub heavy: Vec<HeavySource>,
    /// Navegadores de otras escenas que siguen funcionando aunque no se vean.
    pub hidden_browsers: Vec<String>,
}

#[derive(Default, Debug, PartialEq)]
pub struct LogFacts {
    pub failed_sources: BTreeSet<String>,
    pub missing_monitors: BTreeSet<String>,
    pub browser_errors: BTreeMap<String, u32>,
    pub admin: Option<bool>,
    pub hags: Option<bool>,
    pub encoders: Vec<String>,
    pub encoding_lag_pct: Option<f32>,
    pub render_lag_pct: Option<f32>,
}

// --- archivos ---

pub fn obs_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| Path::new(&a).join("obs-studio"))
}

/// Valor de una clave de un .ini de OBS.
pub fn ini_get<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = s == section;
        } else if inside {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

/// Nombre de carpeta simple: sin separadores ni `..`.
pub fn plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':'])
}

/// Carpeta y nombre del perfil activo, y archivo de la colección de escenas.
pub struct Active {
    pub profile_dir: String,
    pub profile: String,
    pub scenes_file: Option<String>,
}

pub fn parse_active(ini: &str) -> Option<Active> {
    let profile_dir = ini_get(ini, "Basic", "ProfileDir").filter(|d| plain_name(d))?.to_string();
    Some(Active {
        profile: ini_get(ini, "Basic", "Profile").unwrap_or(&profile_dir).to_string(),
        profile_dir,
        scenes_file: ini_get(ini, "Basic", "SceneCollectionFile")
            .filter(|f| plain_name(f))
            .map(|f| if f.ends_with(".json") { f.to_string() } else { format!("{f}.json") }),
    })
}

/// OBS 31+ lo guarda en `user.ini`; antes, en `global.ini`.
pub fn read_active(root: &Path) -> Option<Active> {
    ["user.ini", "global.ini"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(root.join(f)).ok())
        .find_map(|t| parse_active(&t))
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

// --- códecs ---

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn num(v: &Value, key: &str) -> Option<u32> {
    v.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// El NVENC antiguo (`jim_*`) guarda el preset en `preset2`; QuickSync, en `target_usage`.
pub fn preset_key(encoder: &str) -> &'static str {
    if encoder.starts_with("jim_") {
        "preset2"
    } else if family(encoder) == Family::Qsv {
        "target_usage"
    } else {
        "preset"
    }
}

fn encode(target: &str, name: &str, encoder: &str, settings: &Value, sends: u32, editable: bool) -> Encode {
    Encode {
        target: target.into(),
        name: name.into(),
        encoder: encoder.into(),
        family: family(encoder),
        preset: text(settings, preset_key(encoder)),
        bitrate_kbps: num(settings, "bitrate"),
        tune: text(settings, "tune"),
        profile: text(settings, "profile"),
        multipass: text(settings, "multipass").is_some_and(|m| m != "disabled"),
        // El análisis previo de AMD gasta gráfica igual que el anticipado de NVIDIA.
        lookahead: ["lookahead", "pre_analysis"].iter().any(|k| settings.get(k).and_then(Value::as_bool).unwrap_or(false)),
        sends,
        editable: editable && family(encoder) != Family::Other,
    }
}

/// Salidas de Aitum Multistream del perfil activo.
pub fn multi_outputs<'a>(cfg: &'a Value, profile: &str) -> &'a [Value] {
    cfg.get("profiles")
        .and_then(Value::as_array)
        .and_then(|ps| ps.iter().find(|p| p.get("name").and_then(Value::as_str) == Some(profile)))
        .and_then(|p| p.get("outputs"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub struct Configs<'a> {
    pub profile: &'a str,
    pub ini: &'a str,
    pub stream: Option<&'a Value>,
    pub vertical: Option<&'a Value>,
    pub multi: Option<&'a Value>,
}

/// Todo lo que OBS codifica por separado al emitir.
pub fn encodes(c: &Configs) -> Vec<Encode> {
    let outputs = c.multi.map_or(&[][..], |m| multi_outputs(m, c.profile));
    let own = |o: &&Value| text(o, "video_encoder").is_some();
    let shared = outputs.iter().filter(|o| !own(o)).count() as u32;
    let mut out = Vec::new();
    if ini_get(c.ini, "Output", "Mode") == Some("Advanced") {
        let enc = ini_get(c.ini, "AdvOut", "Encoder").unwrap_or_default();
        out.push(encode("main", "", enc, c.stream.unwrap_or(&Value::Null), 1 + shared, c.stream.is_some()));
    } else {
        // Modo simple: OBS usa sus propios ajustes; se enseña, pero no se cambia desde aquí.
        let enc = ini_get(c.ini, "SimpleOutput", "StreamEncoder").unwrap_or_default();
        let mut e = encode("main", "", enc, &Value::Null, 1 + shared, false);
        let key = match e.family {
            Family::Amf => "AMDPreset",
            Family::Qsv => "QSVPreset",
            Family::X264 => "Preset",
            _ => "NVENCPreset2",
        };
        e.preset = ini_get(c.ini, "SimpleOutput", key).map(str::to_string);
        e.bitrate_kbps = ini_get(c.ini, "SimpleOutput", "VBitrate").and_then(|v| v.parse().ok());
        out.push(e);
    }
    if let Some(v) = c.vertical.and_then(|v| v.get("canvas")?.as_array()?.first()) {
        let sends = v.get("stream_outputs").and_then(Value::as_array).map_or(1, |o| {
            o.iter().filter(|x| x.get("enabled").and_then(Value::as_bool).unwrap_or(true)).count() as u32
        });
        let advanced = v.get("stream_advanced_settings").and_then(Value::as_bool).unwrap_or(false);
        let settings = v.get("stream_encoder_settings").filter(|_| advanced).unwrap_or(&Value::Null);
        let enc = text(v, "stream_encoder").unwrap_or_default();
        let mut e = encode("vertical", "", &enc, settings, sends, advanced && settings.is_object());
        e.bitrate_kbps = e.bitrate_kbps.or_else(|| num(v, "streaming_video_bitrate"));
        out.push(e);
    }
    for (i, o) in outputs.iter().enumerate().filter(|(_, o)| own(o)) {
        let settings = o.get("video_encoder_settings").unwrap_or(&Value::Null);
        out.push(encode(
            &format!("multi:{i}"),
            &text(o, "name").unwrap_or_default(),
            &text(o, "video_encoder").unwrap_or_default(),
            settings,
            1,
            settings.is_object(),
        ));
    }
    out
}

/// Una salida de OBS: `stream`, `record`, `replay`, `multi`, `v_stream`, `v_record` o `v_replay`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct OutputRef {
    pub id: &'static str,
    /// El que le puso el usuario; vacío en las propias de OBS.
    pub name: String,
    pub enabled: bool,
}

/// Un codificador y las salidas que aprovechan su vídeo sin volver a codificarlo.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct EncoderGroup {
    /// `main`, `record`, `vertical`, `vertical_record`, `multi:<n>` o `vertical:<n>`.
    pub target: String,
    pub encoder: String,
    pub preset: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub outputs: Vec<OutputRef>,
}

/// Qué salidas comparten codificador, con las mismas reglas que OBS y los plugins de Aitum.
pub fn groups(c: &Configs) -> Vec<EncoderGroup> {
    let encs = encodes(c);
    let out = |id, name: String, enabled| OutputRef { id, name, enabled };
    let from = |e: &Encode, outputs| EncoderGroup {
        target: e.target.clone(),
        encoder: e.encoder.clone(),
        preset: e.preset.clone(),
        bitrate_kbps: e.bitrate_kbps,
        outputs,
    };
    let advanced = ini_get(c.ini, "Output", "Mode") == Some("Advanced");
    let section = if advanced { "AdvOut" } else { "SimpleOutput" };
    // La grabación y el búfer van siempre juntos: con el códec del directo o con el de grabar.
    let record_own = if advanced {
        ini_get(c.ini, section, "RecEncoder").is_some_and(|e| !e.eq_ignore_ascii_case("none"))
    } else {
        ini_get(c.ini, section, "RecQuality").is_some_and(|q| q != "Stream")
    };
    let saved = vec![
        out("replay", String::new(), ini_get(c.ini, section, "RecRB") == Some("true")),
        out("record", String::new(), true),
    ];
    let multi = c.multi.map_or(&[][..], |m| multi_outputs(m, c.profile));
    let name = |o: &Value| text(o, "name").unwrap_or_default();

    let mut res = Vec::new();
    if let Some(e) = encs.iter().find(|e| e.target == "main") {
        let mut o = vec![out("stream", String::new(), true)];
        o.extend(multi.iter().filter(|m| text(m, "video_encoder").is_none()).map(|m| out("multi", name(m), true)));
        if !record_own {
            o.extend(saved.clone());
        }
        res.push(from(e, o));
    }
    if record_own {
        let encoder = ini_get(c.ini, section, "RecEncoder").unwrap_or_default().to_string();
        res.push(EncoderGroup { target: "record".into(), encoder, preset: None, bitrate_kbps: None, outputs: saved });
    }
    for e in encs.iter().filter(|e| e.target.starts_with("multi:")) {
        res.push(from(e, vec![out("multi", e.name.clone(), true)]));
    }
    let canvas = c.vertical.and_then(|v| v.get("canvas")?.as_array()?.first());
    if let (Some(v), Some(e)) = (canvas, encs.iter().find(|e| e.target == "vertical")) {
        let flag = |o: &Value, k: &str, d| o.get(k).and_then(Value::as_bool).unwrap_or(d);
        let streams = v.get("stream_outputs").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let own = |o: &Value| text(o, "video_encoder").filter(|_| flag(o, "advanced", false));
        let stream = |o: &Value| out("v_stream", name(o), flag(o, "enabled", true));
        // Sin ajustes propios de grabación, el vertical copia lo que haga OBS.
        let rec = if flag(v, "record_advanced_settings", false) {
            text(v, "record_encoder")
        } else {
            record_own.then(|| ini_get(c.ini, section, "RecEncoder").unwrap_or_default().to_string())
        };
        let saved = vec![out("v_replay", String::new(), true), out("v_record", String::new(), true)];
        let mut o: Vec<_> = streams.iter().filter(|s| own(s).is_none()).map(stream).collect();
        if rec.is_none() {
            o.extend(saved.clone());
        }
        res.push(from(e, o));
        if let Some(encoder) = rec {
            let s = v.get("record_encoder_settings").unwrap_or(&Value::Null);
            res.push(EncoderGroup {
                target: "vertical_record".into(),
                preset: text(s, preset_key(&encoder)),
                bitrate_kbps: num(s, "bitrate"),
                encoder,
                outputs: saved,
            });
        }
        for (i, s) in streams.iter().enumerate() {
            let Some(encoder) = own(s) else { continue };
            let set = s.get("video_encoder_settings").unwrap_or(&Value::Null);
            res.push(EncoderGroup {
                target: format!("vertical:{i}"),
                preset: text(set, preset_key(&encoder)),
                bitrate_kbps: num(set, "bitrate"),
                encoder,
                outputs: vec![stream(s)],
            });
        }
    }
    res
}

/// Subida total en kbps si se encienden todas las salidas. `None` si falta algún bitrate.
pub fn total_upload(encodes: &[Encode]) -> Option<u32> {
    encodes.iter().map(|e| e.bitrate_kbps.map(|b| b * e.sends)).sum()
}

// --- registro de OBS ---

fn quoted(line: &str, before: &str) -> Option<String> {
    let rest = &line[line.find(before)? + before.len()..];
    Some(rest[..rest.find('\'')?].to_string())
}

/// `... lag: 3/885314 (0.0%)` → 0.0
fn trailing_pct(line: &str) -> Option<f32> {
    line.rsplit_once('(')?.1.split_once('%')?.0.trim().parse().ok()
}

pub fn parse_log(text: &str) -> LogFacts {
    let mut f = LogFacts::default();
    let mut listing = false;
    for line in text.lines() {
        // Quita la hora: `19:58:29.934: `.
        let body = line.split_once(": ").map_or(line, |(_, b)| b);
        let trimmed = body.trim();
        if trimmed == "Video Encoders:" {
            listing = true;
            f.encoders.clear();
            continue;
        }
        if listing {
            match trimmed.strip_prefix("- ") {
                Some(e) => f.encoders.push(e.split(' ').next().unwrap_or(e).to_string()),
                None => listing = false,
            }
        }
        if trimmed.starts_with("Failed to create source '") {
            f.failed_sources.extend(quoted(body, "source '"));
        } else if body.contains("audio_monitor_init_wasapi: Failed to get device") {
            f.missing_monitors.extend(quoted(body, "audio monitoring: '"));
        } else if body.starts_with("[obs-browser: '") && body.contains("] Error:") {
            if let Some(n) = quoted(body, "[obs-browser: '") {
                *f.browser_errors.entry(n).or_default() += 1;
            }
        } else if let Some(v) = trimmed.strip_prefix("Running as administrator: ") {
            f.admin = Some(v == "true");
        } else if let Some(v) = trimmed.strip_prefix("HAGS Status:") {
            // La primera tarjeta de la lista es la que usa OBS.
            f.hags = f.hags.or(Some(v.trim_start().starts_with("Enabled")));
        } else if body.contains("skipped frames due to encoding lag") {
            f.encoding_lag_pct = trailing_pct(body).or(f.encoding_lag_pct);
        } else if body.contains("lagged frames due to rendering lag") {
            f.render_lag_pct = trailing_pct(body).or(f.render_lag_pct);
        }
    }
    f
}

fn read_last_log(root: &Path) -> Option<LogFacts> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(root.join("logs"))
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    logs.sort(); // el nombre es la fecha
    let bytes = std::fs::read(logs.last()?).ok()?;
    Some(parse_log(&String::from_utf8_lossy(&bytes)))
}

pub fn last_hags(root: &Path) -> Option<bool> {
    read_last_log(root)?.hags
}

// --- escenas ---

pub(crate) fn source_kind(id: &str) -> Option<&'static str> {
    Some(match id {
        "browser_source" => "browser",
        "ffmpeg_source" | "vlc_source" => "media",
        "monitor_capture" => "monitor",
        "window_capture" => "window",
        "game_capture" => "game",
        "dshow_input" => "camera",
        _ => return None,
    })
}

/// Filtros que dibujan la fuente varias veces o con cálculos pesados.
fn heavy_filter(id: &str) -> bool {
    ["shader", "blur", "glow", "chroma_key", "mask", "background_removal", "nv_greenscreen"].iter().any(|k| id.contains(k))
}

fn id_of(s: &Value) -> &str {
    s.get("id").and_then(Value::as_str).unwrap_or_default()
}

fn name_of(s: &Value) -> &str {
    s.get("name").and_then(Value::as_str).unwrap_or_default()
}

fn items(s: &Value) -> &[Value] {
    s.pointer("/settings/items").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Fuentes pesadas que se ven en `scene` (o en la última escena guardada).
pub fn scene_report(cfg: &Value, scene: Option<&str>) -> Option<SceneReport> {
    let list = |k: &str| cfg.get(k).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let all: HashMap<&str, &Value> =
        list("sources").iter().chain(list("groups")).map(|s| (name_of(s), s)).collect();
    let start = scene
        .filter(|s| all.contains_key(s))
        .or_else(|| cfg.get("current_program_scene").and_then(Value::as_str))
        .or_else(|| cfg.get("current_scene").and_then(Value::as_str))?;
    let mut seen: HashSet<&str> = HashSet::new();
    let mut order = Vec::new();
    let mut todo = vec![start];
    while let Some(n) = todo.pop() {
        let Some(s) = all.get(n).copied() else { continue };
        if !seen.insert(name_of(s)) {
            continue;
        }
        order.push(s);
        let visible = |i: &&Value| i.get("visible").and_then(Value::as_bool).unwrap_or(true);
        todo.extend(items(s).iter().filter(visible).map(name_of));
        // Source Clone dibuja otra fuente.
        if id_of(s) == "source-clone" {
            todo.extend(s.pointer("/settings/clone").and_then(Value::as_str));
        }
    }
    let filters = |s: &Value| {
        s.get("filters").and_then(Value::as_array).map_or(0, |fs| {
            fs.iter()
                .filter(|f| f.get("enabled").and_then(Value::as_bool).unwrap_or(true) && heavy_filter(id_of(f)))
                .count() as u32
        })
    };
    let mut heavy: Vec<HeavySource> = order
        .iter()
        .filter_map(|s| {
            let n = filters(s);
            let kind = source_kind(id_of(s)).or((n > 0).then_some("other"))?;
            Some(HeavySource { name: name_of(s).to_string(), kind, heavy_filters: n })
        })
        .collect();
    heavy.sort_by(|a, b| b.heavy_filters.cmp(&a.heavy_filters).then(a.kind.cmp(b.kind)).then(a.name.cmp(&b.name)));
    let hidden_browsers = list("sources")
        .iter()
        .filter(|s| id_of(s) == "browser_source" && !seen.contains(name_of(s)))
        .filter(|s| !s.pointer("/settings/shutdown").and_then(Value::as_bool).unwrap_or(false))
        .map(|s| name_of(s).to_string())
        .collect();
    Some(SceneReport { scene: start.to_string(), heavy, hidden_browsers })
}

// --- avisos ---

/// A partir de aquí una fuente de navegador falla de forma repetida.
const BROWSER_ERRORS_MANY: u32 = 20;

fn join<'a>(names: impl IntoIterator<Item = &'a String>) -> String {
    names.into_iter().map(String::as_str).collect::<Vec<_>>().join(", ")
}

pub fn analyze(encs: &[Encode], ini: &str, log: Option<&LogFacts>, scene: Option<&SceneReport>) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut add = |id, level, value: String| out.push(Finding { id, level, value });
    let hardware: Vec<&Encode> = encs.iter().filter(|e| e.family.hardware()).collect();

    if let Some(l) = log {
        if let Some(p) = l.render_lag_pct.filter(|p| *p > 1.0) {
            add("render_lag", Level::Warn, format!("{p:.1}"));
        }
        if let Some(p) = l.encoding_lag_pct.filter(|p| *p > 1.0) {
            add("encoding_lag", Level::Warn, format!("{p:.1}"));
        }
        if l.admin == Some(false) {
            add("not_admin", Level::Warn, String::new());
        }
        if !l.failed_sources.is_empty() {
            add("failed_sources", Level::Warn, join(&l.failed_sources));
        }
        if !l.missing_monitors.is_empty() {
            add("missing_monitors", Level::Info, join(&l.missing_monitors));
        }
        let noisy: Vec<&String> =
            l.browser_errors.iter().filter(|(_, n)| **n >= BROWSER_ERRORS_MANY).map(|(k, _)| k).collect();
        if !noisy.is_empty() {
            add("browser_errors", Level::Warn, join(noisy));
        }
    }
    for e in &hardware {
        let who = if e.target == "main" { "main" } else if e.target == "vertical" { "vertical" } else { "multi" };
        if let Some(p) = &e.preset {
            if e.family.odd(p) {
                let id = match who { "main" => "preset_odd_main", "vertical" => "preset_odd_vertical", _ => "preset_odd_multi" };
                add(id, Level::Warn, p.clone());
            } else if e.family.heavy(p) {
                add("preset_heavy", Level::Warn, p.clone());
            }
        }
        if e.multipass || e.lookahead {
            add("encoder_extras", Level::Info, String::new());
        }
    }
    if hardware.len() >= 2 {
        add("nvenc_count", if hardware.len() >= 3 { Level::Warn } else { Level::Info }, hardware.len().to_string());
    }
    if ini_get(ini, "AdvOut", "RecEncoder").is_some_and(|r| r != "none" && !r.is_empty())
        && ini_get(ini, "Output", "Mode") == Some("Advanced")
    {
        add("record_separate", Level::Info, String::new());
    }
    if let Some(total) = total_upload(encs).filter(|_| encs.iter().map(|e| e.sends).sum::<u32>() > 1) {
        // Margen del 30 % sobre lo que se envía.
        add("upload", Level::Info, format!("{:.1}|{:.0}", total as f32 / 1000.0, (total as f32 * 1.3 / 1000.0).ceil()));
    }
    if let Some(s) = scene.filter(|s| !s.hidden_browsers.is_empty()) {
        add("hidden_browsers", Level::Info, s.hidden_browsers.len().to_string());
    }
    out
}

// --- informe completo ---

/// Procesos de navegador de OBS (`obs-browser-page.exe`), medidos durante medio segundo.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct BrowserLoad {
    pub processes: u32,
    pub cpu_pct: f32,
    pub ram_mb: f32,
}

/// Resolución del lienzo y de salida, y FPS de OBS.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Video {
    pub base: (u32, u32),
    pub output: (u32, u32),
    /// `None` con FPS personalizados.
    pub fps: Option<u32>,
}

pub fn video(ini: &str) -> Option<Video> {
    let n = |k| ini_get(ini, "Video", k)?.parse::<u32>().ok().filter(|n| *n > 0);
    let common = ini_get(ini, "Video", "FPSType").unwrap_or("0") == "0";
    Some(Video {
        base: (n("BaseCX")?, n("BaseCY")?),
        output: (n("OutputCX")?, n("OutputCY")?),
        fps: n("FPSCommon").filter(|_| common),
    })
}

#[derive(Serialize, Clone, Debug)]
pub struct ObsReport {
    pub video: Option<Video>,
    pub profile: String,
    pub obs_running: bool,
    pub encodes: Vec<Encode>,
    pub groups: Vec<EncoderGroup>,
    pub available: Vec<String>,
    pub findings: Vec<Finding>,
    pub scene: Option<SceneReport>,
    pub browsers: Option<BrowserLoad>,
}

pub fn obs_running() -> bool {
    // Sin poder consultar los procesos se supone abierto: así nunca se escribe por error.
    let Ok(mut sys) = sysinfo::System::new() else { return true };
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, sysinfo::ProcessRefreshKind::nothing());
    sys.processes().values().any(|p| p.name().eq_ignore_ascii_case("obs64.exe"))
}

fn browser_load() -> Option<BrowserLoad> {
    let mut sys = sysinfo::System::new().ok()?;
    let kind = sysinfo::ProcessRefreshKind::nothing().with_cpu().with_memory();
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, kind);
    std::thread::sleep(std::time::Duration::from_millis(500));
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, kind);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let rows: Vec<_> =
        sys.processes().values().filter(|p| p.name().eq_ignore_ascii_case("obs-browser-page.exe")).collect();
    (!rows.is_empty()).then(|| BrowserLoad {
        processes: rows.len() as u32,
        cpu_pct: rows.iter().map(|p| p.cpu_usage()).sum::<f32>() / cores,
        ram_mb: (rows.iter().map(|p| p.memory()).sum::<u64>() as f64 / 1_048_576.0) as f32,
    })
}

pub fn vertical_path(root: &Path) -> PathBuf {
    root.join("plugin_config/vertical-canvas/config.json")
}

pub fn multi_path(root: &Path) -> PathBuf {
    root.join("plugin_config/aitum-multistream/config.json")
}

pub fn profile_path(root: &Path, dir: &str) -> PathBuf {
    root.join("basic/profiles").join(dir)
}

/// Ajustes de OBS con los que se hizo una prueba, para comparar antes y después de un cambio.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ObsSetup {
    pub video: Option<Video>,
    pub encodes: Vec<Encode>,
}

pub fn setup(root: &Path) -> Option<ObsSetup> {
    let (_, ini, encodes, _) = read_profile(root)?;
    Some(ObsSetup { video: video(&ini), encodes })
}

/// Perfil activo, su `basic.ini` y todo lo que codifica.
fn read_profile(root: &Path) -> Option<(Active, String, Vec<Encode>, Vec<EncoderGroup>)> {
    let active = read_active(root)?;
    let dir = profile_path(root, &active.profile_dir);
    let ini = std::fs::read_to_string(dir.join("basic.ini")).ok()?;
    let stream = read_json(&dir.join("streamEncoder.json"));
    let vertical = read_json(&vertical_path(root));
    let multi = read_json(&multi_path(root));
    let c = Configs {
        profile: &active.profile,
        ini: &ini,
        stream: stream.as_ref(),
        vertical: vertical.as_ref(),
        multi: multi.as_ref(),
    };
    let (encs, groups) = (encodes(&c), groups(&c));
    Some((active, ini, encs, groups))
}

/// `scene`: escena que se emite ahora, si OBS está conectado.
pub fn report(root: &Path, scene: Option<&str>) -> Option<ObsReport> {
    let (active, ini, encs, groups) = read_profile(root)?;
    let log = read_last_log(root);
    let scene = active
        .scenes_file
        .and_then(|f| read_json(&root.join("basic/scenes").join(f)))
        .and_then(|c| scene_report(&c, scene));
    Some(ObsReport {
        video: video(&ini),
        findings: analyze(&encs, &ini, log.as_ref(), scene.as_ref()),
        profile: active.profile,
        obs_running: obs_running(),
        encodes: encs,
        groups,
        available: log.map(|l| l.encoders).unwrap_or_default(),
        scene,
        browsers: browser_load(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const INI: &str = "\u{feff}[Output]\r\nMode=Advanced\r\n[SimpleOutput]\r\nEncoder=no\r\n[AdvOut]\r\nEncoder=obs_nvenc_h264_tex\r\nRecEncoder=none\r\n";

    fn sample() -> (Value, Value, Value) {
        (
            json!({"bitrate": 8000, "preset": "p4", "multipass": "disabled"}),
            json!({"canvas": [{
                "stream_encoder": "obs_nvenc_h264_tex", "stream_advanced_settings": true, "streaming_video_bitrate": 3000,
                "stream_encoder_settings": {"bitrate": 3000, "preset": "veryfast"},
                "stream_outputs": [{"enabled": true, "stream_key": "CLAVE"}, {"enabled": true, "stream_key": "CLAVE"}]
            }]}),
            json!({"profiles": [
                {"name": "otro", "outputs": [{"name": "x", "video_encoder": "obs_x264"}]},
                {"name": "P", "outputs": [
                    {"name": "YT", "video_encoder": "", "stream_key": "CLAVE"},
                    {"name": "KICK", "stream_key": "CLAVE"},
                    {"name": "Propia", "video_encoder": "obs_nvenc_h264_tex", "stream_key": "CLAVE", "video_encoder_settings": {"bitrate": 2000, "preset": "p7"}}
                ]}
            ]}),
        )
    }

    fn sample_encodes() -> Vec<Encode> {
        let (s, v, m) = sample();
        encodes(&Configs { profile: "P", ini: INI, stream: Some(&s), vertical: Some(&v), multi: Some(&m) })
    }

    #[test]
    fn knows_amd_and_intel_encoders() {
        for (id, f) in [
            ("h264_texture_amf", Family::Amf),
            ("amd_hevc", Family::Amf),
            ("obs_qsv11_v2", Family::Qsv),
            ("qsv", Family::Qsv),
            ("obs_nvenc_h264_tex", Family::Nvenc),
            ("ffmpeg_svt_av1", Family::Other),
        ] {
            assert_eq!(family(id), f, "{id}");
        }
        let one = |id: &str, s: Value| encode("main", "", id, &s, 1, true);
        let amd = one("h264_texture_amf", serde_json::json!({"preset": "quality", "bitrate": 6000, "pre_analysis": true}));
        assert_eq!((amd.preset.as_deref(), amd.lookahead, amd.editable), (Some("quality"), true, true));
        let intel = one("obs_qsv11_v2", serde_json::json!({"target_usage": "TU1", "bitrate": 6000}));
        assert_eq!(intel.preset.as_deref(), Some("TU1"));
        let ids = |e: Encode| analyze(&[e], "", None, None).iter().map(|f| f.id).collect::<Vec<_>>();
        assert_eq!(ids(amd), ["encoder_extras"]);
        assert_eq!(ids(intel), ["preset_heavy"]);
        assert_eq!(ids(one("h264_texture_amf", serde_json::json!({"preset": "p4"}))), ["preset_odd_main"]);
        assert!(ids(one("obs_qsv11_v2", serde_json::json!({"target_usage": "balanced"}))).is_empty());
    }

    #[test]
    fn encodes_count_shared_outputs_and_never_keys() {
        let e = sample_encodes();
        let short: Vec<_> = e.iter().map(|e| (e.target.as_str(), e.bitrate_kbps, e.sends, e.editable)).collect();
        assert_eq!(
            short,
            [("main", Some(8000), 3, true), ("vertical", Some(3000), 2, true), ("multi:2", Some(2000), 1, true)]
        );
        assert_eq!(total_upload(&e), Some(32000));
        assert!(!serde_json::to_string(&e).unwrap().contains("CLAVE"));
    }

    #[test]
    fn groups_outputs_by_the_encoder_they_share() {
        let (s, mut v, m) = sample();
        let show = |ini: &str, v: &Value| -> Vec<String> {
            groups(&Configs { profile: "P", ini, stream: Some(&s), vertical: Some(v), multi: Some(&m) })
                .iter()
                .map(|g| format!("{}: {}", g.target, g.outputs.iter().map(|o| format!("{}{}", o.id, o.name)).collect::<Vec<_>>().join(" ")))
                .collect()
        };
        assert_eq!(
            show(INI, &v),
            ["main: stream multiYT multiKICK replay record", "multi:2: multiPropia", "vertical: v_stream v_stream v_replay v_record"]
        );
        // La grabación con códec propio se lleva también los búferes, también el del vertical.
        let own = INI.replace("RecEncoder=none", "RecEncoder=obs_x264");
        assert_eq!(
            show(&own, &v),
            ["main: stream multiYT multiKICK", "record: replay record", "multi:2: multiPropia", "vertical: v_stream v_stream", "vertical_record: v_replay v_record"]
        );
        // El vertical con ajustes propios y sin códec de grabación usa el de su directo.
        v["canvas"][0]["record_advanced_settings"] = json!(true);
        v["canvas"][0]["stream_outputs"][1] = json!({"name": "TT", "advanced": true, "video_encoder": "obs_x264", "stream_key": "CLAVE"});
        assert_eq!(show(&own, &v)[3..], ["vertical: v_stream v_replay v_record", "vertical:1: v_streamTT"]);
        let all = groups(&Configs { profile: "P", ini: INI, stream: Some(&s), vertical: Some(&v), multi: Some(&m) });
        assert!(!serde_json::to_string(&all).unwrap().contains("CLAVE"));
    }

    #[test]
    fn simple_mode_is_read_only() {
        let ini = "[Output]\nMode=Simple\n[SimpleOutput]\nStreamEncoder=nvenc\nVBitrate=6000\n";
        let e = encodes(&Configs { profile: "P", ini, stream: None, vertical: None, multi: None });
        assert_eq!((e[0].editable, e[0].bitrate_kbps, e[0].family), (false, Some(6000), Family::Nvenc));
    }

    #[test]
    fn active_profile_rejects_paths() {
        let a = parse_active("[Basic]\nProfile=A B\nProfileDir=A_B\nSceneCollectionFile=esc\n").unwrap();
        assert_eq!((a.profile.as_str(), a.profile_dir.as_str(), a.scenes_file.as_deref()), ("A B", "A_B", Some("esc.json")));
        assert!(parse_active("[Basic]\nProfileDir=..\\..\\x\n").is_none());
        assert!(parse_active("[Otro]\nProfileDir=x\n").is_none());
    }

    const LOG: &str = "\
10:00:00.000: Running as administrator: true\n\
10:00:01.000:   Video Encoders:\n\
10:00:01.000: \t- obs_x264 (x264)\n\
10:00:01.000: \t- obs_nvenc_h264_tex (NVIDIA NVENC H.264)\n\
10:00:01.000:   Audio Encoders:\n\
10:00:01.000: \t- ffmpeg_aac (FFmpeg AAC)\n\
10:00:02.000: Failed to create source 'Glow'!\n\
10:00:02.000: Failed to create source 'Glow'!\n\
10:00:02.000: [audio monitoring: 'Notis'] audio_monitor_init_wasapi: Failed to get device: 80070490\n\
10:00:03.000: [obs-browser: 'CHAT'] Error: Uncaught TypeError (https://x/?token=CLAVE)\n\
11:00:00.000: Output 'a': Number of lagged frames due to rendering lag/stalls: 50 (2.5%)\n\
11:00:00.000: Video stopped, number of skipped frames due to encoding lag: 3/885314 (0.0%)\n";

    #[test]
    fn log_facts() {
        let f = parse_log(LOG);
        assert_eq!(f.encoders, ["obs_x264", "obs_nvenc_h264_tex"]);
        assert_eq!(join(&f.failed_sources), "Glow");
        assert_eq!(join(&f.missing_monitors), "Notis");
        assert_eq!(f.browser_errors.get("CHAT"), Some(&1));
        assert_eq!(f.admin, Some(true));
        assert_eq!((f.render_lag_pct, f.encoding_lag_pct), (Some(2.5), Some(0.0)));
        assert!(!format!("{f:?}").contains("CLAVE"));
    }

    #[test]
    fn findings() {
        let log = parse_log(LOG);
        let ids: Vec<_> = analyze(&sample_encodes(), INI, Some(&log), None).into_iter().map(|f| (f.id, f.value)).collect();
        let has = |id: &str, v: &str| ids.iter().any(|(i, x)| *i == id && x == v);
        assert!(has("render_lag", "2.5") && has("failed_sources", "Glow"));
        assert!(has("preset_odd_vertical", "veryfast") && has("preset_heavy", "p7") && has("nvenc_count", "3"));
        assert!(has("upload", "32.0|42"));
        for no in ["encoding_lag", "not_admin", "browser_errors", "record_separate"] {
            assert!(!ids.iter().any(|(i, _)| *i == no), "{no}");
        }
    }

    #[test]
    fn scene_walks_nested_scenes_and_ignores_hidden() {
        let cfg = json!({
            "current_program_scene": "Juego",
            "sources": [
                {"name": "Juego", "id": "scene", "settings": {"items": [
                    {"name": "Base", "visible": true}, {"name": "Oculta", "visible": false}, {"name": "Clon"}]}},
                {"name": "Base", "id": "scene", "settings": {"items": [{"name": "Chat"}, {"name": "Juego"}]}},
                {"name": "Chat", "id": "browser_source", "settings": {}},
                {"name": "Oculta", "id": "browser_source", "settings": {}},
                {"name": "Apagada", "id": "browser_source", "settings": {"shutdown": true}},
                {"name": "Clon", "id": "source-clone", "settings": {"clone": "Cam"}, "filters": [
                    {"id": "shader_filter", "enabled": true}, {"id": "shader_filter", "enabled": false}, {"id": "color_filter"}]},
                {"name": "Cam", "id": "dshow_input"}
            ]
        });
        let r = scene_report(&cfg, None).unwrap();
        let names: Vec<_> = r.heavy.iter().map(|h| (h.name.as_str(), h.kind, h.heavy_filters)).collect();
        assert_eq!(names, [("Clon", "other", 1), ("Chat", "browser", 0), ("Cam", "camera", 0)]);
        assert_eq!(r.hidden_browsers, ["Oculta"]);
        assert_eq!(scene_report(&cfg, Some("Base")).unwrap().scene, "Base");
    }

    /// Manual, solo lee: `cargo test live_obs_report -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_obs_report() {
        println!("{:#?}", report(&obs_root().unwrap(), None));
    }
}
