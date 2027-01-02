//! Ajustes del archivo de cada juego. Solo se tocan los de `UNREAL` y `CYBERPUNK`, y solo si el
//! archivo ya los trae: nunca se añaden líneas. Antes de cambiar nada se guarda una copia entera y
//! el valor de cada ajuste; al deshacer se respeta lo que se haya cambiado después.
//! Los demás juegos con un archivo sencillo van por `plaincfg`. `data/configs.tsv` dice en qué carpeta
//! guarda sus ajustes cada uno, y si no aparece el usuario puede señalar el archivo.
//! `data/unreal.tsv` dice dónde guarda sus ajustes cada juego de Unreal (de Ludusavi y PCGamingWiki).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::changes::write_atomic;
use crate::commands::SessionState;
use crate::library::Chosen;
use crate::plaincfg;
use crate::prefs;
use crate::share::game_name;
use crate::steam::{self, SteamGame};
use crate::store::write_json_atomic;

const UNREAL_PATHS: &str = include_str!("../data/unreal.tsv");
/// `#número de Steam<tab>carpeta de instalación[<tab>R]` y debajo sus carpetas; `R`: usa el Registro.
const CONFIG_PATHS: &str = include_str!("../data/configs.tsv");
const SETTINGS_INI: &str = "GameUserSettings.ini";
const PLAIN_EXT: [&str; 13] = ["yaml", "yml", "ini", "cfg", "xml", "json", "txt", "conf", "config", "mxml", "ron", "settings", "toml"];
const MAX_PLAIN: u64 = 512 * 1024;
const MAX_ENTRIES: usize = 300;
/// Archivos que se ofrecen además del principal.
const MAX_OTHERS: usize = 8;
const MAX_FILE: u64 = 2 * 1024 * 1024;

/// Juegos en línea que no se tocan aunque no se vea su antitrampas en el disco.
pub(crate) const ONLINE: [&str; 8] = ["fortnitegame", "shootergame", "tslgame", "deadbydaylight", "pioneergame", "marvel", "discovery", "hawkengame"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// 0 bajo … 3 épico, 4 cinemático.
    Level,
    Switch,
    Limit,
    Percent,
}

const UNREAL: [(&str, &str, Kind); 15] = [
    ("textures", "sg.TextureQuality", Kind::Level),
    ("shadows", "sg.ShadowQuality", Kind::Level),
    ("gi", "sg.GlobalIlluminationQuality", Kind::Level),
    ("reflections", "sg.ReflectionQuality", Kind::Level),
    ("effects", "sg.EffectsQuality", Kind::Level),
    ("post", "sg.PostProcessQuality", Kind::Level),
    ("view", "sg.ViewDistanceQuality", Kind::Level),
    ("foliage", "sg.FoliageQuality", Kind::Level),
    ("shading", "sg.ShadingQuality", Kind::Level),
    ("landscape", "sg.LandscapeQuality", Kind::Level),
    ("aa", "sg.AntiAliasingQuality", Kind::Level),
    ("scale", "sg.ResolutionQuality", Kind::Percent),
    ("limit", "FrameRateLimit", Kind::Limit),
    ("vsync", "bUseVSync", Kind::Switch),
    ("dynres", "bUseDynamicResolution", Kind::Switch),
];

/// El propio archivo trae los valores posibles de cada opción.
const CYBERPUNK: [(&str, &str); 23] = [
    ("textures", "TextureQuality"),
    ("shadows_local", "LocalShadowsQuality"),
    ("shadows_range", "CascadedShadowsRange"),
    ("shadows_res", "CascadedShadowsResolution"),
    ("shadows_far", "DistantShadowsResolution"),
    ("shadows_mesh", "ShadowMeshQuality"),
    ("reflections", "ScreenSpaceReflectionsQuality"),
    ("ao", "AmbientOcclusion"),
    ("fog", "VolumetricFogResolution"),
    ("clouds", "VolumetricCloudsQuality"),
    ("decals", "MaxDynamicDecals"),
    ("skin", "SubsurfaceScatteringQuality"),
    ("mirrors", "MirrorQuality"),
    ("view", "LODPreset"),
    ("crowd", "CrowdDensity"),
    ("aniso", "Anisotropy"),
    ("rt", "RayTracing"),
    ("rt_reflections", "RayTracedReflections"),
    ("rt_sun", "RayTracedSunShadows"),
    ("rt_local", "RayTracedLocalShadows"),
    ("rt_light", "RayTracedLighting"),
    ("pt", "RayTracedPathTracing"),
    ("blur", "MotionBlur"),
];
const CYBERPUNK_EXE: &str = "cyberpunk2077.exe";
const CP_LIMIT: (&str, &str) = ("MaximumFPS_OnOff", "MaximumFPS_Value");

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Engine {
    Unreal,
    Cyberpunk,
    /// Una opción por línea; ver `plaincfg`.
    Plain,
}

pub type Setup = BTreeMap<String, String>;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Field {
    key: Cow<'static, str>,
    value: String,
    /// De menos a más. Vacío: es un número entre `min` y `max`, o lo que diga `plaincfg::same_kind` si es `raw:`.
    options: Vec<String>,
    /// Valores habituales; se puede escribir otro.
    suggest: Vec<String>,
    min: f64,
    max: f64,
    /// En el límite de FPS, 0 es «sin límite».
    zero: bool,
}

impl Field {
    fn pick(key: &'static str, value: impl Into<String>, options: &[&str]) -> Self {
        Self { key: key.into(), value: value.into(), options: options.iter().map(|s| s.to_string()).collect(), suggest: vec![], min: 0.0, max: 0.0, zero: false }
    }

    fn number(key: &'static str, value: String, min: f64, max: f64, zero: bool) -> Self {
        Self { min, max, zero, ..Self::pick(key, value, &[]) }
    }

    fn from(e: plaincfg::Entry) -> Self {
        let mut f = Self { key: e.key.into(), value: e.value, suggest: e.suggest, ..Self::pick("", "", &[]) };
        if e.switch {
            f.options = vec!["off".into(), "on".into()];
            // Un valor de más, como un 2, se puede dejar.
            if !f.options.contains(&f.value) {
                f.options.push(f.value.clone());
            }
        } else if f.key == "limit" {
            // Un número pequeño no son FPS, sino una opción del menú o «sin límite».
            (f.min, f.max) = if f.value.parse().is_ok_and(|n: f64| n < 20.0) { (0.0, 500.0) } else { (20.0, 500.0) };
        }
        f
    }

    fn accepts(&self, v: &str) -> bool {
        if !self.options.is_empty() {
            return self.options.iter().any(|o| o == v);
        }
        if self.key.starts_with(plaincfg::RAW) {
            return plaincfg::same_kind(&self.value, v) && (self.min == self.max || v.parse().is_ok_and(|n: f64| (self.min..=self.max).contains(&n)));
        }
        v.parse::<u32>().is_ok_and(|n| (self.zero && n == 0) || (self.min..=self.max).contains(&f64::from(n)))
    }
}

// ---------- Leer y cambiar el texto ----------

