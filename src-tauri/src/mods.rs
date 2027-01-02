//! Mods de imagen por juego: OptiScaler, DLSS Enabler y RenoDX (con ReShade).
//! Se bajan de su página oficial solo cuando el usuario lo pide, se comprueban y se ponen junto al
//! programa del juego. Lo que había se guarda antes, y «Quitar» lo deja como estaba.

use crate::store::write_json_atomic;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

pub(crate) type Res<T> = Result<T, &'static str>;
type Values = BTreeMap<String, String>;

const ANTICHEAT: &str = include_str!("../data/anticheat.tsv");
const RENODX: &str = include_str!("../data/renodx.tsv");
const AUTO: &str = "auto";

// ---------- Mods ----------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Mod {
    Optiscaler,
    Enabler,
    Renodx,
}

const ALL: [Mod; 3] = [Mod::Optiscaler, Mod::Enabler, Mod::Renodx];
const RESHADE_SIDE: &str = "ReShade64.dll";
/// ReShade no publica huellas: se fija la versión y la suya, comprobada al preparar esta app.
const RESHADE: (&str, &str, &str, u64) =
    ("6.9.1", "https://reshade.me/downloads/ReShade_Setup_6.9.1_Addon.exe", "bbc176d567b1c4f68b91f1362fb24f3f607104a494f431d99427c2d819551f5a", 4_426_008);

impl Mod {
    /// Nombres con los que el juego lo carga, el recomendado primero.
    fn names(self) -> &'static [&'static str] {
        match self {
            Mod::Optiscaler => &["dxgi.dll", "winmm.dll", "version.dll", "dbghelp.dll", "d3d12.dll", "wininet.dll", "winhttp.dll"],
            Mod::Renodx => &["dxgi.dll", "d3d11.dll", "d3d12.dll", "d3d9.dll"],
            Mod::Enabler => &[],
        }
    }

    fn config(self) -> &'static str {
        match self {
            Mod::Optiscaler => "OptiScaler.ini",
            Mod::Enabler => "nvngx.ini",
            Mod::Renodx => "ReShade.ini",
        }
    }

    /// Lo que el propio mod crea al usarse.
    fn leftovers(self) -> &'static [&'static str] {
        match self {
            Mod::Optiscaler => &["OptiScaler.log", "fakenvapi.log", "dlssg_to_fsr3.log"],
            Mod::Enabler => &["dlss-enabler.log", "fakenvapi.log", "dlssg_to_fsr3.log", "OptiScaler.log"],
            Mod::Renodx => &["ReShade.log", "ReShade.log1", "ReShade.log2", "ReShade.log3", "ReShade.log4", "ReShadePreset.ini"],
        }
    }

    fn page(self) -> &'static str {
        match self {
            Mod::Optiscaler => "https://github.com/optiscaler/OptiScaler/wiki",
            Mod::Enabler => "https://github.com/artur-graniszewski/DLSS-Enabler",
            Mod::Renodx => "https://github.com/clshortfuse/renodx/wiki/Mods",
        }
    }
}

// ---------- Ajustes ----------

type Keys = &'static [(&'static str, &'static str, &'static str)];

enum Kind {
    Choice(&'static [(&'static str, Keys)]),
    Number { section: &'static str, key: &'static str, min: u32, max: u32 },
}

const UPSCALER: Kind = Kind::Choice(&[
    (AUTO, &[("Upscalers", "Dx12Upscaler", AUTO), ("Upscalers", "Dx11Upscaler", AUTO), ("Upscalers", "VulkanUpscaler", AUTO)]),
    ("dlss", &[("Upscalers", "Dx12Upscaler", "dlss"), ("Upscalers", "Dx11Upscaler", "dlss"), ("Upscalers", "VulkanUpscaler", "dlss")]),
    ("fsr31", &[("Upscalers", "Dx12Upscaler", "fsr31"), ("Upscalers", "Dx11Upscaler", "fsr31"), ("Upscalers", "VulkanUpscaler", "fsr31")]),
    ("xess", &[("Upscalers", "Dx12Upscaler", "xess"), ("Upscalers", "Dx11Upscaler", "xess_12"), ("Upscalers", "VulkanUpscaler", "xess")]),
]);

/// Generación de fotogramas: de dónde toma los datos y quién los crea.
const FRAMES: Kind = Kind::Choice(&[
    (AUTO, &[("FrameGen", "Enabled", AUTO), ("FrameGen", "FGInput", AUTO), ("FrameGen", "FGOutput", AUTO), ("OptiFG", "HUDFix", AUTO)]),
    ("dlssg_fsr", &[("FrameGen", "Enabled", AUTO), ("FrameGen", "FGInput", "nukems"), ("FrameGen", "FGOutput", "nukems"), ("OptiFG", "HUDFix", AUTO)]),
    ("dlssg_xess", &[("FrameGen", "Enabled", "true"), ("FrameGen", "FGInput", "dlssg"), ("FrameGen", "FGOutput", "xefg"), ("OptiFG", "HUDFix", AUTO)]),
    ("any_fsr", &[("FrameGen", "Enabled", "true"), ("FrameGen", "FGInput", "upscaler"), ("FrameGen", "FGOutput", "fsrfg"), ("OptiFG", "HUDFix", "true")]),
    ("any_xess", &[("FrameGen", "Enabled", "true"), ("FrameGen", "FGInput", "upscaler"), ("FrameGen", "FGOutput", "xefg"), ("OptiFG", "HUDFix", AUTO)]),
]);

const SHARPEN: Kind = Kind::Choice(&[
    (AUTO, &[("Sharpness", "OverrideSharpness", AUTO), ("Sharpness", "Sharpness", AUTO), ("CAS", "Enabled", AUTO)]),
    ("none", &[("Sharpness", "OverrideSharpness", "true"), ("Sharpness", "Sharpness", "0.0"), ("CAS", "Enabled", AUTO)]),
    ("soft", &[("Sharpness", "OverrideSharpness", "true"), ("Sharpness", "Sharpness", "0.2"), ("CAS", "Enabled", "true")]),
    ("medium", &[("Sharpness", "OverrideSharpness", "true"), ("Sharpness", "Sharpness", "0.5"), ("CAS", "Enabled", "true")]),
    ("strong", &[("Sharpness", "OverrideSharpness", "true"), ("Sharpness", "Sharpness", "0.8"), ("CAS", "Enabled", "true")]),
]);

const COUNTER: Kind = Kind::Choice(&[
    (AUTO, &[("Menu", "ShowFps", AUTO), ("Menu", "FpsOverlayType", AUTO)]),
    ("simple", &[("Menu", "ShowFps", "true"), ("Menu", "FpsOverlayType", "0")]),
    ("graph", &[("Menu", "ShowFps", "true"), ("Menu", "FpsOverlayType", "3")]),
]);

const OPTI_KEY: Kind = Kind::Choice(&[
    (AUTO, &[("Menu", "ShortcutKey", AUTO)]),
    ("home", &[("Menu", "ShortcutKey", "0x24")]),
    ("f2", &[("Menu", "ShortcutKey", "0x71")]),
    ("f10", &[("Menu", "ShortcutKey", "0x79")]),
]);

const OPTI_SIZE: Kind = Kind::Choice(&[(AUTO, &[("Menu", "Scale", AUTO)]), ("big", &[("Menu", "Scale", "1.5")]), ("huge", &[("Menu", "Scale", "2.0")])]);

const OPTI: &[(&str, Kind)] = &[
    ("upscaler", UPSCALER),
    ("frames", FRAMES),
    ("sharpen", SHARPEN),
    ("limit", Kind::Number { section: "Framerate", key: "FramerateLimit", min: 20, max: 500 }),
    ("counter", COUNTER),
    ("menu_key", OPTI_KEY),
    ("menu_size", OPTI_SIZE),
];

const PRESET: &str = "renodx-preset1";
const NITS: &[(char, &str, &str, u32)] = &[('p', "peak", "Peak", 4000), ('g', "game", "Game", 500), ('u', "ui", "UI", 500)];