/// Posición del valor de `key` en un .ini; `None` si no está o está repetido.
fn ini_value<'a>(text: &'a str, key: &str) -> Option<(usize, &'a str)> {
    let mut found = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                if found.is_some() {
                    return None;
                }
                let start = at + k.len() + 1 + (v.len() - v.trim_start().len());
                found = Some((start, v.trim()));
            }
        }
        at += line.len();
    }
    found
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn unreal_field(text: &str, (key, name, kind): (&'static str, &str, Kind)) -> Option<Field> {
    let (_, raw) = ini_value(text, name)?;
    let number = raw.parse::<f64>().ok().filter(|n| n.is_finite());
    match kind {
        Kind::Level => {
            let n = number.filter(|n| n.fract() == 0.0)?;
            let all = ["0", "1", "2", "3", "4"];
            // Algún juego deja un número sin sentido: se enseña y se puede cambiar.
            if !(0.0..=4.0).contains(&n) {
                return Some(Field::pick(key, raw, &[raw, "0", "1", "2", "3"]));
            }
            let n = n as usize;
            // El nivel cinemático no está pensado para jugar: solo se ofrece si ya estaba puesto.
            Some(Field::pick(key, all[n], &all[..if n == 4 { 5 } else { 4 }]))
        }
        Kind::Switch => {
            let on = if raw.eq_ignore_ascii_case("true") { true } else if raw.eq_ignore_ascii_case("false") { false } else { return None };
            Some(Field::pick(key, on_off(on), &["off", "on"]))
        }
        Kind::Limit => {
            let n = number.filter(|n| (0.0..=1000.0).contains(n))?;
            Some(Field::number(key, format!("{n:.0}"), 20.0, 500.0, true))
        }
        // En UE5, 0 es «lo que decida el juego»: solo se ofrece si ya estaba.
        Kind::Percent => {
            let n = number.filter(|n| *n == 0.0 || (10.0..=100.0).contains(n))?;
            Some(Field::number(key, format!("{n:.0}"), 50.0, 100.0, n == 0.0))
        }
    }
}

fn unreal_raw(old: &str, kind: Kind, v: &str) -> String {
    match kind {
        Kind::Switch if old.starts_with(|c: char| c.is_ascii_lowercase()) => if v == "on" { "true" } else { "false" }.into(),
        Kind::Switch => if v == "on" { "True" } else { "False" }.into(),
        _ if old.contains('.') => format!("{v}.000000"),
        _ => v.to_string(),
    }
}

/// Trozo `{ … }` de una opción de UserSettings.json; `None` si falta o está repetida.
fn json_option(text: &str, name: &str) -> Option<std::ops::Range<usize>> {
    let mark = format!("\"name\": \"{name}\"");
    let at = text.find(&mark)?;
    if text[at + mark.len()..].contains(&mark) {
        return None;
    }
    let start = text[..at].rfind('{')?;
    let end = at + text[at..].find('}')? + 1;
    Some(start..end)
}

fn json_token(option: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let mark = format!("\"{key}\": ");
    let start = option.find(&mark)? + mark.len();
    let len = option[start..].find([',', '\n', '\r', '}'])?;
    Some(start..start + option[start..].get(..len)?.trim_end().len())
}

fn json_read(text: &str, name: &str) -> Option<serde_json::Value> {
    serde_json::from_str(&text[json_option(text, name)?]).ok()
}

fn plain(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn cyberpunk_field(text: &str, (key, name): (&'static str, &str)) -> Option<Field> {
    let o = json_read(text, name)?;
    if let Some(on) = o["value"].as_bool() {
        return Some(Field::pick(key, on_off(on), &["off", "on"]));
    }
    let options: Vec<String> = o["values"].as_array()?.iter().map(plain).collect::<Option<_>>()?;
    let f = Field { options, ..Field::pick(key, plain(&o["value"])?, &[]) };
    (f.options.len() > 1 && f.accepts(&f.value)).then_some(f)
}

/// Las demás opciones del menú de Cyberpunk, con los valores que dice su archivo.
fn cyberpunk_rest(text: &str) -> Vec<Field> {
    let all: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let groups = all["data"].as_array().into_iter().flatten();
    let menus = groups.filter(|g| g["group_name"].as_str().is_some_and(|n| !["key_bindings", "ui_to_remove", "gallery", "dlcContent", "presets", "language"].iter().any(|x| n.contains(x))));
    let one = |o: &serde_json::Value| {
        let name = o["name"].as_str().filter(|n| !n.ends_with("_UNSUPPORTED") && !n.contains("Telemetry"))?;
        if CYBERPUNK.iter().any(|k| k.1 == name) || [CP_LIMIT.0, CP_LIMIT.1].contains(&name) {
            return None;
        }
        // Repetida: no se sabe cuál usa el juego.
        json_option(text, name)?;
        let mut f = Field::pick("", plain(&o["value"]).unwrap_or_default(), &[]);
        f.key = format!("{}{name}", plaincfg::RAW).into();
        if let Some(on) = o["value"].as_bool() {
            (f.value, f.options) = (on_off(on).into(), vec!["off".into(), "on".into()]);
            return Some(f);
        }
        if let Some(v) = o["values"].as_array() {
            f.options = v.iter().map(plain).collect::<Option<_>>()?;
            return (f.options.len() > 1 && f.options.contains(&f.value) && !f.options.iter().any(|v| v.contains('#'))).then_some(f);
        }
        (f.min, f.max) = (o["min_value"].as_f64()?, o["max_value"].as_f64()?);
        (f.max > f.min && f.accepts(&f.value)).then_some(f)
    };
    menus.flat_map(|g| g["options"].as_array().into_iter().flatten()).filter_map(one).collect()
}

fn json_set(text: &mut String, name: &str, key: &str, new: &str) -> Option<()> {
    let o = json_option(text, name)?;
    let t = json_token(&text[o.clone()], key)?;
    text.replace_range(o.start + t.start..o.start + t.end, new);
    Some(())
}

/// Lo que trae el archivo de un juego de Unreal además de lo común a todos.
fn unreal_rest(text: &str) -> Vec<plaincfg::Entry> {
    plaincfg::read(text, false, &UNREAL.map(|d| d.1))
}

/// Unreal guarda aparte la última resolución y el último modo que aceptó el jugador, y si no coinciden vuelve a ellos.
fn confirm(text: &mut String, want: &Setup) {
    const TWINS: [(&str, &str); 3] = [("raw:ResolutionSizeX", "LastUserConfirmedResolutionSizeX"), ("raw:ResolutionSizeY", "LastUserConfirmedResolutionSizeY"), ("raw:FullscreenMode", "LastConfirmedFullscreenMode")];
    for (key, twin) in TWINS {
        if let Some((v, (at, old))) = want.get(key).zip(ini_value(text, twin)) {
            let end = at + old.len();
            text.replace_range(at..end, v);
        }
    }
}

/// Todos los de Unreal numeran igual el modo de pantalla.
fn unreal_window(mut f: Field) -> Field {
    if ["raw:FullscreenMode", "raw:PreferredFullscreenMode"].contains(&&*f.key) && ["0", "1", "2"].contains(&f.value.as_str()) {
        f.options = vec!["0".into(), "1".into(), "2".into()];
    }
    f
}

impl Engine {
    fn fields(self, text: &str) -> Vec<Field> {
        match self {
            Self::Unreal => {
                let known: Vec<Field> = UNREAL.iter().filter_map(|d| unreal_field(text, *d)).collect();
                known.into_iter().chain(unreal_rest(text).into_iter().map(Field::from)).map(unreal_window).collect()
            }
            Self::Cyberpunk => {
                let limit = || {
                    let (on, n) = (json_read(text, CP_LIMIT.0)?["value"].as_bool()?, json_read(text, CP_LIMIT.1)?["value"].as_u64()?);
                    Some(Field::number("limit", if on { n.to_string() } else { "0".into() }, 20.0, 240.0, true))
                };
                CYBERPUNK.iter().filter_map(|d| cyberpunk_field(text, *d)).chain(limit()).chain(cyberpunk_rest(text)).collect()
            }
            Self::Plain => plaincfg::entries(text).into_iter().map(Field::from).collect(),
        }
    }

    /// Lo que pide el usuario tiene que estar entre lo que se ofrece.
    fn edit(self, text: &str, want: &Setup) -> Result<String, &'static str> {
        let fields = self.fields(text);
        if want.iter().all(|(k, v)| fields.iter().any(|f| f.key == *k && f.accepts(v))) { self.replace(text, want) } else { Err("invalid_value") }
    }

    /// Texto nuevo con esos valores. Al releerlo tiene que decir justo lo pedido y nada más.
    fn replace(self, text: &str, want: &Setup) -> Result<String, &'static str> {
        let before = self.fields(text);
        let mut out = text.to_string();
        for (k, v) in want {
            let f = before.iter().find(|f| f.key == *k).ok_or("invalid_value")?;
            if f.value == *v {
                continue;
            }
            match self {
                Self::Unreal if k.starts_with(plaincfg::RAW) => {
                    let all = unreal_rest(&out);
                    plaincfg::put(&mut out, &all, k, v).ok_or("gf_failed")?;
                }
                Self::Unreal => {
                    let (_, name, kind) = UNREAL.iter().find(|d| d.0 == k).ok_or("invalid_value")?;
                    let (at, old) = ini_value(&out, name).ok_or("gf_failed")?;
                    let (new, end) = (unreal_raw(old, *kind, v), at + old.len());
                    out.replace_range(at..end, &new);
                }
                Self::Plain => {
                    let all = plaincfg::entries(&out);
                    plaincfg::put(&mut out, &all, k, v).ok_or("gf_failed")?;
                }
                Self::Cyberpunk if k == "limit" => {
                    json_set(&mut out, CP_LIMIT.0, "value", if v == "0" { "false" } else { "true" }).ok_or("gf_failed")?;
                    if v != "0" {
                        json_set(&mut out, CP_LIMIT.1, "value", v).ok_or("gf_failed")?;
                    }
                }
                Self::Cyberpunk => {
                    let name = k.strip_prefix(plaincfg::RAW).or_else(|| CYBERPUNK.iter().find(|d| d.0 == k).map(|d| d.1)).ok_or("invalid_value")?;
                    let option = json_read(&out, name).ok_or("gf_failed")?;
                    let new = match &option["value"] {
                        serde_json::Value::Bool(_) => (v == "on").to_string(),
                        serde_json::Value::Number(_) => v.clone(),
                        _ => serde_json::to_string(v).map_err(|_| "gf_failed")?,
                    };
                    json_set(&mut out, name, "value", &new).ok_or("gf_failed")?;
                    if option["index"].is_i64() {
                        let i = f.options.iter().position(|o| o == v).ok_or("gf_failed")?;
                        json_set(&mut out, name, "index", &i.to_string()).ok_or("gf_failed")?;
                    }
                }
            }
        }
        if self == Self::Unreal {
            confirm(&mut out, want);
        }
        let after = self.fields(&out);
        let right = after.len() == before.len() && after.iter().zip(&before).all(|(a, b)| a.key == b.key && a.value == *want.get(&*b.key).unwrap_or(&b.value));
        let json = |t: &str| serde_json::from_str::<serde_json::Value>(t).is_ok();
        let sound = json(&out) || !json(text);
        if right && sound { Ok(out) } else { Err("gf_failed") }
    }
}

/// Texto y si era UTF-16 (algunos juegos de Unreal lo usan).
fn decode(bytes: &[u8]) -> Option<(String, bool)> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return (rest.len() % 2 == 0).then(|| String::from_utf16(&units).ok()).flatten().map(|t| (t, true));
    }
    String::from_utf8(bytes.to_vec()).ok().filter(|t| !t.contains('\0')).map(|t| (t, false))
}

fn encode(text: &str, utf16: bool) -> Vec<u8> {
    if !utf16 {
        return text.as_bytes().to_vec();
    }
    [0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect()
}

// ---------- Encontrar los juegos ----------

struct Roots {
    local: PathBuf,
    roaming: PathBuf,
    home: PathBuf,
    documents: PathBuf,
}

impl Roots {
    fn real() -> Option<Self> {
        let var = |k| std::env::var_os(k).map(PathBuf::from);
        let home = var("USERPROFILE")?;
        Some(Self { local: var("LOCALAPPDATA")?, roaming: var("APPDATA")?, documents: documents().unwrap_or_else(|| home.join("Documents")), home })
    }
}

/// Documentos puede estar en otro disco.
fn documents() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    // SAFETY: Windows devuelve una cadena suya que hay que liberar tras copiarla.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Documents, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

/// Carpetas que cumplen una ruta de la lista; `*` vale por una carpeta cualquiera.
fn expand(template: &str, roots: &Roots, install: &Path) -> Vec<PathBuf> {
    let Some((root, rest)) = template.split_once('/') else { return vec![] };
    let start = match root {
        "<winLocalAppData>" => &roots.local,
        "<winAppData>" => &roots.roaming,
        "<winDocuments>" => &roots.documents,
        "<home>" => &roots.home,
        "<base>" => install,
        _ => return vec![],
    };
    rest.split('/').fold(vec![start.to_path_buf()], |at, part| match part {
        ".." => vec![],
        "*" => at.iter().flat_map(|p| dirs(p)).collect(),
        _ => at.into_iter().map(|p| p.join(part)).filter(|p| p.is_dir()).collect(),
    })
}

/// Sitios donde guarda sus ajustes un juego que no es de Unreal.
#[derive(Default, Debug, PartialEq)]
struct Places {
    found: Vec<PathBuf>,
    /// Los guarda, todos o parte, en el Registro de Windows.
    registry: bool,
}

/// Archivos y carpetas que existen de un juego, por su número de Steam o por su carpeta de instalación.
fn places(roots: &Roots, app: Option<&str>, install: &Path) -> Places {
    let folder = install.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut out = Places::default();
    let mut mine = false;
    for line in CONFIG_PATHS.lines() {
        if let Some(head) = line.strip_prefix('#') {
            let mut parts = head.split('\t');
            let (id, dir) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            mine = match app {
                Some(a) => a == id,
                None => !dir.is_empty() && dir.to_lowercase() == folder,
            };
            out.registry |= mine && parts.next() == Some("R");
        } else if mine {
            let (root, rest) = line.split_once('/').unwrap_or((line, ""));
            let start = match root {
                "L" => &roots.local,
                "R" => &roots.roaming,
                "D" => &roots.documents,
                "H" => &roots.home,
                "B" => install,
                _ => continue,
            };
            let parts = rest.split('/').filter(|p| !p.is_empty());
            out.found.extend(parts.fold(vec![start.to_path_buf()], |at, part| match part.split_once('*') {
                _ if part == ".." => vec![],
                Some((a, b)) => at.iter().flat_map(|p| inside(p)).filter(|p| p.file_name().is_some_and(|n| n.len() >= a.len() + b.len() && n.to_string_lossy().starts_with(a) && n.to_string_lossy().ends_with(b))).collect(),
                None => at.into_iter().map(|p| p.join(part)).filter(|p| p.exists()).collect(),
            }));
        }
    }
    out
}

fn inside(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p).map(|d| d.flatten().take(MAX_ENTRIES).map(|e| e.path()).collect()).unwrap_or_default()
}