const RENO_KEY: Kind = Kind::Choice(&[
    (AUTO, &[("INPUT", "KeyOverlay", AUTO)]),
    ("f2", &[("INPUT", "KeyOverlay", "113,0,0,0")]),
    ("f10", &[("INPUT", "KeyOverlay", "121,0,0,0")]),
]);

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Field {
    key: &'static str,
    /// Vacío si es un número.
    options: Vec<&'static str>,
    min: u32,
    max: u32,
    /// `auto`: lo que trae el mod. `custom`: lo cambió el usuario desde el propio mod.
    value: String,
}

fn ini_line<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for l in text.lines() {
        let l = l.trim();
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            inside = s == section;
        } else if let (true, Some((k, v))) = (inside && !l.starts_with(';'), l.split_once('=')) {
            if k.trim() == key {
                return Some(v.trim());
            }
        }
    }
    None
}

/// Cambia una clave y deja el resto igual. `None` la borra.
fn ini_put(text: &str, section: &str, key: &str, value: Option<&str>) -> String {
    let nl = if text.contains("\r\n") || text.is_empty() { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header = format!("[{section}]");
    let start = lines.iter().position(|l| l.trim() == header);
    let end = start.map_or(lines.len(), |s| lines[s + 1..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |n| s + 1 + n));
    let at = start.and_then(|s| (s + 1..end).find(|&i| !lines[i].trim_start().starts_with(';') && lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == key)));
    match (at, value) {
        (Some(i), Some(v)) => lines[i] = format!("{key}={v}"),
        (Some(i), None) => {
            lines.remove(i);
        }
        (None, Some(v)) => {
            if let Some(s) = start {
                lines.insert(s + 1, format!("{key}={v}"));
            } else {
                lines.extend([header, format!("{key}={v}")]);
            }
        }
        (None, None) => {}
    }
    lines.join(nl) + nl
}

fn same(a: &str, b: &str) -> bool {
    let number = |s: &str| match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).ok().map(f64::from),
        None => s.parse::<f64>().ok(),
    };
    a.eq_ignore_ascii_case(b) || number(a).zip(number(b)).is_some_and(|(a, b)| (a - b).abs() < 0.001)
}

/// Lee y cambia los ajustes de un mod en el texto de su archivo.
struct Settings {
    what: Mod,
    /// Nombres de los nits de este juego en RenoDX: `T` o `t`, y cuáles tiene.
    nits: String,
}

impl Settings {
    fn choices(&self) -> Vec<(&'static str, &'static Kind)> {
        match self.what {
            Mod::Optiscaler => OPTI.iter().map(|(k, f)| (*k, f)).collect(),
            // Este ya trae su propia generación de fotogramas.
            Mod::Enabler => OPTI.iter().filter(|(k, _)| *k != "frames").map(|(k, f)| (*k, f)).collect(),
            Mod::Renodx => vec![("menu_key", &RENO_KEY)],
        }
    }

    fn nit_fields(&self) -> Vec<(&'static str, String, u32)> {
        let Some(first) = self.nits.chars().next().filter(|_| self.what == Mod::Renodx) else { return vec![] };
        let start = if first == 'T' { 'T' } else { 't' };
        NITS.iter().filter(|(c, ..)| self.nits[1..].contains(*c)).map(|(_, id, name, max)| (*id, format!("{start}oneMap{name}Nits"), *max)).collect()
    }

    fn read(&self, text: &str) -> Vec<Field> {
        let get = |s: &str, k: &str| ini_line(text, s, k).unwrap_or(AUTO);
        let whole = |v: &str| v.parse::<f64>().ok().filter(|n| *n > 0.0).map_or(AUTO.to_string(), |n| n.round().to_string());
        let mut out: Vec<Field> = self.nit_fields().into_iter().map(|(key, name, max)| Field { key, options: vec![], min: 48, max, value: whole(get(PRESET, &name)) }).collect();
        out.extend(self.choices().into_iter().map(|(key, kind)| match kind {
            Kind::Number { section, key: k, min, max } => Field { key, options: vec![], min: *min, max: *max, value: whole(get(section, k)) },
            Kind::Choice(all) => {
                let now = all.iter().find(|(_, keys)| keys.iter().all(|(s, k, v)| same(get(s, k), v)));
                Field { key, options: all.iter().map(|(id, _)| *id).collect(), min: 0, max: 0, value: now.map_or("custom", |(id, _)| id).to_string() }
            }
        }));
        out
    }

    /// Solo toca lo que cambia. Un valor que no es de la lista no pasa.
    fn write(&self, text: &str, want: &Values) -> Res<String> {
        let now = self.read(text);
        let mut text = text.to_string();
        for (key, value) in want {
            let f = now.iter().find(|f| f.key == key).ok_or("invalid_value")?;
            if f.value == *value {
                continue;
            }
            let value = value.as_str();
            let number = |min: u32, max: u32| if value == AUTO { Ok(AUTO.to_string()) } else { value.parse::<u32>().ok().filter(|n| (min..=max).contains(n)).map(|n| format!("{n}.0")).ok_or("invalid_value") };
            if let Some((_, name, _)) = self.nit_fields().into_iter().find(|(k, ..)| *k == key) {
                text = self.put(&text, PRESET, &name, &number(f.min, f.max)?);
                continue;
            }
            match self.choices().into_iter().find(|(k, _)| *k == key).ok_or("invalid_value")?.1 {
                Kind::Number { section, key: k, min, max } => text = self.put(&text, section, k, &number(*min, *max)?),
                Kind::Choice(all) => {
                    let keys = all.iter().find(|(id, _)| *id == value).ok_or("invalid_value")?.1;
                    for (s, k, v) in keys {
                        text = self.put(&text, s, k, v);
                    }
                }
            }
        }
        Ok(text)
    }

    /// OptiScaler escribe «auto»; en ReShade, lo que no está es lo que trae el mod.
    fn put(&self, text: &str, section: &str, key: &str, value: &str) -> String {
        ini_put(text, section, key, Some(value).filter(|v| *v != AUTO || self.what != Mod::Renodx))
    }
}

/// Pasa al archivo nuevo de OptiScaler lo que el usuario tenía cambiado en el viejo.
fn carry(old: &str, new: &str) -> String {
    let (mut out, mut section) = (new.to_string(), "");
    for l in old.lines().map(str::trim) {
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = s;
        } else if let (false, Some((k, v))) = (l.starts_with(';'), l.split_once('=')) {
            let (k, v) = (k.trim(), v.trim());
            if !v.is_empty() && v != AUTO && ini_line(&out, section, k).is_some_and(|n| n != v) {
                out = ini_put(&out, section, k, Some(v));
            }
        }
    }
    out
}

// ---------- Bases de datos ----------

fn plain(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Anticheat {
    /// `?` si se sabe que lleva uno pero no cuál.
    names: String,
    /// Visto en la carpeta del juego; si no, lo dice la lista.
    seen: bool,
}

fn listed_anticheat(app: Option<&str>, name: &str) -> Option<String> {
    let rows = || ANTICHEAT.lines().filter_map(|l| l.split_once('\t').and_then(|(id, r)| r.split_once('\t').map(|(n, a)| (id, n, a))));
    let want = plain(name);
    rows().find(|(id, ..)| !id.is_empty() && Some(*id) == app).or_else(|| rows().find(|(_, n, _)| !want.is_empty() && plain(n) == want)).map(|r| r.2.to_string())
}

#[derive(Debug, PartialEq, Clone)]
struct Addon {
    slug: &'static str,
    wide: bool,
    narrow: bool,
    nits: &'static str,
    status: &'static str,
    /// Necesita además REFramework.
    extra: bool,
}

/// Versión de RenoDX de ese juego o, si es de Unreal, la general.
fn addon_for(app: Option<&str>, name: &str, unreal: bool) -> Option<Addon> {
    let want = plain(name);
    let rows: Vec<Vec<&'static str>> = RENODX.lines().map(|l| l.split('\t').collect()).filter(|r: &Vec<_>| r.len() == 7).collect();
    let by_id = rows.iter().find(|r| app.is_some_and(|a| r[5].split(',').any(|i| i == a)));
    let by_name = || rows.iter().find(|r| !want.is_empty() && r[6].split('|').any(|n| plain(n) == want));
    let general = || rows.iter().find(|r| unreal && r[0] == "unrealengine");
    by_id.or_else(by_name).or_else(general).map(|r| Addon { slug: r[0], wide: r[1].contains("64"), narrow: r[1].contains("32"), nits: r[2], status: r[3], extra: r[4] == "ref" })
}

// ---------- Carpeta del juego ----------

pub(crate) struct Spot {
    /// Carpeta del programa: ahí van los mods.
    pub(crate) dir: PathBuf,
    pub(crate) exe: String,
    pub(crate) wide: bool,
    /// Solo usa DirectX 9.
    old: bool,
    pub(crate) root: PathBuf,
    pub(crate) app: Option<String>,
    pub(crate) name: String,
}

/// 64 bits según la cabecera del programa.
fn is_wide(exe: &Path) -> Option<bool> {
    let mut f = std::fs::File::open(exe).ok()?;
    let mut head = vec![0; 4096];
    let n = f.read(&mut head).ok()?;
    let at = u32::from_le_bytes(head.get(0x3c..0x40)?.try_into().ok()?) as usize;
    let sign = head[..n].get(at..at + 6)?;
    match (&sign[..4], u16::from_le_bytes([sign[4], sign[5]])) {
        (b"PE\0\0", 0x8664) => Some(true),
        (b"PE\0\0", 0x14c) => Some(false),
        _ => None,
    }
}

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w.eq_ignore_ascii_case(what))
}

/// ¿Es ese archivo del mod? Lo dice el nombre original que lleva dentro.
fn is_from(path: &Path, name: &str) -> bool {
    let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::metadata(path).is_ok_and(|m| m.len() < 80_000_000) && std::fs::read(path).is_ok_and(|b| b.windows(wide.len()).any(|w| w == wide))
}

#[derive(Default, Debug)]
struct Look {
    tech: Vec<&'static str>,
    anticheat: Option<&'static str>,
}

/// Recorre la carpeta del juego buscando antitrampas y qué escaladores trae. `skip`: lo que puso la app.
fn look(root: &Path, skip: &[PathBuf]) -> Look {
    let (mut out, mut left) = (Look::default(), 30_000u32);
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0u8)]);
    while let Some((dir, depth)) = queue.pop_front() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            left = left.saturating_sub(1);
            if left == 0 {
                return out;
            }
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("easyanticheat") || n.starts_with("start_protected_game") {
                out.anticheat = Some("Easy Anti-Cheat");
            } else if n.starts_with("battleye") || n == "beservice.exe" || n == "beclient_x64.dll" {
                out.anticheat = Some("BattlEye");
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 9 {
                    queue.push_back((e.path(), depth + 1));
                }
                continue;
            }
            let tech = match n.as_str() {
                "nvngx_dlss.dll" => "dlss",
                "nvngx_dlssg.dll" => "dlssg",
                "libxess.dll" | "libxess_dx11.dll" => "xess",
                _ if n.ends_with(".dll") && (n.starts_with("amd_fidelityfx") || n.starts_with("ffx_fsr")) => "fsr",
                _ => continue,
            };
            if !out.tech.contains(&tech) && !skip.contains(&e.path()) {
                out.tech.push(tech);
            }
        }
    }
    out
}

// ---------- Lo que se puso ----------

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Item {
    path: String,
    /// Huella de lo que se puso. Vacía: el instalador aún no ha terminado.
    sha: String,
    /// Nombre de la copia de lo que había.
    backup: Option<String>,
    config: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Entry {
    version: String,
    /// Nombre con el que lo carga el juego.
    name: String,
    items: Vec<Item>,
    folders: Vec<String>,
    /// Lo que el mod puede crear y no estaba antes.
    leftovers: Vec<String>,
    /// Quita DLSS Enabler.
    uninstaller: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Book {
    /// Carpeta → mods puestos.
    places: BTreeMap<String, BTreeMap<Mod, Entry>>,
}

pub(crate) fn key_of(dir: &Path) -> String {
    dir.to_string_lossy().to_lowercase().replace('/', "\\").trim_end_matches('\\').to_string()
}

pub(crate) fn sha_of(path: &Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).ok()?;
    Some(hex(&h.finalize()))
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn why(e: std::io::Error) -> &'static str {
    match (e.kind(), e.raw_os_error()) {
        (_, Some(32 | 33)) => "mod_in_use",
        (_, Some(112)) => "mod_space",
        (std::io::ErrorKind::PermissionDenied, _) => "mod_denied",
        _ => "mod_failed",
    }
}

pub(crate) struct Shelf {
    /// Carpeta de la app para las descargas y las copias.
    root: PathBuf,
}

#[cfg(test)]
impl Shelf {
    pub(crate) fn at(root: PathBuf) -> Self {
        Self { root }
    }
}

#[cfg(test)]
impl Spot {
    pub(crate) fn at(root: &Path, dir: &str, exe: &str) -> Self {
        Self { dir: root.join(dir), exe: exe.into(), wide: true, old: false, root: root.into(), app: None, name: "Juego".into() }
    }
}

impl Shelf {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Archivos puestos por estos tres mods en un juego, desde su carpeta.
    pub(crate) fn placed_in(&self, root: &Path) -> Vec<String> {
        let start = key_of(root) + "\\";
        let here = |dir: String| (dir.clone() + "\\").strip_prefix(&start).map(String::from);
        let places = self.book().map(|b| b.places).unwrap_or_default();
        places.into_iter().filter_map(|(d, m)| here(d).map(|r| (r, m))).flat_map(|(r, m)| m.into_values().flat_map(|e| e.items).map(move |i| format!("{r}{}", i.path)).collect::<Vec<_>>()).collect()
    }

    fn book(&self) -> Res<Book> {
        match std::fs::read(self.root.join("mods.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "mod_book"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Book::default()),
            Err(_) => Err("mod_book"),
        }
    }

    fn keep(&self, b: &Book) -> Res<()> {
        write_json_atomic(&self.root.join("mods.json"), b).map_err(|_| "mod_book")
    }

    fn backups(&self) -> PathBuf {
        self.root.join("copias")
    }

    /// Guarda lo que hubiera en ese sitio antes de cambiarlo.
    fn save_old(&self, path: &Path) -> Res<Option<String>> {
        if !path.exists() {
            return Ok(None);
        }
        let sha = sha_of(path).ok_or("mod_failed")?;
        let id = format!("{}-{}", hex(&Sha256::digest(key_of(path)))[..16].to_owned(), &sha[..16]);
        std::fs::create_dir_all(self.backups()).map_err(why)?;
        let to = self.backups().join(&id);
        std::fs::copy(path, &to).map_err(why)?;
        if sha_of(&to).as_ref() == Some(&sha) { Ok(Some(id)) } else { Err("mod_failed") }
    }

    /// Pone en el juego lo preparado en `staged`. Si algo falla, deja todo como estaba.
    fn place(&self, dir: &Path, what: Mod, staged: &Path, mut entry: Entry) -> Res<()> {
        let mut files = Vec::new();
        list_files(staged, staged, &mut files)?;
        for rel in &files {
            let sha = sha_of(&staged.join(rel)).ok_or("mod_failed")?;
            entry.items.push(Item { path: rel.clone(), sha, backup: self.save_old(&dir.join(rel))?, config: rel == what.config() });
            for p in Path::new(rel).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
                let folder = p.to_string_lossy().into_owned();
                if !entry.folders.contains(&folder) && !dir.join(p).exists() {
                    entry.folders.push(folder);
                }
            }
        }
        entry.leftovers = what.leftovers().iter().filter(|n| !dir.join(n).exists() && !files.iter().any(|f| f == *n)).map(|n| n.to_string()).collect();
        // Se apunta antes de copiar: si se corta la luz, «Quitar» sabe qué hay que deshacer.
        self.note(dir, what, Some(entry))?;
        for rel in &files {
            let to = dir.join(rel);
            let copied = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(staged.join(rel), &to));
            if let Err(e) = copied {
                let _ = self.take_out(dir, what);
                return Err(why(e));
            }
        }
        Ok(())
    }

    fn note(&self, dir: &Path, what: Mod, entry: Option<Entry>) -> Res<()> {
        let mut book = self.book()?;
        let mods = book.places.entry(key_of(dir)).or_default();
        match entry {
            Some(e) => mods.insert(what, e),
            None => mods.remove(&what),
        };
        book.places.retain(|_, m| !m.is_empty());
        self.keep(&book)
    }

    fn entry(&self, dir: &Path, what: Mod) -> Res<Option<Entry>> {
        Ok(self.book()?.places.get(&key_of(dir)).and_then(|m| m.get(&what)).cloned())
    }

    /// Deshace una instalación. Devuelve cuántos archivos dejó porque ya no son los que puso.
    fn take_out(&self, dir: &Path, what: Mod) -> Res<usize> {
        let Some(entry) = self.entry(dir, what)? else { return Ok(0) };
        let (mut left, mut bad) = (0, None);
        for i in &entry.items {
            let path = dir.join(&i.path);
            let now = sha_of(&path);
            let old = i.backup.as_ref().map(|b| self.backups().join(b));
            let ours = now.is_none() && !path.exists() || i.config || i.sha.is_empty() || now.as_ref() == Some(&i.sha);
            let done = match old {
                _ if path.exists() && now.is_none() => Err("mod_in_use"),
                Some(b) if now.is_some() && now == sha_of(&b) => Ok(()),
                Some(b) if ours => std::fs::copy(b, &path).map(|_| ()).map_err(why),
                None if ours && path.exists() => std::fs::remove_file(&path).map_err(why),
                None if ours => Ok(()),
                _ => {
                    left += 1;
                    Ok(())
                }
            };
            bad = bad.or(done.err());
        }
        if let Some(e) = bad {
            return Err(e);
        }
        for n in &entry.leftovers {
            let _ = std::fs::remove_file(dir.join(n));
        }
        let mut folders = entry.folders.clone();
        folders.sort_by_key(|f| std::cmp::Reverse(f.len()));
        for f in folders {
            // Solo si quedó vacía.
            let _ = std::fs::remove_dir(dir.join(f));
        }
        self.note(dir, what, None)?;
        let used: Vec<String> = self.book()?.places.into_values().flat_map(BTreeMap::into_values).flat_map(|e| e.items).filter_map(|i| i.backup).collect();
        for b in entry.items.iter().filter_map(|i| i.backup.as_ref()).filter(|b| !used.contains(b)) {
            let _ = std::fs::remove_file(self.backups().join(b));
        }
        Ok(left)
    }

    /// Con OptiScaler puesto, ReShade lo carga él con otro nombre; sin él, vuelve al suyo.
    fn arrange(&self, dir: &Path, with_opti: bool) -> Res<()> {
        let Some(mut e) = self.entry(dir, Mod::Renodx)? else { return Ok(()) };
        let to = if with_opti { RESHADE_SIDE.to_string() } else { e.name.clone() };
        let Some(i) = e.items.iter_mut().find(|i| i.path == RESHADE_SIDE || i.path == e.name) else { return Ok(()) };
        if i.path == to {
            return Ok(());
        }
        if dir.join(&to).exists() {
            return Err("mod_name_taken");
        }
        std::fs::rename(dir.join(&i.path), dir.join(&to)).map_err(why)?;
        let from = std::mem::replace(&mut i.path, to.clone());
        self.note(dir, Mod::Renodx, Some(e)).inspect_err(|_| {
            let _ = std::fs::rename(dir.join(&to), dir.join(from));
        })
    }
}