/// Texto de un archivo de ajustes, si de verdad lo parece.
fn settings_text(path: &Path) -> Option<String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    if !ext.is_some_and(|e| PLAIN_EXT.contains(&e.as_str())) || std::fs::metadata(path).ok().filter(|m| m.is_file() && m.len() <= MAX_PLAIN).is_none() {
        return None;
    }
    decode(&std::fs::read(path).ok()?).map(|(t, _)| t)
}

/// El archivo que más parece el de los gráficos entre los sitios de ese juego.
fn best_plain(places: &[PathBuf]) -> Option<PathBuf> {
    let files = places.iter().flat_map(|p| if p.is_dir() { inside(p) } else { vec![p.clone()] });
    let rated = files.filter_map(|f| Some((plaincfg::score(&f.file_name()?.to_string_lossy(), &settings_text(&f)?)?, f)));
    rated.filter(|(n, _)| *n > 0).max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1))).map(|(_, f)| f)
}

/// Carpeta de datos de un juego de Unity, con el mismo nombre que su clave del Registro.
fn unity_folders(roots: &Roots, key: &str) -> Vec<PathBuf> {
    let Some((company, game)) = key.strip_prefix(prefs::ROOT).and_then(|k| k.split_once('\\')) else { return vec![] };
    let base = roots.home.join("AppData").join("LocalLow").join(company).join(game);
    let named = dirs(&base).into_iter().filter(|d| d.file_name().is_some_and(|n| ["setting", "config", "option"].iter().any(|w| n.to_string_lossy().to_lowercase().contains(w))));
    std::iter::once(base.clone()).chain(named).filter(|d| d.is_dir()).collect()
}

/// Con qué se lee un archivo que señaló el usuario.
fn engine_of(path: &Path) -> Option<Engine> {
    let text = decode(&std::fs::metadata(path).ok().filter(|m| m.is_file() && m.len() <= MAX_FILE).and_then(|_| std::fs::read(path).ok())?)?.0;
    [Engine::Unreal, Engine::Cyberpunk, Engine::Plain].into_iter().find(|e| e.fields(&text).iter().filter(|f| *e == Engine::Plain || !f.key.starts_with(plaincfg::RAW)).count() >= if *e == Engine::Plain { 1 } else { 3 })
}

/// El archivo de ajustes más reciente de una carpeta `Saved/Config`.
fn newest_ini(config: &Path) -> Option<PathBuf> {
    let files = dirs(config).into_iter().chain([config.to_path_buf()]).map(|d| d.join(SETTINGS_INI));
    files.filter_map(|f| Some((std::fs::metadata(&f).ok()?.modified().ok()?, f))).max().map(|(_, f)| f)
}

#[derive(Clone, Debug)]
struct Found {
    id: String,
    name: String,
    engine: Engine,
    path: PathBuf,
    /// Carpeta del proyecto de Unreal, que suele dar nombre al programa.
    project: String,
    install: Option<PathBuf>,
}

impl Found {
    /// Clave del Registro, en los juegos de Unity que guardan ahí sus ajustes.
    fn key(&self) -> Option<&str> {
        registry_key(&self.path)
    }
}

fn registry_key(path: &Path) -> Option<&str> {
    path.to_str().filter(|p| p.starts_with(prefs::ROOT))
}

fn id_of(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(path.to_string_lossy().to_lowercase().replace('/', "\\").as_bytes());
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn discover(roots: &Roots, library: &[SteamGame]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut add = |path: PathBuf, engine, project: String, game: Option<&SteamGame>| {
        let id = id_of(&path);
        if !out.iter().any(|f| f.id == id) {
            // Algún juego dice llamarse «appid_…»: su carpeta tiene mejor nombre.
            let folder = |g: &SteamGame| g.install_dir.file_name().map(|n| n.to_string_lossy().into_owned());
            let name = game.and_then(|g| if g.name.starts_with("appid_") { folder(g) } else { Some(g.name.clone()) }).unwrap_or_else(|| project.clone());
            out.push(Found { id, name, engine, path, project, install: game.map(|g| g.install_dir.clone()) });
        }
    };
    let project = |config: &Path| config.ancestors().nth(2).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    let known: BTreeMap<&str, Vec<&str>> = UNREAL_PATHS.lines().filter_map(|l| l.split_once('\t')).fold(BTreeMap::new(), |mut m, (id, p)| {
        m.entry(id).or_insert_with(Vec::new).push(p);
        m
    });
    for g in library {
        for config in known.get(g.app_id.as_str()).into_iter().flatten().flat_map(|t| expand(t, roots, &g.install_dir)) {
            if let Some((ini, name)) = newest_ini(&config).zip(project(&config)) {
                add(ini, Engine::Unreal, name, Some(g));
            }
        }
    }
    let places = [&roots.local, &roots.documents, &roots.documents.join("My Games")];
    for config in places.into_iter().flat_map(|p| dirs(p)).map(|p| p.join("Saved").join("Config")).filter(|p| p.is_dir()) {
        if let Some((ini, name)) = newest_ini(&config).zip(project(&config)) {
            let game = library.iter().find(|g| g.install_dir.join(&name).is_dir());
            add(ini, Engine::Unreal, name, game);
        }
    }
    let cp = roots.local.join("CD Projekt Red").join("Cyberpunk 2077").join("UserSettings.json");
    if cp.is_file() {
        add(cp, Engine::Cyberpunk, "Cyberpunk 2077".into(), library.iter().find(|g| g.app_id == "1091500"));
    }
    out.sort_by_key(|f| (f.install.is_none(), f.name.to_lowercase()));
    out
}

/// ¿Lleva antitrampas? Entonces solo se mira.
fn protected(f: &Found) -> bool {
    fn seen(dir: &Path, depth: u8, left: &mut u32) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else { return false };
        let mut inner = Vec::new();
        for e in entries.flatten() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                return false;
            }
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("easyanticheat") || n.starts_with("battleye") || n.starts_with("start_protected_game") {
                return true;
            }
            if depth > 0 && e.file_type().is_ok_and(|t| t.is_dir()) {
                inner.push(e.path());
            }
        }
        inner.iter().any(|d| seen(d, depth - 1, left))
    }
    ONLINE.contains(&f.project.to_lowercase().as_str()) || f.install.as_deref().is_some_and(|d| seen(d, 3, &mut 5000))
}

/// Programas en marcha: nombre en minúsculas y ruta, si se deja leer.
pub(crate) fn processes() -> Vec<(String, Option<PathBuf>)> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let Ok(mut sys) = sysinfo::System::new() else { return vec![] };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet));
    sys.processes().values().map(|p| (p.name().to_string_lossy().to_lowercase(), p.exe().map(PathBuf::from))).collect()
}

impl Found {
    /// Por la carpeta donde está instalado o por la del proyecto (`…/Proyecto/Binaries/Win64/x.exe`).
    fn owns(&self, exe: &str, path: Option<&Path>) -> bool {
        let project = self.project.to_lowercase();
        let exe = exe.to_lowercase();
        if self.engine == Engine::Cyberpunk {
            return exe == CYBERPUNK_EXE;
        }
        if !project.is_empty() && ["-win64-shipping.exe", "-wingdk-shipping.exe", ".exe"].iter().any(|end| exe.strip_suffix(end) == Some(&project)) {
            return true;
        }
        let Some(path) = path else { return false };
        let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
        let in_project = !project.is_empty() && parts.windows(2).any(|w| w[1] == "binaries" && w[0] == project);
        let game = self.install.clone().map(|d| SteamGame { played: None, app_id: String::new(), name: String::new(), install_dir: d });
        in_project || game.is_some_and(|g| steam::find_by_path(&[g], path).is_some())
    }
}

// ---------- Copia y cambios ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Saved {
    before: String,
    after: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Book {
    /// Programa → juego, visto en marcha alguna vez.
    links: BTreeMap<String, String>,
    changes: BTreeMap<String, BTreeMap<String, Saved>>,
    /// Archivos que no salen al buscar: los sencillos y los que señaló el usuario.
    extra: BTreeMap<String, Extra>,
    /// Juego de la biblioteca (o programa) → archivo que señaló el usuario.
    by_hand: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Extra {
    path: PathBuf,
    name: String,
    install: Option<PathBuf>,
}

/// Lo guardado por versiones anteriores, que llamaban «True» a lo que ahora es `on` y `raw:` a algún límite.
fn modern(fields: &[Field], saved: BTreeMap<String, Saved>) -> BTreeMap<String, Saved> {
    let has = |k: &str| fields.iter().find(|f| f.key == k);
    let old_limit = |k: &str| has(k).is_none() && k.strip_prefix(plaincfg::RAW).is_some_and(plaincfg::is_limit) && has("limit").is_some();
    let taken = saved.contains_key("limit");
    saved
        .into_iter()
        .map(|(k, mut s)| {
            let k = if !taken && old_limit(&k) { "limit".to_string() } else { k };
            if has(&k).is_some_and(|f| f.options.iter().any(|o| o == "on")) {
                for v in [&mut s.before, &mut s.after] {
                    if let Some(x) = plaincfg::on(v, true) {
                        *v = on_off(x).into();
                    }
                }
            }
            (k, s)
        })
        .collect()
}

static LOCK: Mutex<()> = Mutex::new(());

/// ¿Está hecho con Unreal? Lo dicen sus carpetas, aunque aún no haya guardado ajustes.
pub(crate) fn is_unreal(dir: &Path) -> bool {
    dir.join("Engine").join("Binaries").is_dir() || dirs(dir).iter().any(|d| d.join("Content").join("Paks").is_dir())
}

/// Con qué se recuerda el archivo señalado a mano.
fn hand_key<'a>(exe: &'a str, game: Option<&'a Chosen>) -> &'a str {
    game.map_or(exe, |g| &g.id)
}

/// Algunos juegos dejan al lado sus valores de fábrica (`local_config_default.ini`): el que usan es el otro.
fn in_use(path: PathBuf) -> PathBuf {
    let other = || {
        let stem = path.file_stem()?.to_str()?;
        let cut = stem.len().checked_sub("default".len()).filter(|n| stem.is_char_boundary(*n) && stem[*n..].eq_ignore_ascii_case("default"))?;
        let name = stem[..cut].trim_end_matches(['_', '-', '.', ' ']);
        let near = path.with_file_name(format!("{name}.{}", path.extension()?.to_str()?));
        (!name.is_empty() && engine_of(&near).is_some()).then_some(near)
    };
    other().unwrap_or(path)
}

/// ¿Se puede publicar? Nombre y valor cortos, sin rutas ni nada que señale a una persona o a su equipo.
pub(crate) fn shareable(key: &str, value: &str) -> bool {
    const PRIVATE: [&str; 14] = ["user", "name", "account", "player", "serial", "device", "region", "country", "server", "mail", "token", "password", "language", "address"];
    let fine = |s: &str, max: usize, more: &str| (1..=max).contains(&s.chars().count()) && s.chars().all(|c| c.is_alphanumeric() || more.contains(c));
    let low = key.to_lowercase();
    fine(key, 80, " _.:()+-›") && fine(value, 32, " _.:+%-") && !PRIVATE.iter().any(|p| low.contains(p)) && value.parse::<std::net::IpAddr>().is_err() && !value.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() > 9 && !value.contains('.'))
}

/// Las opciones que tiene ahora el juego, para acompañar a una prueba. Solo lee.
pub(crate) fn snapshot(root: PathBuf, exe: &str, game: Option<&str>) -> Option<Setup> {
    let mut x = Files::real(root).ok()?;
    let id = x.current(exe, game.and_then(crate::library::chosen).as_ref())?;
    // Un juego de Unity guarda también en el Registro avances de la partida: eso no se comparte.
    if x.get(&id).ok()?.key().is_some() {
        return None;
    }
    let all: Setup = x.state(&id).ok()?.fields.into_iter().map(|f| (f.key.into_owned(), f.value)).filter(|(k, v)| shareable(k, v)).take(120).collect();
    (!all.is_empty()).then_some(all)
}

struct Files {
    roots: Roots,
    root: PathBuf,
    games: Vec<Found>,
    running: Vec<(String, Option<PathBuf>)>,
}

impl Files {
    fn real(root: PathBuf) -> Result<Self, &'static str> {
        let library = steam::steam_root().map(|r| steam::installed_games(&r)).unwrap_or_default();
        let roots = Roots::real().ok_or("gf_failed")?;
        let mut x = Self { games: discover(&roots, &library), root, running: processes(), roots };
        for e in x.book()?.extra.into_values() {
            x.add(e);
        }
        Ok(x)
    }

    /// Añade un archivo suelto a los conocidos. Devuelve su identificador si se puede leer.
    fn add(&mut self, e: Extra) -> Option<String> {
        let id = id_of(&e.path);
        let e = Extra { path: in_use(e.path), ..e };
        if !self.games.iter().any(|g| g.id == id) {
            let engine = if let Some(k) = registry_key(&e.path) { prefs::read(k).map(|_| Engine::Plain) } else { engine_of(&e.path) }?;
            self.games.push(Found { id: id.clone(), name: e.name, engine, path: e.path, project: String::new(), install: e.install });
        }
        Some(id)
    }

    /// Guarda un archivo suelto para los próximos días y lo relaciona con su programa.
    fn learn(&mut self, e: Extra, exe: &str, hand: Option<&str>) -> Result<String, &'static str> {
        let e = Extra { path: in_use(e.path), ..e };
        let id = self.add(e.clone()).ok_or("gf_no_fields")?;
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut book = self.book()?;
        book.extra.insert(id.clone(), e);
        book.links.insert(exe.to_string(), id.clone());
        if let Some(k) = hand {
            book.by_hand.insert(k.to_string(), id.clone());
        }
        self.keep(&book)?;
        Ok(id)
    }

    /// Archivo de ajustes de ese programa: el que señaló el usuario, el de Unreal o uno sencillo.
    fn current(&mut self, exe: &str, game: Option<&Chosen>) -> Option<String> {
        let exe = game_name(exe)?;
        let hand = self.book().ok()?.by_hand.get(hand_key(&exe, game)).cloned();
        if let Some(id) = hand.filter(|id| self.get(id).is_ok()) {
            return Some(id);
        }
        // Varios juegos llaman igual a su programa («game.exe»): con la carpeta a la vista manda ella.
        let low = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
        let other = |id: &String| game.zip(self.get(id).ok().and_then(|f| f.install.as_ref())).is_some_and(|(g, i)| low(i) != low(&g.dir));
        if let Some(id) = self.find(&exe, game.map(|g| g.dir.as_path())).filter(|id| !other(id)) {
            return Some(id);
        }
        // Uno de Unreal sin abrir creará el suyo; lo demás que tenga no es su menú de gráficos.
        let g = game.filter(|g| !is_unreal(&g.dir))?;
        let unity = prefs::of_game(&g.dir);
        let mut all = places(&self.roots, g.app.as_deref(), &g.dir).found;
        all.extend(unity.as_deref().map(|k| unity_folders(&self.roots, k)).unwrap_or_default());
        let path = best_plain(&all).or_else(|| unity.filter(|k| prefs::read(k).is_some()).map(PathBuf::from))?;
        self.learn(Extra { path, name: g.name.clone(), install: Some(g.dir.clone()) }, &exe, None).ok()
    }

    /// Los demás archivos con ajustes de ese juego, para poder elegir cuál se cambia.
    fn others(&mut self, current: &str, game: Option<&Chosen>) -> Result<Vec<Other>, &'static str> {
        let now = self.get(current)?.clone();
        let Some(dir) = now.install.clone().or_else(|| game.map(|g| g.dir.clone())) else { return Ok(vec![]) };
        let mut at = places(&self.roots, game.and_then(|g| g.app.as_deref()), &dir).found;
        if now.engine == Engine::Unreal {
            at.extend(now.path.parent().map(Path::to_path_buf));
        }
        let key = prefs::of_game(&dir);
        at.extend(key.as_deref().map(|k| unity_folders(&self.roots, k)).unwrap_or_default());
        let mut files: Vec<PathBuf> = at.into_iter().flat_map(|p| if p.is_dir() { inside(&p) } else { vec![p] }).collect();
        files.sort();
        files.dedup();
        files.retain(|f| *f != now.path && f.file_name().zip(settings_text(f)).is_some_and(|(n, t)| plaincfg::useful(&n.to_string_lossy(), &t)));
        files.truncate(MAX_OTHERS);
        files.extend(key.filter(|k| now.key().is_none() && prefs::read(k).is_some()).map(PathBuf::from));
        let mut fresh = Vec::new();
        let mut out = vec![];
        for path in std::iter::once(now.path.clone()).chain(files) {
            let e = Extra { path, name: now.name.clone(), install: Some(dir.clone()) };
            let Some(id) = self.add(e.clone()) else { continue };
            let f = self.get(&id)?;
            let n = self.load(f).map_or(0, |(t, _)| f.engine.fields(&t).len());
            let file = if f.key().is_some() { None } else { f.path.file_name().map(|n| n.to_string_lossy().into_owned()) };
            if n > 0 && !out.iter().any(|o: &Other| o.id == id) {
                out.push(Other { id: id.clone(), file, n });
                fresh.push((id, e));
            }
        }
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut book = self.book()?;
        let before = book.extra.len();
        for (id, e) in fresh.into_iter().filter(|(id, _)| id != current) {
            book.extra.entry(id).or_insert(e);
        }
        if book.extra.len() > before {
            self.keep(&book)?;
        }
        Ok(out)
    }

    fn book_path(&self) -> PathBuf {
        self.root.join("archivos-juegos.json")
    }

    fn book(&self) -> Result<Book, &'static str> {
        match std::fs::read(self.book_path()) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "gf_backup"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Book::default()),
            Err(_) => Err("gf_backup"),
        }
    }

    fn keep(&self, b: &Book) -> Result<(), &'static str> {
        write_json_atomic(&self.book_path(), b).map_err(|_| "gf_backup")
    }

    fn get(&self, id: &str) -> Result<&Found, &'static str> {
        self.games.iter().find(|g| g.id == id).ok_or("gf_missing")
    }

    fn load(&self, f: &Found) -> Result<(String, bool), &'static str> {
        if let Some(k) = f.key() {
            return prefs::read(k).map(|t| (t, false)).ok_or("gf_missing");
        }
        let size = std::fs::metadata(&f.path).map_err(|_| "gf_missing")?.len();
        if size > MAX_FILE {
            return Err("gf_failed");
        }
        decode(&std::fs::read(&f.path).map_err(|_| "gf_missing")?).ok_or("gf_failed")
    }

    fn is_running(&self, f: &Found, book: &Book) -> bool {
        // Otro archivo del mismo juego se usa a la vez que este.
        let same = |id: &str| id == f.id || (f.install.is_some() && self.get(id).is_ok_and(|g| g.install == f.install));
        let linked: BTreeSet<&str> = book.links.iter().filter(|(_, id)| same(id)).map(|(exe, _)| exe.as_str()).collect();
        self.running.iter().any(|(exe, path)| linked.contains(exe.as_str()) || f.owns(exe, path.as_deref()))
    }

    /// Juego instalado en esa carpeta: no hace falta haberlo visto abierto.
    fn in_folder(&self, dir: &Path, exe: &str) -> Option<&Found> {
        let low = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
        let here = |f: &&Found| match &f.install {
            Some(i) => low(i) == low(dir),
            None => f.engine == Engine::Unreal && !f.project.is_empty() && dir.join(&f.project).is_dir(),
        };
        let found: Vec<&Found> = self.games.iter().filter(here).collect();
        found.iter().find(|f| f.owns(exe, None)).or(found.first()).copied()
    }

    /// Juego de ese programa; lo recuerda para cuando esté cerrado. `dir`: su carpeta, si se eligió de la biblioteca.
    fn find(&self, exe: &str, dir: Option<&Path>) -> Option<String> {
        let exe = game_name(exe)?;
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut book = self.book().ok()?;
        let chosen = dir.and_then(|d| self.in_folder(d, &exe)).map(|f| f.id.clone());
        if let Some(id) = book.links.get(&exe).filter(|id| self.get(id).is_ok() && chosen.as_ref().is_none_or(|c| c == *id)) {
            return Some(id.clone());
        }
        let path = self.running.iter().find(|(n, _)| *n == exe).and_then(|(_, p)| p.as_deref());
        let id = chosen.or_else(|| self.games.iter().find(|g| g.owns(&exe, path)).map(|g| g.id.clone()))?;
        book.links.insert(exe, id.clone());
        let _ = self.keep(&book);
        Some(id)
    }

    fn state(&self, id: &str) -> Result<State, &'static str> {
        let f = self.get(id)?;
        let fields = f.engine.fields(&self.load(f)?.0);
        let book = self.book()?;
        let saved = modern(&fields, book.changes.get(id).cloned().unwrap_or_default());
        let now = |k: &str| fields.iter().find(|x| x.key == k).map(|x| x.value.as_str());
        Ok(State {
            changed: saved.iter().filter(|(k, s)| now(k) == Some(&s.after)).map(|(k, _)| k.clone()).collect(),
            lost: saved.iter().filter(|(k, s)| now(k) != Some(&s.after)).map(|(k, _)| k.clone()).collect(),
            id: f.id.clone(),
            name: f.name.clone(),
            engine: f.engine,
            locked: protected(f),
            read_only: std::fs::metadata(&f.path).is_ok_and(|m| m.permissions().readonly()),
            running: self.is_running(f, &book),
            fields,
            vram_gb: None,
        })
    }

    fn writable(&self, f: &Found, book: &Book) -> Result<(), &'static str> {
        if self.is_running(f, book) {
            return Err("gf_running");
        }
        if protected(f) {
            return Err("gf_locked");
        }
        if f.key().is_some() {
            return Ok(());
        }
        if std::fs::metadata(&f.path).map_err(|_| "gf_missing")?.permissions().readonly() {
            return Err("gf_readonly");
        }
        Ok(())
    }

    fn write(&self, f: &Found, text: &str, utf16: bool) -> Result<(), &'static str> {
        match f.key() {
            Some(k) => prefs::write(k, text).ok_or("gf_failed")?,
            None => write_atomic(&f.path, &encode(text, utf16)).map_err(|_| "gf_failed")?,
        }
        if self.load(f)?.0 == text { Ok(()) } else { Err("gf_failed") }
    }

    /// Número de ajustes cambiados.
    fn set(&self, id: &str, want: &Setup) -> Result<usize, &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = self.get(id)?;
        let old = self.book()?;
        self.writable(f, &old)?;
        let (text, utf16) = self.load(f)?;
        let new = f.engine.edit(&text, want)?;
        let fields = f.engine.fields(&text);
        let changed: Vec<&Field> = fields.iter().filter(|x| want.get(&*x.key).is_some_and(|v| *v != x.value)).collect();
        if changed.is_empty() {
            return Ok(0);
        }
        let mut book = old.clone();
        let saved = book.changes.entry(id.to_string()).or_default();
        *saved = modern(&fields, std::mem::take(saved));
        if saved.is_empty() {
            let ext = if f.key().is_some() { "txt".into() } else { f.path.extension().unwrap_or_default().to_string_lossy().into_owned() };
            let copy = self.root.join("archivos").join(id).join(format!("original.{ext}"));
            std::fs::create_dir_all(copy.parent().ok_or("gf_backup")?).map_err(|_| "gf_backup")?;
            write_atomic(&copy, &encode(&text, utf16)).map_err(|_| "gf_backup")?;
        }
        for x in &changed {
            let after = want[&*x.key].clone();
            // Si lo de ahora no es lo que puso la app, eso es lo que hay que recordar.
            let before = saved.get(&*x.key).filter(|s| s.after == x.value).map_or_else(|| x.value.clone(), |s| s.before.clone());
            saved.insert(x.key.to_string(), Saved { before, after });
        }
        self.keep(&book)?;
        self.write(f, &new, utf16).inspect_err(|_| {
            if self.load(f).is_ok_and(|(now, _)| now == text) {
                let _ = self.keep(&old);
            }
        })?;
        Ok(changed.len())
    }

    /// Número de ajustes que se dejaron porque cambiaron fuera de la app. Con `key`, solo ese.
    fn restore(&self, id: &str, key: Option<&str>) -> Result<usize, &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = self.get(id)?;
        let mut book = self.book()?;
        self.writable(f, &book)?;
        let (text, utf16) = self.load(f)?;
        let now = f.engine.fields(&text);
        let saved = modern(&now, book.changes.remove(id).ok_or("nothing_to_undo")?);
        let (these, rest): (BTreeMap<_, _>, BTreeMap<_, _>) = saved.into_iter().partition(|(k, _)| key.is_none_or(|x| x == k));
        if these.is_empty() {
            return Err("nothing_to_undo");
        }
        if !rest.is_empty() {
            book.changes.insert(id.to_string(), rest);
        }
        let back: Setup = these.iter().filter(|(k, s)| now.iter().any(|x| x.key == k.as_str() && x.value == s.after)).map(|(k, s)| (k.clone(), s.before.clone())).collect();
        if !back.is_empty() {
            // Lo que había puede salirse de lo que ofrece la app y hay que devolverlo igual.
            self.write(f, &f.engine.replace(&text, &back)?, utf16)?;
        }
        self.keep(&book)?;
        Ok(these.len() - back.len())
    }
}