pub(crate) fn list_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Res<()> {
    for e in std::fs::read_dir(dir).map_err(why)?.flatten() {
        if e.path().is_dir() {
            list_files(root, &e.path(), out)?;
        } else if let Ok(rel) = e.path().strip_prefix(root) {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
    out.sort();
    Ok(())
}

// ---------- Avance ----------

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// `search`, `download`, `unpack`, `copy`, `installer` o, con SCSKiller, `sh_plan`, `sh_warm`, `sh_save` y `sh_wait`.
    phase: &'static str,
    done: u64,
    /// 0 si no se puede saber.
    total: u64,
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static ONE: Mutex<()> = Mutex::new(());

pub(crate) fn tell(phase: &'static str, done: u64, total: u64) {
    *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Progress { phase, done, total });
}

/// Falla si el usuario pulsó «Cancelar».
pub(crate) fn go_on() -> Res<()> {
    if STOP.load(Ordering::Relaxed) { Err("cancelled") } else { Ok(()) }
}

// ---------- Descargas ----------

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Source {
    pub(crate) url: String,
    sha: String,
    size: u64,
    pub(crate) version: String,
}

pub(crate) fn release(json: &[u8], pick: impl Fn(&str) -> bool) -> Option<Source> {
    let r: serde_json::Value = serde_json::from_slice(json).ok()?;
    let a = r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(&pick))?;
    let sha = a["digest"].as_str()?.strip_prefix("sha256:").filter(|s| s.len() == 64)?;
    let version = r["tag_name"].as_str()?.trim_start_matches('v').to_string();
    Some(Source { url: a["browser_download_url"].as_str()?.into(), sha: sha.into(), size: a["size"].as_u64()?, version })
}

/// Una versión publicada que se puede poner.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Version {
    /// Su etiqueta en GitHub: es lo que manda la pantalla.
    id: String,
    name: String,
    date: String,
    size: u64,
    /// Compilación diaria, sin revisar.
    daily: bool,
    #[serde(skip)]
    source: Source,
}

/// Las versiones de una lista de GitHub, la más nueva primero. Sin huella no se puede comprobar: no sale.
pub(crate) fn versions(json: &[u8], tests: bool, pick: impl Fn(&str) -> bool) -> Vec<Version> {
    let all: Vec<serde_json::Value> = serde_json::from_slice(json).unwrap_or_default();
    let mut out: Vec<Version> = all.iter().filter_map(|r| {
        let tag = r["tag_name"].as_str()?;
        if !tests && (r["prerelease"] == true || r["draft"] == true || tag.contains("-pre") || tag.contains("nightly")) {
            return None;
        }
        // Si volvió a subir un archivo, vale el último.
        let a = r["assets"].as_array()?.iter().filter(|a| a["name"].as_str().is_some_and(&pick)).max_by_key(|a| a["updated_at"].as_str().unwrap_or_default())?;
        let sha = a["digest"].as_str()?.strip_prefix("sha256:").filter(|s| s.len() == 64)?;
        let daily = tag.strip_prefix("nightly-").filter(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit())).map(|d| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]));
        let date = match &daily {
            Some(d) => d.clone(),
            // `snapshot` es siempre la misma entrada, con archivos nuevos.
            None => (if tag == "snapshot" { &a["updated_at"] } else { &r["published_at"] }).as_str()?.get(..10)?.to_string(),
        };
        let name = if tag == "snapshot" || daily.is_some() { date.clone() } else { tag.trim_start_matches('v').to_string() };
        let source = Source { url: a["browser_download_url"].as_str()?.into(), sha: sha.into(), size: a["size"].as_u64()?, version: name.clone() };
        Some(Version { id: tag.into(), name, date, size: source.size, daily: daily.is_some(), source })
    }).collect();
    out.sort_by(|a, b| b.date.cmp(&a.date).then(a.daily.cmp(&b.daily)));
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|v| seen.insert(v.source.sha.clone()) && seen.insert(v.name.clone()));
    out.truncate(MAX_VERSIONS);
    out
}

const MAX_VERSIONS: usize = 10;
/// GitHub deja pocas preguntas por hora: la lista se guarda un rato.
const KEEP_LIST: std::time::Duration = std::time::Duration::from_secs(30 * 60);
type Kept = BTreeMap<&'static str, (std::time::Instant, std::sync::Arc<Vec<u8>>)>;
static LISTS: Mutex<Kept> = Mutex::new(BTreeMap::new());

pub(crate) fn list_of(url: &'static str) -> Res<std::sync::Arc<Vec<u8>>> {
    let kept = || LISTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, b)) = kept().get(url).filter(|(at, _)| at.elapsed() < KEEP_LIST) {
        return Ok(b.clone());
    }
    let b = std::sync::Arc::new(crate::net::get_bytes(url).map_err(|_| "network")?);
    kept().insert(url, (std::time::Instant::now(), b.clone()));
    Ok(b)
}

fn versions_of(what: Mod, addon: Option<&str>) -> Res<Vec<Version>> {
    Ok(match what {
        Mod::Optiscaler => versions(&list_of("https://api.github.com/repos/optiscaler/OptiScaler/releases?per_page=20")?, false, |n| n.to_lowercase().starts_with("optiscaler") && n.ends_with(".7z")),
        Mod::Enabler => versions(&list_of("https://api.github.com/repos/artur-graniszewski/DLSS-Enabler/releases?per_page=20")?, false, |n| n.starts_with("dlss-enabler-setup") && n.ends_with(".exe")),
        Mod::Renodx => {
            let file = addon.ok_or("mod_no_addon")?;
            versions(&list_of("https://api.github.com/repos/clshortfuse/renodx/releases?per_page=4")?, true, |n| n == file)
        }
    })
}

/// La versión pedida o, si no se pide ninguna, la más nueva.
pub(crate) fn chosen(all: Vec<Version>, id: Option<&str>) -> Res<Source> {
    all.into_iter().find(|v| id.is_none_or(|i| i == v.id)).map(|v| v.source).ok_or("mod_changed")
}

impl Shelf {
    /// Baja el archivo o aprovecha el que ya estaba, y comprueba su huella.
    pub(crate) fn fetch(&self, group: &str, s: &Source, end: &str) -> Res<PathBuf> {
        let dir = self.root.join("descargas").join(group);
        std::fs::create_dir_all(&dir).map_err(why)?;
        let to = dir.join(format!("{}{end}", &s.sha[..20]));
        if sha_of(&to).as_ref() == Some(&s.sha) {
            return Ok(to);
        }
        // De cada mod se guarda solo lo último.
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(e.path());
        }
        let part = dir.join("bajando.part");
        let mut file = std::fs::File::create(&part).map_err(why)?;
        let mut h = Sha256::new();
        let mut got = 0;
        let result = crate::net::download(&s.url, |chunk| {
            go_on()?;
            got += chunk.len() as u64;
            if got > s.size {
                return Err("mod_damaged");
            }
            h.update(chunk);
            file.write_all(chunk).map_err(why)?;
            tell("download", got, s.size);
            Ok(())
        });
        let checked = result.and_then(|()| file.sync_all().map_err(why)).and_then(|()| if hex(&h.finalize()) == s.sha { Ok(()) } else { Err("mod_damaged") });
        drop(file);
        checked.and_then(|()| std::fs::rename(&part, &to).map_err(why)).inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
        Ok(to)
    }

    pub(crate) fn stage(&self) -> Res<PathBuf> {
        let dir = self.root.join("preparando");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(why)?;
        Ok(dir)
    }
}

/// Ruta de dentro de un archivo comprimido, si no se sale de la carpeta.
pub(crate) fn inner(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(name.replace('/', "\\"));
    (!name.contains(':') && !name.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))).then_some(p)
}

const MAX_UNPACKED: u64 = 1_500_000_000;

/// OptiScaler sin sus instaladores, y con el nombre que carga el juego.
fn unpack_opti(file: &Path, to: &Path, name: &str) -> Res<()> {
    let total = sevenz_rust2::Archive::open(file).map_err(|_| "mod_damaged")?.files.iter().map(|f| f.size()).sum::<u64>();
    if total > MAX_UNPACKED {
        return Err("mod_damaged");
    }
    let (mut done, mut bad) = (0u64, None);
    let result = sevenz_rust2::decompress_file_with_extract_fn(file, to, |e, r, _| {
        let mut step = || -> Res<()> {
            go_on()?;
            let rel = inner(e.name()).ok_or("mod_damaged")?;
            if e.is_directory() {
                return Ok(());
            }
            let low = e.name().to_lowercase();
            let skip = low.starts_with("!!") || low.ends_with(".bat") || low.ends_with(".sh");
            let to = to.join(if low == "optiscaler.dll" { PathBuf::from(name) } else { rel });
            // Hay que leerlo aunque no se guarde: los archivos van seguidos.
            let n = if skip {
                std::io::copy(r, &mut std::io::sink())
            } else {
                to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::io::copy(r, &mut std::fs::File::create(&to)?))
            };
            done += n.map_err(why)?;
            tell("unpack", done, total);
            Ok(())
        };
        match step() {
            Ok(()) => Ok(true),
            Err(e) => {
                bad = Some(e);
                Ok(false)
            }
        }
    });
    if let Some(e) = bad {
        return Err(e);
    }
    result.map_err(|_| "mod_damaged")?;
    if to.join(name).is_file() && to.join(Mod::Optiscaler.config()).is_file() { Ok(()) } else { Err("mod_changed") }
}

/// El instalador de ReShade lleva sus bibliotecas al final, en un zip: no hace falta abrirlo.
fn unpack_reshade(file: &Path, to: &Path, wide: bool) -> Res<()> {
    let f = std::fs::File::open(file).map_err(why)?;
    let mut zip = zip::ZipArchive::new(f).map_err(|_| "mod_damaged")?;
    let mut dll = zip.by_name(if wide { "ReShade64.dll" } else { "ReShade32.dll" }).map_err(|_| "mod_damaged")?;
    std::fs::File::create(to).and_then(|mut o| std::io::copy(&mut dll, &mut o)).map_err(why)?;
    Ok(())
}

// ---------- Estado ----------

#[derive(Serialize, Debug)]
pub struct Card {
    id: Mod,
    /// `none`, `installed`, `broken` (faltan archivos) o `by_hand` (lo puso el usuario).
    state: &'static str,
    version: String,
    /// Por qué no se puede poner.
    blocked: Option<&'static str>,
    fields: Vec<Field>,
    name: String,
    /// Nombres libres para elegir.
    names: Vec<&'static str>,
    /// RenoDX: `stable`, `beta`, `experimental` o nada.
    quality: &'static str,
    /// RenoDX: la versión general de Unreal, no una hecha para el juego.
    general: bool,
    /// RenoDX: necesita además REFramework.
    extra: bool,
}

#[derive(Serialize, Debug)]
pub struct Screen {
    hdr: bool,
    /// Brillo máximo en nits.
    peak: Option<u32>,
}

#[derive(Serialize, Debug)]
pub struct State {
    folder: String,
    anticheat: Option<Anticheat>,
    tech: Vec<&'static str>,
    running: bool,
    gpu: Option<String>,
    screen: Option<Screen>,
    /// Minecraft: estos tres no le sirven.
    craft: bool,
    mods: Vec<Card>,
}

/// La pantalla con HDR activado o, si no hay, la principal.
fn screen() -> Option<Screen> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
    let mut out: Vec<Screen> = Vec::new();
    // SAFETY: llamadas de lectura a DXGI con objetos que viven en este bloque.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for a in (0..8).map_while(|i| factory.EnumAdapters1(i).ok()) {
            for o in (0..16).map_while(|i| a.EnumOutputs(i).ok()) {
                if let Some(d) = o.cast::<IDXGIOutput6>().ok().and_then(|o| o.GetDesc1().ok()) {
                    let peak = d.MaxLuminance.round();
                    out.push(Screen { hdr: d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, peak: (48.0..=10_000.0).contains(&peak).then_some(peak as u32) });
                }
            }
        }
    }
    let at = out.iter().position(|s| s.hdr).unwrap_or(0);
    (at < out.len()).then(|| out.swap_remove(at))
}