#[derive(Serialize, Debug)]
pub struct State {
    id: String,
    name: String,
    engine: Engine,
    fields: Vec<Field>,
    /// Los que puso la app y siguen así.
    changed: Vec<String>,
    /// Los que puso la app y el juego u otra persona volvió a cambiar.
    lost: Vec<String>,
    /// Lleva antitrampas: solo se mira.
    locked: bool,
    read_only: bool,
    running: bool,
    vram_gb: Option<f64>,
}

/// Un archivo con ajustes del juego; sin nombre, el Registro de Windows.
#[derive(Serialize, Debug)]
pub struct Other {
    id: String,
    file: Option<String>,
    /// Ajustes que trae.
    n: usize,
}

#[derive(Serialize)]
pub struct List {
    /// Todos los que se pueden cambiar, con el principal delante.
    files: Vec<Other>,
    /// El del programa elegido arriba.
    current: Option<String>,
    /// Lo señaló el usuario.
    by_hand: bool,
    /// Sin archivo todavía, pero es de Unreal: lo creará al abrirse.
    unopened: bool,
    /// Guarda sus ajustes en el Registro de Windows, que la app no toca.
    registry: bool,
    /// Se sabe en qué carpeta guarda sus ajustes y existe.
    folder: bool,
    /// Tiene página en PCGamingWiki.
    guide: bool,
}

async fn job<T: Send + 'static>(app: &AppHandle, f: impl FnOnce(Files) -> Result<T, &'static str> + Send + 'static) -> Result<T, String> {
    let root = app.state::<SessionState>().store.root().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || f(Files::real(root)?)).await.map_err(|_| "gf_failed")?.map_err(String::from)
}

fn chosen(game: Option<String>) -> Option<Chosen> {
    game.and_then(|g| crate::library::chosen(&g))
}

#[tauri::command]
pub async fn gamefiles_list(exe: Option<String>, game: Option<String>, app: AppHandle) -> Result<List, String> {
    job(&app, move |mut x| {
        let game = chosen(game);
        let current = exe.as_deref().and_then(|e| x.current(e, game.as_ref()));
        let known = game.as_ref().map(|g| places(&x.roots, g.app.as_deref(), &g.dir)).unwrap_or_default();
        let hand = exe.as_deref().and_then(game_name).and_then(|e| x.book().ok()?.by_hand.get(hand_key(&e, game.as_ref())).cloned());
        let files = current.as_deref().map(|id| x.others(id, game.as_ref())).transpose()?.unwrap_or_default();
        let closed = || game.as_ref().is_some_and(|g| is_unreal(&g.dir) || prefs::of_game(&g.dir).is_some());
        Ok(List {
            files,
            by_hand: current.is_some() && hand == current,
            unopened: current.is_none() && closed(),
            registry: known.registry,
            folder: current.is_some() || !known.found.is_empty(),
            guide: game.is_some_and(|g| g.app.is_some()),
            current,
        })
    })
    .await
}

/// Qué se señala en el explorador.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Ask {
    Settings,
    Mod,
    Picture,
    Program,
    Folder,
}

/// Explorador de Windows para señalar el archivo. `None` si se cancela.
pub(crate) fn ask_file(owner: isize, start: Option<PathBuf>, what: Ask) -> Option<PathBuf> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    // La ventana necesita un hilo propio con COM en modo apartamento.
    std::thread::spawn(move || {
        // SAFETY: COM se inicia y se cierra en este hilo, y todo lo que usa vive dentro de `show`.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
            let show = || -> windows::core::Result<PathBuf> {
                let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
                let kinds = [
                    if what == Ask::Mod { COMDLG_FILTERSPEC { pszName: w!("ZIP, 7Z, RAR, PAK, JAR"), pszSpec: w!("*.zip;*.7z;*.rar;*.jar;*.mcpack;*.mcaddon;*.pak;*.dll;*.asi;*.archive;*.esp") } } else if what == Ask::Program { COMDLG_FILTERSPEC { pszName: w!("EXE"), pszSpec: w!("*.exe") } } else if what == Ask::Picture { COMDLG_FILTERSPEC { pszName: w!("JPG, PNG, WEBP"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.webp;*.gif") } } else { COMDLG_FILTERSPEC { pszName: w!("INI, CFG, XML, JSON, TXT"), pszSpec: w!("*.ini;*.cfg;*.xml;*.json;*.txt;*.conf;*.config;*.mxml;*.ron;*.settings;*.toml") } },
                    COMDLG_FILTERSPEC { pszName: w!("*.*"), pszSpec: w!("*.*") },
                ];
                if what == Ask::Folder {
                    d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS)?;
                } else {
                    d.SetFileTypes(&kinds)?;
                    d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
                }
                if let Some(item) = start.and_then(|p| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_os_str()), None).ok()) {
                    d.SetFolder(&item)?;
                }
                d.Show(Some(HWND(owner as *mut _)))?;
                let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = name.to_string().map(PathBuf::from);
                CoTaskMemFree(Some(name.0 as *const _));
                Ok(path?)
            };
            let picked = show().ok();
            CoUninitialize();
            picked
        }
    })
    .join()
    .ok()?
}

/// Carpetas de Windows, de los programas de streaming y de esta app: ahí no hay ajustes de juegos.
pub(crate) fn off_limits(path: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase().replace('/', "\\");
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    p.starts_with(&format!("{windows}\\")) || p.starts_with("\\\\") || ["\\obs-studio\\", "\\streamer tuner tool\\", "\\vr-stream-tuner\\"].iter().any(|x| p.contains(x))
}