impl Shelf {
    fn cards(&self, spot: &Spot, addon: Option<&Addon>) -> Res<Vec<Card>> {
        let dir = &spot.dir;
        let mine = self.book()?.places.remove(&key_of(dir)).unwrap_or_default();
        let ours = |n: &str| mine.values().any(|e| e.items.iter().any(|i| i.path.eq_ignore_ascii_case(n)));
        let loose: Vec<&str> = Mod::Optiscaler.names().iter().chain(Mod::Renodx.names()).chain(&["OptiScaler.asi", RESHADE_SIDE, "nvngx.dll"]).filter(|n| !ours(n) && dir.join(n).is_file()).copied().collect();
        let found = |name: &str| loose.iter().any(|n| is_from(&dir.join(n), name));
        let by_hand = |m: Mod| match m {
            Mod::Optiscaler => found("OptiScaler"),
            Mod::Enabler => dir.join("dlss-enabler-upscaler.dll").exists(),
            Mod::Renodx => found("ReShade"),
        };
        ALL.iter()
            .map(|&id| {
                let e = mine.get(&id);
                let whole = |e: &Entry| e.items.iter().all(|i| dir.join(&i.path).is_file()) && (id != Mod::Enabler || e.uninstaller.as_ref().is_some_and(|u| dir.join(u).is_file()));
                let state = match e {
                    Some(e) if whole(e) => "installed",
                    Some(_) => "broken",
                    None if by_hand(id) => "by_hand",
                    None => "none",
                };
                let other = |m: Mod| mine.contains_key(&m) || by_hand(m);
                let blocked = match id {
                    _ if state != "none" => None,
                    Mod::Optiscaler | Mod::Enabler if !spot.wide => Some("not_64"),
                    Mod::Optiscaler if other(Mod::Enabler) => Some("other"),
                    Mod::Enabler if other(Mod::Optiscaler) => Some("other"),
                    Mod::Renodx if !addon.is_some_and(|a| if spot.wide { a.wide } else { a.narrow }) => Some("no_addon"),
                    _ => None,
                };
                let settings = Settings { what: id, nits: addon.map(|a| a.nits.to_string()).unwrap_or_default() };
                let text = e.and_then(|_| std::fs::read_to_string(dir.join(id.config())).ok()).unwrap_or_default();
                // Con OptiScaler, ReShade cambia de nombre: su sitio de siempre queda libre.
                let movable = |n: &str| id == Mod::Optiscaler && mine.get(&Mod::Renodx).is_some_and(|r| r.name == n);
                let names: Vec<&str> = id.names().iter().filter(|n| !dir.join(n).exists() || movable(n)).copied().collect();
                let first = if id == Mod::Renodx && spot.old { "d3d9.dll" } else { id.names().first().copied().unwrap_or_default() };
                let pick = names.iter().find(|n| **n == first).or(names.first()).copied().unwrap_or_default();
                Ok(Card {
                    id,
                    state,
                    version: e.map(|e| e.version.clone()).unwrap_or_default(),
                    blocked,
                    fields: settings.read(&text),
                    name: e.map_or(pick.to_string(), |e| e.name.clone()),
                    names,
                    quality: if id == Mod::Renodx { addon.map_or("", |a| a.status) } else { "" },
                    general: id == Mod::Renodx && addon.is_some_and(|a| a.slug == "unrealengine"),
                    extra: id == Mod::Renodx && addon.is_some_and(|a| a.extra),
                })
            })
            .collect()
    }

    fn placed(&self, dir: &Path) -> Vec<PathBuf> {
        self.book().ok().and_then(|mut b| b.places.remove(&key_of(dir))).into_iter().flat_map(BTreeMap::into_values).flat_map(|e| e.items).map(|i| dir.join(i.path)).collect()
    }
}

fn spot(game: &str, exe: &str) -> Res<Spot> {
    let g = crate::library::chosen(game).ok_or("game_gone")?;
    let path = crate::library::program_path(game, exe).ok_or("mod_no_program")?;
    let wide = is_wide(&path).ok_or("mod_no_program")?;
    let old = !wide && std::fs::metadata(&path).is_ok_and(|m| m.len() < 100_000_000) && std::fs::read(&path).is_ok_and(|b| holds(&b, b"d3d9.dll") && !holds(&b, b"d3d11.dll") && !holds(&b, b"dxgi.dll"));
    Ok(Spot { dir: path.parent().ok_or("mod_no_program")?.to_path_buf(), exe: exe.to_lowercase(), wide, old, root: g.dir, app: g.app, name: g.name })
}

impl Spot {
    #[cfg(test)]
    pub(crate) fn test(root: &Path, dir: &str, name: &str) -> Spot {
        Spot { dir: root.join(dir), exe: "juego.exe".into(), wide: true, old: false, root: root.to_path_buf(), app: None, name: name.into() }
    }

    fn running(&self) -> bool {
        if crate::minecraft::is_craft(&self.root) {
            return crate::minecraft::running(&self.root, &crate::gamefiles::processes());
        }
        let root = key_of(&self.root) + "\\";
        crate::gamefiles::processes().iter().any(|(n, p)| match p {
            Some(p) => key_of(p).starts_with(&root),
            None => *n == self.exe,
        })
    }

    fn addon(&self) -> Option<Addon> {
        addon_for(self.app.as_deref(), &self.name, crate::gamefiles::is_unreal(&self.root))
    }

    /// Su archivo en RenoDX.
    fn addon_file(&self) -> Option<String> {
        self.addon().map(|a| format!("renodx-{}.addon{}", a.slug, if self.wide { "64" } else { "32" }))
    }

    pub(crate) fn anticheat_now(&self, shelf: &Shelf) -> Option<Anticheat> {
        self.anticheat(&look(&self.root, &shelf.placed(&self.dir)))
    }

    /// Con antitrampas, solo si el usuario leyó el aviso.
    pub(crate) fn accepted(&self, shelf: &Shelf, accept: bool) -> Res<()> {
        if accept || self.anticheat_now(shelf).is_none() { Ok(()) } else { Err("mod_anticheat") }
    }

    fn anticheat(&self, seen: &Look) -> Option<Anticheat> {
        let listed = listed_anticheat(self.app.as_deref(), &self.name);
        let online = || crate::gamefiles::ONLINE.iter().any(|o| self.exe.starts_with(o)).then(|| "?".to_string());
        match seen.anticheat {
            Some(a) => Some(Anticheat { names: a.into(), seen: true }),
            None => listed.or_else(online).map(|names| Anticheat { names, seen: false }),
        }
    }
}

// ---------- Poner, ajustar y quitar ----------

#[derive(Deserialize, Default)]
pub struct Want {
    values: Values,
    name: Option<String>,
    /// El usuario leyó el aviso de antitrampas.
    accept: bool,
    /// Qué versión. Sin ella, la más nueva.
    #[serde(default)]
    version: Option<String>,
}

/// Archivos del juego que el instalador de DLSS Enabler puede pisar sin guardar copia.
const ENABLER_FILES: &[&str] = &["libxess.dll", "libxess_dx11.dll", "amd_fidelityfx_dx12.dll", "amd_fidelityfx_vk.dll", "D3D12Core.dll", "version.dll", "winmm.dll", "dxgi.dll", "nvngx.ini"];

fn uninstallers(dir: &Path) -> Vec<String> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    all.filter(|n| n.to_lowercase().starts_with("unins") && n.to_lowercase().ends_with(".exe")).collect()
}

impl Shelf {
    fn install_opti(&self, dir: &Path, file: &Path, version: &str, name: &str, values: &Values) -> Res<()> {
        let stage = self.stage()?;
        unpack_opti(file, &stage, name)?;
        let config = stage.join(Mod::Optiscaler.config());
        let mut text = std::fs::read_to_string(&config).map_err(|_| "mod_changed")?;
        let before = self.entry(dir, Mod::Optiscaler)?;
        if let Some(old) = before.as_ref().and_then(|_| std::fs::read_to_string(dir.join(Mod::Optiscaler.config())).ok()) {
            text = carry(&old, &text);
        }
        text = Settings { what: Mod::Optiscaler, nits: String::new() }.write(&text, values)?;
        if self.entry(dir, Mod::Renodx)?.is_some() {
            text = ini_put(&text, "Plugins", "LoadReshade", Some("true"));
        }
        std::fs::write(&config, text).map_err(why)?;
        go_on()?;
        tell("copy", 0, 0);
        self.take_out(dir, Mod::Optiscaler)?;
        self.arrange(dir, true)?;
        let free = !dir.join(name).exists();
        let done = if free { self.place(dir, Mod::Optiscaler, &stage, Entry { version: version.into(), name: name.into(), ..Entry::default() }) } else { Err("mod_name_taken") };
        if done.is_err() {
            let _ = self.arrange(dir, false);
        }
        let _ = std::fs::remove_dir_all(stage);
        done
    }