/// Carpeta donde empezar a mirar: la de sus ajustes o, si no se sabe, la del juego.
fn start_folder(x: &Files, current: Option<&str>, game: Option<&Chosen>) -> Option<PathBuf> {
    let folder = |p: PathBuf| if p.is_dir() { Some(p) } else { p.parent().map(Path::to_path_buf) };
    let here = current.and_then(|id| x.get(id).ok()).filter(|f| f.key().is_none()).map(|f| f.path.clone());
    let known = || game.and_then(|g| places(&x.roots, g.app.as_deref(), &g.dir).found.into_iter().next());
    here.or_else(known).and_then(folder)
}

/// El usuario señala el archivo en el explorador. `false` si lo cierra sin elegir.
#[tauri::command]
pub async fn gamefiles_pick(exe: String, game: Option<String>, window: tauri::WebviewWindow, app: AppHandle) -> Result<bool, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    job(&app, move |mut x| {
        let exe = game_name(&exe).ok_or("invalid_value")?;
        let game = chosen(game);
        let now = x.current(&exe, game.as_ref());
        let start = start_folder(&x, now.as_deref(), game.as_ref()).or_else(|| game.as_ref().map(|g| g.dir.clone()));
        let Some(path) = ask_file(owner, start, Ask::Settings) else { return Ok(false) };
        if off_limits(&path) {
            return Err("gf_off_limits");
        }
        let name = game.as_ref().map_or_else(|| exe.trim_end_matches(".exe").to_string(), |g| g.name.clone());
        x.learn(Extra { path, name, install: game.as_ref().map(|g| g.dir.clone()) }, &exe, Some(hand_key(&exe, game.as_ref())))?;
        Ok(true)
    })
    .await
}

/// Olvida el archivo señalado a mano y vuelve a buscarlo sola.
#[tauri::command]
pub async fn gamefiles_forget(exe: String, game: Option<String>, app: AppHandle) -> Result<(), String> {
    job(&app, move |x| {
        let exe = game_name(&exe).ok_or("invalid_value")?;
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut book = x.book()?;
        book.by_hand.remove(hand_key(&exe, chosen(game).as_ref()));
        book.links.remove(&exe);
        x.keep(&book)
    })
    .await
}

/// Abre la carpeta de los ajustes en el explorador.
#[tauri::command]
pub async fn gamefiles_folder(exe: String, game: Option<String>, app: AppHandle) -> Result<(), String> {
    job(&app, move |mut x| {
        let game = chosen(game);
        let now = x.current(&exe, game.as_ref());
        let dir = start_folder(&x, now.as_deref(), game.as_ref()).filter(|d| d.is_dir()).ok_or("gf_missing")?;
        std::process::Command::new("explorer.exe").arg(dir).spawn().map(|_| ()).map_err(|_| "gf_failed")
    })
    .await
}

/// Página del juego en PCGamingWiki, que explica sus ajustes.
#[tauri::command]
pub async fn gamefiles_guide(game: String) -> Result<(), String> {
    let id = crate::library::chosen(&game).and_then(|g| g.app).filter(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit())).ok_or("not_allowed")?;
    let url = format!("https://www.pcgamingwiki.com/api/appid.php?appid={id}");
    let open = tauri::async_runtime::spawn_blocking(move || crate::commands::shell_open(&url)).await;
    if open.unwrap_or(false) { Ok(()) } else { Err("failed".into()) }
}

#[tauri::command]
pub async fn gamefiles_state(id: String, app: AppHandle) -> Result<State, String> {
    job(&app, move |x| {
        let vram_gb = nvml_wrapper::Nvml::init().ok().and_then(|n| Some(n.device_by_index(0).ok()?.memory_info().ok()?.total as f64 / 1024f64.powi(3))).or_else(|| crate::sources::gpu::main_adapter().map(|a| a.total_mb() / 1024.0));
        Ok(State { vram_gb, ..x.state(&id)? })
    })
    .await
}

#[tauri::command]
pub async fn gamefiles_set(id: String, setup: Setup, app: AppHandle, state: tauri::State<'_, SessionState>, sampler: tauri::State<'_, crate::sampler::Sampler>) -> Result<usize, String> {
    if state.busy() {
        return Err("session_running".into());
    }
    let live = sampler.subscribe();
    job(&app, move |x| crate::nvidia::quiet(&live).and_then(|()| x.set(&id, &setup))).await
}