    fn install_reno(&self, spot: &Spot, reshade: &Path, addon: (&Path, &str), version: &str, settings: &Settings, want: (&str, &Values)) -> Res<()> {
        let (dir, (name, values)) = (&spot.dir, want);
        let stage = self.stage()?;
        let opti = self.entry(dir, Mod::Optiscaler)?.is_some();
        let dll = if opti { RESHADE_SIDE } else { name };
        unpack_reshade(reshade, &stage.join(dll), spot.wide)?;
        std::fs::copy(addon.0, stage.join(addon.1)).map_err(why)?;
        let old = std::fs::read_to_string(dir.join(Mod::Renodx.config())).unwrap_or_default();
        // Sin esto ReShade abre un tutorial la primera vez.
        let mut text = if ini_line(&old, "OVERLAY", "TutorialProgress").is_none() { ini_put(&old, "OVERLAY", "TutorialProgress", Some("4")) } else { old };
        text = settings.write(&text, values)?;
        std::fs::write(stage.join(Mod::Renodx.config()), text).map_err(why)?;
        go_on()?;
        tell("copy", 0, 0);
        self.take_out(dir, Mod::Renodx)?;
        if dir.join(dll).exists() {
            return Err("mod_name_taken");
        }
        self.place(dir, Mod::Renodx, &stage, Entry { version: version.into(), name: name.into(), ..Entry::default() })?;
        let _ = std::fs::remove_dir_all(stage);
        if opti { self.reshade_by_opti(dir, true) } else { Ok(()) }
    }

    fn reshade_by_opti(&self, dir: &Path, on: bool) -> Res<()> {
        let path = dir.join(Mod::Optiscaler.config());
        let text = std::fs::read_to_string(&path).map_err(why)?;
        std::fs::write(path, ini_put(&text, "Plugins", "LoadReshade", Some(if on { "true" } else { AUTO }))).map_err(why)
    }

    /// Su instalador se abre y lo termina el usuario; la app guarda antes lo que pueda pisar.
    fn install_enabler(&self, dir: &Path, version: &str, values: &Values, run: impl FnOnce() -> Res<()>) -> Res<()> {
        let mut entry = Entry { version: version.into(), ..Entry::default() };
        for n in ENABLER_FILES {
            if let Some(b) = self.save_old(&dir.join(n))? {
                entry.items.push(Item { path: n.to_string(), backup: Some(b), ..Item::default() });
            }
        }
        entry.leftovers = Mod::Enabler.leftovers().iter().filter(|n| !dir.join(n).exists()).map(|n| n.to_string()).collect();
        let before = uninstallers(dir);
        self.note(dir, Mod::Enabler, Some(entry.clone()))?;
        tell("installer", 0, 0);
        let ran = run();
        let added = uninstallers(dir).into_iter().find(|u| !before.contains(u));
        if let (Ok(()), Some(u)) = (ran, added) {
            entry.uninstaller = Some(u);
            let config = dir.join(Mod::Enabler.config());
            if let Ok(text) = std::fs::read_to_string(&config) {
                std::fs::write(&config, Settings { what: Mod::Enabler, nits: String::new() }.write(&text, values)?).map_err(why)?;
            }
            entry.items.clear();
            let backups: BTreeMap<String, String> = self.entry(dir, Mod::Enabler)?.into_iter().flat_map(|e| e.items).filter_map(|i| Some((i.path, i.backup?))).collect();
            for n in ENABLER_FILES {
                if let Some(sha) = sha_of(&dir.join(n)) {
                    let backup = backups.get(*n).cloned();
                    // Lo que el instalador no tocó no es cosa suya.
                    if backup.as_ref().is_none_or(|b| sha_of(&self.backups().join(b)).as_ref() != Some(&sha)) {
                        entry.items.push(Item { path: n.to_string(), sha, backup, config: *n == Mod::Enabler.config() });
                    }
                }
            }
            return self.note(dir, Mod::Enabler, Some(entry));
        }
        self.take_out(dir, Mod::Enabler)?;
        Err("mod_not_finished")
    }

    fn remove(&self, dir: &Path, what: Mod) -> Res<usize> {
        let entry = self.entry(dir, what)?.ok_or("mod_missing")?;
        if let Some(u) = entry.uninstaller.as_ref().map(|u| dir.join(u)).filter(|u| u.is_file()) {
            tell("installer", 0, 0);
            std::process::Command::new(&u).arg("/SILENT").current_dir(dir).spawn().and_then(|mut c| c.wait()).map_err(why)?;
            // El desinstalador sigue desde una copia suya: ha terminado cuando se borra a sí mismo.
            let start = std::time::Instant::now();
            while u.exists() {
                if start.elapsed().as_secs() > 60 {
                    return Err("mod_not_finished");
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
        tell("copy", 0, 0);
        let left = self.take_out(dir, what)?;
        match what {
            Mod::Optiscaler => self.arrange(dir, false)?,
            Mod::Renodx if self.entry(dir, Mod::Optiscaler)?.is_some() => self.reshade_by_opti(dir, false)?,
            _ => {}
        }
        Ok(left)
    }

    fn install(&self, spot: &Spot, what: Mod, want: &Want) -> Res<()> {
        let addon = spot.addon();
        let card = self.cards(spot, addon.as_ref())?.into_iter().find(|c| c.id == what).ok_or("mod_failed")?;
        if card.blocked.is_some() || card.state == "by_hand" {
            return Err("mod_blocked");
        }
        // Un ajuste mal escrito se ve antes de bajar nada.
        let settings = Settings { what, nits: addon.as_ref().map(|a| a.nits.to_string()).unwrap_or_default() };
        settings.write("", &want.values)?;
        let old = self.entry(&spot.dir, what)?;
        let others = crate::packs::taken(self, &spot.root);
        let mine = |n: &str| others.iter().any(|o| key_of(o) == key_of(&spot.dir.join(n)));
        if ENABLER_FILES.iter().chain(&["amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll", "fakenvapi.dll", "OptiScaler.ini", "ReShade.ini"]).any(|n| mine(n)) {
            return Err("mod_clash");
        }
        let name = old.as_ref().map(|e| e.name.clone()).or(want.name.clone()).unwrap_or(card.name.clone());
        if what != Mod::Enabler && !what.names().contains(&name.as_str()) {
            return Err("invalid_value");
        }
        if old.is_none() && what != Mod::Enabler && !card.names.contains(&name.as_str()) {
            return Err("mod_name_taken");
        }
        let file = spot.addon_file();
        tell("search", 0, 0);
        let source = chosen(versions_of(what, file.as_deref())?, want.version.as_deref())?;
        if card.state == "installed" && source.version == card.version {
            return Err("mod_latest");
        }
        match what {
            Mod::Optiscaler => self.install_opti(&spot.dir, &self.fetch("optiscaler", &source, ".7z")?, &source.version, &name, &want.values),
            Mod::Renodx => {
                let file = file.ok_or("mod_no_addon")?;
                let (version, url, sha, size) = RESHADE;
                let reshade = self.fetch("reshade", &Source { url: url.into(), sha: sha.into(), size, version: version.into() }, ".bin")?;
                let addon = self.fetch("renodx", &source, ".bin")?;
                self.install_reno(spot, &reshade, (&addon, &file), &source.version, &settings, (&name, &want.values))
            }
            Mod::Enabler => {
                let setup = self.fetch("dlss-enabler", &source, ".exe")?;
                if old.is_some() {
                    self.remove(&spot.dir, Mod::Enabler)?;
                }
                self.install_enabler(&spot.dir, &source.version, &want.values, || {
                    use std::os::windows::process::CommandExt;
                    let mut run = std::process::Command::new(&setup);
                    run.raw_arg(format!("/DIR=\"{}\"", spot.dir.display()));
                    run.spawn().and_then(|mut c| c.wait()).map(|_| ()).map_err(why)
                })
            }
        }
    }

    fn adjust(&self, spot: &Spot, what: Mod, values: &Values) -> Res<()> {
        self.entry(&spot.dir, what)?.ok_or("mod_missing")?;
        let settings = Settings { what, nits: spot.addon().map(|a| a.nits.to_string()).unwrap_or_default() };
        let path = spot.dir.join(what.config());
        let text = std::fs::read_to_string(&path).map_err(|_| "mod_missing")?;
        crate::changes::write_atomic(&path, settings.write(&text, values)?.as_bytes()).map_err(why)
    }
}

impl Shelf {
    /// Todos los ajustes del archivo del mod, tal como están ahora.
    fn config(&self, dir: &Path, what: Mod) -> Res<(PathBuf, String, Vec<crate::modset::Item>)> {
        self.entry(dir, what)?.ok_or("mod_missing")?;
        let path = dir.join(what.config());
        let text = std::fs::read_to_string(&path).map_err(|_| "mod_config")?;
        let items = if what == Mod::Renodx { crate::modini::reno(&text) } else { crate::modini::items(&text) };
        Ok((path, text, items))
    }

    fn set_config(&self, dir: &Path, what: Mod, values: &Values) -> Res<()> {
        let (path, mut text, items) = self.config(dir, what)?;
        for (section, key, v) in crate::modini::checked(&items, values)? {
            text = ini_put(&text, &section, &key, Some(&v));
        }
        crate::changes::write_atomic(&path, text.as_bytes()).map_err(why)
    }
}

// ---------- Órdenes de la pantalla ----------

pub(crate) fn shelf(app: &AppHandle) -> Shelf {
    Shelf { root: app.state::<crate::commands::SessionState>().store.root().join("mods") }
}

async fn job<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "mod_failed")?.map_err(String::from)
}

/// Solo un cambio a la vez, con el juego cerrado y sin emitir.
pub(crate) async fn change<T: Send + 'static>(app: AppHandle, game: String, exe: String, f: impl FnOnce(&Shelf, &Spot) -> Res<T> + Send + 'static) -> Result<T, String> {
    if app.state::<crate::commands::SessionState>().busy() {
        return Err("session_running".into());
    }
    let live = app.state::<crate::sampler::Sampler>().subscribe();
    let shelf = shelf(&app);
    job(move || {
        let Ok(_one) = ONE.try_lock() else { return Err("mod_busy") };
        crate::nvidia::quiet(&live)?;
        let spot = spot(&game, &exe)?;
        if spot.running() {
            return Err("gf_running");
        }
        STOP.store(false, Ordering::Relaxed);
        let r = f(&shelf, &spot);
        *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        r
    })
    .await
}