#[tauri::command]
pub async fn gamefiles_restore(id: String, key: Option<String>, app: AppHandle, state: tauri::State<'_, SessionState>, sampler: tauri::State<'_, crate::sampler::Sampler>) -> Result<usize, String> {
    if state.busy() {
        return Err("session_running".into());
    }
    let live = sampler.subscribe();
    job(&app, move |x| crate::nvidia::quiet(&live).and_then(|()| x.restore(&id, key.as_deref()))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = ";METADATA=(Diff=true)\r\n[ScalabilityGroups]\r\nsg.ResolutionQuality=100.000000\r\nsg.ShadowQuality=3\r\nsg.TextureQuality=-1758521065\r\nsg.EffectsQuality=2\r\n\r\n[/Script/Engine.GameUserSettings]\r\nbUseVSync=False\r\nFrameRateLimit=60.000000\r\nName=Ñandú\r\n";
    const JSON: &str = r#"{
    "data": [
        {
            "group_name": "/graphics",
            "options": [
                {
                    "name": "TextureQuality",
                    "type": "string_list",
                    "value": "High",
                    "index": 2,
                    "values": [
                        "Low",
                        "Medium",
                        "High"
                    ]
                },
                {
                    "name": "DLSS",
                    "value": "Quality",
                    "index": 2
                },
                {
                    "name": "Anisotropy",
                    "value": 16,
                    "index": 1,
                    "values": [
                        1,
                        16
                    ]
                },
                {
                    "name": "RayTracing",
                    "value": true,
                    "default_value": false
                },
                {
                    "name": "MaximumFPS_OnOff",
                    "value": false
                },
                {
                    "name": "MaximumFPS_Value",
                    "value": 30
                }
            ]
        }
    ]
}"#;

    fn setup(p: &[(&str, &str)]) -> Setup {
        p.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn values(e: Engine, text: &str) -> Setup {
        e.fields(text).into_iter().map(|f| (f.key.to_string(), f.value)).collect()
    }

    #[test]
    fn unreal_reads_only_what_it_understands() {
        assert_eq!(values(Engine::Unreal, INI), setup(&[("scale", "100"), ("shadows", "3"), ("textures", "-1758521065"), ("effects", "2"), ("vsync", "off"), ("limit", "60")]));
        assert_eq!(values(Engine::Unreal, "bUseVSync=True\nbUseVSync=False\nsg.ResolutionQuality=0"), setup(&[("scale", "0")]), "repetido: no se toca");
        // Lo propio de cada juego sale con su nombre.
        let more = "[a]\nbUseVSync=True\nDLSSQuality=3\nbAmbientOcclusion=True\nFullscreenMode=1\nMusicVolume=1.000000\nLastUserConfirmedResolutionSizeX=1920\n";
        let want = setup(&[("vsync", "on"), ("raw:DLSSQuality", "3"), ("raw:bAmbientOcclusion", "on"), ("raw:FullscreenMode", "1"), ("raw:MusicVolume", "1.000000")]);
        assert_eq!(values(Engine::Unreal, more), want);
        let new = Engine::Unreal.edit(more, &setup(&[("raw:DLSSQuality", "1"), ("raw:bAmbientOcclusion", "off"), ("raw:FullscreenMode", "0"), ("raw:MusicVolume", "0.5"), ("vsync", "off")])).unwrap();
        let size = Engine::Unreal.edit("ResolutionSizeX=1920\nLastUserConfirmedResolutionSizeX=1920\n", &setup(&[("raw:ResolutionSizeX", "1280")]));
        assert_eq!(size.as_deref(), Ok("ResolutionSizeX=1280\nLastUserConfirmedResolutionSizeX=1280\n"), "las dos a la vez");
        assert_eq!(new, more.replace("DLSSQuality=3", "DLSSQuality=1").replace("True", "False").replace("Mode=1", "Mode=0").replace("1.000000", "0.5"));
    }

    #[test]
    fn unreal_changes_only_those_values() {
        let new = Engine::Unreal.edit(INI, &setup(&[("shadows", "1"), ("vsync", "on"), ("limit", "0"), ("effects", "2")])).unwrap();
        assert_eq!(new, INI.replace("ShadowQuality=3", "ShadowQuality=1").replace("VSync=False", "VSync=True").replace("60.000000", "0.000000"));
        for bad in [("shadows", "9"), ("shadows", "4"), ("textures", "4"), ("limit", "5"), ("scale", "20"), ("vsync", "1"), ("otro", "1"), ("limit", "60\nx=1")] {
            assert_eq!(Engine::Unreal.edit(INI, &setup(&[bad])), Err("invalid_value"), "{bad:?}");
        }
    }

    #[test]
    fn cyberpunk_uses_the_values_in_its_file() {
        assert_eq!(values(Engine::Cyberpunk, JSON), setup(&[("textures", "High"), ("aniso", "16"), ("rt", "on"), ("limit", "0")]));
        let new = Engine::Cyberpunk.edit(JSON, &setup(&[("textures", "Low"), ("aniso", "1"), ("rt", "off"), ("limit", "60")])).unwrap();
        let want = JSON
            .replacen("\"High\",\n                    \"index\": 2", "\"Low\",\n                    \"index\": 0", 1)
            .replace("\"value\": 16,\n                    \"index\": 1", "\"value\": 1,\n                    \"index\": 0")
            .replace("\"value\": true", "\"value\": false")
            .replace("\"MaximumFPS_OnOff\",\n                    \"value\": false", "\"MaximumFPS_OnOff\",\n                    \"value\": true")
            .replace("\"value\": 30", "\"value\": 60");
        assert_eq!(new, want);
        assert_eq!(Engine::Cyberpunk.edit(JSON, &setup(&[("textures", "Ultra")])), Err("invalid_value"));
    }

    #[test]
    fn encoding_survives() {
        for utf16 in [false, true] {
            assert_eq!(decode(&encode(INI, utf16)), Some((INI.to_string(), utf16)));
        }
        assert_eq!((decode(&[0xff, 0xfe, 1]), decode(b"a\0b"), decode(&[0xc3, 0x28])), (None, None, None));
    }

    #[test]
    fn the_list_is_well_formed() {
        for l in UNREAL_PATHS.lines() {
            let (id, p) = l.split_once('\t').unwrap();
            assert!(id.parse::<u32>().is_ok() && p.ends_with("/Saved/Config") && !p.contains(".."), "{l}");
        }
    }

    struct Pc {
        dir: tempfile::TempDir,
        library: Vec<SteamGame>,
    }

    impl Pc {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let game = |id: &str, name: &str, folder: &str| {
                let d = dir.path().join("steam").join(folder);
                std::fs::create_dir_all(&d).unwrap();
                SteamGame { played: None, app_id: id.into(), name: name.into(), install_dir: d }
            };
            let library = vec![game("2124490", "SILENT HILL 2", "SH2"), game("1", "Juego Dos", "dos"), game("1623730", "Palworld", "pal")];
            let pc = Self { dir, library };
            std::fs::create_dir_all(pc.at("steam/dos/Dos/Binaries/Win64")).unwrap();
            std::fs::create_dir_all(pc.at("steam/pal/EasyAntiCheat")).unwrap();
            for p in ["local/SilentHill2/Saved/Config/Windows", "docs/My Games/Dos/Saved/Config/WindowsNoEditor", "local/Pal/Saved/Config/Windows", "local/Suelto/Saved/Config/Windows"] {
                std::fs::create_dir_all(pc.at(p)).unwrap();
                std::fs::write(pc.at(p).join(SETTINGS_INI), INI).unwrap();
            }
            pc
        }

        fn at(&self, p: &str) -> PathBuf {
            self.dir.path().join(p)
        }

        fn files(&self, running: &[(&str, &str)]) -> Files {
            let roots = Roots { local: self.at("local"), roaming: self.at("roaming"), home: self.at("home"), documents: self.at("docs") };
            Files { root: self.at("app"), games: discover(&roots, &self.library), roots, running: running.iter().map(|(n, p)| (n.to_string(), Some(self.at(p)))).collect() }
        }
    }

    #[test]
    fn factory_values_are_not_the_ones_in_use() {
        let pc = Pc::new();
        let dir = pc.at("steam/SH2");
        let (factory, used) = (dir.join("local_config_default.ini"), dir.join("local_config.ini"));
        std::fs::write(&factory, "[AppRender]\nAppTextureQuality=0\n").unwrap();
        assert_eq!(in_use(factory.clone()), factory);
        std::fs::write(&used, "[AppRender]\nAppTextureQuality=6\n").unwrap();
        assert_eq!(in_use(factory.clone()), used);
        assert_eq!(in_use(used.clone()), used);
        // El que ya estaba señalado de antes también se corrige.
        let mut x = pc.files(&[]);
        let id = x.add(Extra { path: factory, name: "RE4".into(), install: None }).unwrap();
        assert_eq!(x.state(&id).unwrap().fields[0].value, "6");
    }

    #[test]
    fn only_harmless_settings_are_shared() {
        for (k, v) in [("raw:AppTextureQuality", "6"), ("vsync", "on"), ("raw:AppSafeAreaRatio", "100000"), ("raw:Gamma", "2.2000000000000"), ("raw:Video › Mode", "High")] {
            assert!(shareable(k, v), "{k}");
        }
        for (k, v) in [("raw:UserId", "3"), ("raw:PlayerName", "Ana"), ("raw:Path", "C:\\x"), ("raw:Host", "192.168.1.2"), ("raw:Key", "76561198000000000"), ("raw:a<b", "1"), ("raw:x", "")] {
            assert!(!shareable(k, v), "{k}");
        }
    }

    #[test]
    #[ignore = "lee el archivo de un juego de este PC"]
    fn live_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let real = PathBuf::from(std::env::var("APPDATA").unwrap()).join("VRStreamTuner").join("archivos-juegos.json");
        std::fs::copy(real, tmp.path().join("archivos-juegos.json")).unwrap();
        println!("{:#?}", snapshot(tmp.path().into(), &std::env::var("STT_EXE").unwrap(), None));
    }

    #[test]
    fn finds_games_and_remembers_their_program() {
        let pc = Pc::new();
        let x = pc.files(&[("shproto-win64-shipping.exe", "steam/SH2/SHProto/Binaries/Win64/shproto-win64-shipping.exe")]);
        let names: Vec<_> = x.games.iter().map(|g| (g.name.as_str(), g.install.is_some())).collect();
        assert_eq!(names, [("Juego Dos", true), ("Palworld", true), ("SILENT HILL 2", true), ("Suelto", false)]);
        assert_eq!(pc.files(&[]).find("SHProto-Win64-Shipping.exe", None), None);
        let id = x.find("SHProto-Win64-Shipping.exe", None).unwrap();
        assert_eq!(x.get(&id).unwrap().name, "SILENT HILL 2");
        let closed = pc.files(&[]);
        assert_eq!(closed.find("SHProto-Win64-Shipping.exe", None), Some(id));
        assert_eq!(closed.find("Suelto-Win64-Shipping.exe", None), Some(closed.games[3].id.clone()));
        assert_eq!(closed.find("otro.exe", None), None);
    }

    #[test]
    fn a_closed_game_is_found_by_its_folder() {
        let pc = Pc::new();
        let x = pc.files(&[]);
        let id = |n: &str| x.games.iter().find(|g| g.name == n).map(|g| g.id.clone());
        assert_eq!(x.find("raro.exe", Some(&pc.at("steam/SH2"))), id("SILENT HILL 2"));
        assert_eq!(x.find("raro.exe", None), id("SILENT HILL 2"));
        // Un enlace equivocado se corrige al elegir el juego de la biblioteca.
        assert_eq!(x.find("raro.exe", Some(&pc.at("steam/dos"))), id("Juego Dos"));
        // De otra tienda: la carpeta del proyecto está dentro.
        std::fs::create_dir_all(pc.at("epic/Suelto/Suelto/Content/Paks")).unwrap();
        assert_eq!(x.find("launcher.exe", Some(&pc.at("epic/Suelto"))), id("Suelto"));
        assert!(is_unreal(&pc.at("epic/Suelto")) && !is_unreal(&pc.at("steam/SH2")));
        assert_eq!(x.find("nada.exe", Some(&pc.at("otra"))), None);
    }

    /// Cuántos juegos de este PC encuentran sus ajustes sin haberse abierto con la app. Solo lee.
    /// Un juego que no es de Unreal, con un archivo sencillo en Documentos.
    #[test]
    fn finds_a_plain_file_by_the_known_list_or_by_hand() {
        let pc = Pc::new();
        let dir = pc.at("steam/NinjaStorm");
        std::fs::create_dir_all(&dir).unwrap();
        let save = pc.at("roaming/2Monkeys/CrossMoT/Settings.sav");
        std::fs::create_dir_all(save.parent().unwrap()).unwrap();
        std::fs::write(&save, "x").unwrap();
        let roots = &pc.files(&[]).roots;
        assert_eq!(places(roots, Some("497400"), &dir).found, [save]);
        assert!(places(roots, Some("497400000"), &dir).found.is_empty());

        let ini = pc.at("docs/Otro/graphics.ini");
        std::fs::create_dir_all(ini.parent().unwrap()).unwrap();
        std::fs::write(&ini, "VSync=1\r\nShadowQuality=2\r\nVolume=7\r\n").unwrap();
        std::fs::write(ini.with_file_name("KidEditor.ini"), "VSync=1\r\n").unwrap();
        std::fs::write(ini.with_file_name("nada.ini"), "Path=7\r\n").unwrap();
        assert_eq!(best_plain(&[ini.parent().unwrap().to_path_buf()]), Some(ini.clone()));

        let game = Chosen { id: "g1".into(), app: None, dir: dir.clone(), name: "Ninja".into() };
        let other = Chosen { id: "g2".into(), app: None, dir: pc.at("steam/Otro"), name: "Otro".into() };
        let mut x = pc.files(&[]);
        assert_eq!(x.current("game.exe", Some(&game)), None);
        let extra = |p: &Path| Extra { path: p.into(), name: "Ninja".into(), install: Some(dir.clone()) };
        assert_eq!(x.learn(extra(&ini.with_file_name("nada.ini")), "game.exe", Some("g1")), Err("gf_no_fields"));
        let id = x.learn(extra(&ini), "game.exe", Some("g1")).unwrap();
        assert_eq!(x.current("game.exe", Some(&game)), Some(id.clone()));
        // Otro juego con el mismo nombre de programa no hereda el archivo.
        assert_eq!(x.current("game.exe", Some(&other)), None);

        let keys: Vec<String> = x.state(&id).unwrap().fields.iter().map(|f| f.key.to_string()).collect();
        assert_eq!(keys, ["vsync", "raw:ShadowQuality", "raw:Volume"]);
        assert_eq!(x.set(&id, &setup(&[("raw:ShadowQuality", "alto")])), Err("invalid_value"));
        assert_eq!(x.set(&id, &setup(&[("vsync", "off"), ("raw:ShadowQuality", "1")])), Ok(2));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "VSync=0\r\nShadowQuality=1\r\nVolume=7\r\n");
        assert_eq!(x.restore(&id, None), Ok(0));
        // Un cambio guardado por una versión anterior, con las palabras del archivo.
        std::fs::write(&ini, "VSync=1\r\nUseBloom=False\r\nmax_fps=2\r\n").unwrap();
        let was = |before: &str, after: &str| Saved { before: before.into(), after: after.into() };
        let mut book = x.book().unwrap();
        book.changes.insert(id.clone(), [("raw:UseBloom".to_string(), was("True", "False")), ("raw:max_fps".into(), was("1", "2"))].into());
        x.keep(&book).unwrap();
        assert_eq!((x.state(&id).unwrap().changed, x.restore(&id, None)), (vec!["limit".to_string(), "raw:UseBloom".into()], Ok(0)));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "VSync=1\r\nUseBloom=True\r\nmax_fps=1\r\n");
        std::fs::write(&ini, "VSync=1\r\nShadowQuality=2\r\nVolume=7\r\n").unwrap();
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "VSync=1\r\nShadowQuality=2\r\nVolume=7\r\n");
    }

    #[test]
    fn some_folders_are_off_limits() {
        assert!(off_limits(Path::new(r"C:\Windows\win.ini")) && off_limits(Path::new(r"C:\Users\a\AppData\Roaming\obs-studio\global.ini")) && off_limits(Path::new(r"\\otro-pc\x\a.ini")));
        assert!(!off_limits(Path::new(r"D:\Juegos\a\config.ini")));
    }

    /// Abre el explorador un momento y lo cierra solo: `cargo test live_dialog -- --ignored`.
    #[test]
    #[ignore]
    fn live_dialog() {
        use windows::core::{w, PCWSTR};
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
        let asked = std::thread::spawn(|| ask_file(0, Some(std::env::temp_dir()), Ask::Settings));
        let mut seen = false;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let mut at = None;
            // SAFETY: solo se cierra una ventana de este mismo proceso.
            while let Ok(w) = unsafe { FindWindowExW(None, at, w!("#32770"), PCWSTR::null()) } {
                let mut pid = 0;
                unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
                if pid == std::process::id() {
                    seen = true;
                    unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
                }
                at = Some(w);
            }
            if asked.is_finished() {
                break;
            }
        }
        assert!(seen && asked.join().unwrap().is_none());
    }

    /// Solo lee los archivos de este PC: `cargo test live_plain -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_plain() {
        let roots = Roots::real().unwrap();
        for g in steam::installed_games(&steam::steam_root().unwrap()) {
            let p = places(&roots, Some(&g.app_id), &g.install_dir);
            if is_unreal(&g.install_dir) {
                continue;
            }
            match best_plain(&p.found) {
                Some(f) => {
                    let e = plaincfg::entries(&settings_text(&f).unwrap());
                    let known: Vec<_> = e.iter().filter(|e| !e.key.starts_with("raw:")).map(|e| e.key.as_str()).collect();
                    println!("SI {} | {} | {known:?} +{}", g.name, f.file_name().unwrap().to_string_lossy(), e.len() - known.len());
                }
                None if !p.found.is_empty() => println!("CARPETA {}", g.name),
                None if p.registry => println!("REGISTRO {}", g.name),
                None => {}
            }
        }
    }

    /// Otro valor de los que se ofrecen, para cada ajuste que los tenga.
    fn another(fields: &[Field]) -> Setup {
        fields.iter().filter_map(|f| Some((f.key.to_string(), f.options.iter().chain(&f.suggest).find(|o| **o != f.value)?.clone()))).collect()
    }

    /// Solo lee: qué opciones trae cada archivo de este PC y cuáles se enseñan.
    #[test]
    #[ignore]
    fn live_names() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots::real().unwrap();
        let mut all: Vec<(String, Engine, PathBuf)> = Files::real(dir.path().to_path_buf()).unwrap().games.into_iter().map(|g| (g.name, g.engine, g.path)).collect();
        for g in steam::installed_games(&steam::steam_root().unwrap()).into_iter().filter(|g| !is_unreal(&g.install_dir)) {
            if let Some(f) = best_plain(&places(&roots, Some(&g.app_id), &g.install_dir).found) {
                all.push((g.name, Engine::Plain, f));
            }
        }
        for (name, engine, path) in all {
            let Some((text, _)) = std::fs::read(&path).ok().and_then(|b| decode(&b)) else { continue };
            let shown = engine.fields(&text);
            println!("## {name} | {engine:?} | {} | {}", path.file_name().unwrap().to_string_lossy(), shown.len());
            // Ida y vuelta en memoria: cambia una línea por ajuste y todo vuelve igual.
            let want = another(&shown);
            let new = engine.edit(&text, &want).unwrap();
            let old: Setup = shown.iter().map(|f| (f.key.to_string(), f.value.clone())).collect();
            let same = |t: &str| t.lines().filter(|l| !l.starts_with("LastConfirmedF") && !l.starts_with("LastUserC")).collect::<Vec<_>>().join("\n");
            assert!(same(&engine.replace(&new, &old).unwrap()) == same(&text), "{name}");
            let (new, text) = (same(&new), same(&text));
            let lines = new.lines().zip(text.lines()).filter(|(a, b)| a != b).count();
            assert!(engine == Engine::Cyberpunk || lines == want.len(), "{name}: {lines} {}", want.len());
            for f in shown {
                println!("{}\t{}\t{}\t{}\t{}-{}", f.key, f.value, f.options.join("|"), f.suggest.join("|"), f.min, f.max);
            }
        }
    }

    #[test]
    #[ignore]
    fn live_found_by_folder() {
        let dir = tempfile::tempdir().unwrap();
        let x = Files::real(dir.path().to_path_buf()).unwrap();
        for g in steam::installed_games(&steam::steam_root().unwrap()) {
            match x.in_folder(&g.install_dir, "x.exe") {
                Some(f) => println!("SI {} [{}] ajustes={}", g.name, f.project, x.state(&f.id).map_or(0, |s| s.fields.len())),
                None if is_unreal(&g.install_dir) => println!("SIN ABRIR {}", g.name),
                None => {}
            }
        }
    }

    /// Solo lee: qué archivos se ofrecen de cada juego de este PC, y ensaya en memoria los del Registro.
    #[test]
    #[ignore]
    fn live_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut x = Files::real(dir.path().to_path_buf()).unwrap();
        for g in steam::installed_games(&steam::steam_root().unwrap()) {
            let game = Chosen { id: g.app_id.clone(), app: Some(g.app_id.clone()), name: g.name.clone(), dir: g.install_dir.clone() };
            let Some(id) = x.current("x.exe", Some(&game)) else {
                if prefs::of_game(&g.install_dir).is_some() {
                    println!("SIN ABRIR (Unity) {}", g.name);
                }
                continue;
            };
            x.keep(&Book { links: Default::default(), ..x.book().unwrap() }).unwrap();
            let all = x.others(&id, Some(&game)).unwrap();
            println!("## {} {:?}", g.name, all.iter().map(|o| format!("{}:{}", o.file.as_deref().unwrap_or("REGISTRO"), o.n)).collect::<Vec<_>>());
            for o in &all {
                let f = x.get(&o.id).unwrap();
                let text = x.load(f).unwrap().0;
                let fields = f.engine.fields(&text);
                let want = another(&fields);
                let new = f.engine.edit(&text, &want).unwrap();
                let old: Setup = fields.iter().map(|f| (f.key.to_string(), f.value.clone())).collect();
                let same = |t: &str| t.lines().filter(|l| !l.starts_with("LastConfirmedF") && !l.starts_with("LastUserC")).collect::<Vec<_>>().join("\n");
                assert!(same(&f.engine.replace(&new, &old).unwrap()) == same(&text), "{}", g.name);
                if o.file.is_none() {
                    for f in fields {
                        println!("   {} = {} [{}{}]", f.key, f.value, f.options.join("|"), f.suggest.join("|"));
                    }
                }
            }
        }
    }

    #[test]
    fn changes_and_goes_back() {
        let pc = Pc::new();
        let x = pc.files(&[]);
        let (dos, pal) = (x.games[0].id.clone(), x.games[1].id.clone());
        let ini = x.games[0].path.clone();
        assert_eq!(x.set(&dos, &setup(&[("shadows", "1"), ("effects", "1"), ("limit", "60")])), Ok(2));
        assert_eq!(x.set(&dos, &setup(&[("shadows", "0")])), Ok(1));
        let s = x.state(&dos).unwrap();
        assert_eq!((s.changed, s.lost.len()), (vec!["effects".to_string(), "shadows".to_string()], 0));
        assert_eq!(std::fs::read_to_string(pc.at("app/archivos").join(&dos).join("original.ini")).unwrap(), INI);
        assert_eq!(x.restore(&dos, Some("effects")), Ok(0));
        assert_eq!(x.restore(&dos, None), Ok(0));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), INI);
        assert_eq!(x.restore(&dos, None), Err("nothing_to_undo"));

        // Un valor que la app no ofrece también se devuelve.
        std::fs::write(&ini, INI.replace("ShadowQuality=3", "ShadowQuality=4").replace("60.0", "12.0")).unwrap();
        assert_eq!(x.set(&dos, &setup(&[("shadows", "1"), ("limit", "30")])), Ok(2));
        assert_eq!(x.restore(&dos, None), Ok(0));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), INI.replace("ShadowQuality=3", "ShadowQuality=4").replace("60.0", "12.0"));
        std::fs::write(&ini, INI).unwrap();

        // El juego vuelve a poner lo suyo en uno de los dos.
        x.set(&dos, &setup(&[("shadows", "1"), ("effects", "1")])).unwrap();
        std::fs::write(&ini, std::fs::read_to_string(&ini).unwrap().replace("ShadowQuality=1", "ShadowQuality=2")).unwrap();
        assert_eq!(x.state(&dos).unwrap().lost, ["shadows"]);
        assert_eq!(x.restore(&dos, None), Ok(1));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), INI.replace("ShadowQuality=3", "ShadowQuality=2"));

        // En marcha, con antitrampas o protegido por el usuario no se toca.
        let want = setup(&[("shadows", "0")]);
        assert_eq!(pc.files(&[("dos.exe", "steam/dos/Dos/Binaries/Win64/dos.exe")]).set(&dos, &want), Err("gf_running"));
        assert_eq!((x.set(&pal, &want), x.state(&pal).unwrap().locked), (Err("gf_locked"), true));
        let mut p = std::fs::metadata(&ini).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&ini, p.clone()).unwrap();
        assert_eq!(x.set(&dos, &want), Err("gf_readonly"));
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&ini, p).unwrap();
        assert_eq!(x.set("nada", &want), Err("gf_missing"));
    }

    /// Cambia y deshace de verdad, pero sobre copias de los archivos de este PC.
    #[test]
    #[ignore]
    fn live_on_copies() {
        let dir = tempfile::tempdir().unwrap();
        let mut x = Files::real(dir.path().join("app")).unwrap();
        for g in &mut x.games {
            let copy = dir.path().join(format!("{}.copia", g.id));
            std::fs::copy(&g.path, &copy).unwrap();
            g.path = copy;
        }
        x.running.clear();
        for g in x.games.clone() {
            let original = std::fs::read(&g.path).unwrap();
            let fields = x.state(&g.id).unwrap().fields;
            let want: Setup = another(&fields);
            let done = x.set(&g.id, &want);
            assert_eq!(done, if protected(&g) { Err("gf_locked") } else { Ok(want.len()) }, "{}", g.name);
            if done.is_ok() {
                assert_ne!(std::fs::read(&g.path).unwrap(), original);
                assert_eq!(x.restore(&g.id, None), Ok(0));
            }
            assert_eq!(std::fs::read(&g.path).unwrap(), original, "{}", g.name);
            println!("copia: {} {done:?}", g.name);
        }
    }

    /// Los juegos de este PC: lee los archivos reales y ensaya los cambios solo en memoria.
    #[test]
    #[ignore]
    fn live_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let x = Files::real(dir.path().to_path_buf()).unwrap();
        for g in &x.games {
            let Ok((text, utf16)) = x.load(g) else {
                println!("{}: no se puede leer", g.name);
                continue;
            };
            let fields = g.engine.fields(&text);
            let want: Setup = fields.iter().map(|f| (f.key.to_string(), f.options.iter().find(|o| **o != f.value).cloned().unwrap_or("60".into()))).collect();
            let new = g.engine.edit(&text, &want).unwrap();
            let old: Setup = fields.iter().map(|f| (f.key.to_string(), f.value.clone())).collect();
            let back = g.engine.replace(&new, &old);
            let odd = back.as_ref().map_or(0, |b| b.lines().zip(text.lines()).filter(|(a, b)| a != b).count());
            println!("{} [{}] {:?} utf16={utf16} antitrampas={} steam={} ajustes={} vuelve={:?} lineas_distintas={odd}", g.name, g.project, g.engine, protected(g), g.install.is_some(), fields.len(), back.map(|b| b == text));
        }
    }
}