/// Un cambio que no es de ningún juego, también de uno en uno.
pub(crate) async fn alone<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Result<T, String> {
    job(move || {
        let Ok(_one) = ONE.try_lock() else { return Err("mod_busy") };
        STOP.store(false, Ordering::Relaxed);
        let r = f();
        *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        r
    })
    .await
}

/// Solo mira: vale también con el juego abierto.
pub(crate) async fn look_at<T: Send + 'static>(app: AppHandle, game: String, exe: String, f: impl FnOnce(&Shelf, &Spot) -> Res<T> + Send + 'static) -> Result<T, String> {
    let shelf = shelf(&app);
    job(move || f(&shelf, &spot(&game, &exe)?)).await
}

/// Quita los tres mods de imagen de todas las carpetas de un juego.
pub(crate) fn clean_up(shelf: &Shelf, root: &Path) -> Res<usize> {
    let mut left = 0;
    let start = key_of(root);
    for (dir, mods) in shelf.book()?.places.into_iter().filter(|(d, _)| *d == start || d.starts_with(&format!("{start}\\"))) {
        for m in mods.into_keys() {
            left += shelf.remove(Path::new(&dir), m)?;
        }
    }
    Ok(left)
}

#[tauri::command]
pub async fn mods_state(game: String, exe: String, app: AppHandle) -> Result<State, String> {
    let shelf = shelf(&app);
    job(move || {
        let spot = spot(&game, &exe)?;
        let seen = look(&spot.root, &shelf.placed(&spot.dir));
        let folder = spot.dir.strip_prefix(&spot.root).unwrap_or(&spot.dir);
        Ok(State {
            folder: if folder.as_os_str().is_empty() { spot.root.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { folder.to_string_lossy().into_owned() },
            anticheat: spot.anticheat(&seen),
            running: spot.running(),
            gpu: crate::sources::gpu::main_adapter().map(|a| a.name),
            screen: screen(),
            craft: crate::minecraft::is_craft(&spot.root),
            mods: shelf.cards(&spot, spot.addon().as_ref())?,
            tech: seen.tech,
        })
    })
    .await
}

#[tauri::command]
pub async fn mods_install(game: String, exe: String, what: Mod, want: Want, app: AppHandle) -> Result<(), String> {
    change(app, game, exe, move |shelf, spot| {
        // Su programa es el de Java, que usan todas las instalaciones.
        if crate::minecraft::is_craft(&spot.root) {
            return Err("mod_blocked");
        }
        spot.accepted(shelf, want.accept)?;
        shelf.install(spot, what, &want)
    })
    .await
}

#[derive(Serialize)]
pub struct Versions {
    id: Mod,
    /// `None`: no se pudo preguntar.
    list: Option<Vec<Version>>,
}

/// Qué versiones hay de cada mod para este juego. Solo pregunta a GitHub.
#[tauri::command]
pub async fn mods_versions(game: String, exe: String, app: AppHandle) -> Result<Vec<Versions>, String> {
    look_at(app, game, exe, |_, spot| {
        let file = spot.addon_file();
        let ask = |m: Mod| match versions_of(m, file.as_deref()) {
            Err("mod_no_addon") => Some(vec![]),
            r => r.ok(),
        };
        Ok(std::thread::scope(|s| {
            let all = ALL.map(|m| (m, s.spawn(move || ask(m))));
            all.into_iter().map(|(id, t)| Versions { id, list: t.join().ok().flatten() }).collect()
        }))
    })
    .await
}

#[tauri::command]
pub async fn mods_config(game: String, exe: String, what: Mod, app: AppHandle) -> Result<Vec<crate::modset::Page>, String> {
    look_at(app, game, exe, move |shelf, spot| {
        let items = shelf.config(&spot.dir, what)?.2;
        Ok(vec![crate::modset::Page { file: what.config().into(), title: String::new(), unreadable: false, items }])
    })
    .await
}

#[tauri::command]
pub async fn mods_config_set(game: String, exe: String, what: Mod, values: Values, app: AppHandle) -> Result<(), String> {
    change(app, game, exe, move |shelf, spot| shelf.set_config(&spot.dir, what, &values)).await
}

#[tauri::command]
pub async fn mods_set(game: String, exe: String, what: Mod, values: Values, app: AppHandle) -> Result<(), String> {
    change(app, game, exe, move |shelf, spot| shelf.adjust(spot, what, &values)).await
}

#[tauri::command]
pub async fn mods_remove(game: String, exe: String, what: Mod, app: AppHandle) -> Result<usize, String> {
    change(app, game, exe, move |shelf, spot| shelf.remove(&spot.dir, what)).await
}

#[tauri::command]
pub fn mods_progress() -> Option<Progress> {
    *PROGRESS.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
pub fn mods_cancel() {
    STOP.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub async fn mods_page(what: Mod) -> Result<(), String> {
    job(move || if crate::commands::shell_open(what.page()) { Ok(()) } else { Err("failed") }).await
}

/// Abre la carpeta del programa, donde van los mods que el usuario baje por su cuenta.
#[tauri::command]
pub async fn mods_folder(game: String, exe: String) -> Result<(), String> {
    job(move || std::process::Command::new("explorer.exe").arg({
            let s = spot(&game, &exe)?;
            if crate::minecraft::is_craft(&s.root) { s.root } else { s.dir }
        }).spawn().map(|_| ()).map_err(why)).await
}

#[cfg(test)]
#[path = "mods_tests.rs"]
mod tests;
