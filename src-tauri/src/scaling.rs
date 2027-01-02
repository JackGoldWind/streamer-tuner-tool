//! Para juegos sin DLSS, FSR ni XeSS: Lossless Scaling (de pago, en Steam) y Magpie (gratis).
//! No tocan el juego. De Lossless Scaling solo se cambia el perfil de ese juego, con copia antes.

use crate::mods::{chosen, go_on, list_of, shelf, tell, versions, why, Res, Shelf, Spot, Version};
use crate::modset::{Choice, Item, Page};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const LOSSLESS: &str = "993090";
const LOSSLESS_EXE: &str = "losslessscaling.exe";
const MAGPIE_EXE: &str = "magpie.exe";
const MAGPIE: &str = "https://api.github.com/repos/Blinue/Magpie/releases?per_page=12";
const FILE: &str = "Settings.xml";

// ---------- El archivo de Lossless Scaling ----------

/// Un ajuste del perfil: su etiqueta, cómo se llama, su tema y qué admite.
struct Tag(&'static str, &'static str, &'static str, Takes);

enum Takes {
    Switch,
    One(&'static [(&'static str, &'static str)]),
    Whole(i64, i64),
    Real(f64, f64),
}

use Takes::{One, Real, Switch, Whole};

const TAGS: &[Tag] = &[
    Tag("AutoScale", "Start on its own with this game", "Start", Switch),
    Tag("AutoScaleDelay", "Seconds to wait before starting", "Start", Whole(0, 60)),
    Tag("FrameGeneration", "Create frames", "Frame generation", One(&[("Off", "No"), ("LSFG3", "LSFG 3 (recommended)"), ("LSFG2", "LSFG 2"), ("LSFG1", "LSFG 1")])),
    Tag("LSFG3Mode1", "How many to create", "Frame generation", One(&[("FIXED", "Always the same"), ("ADAPTIVE", "As many as needed to reach a target")])),
    Tag("LSFG3Multiplier", "Multiply FPS by", "Frame generation", Whole(2, 20)),
    Tag("LSFG3Target", "Target FPS", "Frame generation", Whole(10, 1000)),
    Tag("LSFGFlowScale", "Motion detail (%)", "Frame generation", Whole(25, 100)),
    Tag("LSFGSize", "Quality of the created frames", "Frame generation", One(&[("BALANCED", "Balanced"), ("PERFORMANCE", "Performance")])),
    Tag("ScalingType", "Upscaler", "Scaling", One(&[("Off", "No"), ("LS1", "LS1"), ("FSR", "FSR 1"), ("NIS", "NIS"), ("SGSR", "SGSR"), ("BicubicCAS", "Bicubic CAS"), ("Anime4K", "Anime4K"), ("XBR", "xBR (pixel art)"), ("SharpBilinear", "Sharp Bilinear"), ("Integer", "Integer (pixel art)"), ("Nearest", "Nearest (pixel art)")])),
    Tag("ScalingMode", "How much to enlarge", "Scaling", One(&[("Auto", "Up to the whole screen"), ("Custom", "By the number below")])),
    Tag("ScaleFactor", "Enlarge by", "Scaling", Real(1.0, 10.0)),
    Tag("ScalingFitMode", "Shape of the image", "Scaling", One(&[("AspectRatio", "Keep it"), ("Fullscreen", "Stretch to fill the screen")])),
    Tag("Sharpness", "Sharpness", "Scaling", Whole(0, 10)),
    Tag("LS1Type", "LS1 quality", "Scaling", One(&[("BALANCED", "Balanced"), ("PERFORMANCE", "Performance")])),
    Tag("LS1Sharpness", "LS1 sharpness", "Scaling", Whole(0, 10)),
    Tag("FSRType", "FSR version", "Scaling", One(&[("ORIGINAL", "Original"), ("OPTIMIZED", "Optimized")])),
    Tag("Anime4kType", "Anime4K size", "Scaling", One(&[("S", "S"), ("M", "M"), ("L", "L"), ("VL", "VL"), ("UL", "UL")])),
    Tag("ResizeBeforeScaling", "Resize the window before enlarging", "Scaling", Switch),
    Tag("SyncMode", "VSync", "Display", One(&[("DEFAULT", "Default"), ("OFF", "Off (allows tearing)"), ("VSYNC1", "On"), ("VSYNC2", "Half"), ("VSYNC3", "A third"), ("VSYNC4", "A quarter")])),
    Tag("MaxFrameLatency", "Frames in queue", "Display", Whole(1, 10)),
    Tag("GsyncSupport", "G-Sync and FreeSync", "Display", Switch),
    Tag("HdrSupport", "HDR", "Display", Switch),
    Tag("DrawFps", "Show FPS", "Display", Switch),
    Tag("ClipCursor", "Keep the mouse inside the game", "Mouse", Switch),
    Tag("AdjustCursorSpeed", "Match the mouse speed", "Mouse", Switch),
    Tag("HideCursor", "Hide the mouse", "Mouse", Switch),
    Tag("ScaleCursor", "Enlarge the mouse", "Mouse", Switch),
    Tag("CaptureApi", "How it reads the game", "Technical", One(&[("DXGI", "DXGI"), ("WGC", "WGC"), ("GDI", "GDI")])),
    Tag("QueueTarget", "Frames waiting to be read", "Technical", Whole(0, 10)),
    Tag("MultiDisplayMode", "Several screens", "Technical", Switch),
];

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn plain(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Sitio de lo que hay dentro de una etiqueta.
fn inside(text: &str, tag: &str) -> Option<std::ops::Range<usize>> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let start = text.find(&open)? + open.len();
    Some(start..start + text[start..].find(&close)?)
}

fn get(block: &str, tag: &str) -> Option<String> {
    inside(block, tag).map(|r| plain(&block[r]))
}

fn put(block: &str, tag: &str, value: &str) -> Option<String> {
    let r = inside(block, tag)?;
    Some(format!("{}{}{}", &block[..r.start], escape(value), &block[r.end..]))
}

/// Cada `<Profile>…</Profile>`, en orden. El primero es el general.
fn profiles(text: &str) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut at) = (vec![], 0);
    while let Some(s) = text[at..].find("<Profile>").map(|i| at + i) {
        let Some(e) = text[s..].find("</Profile>").map(|i| s + i + "</Profile>".len()) else { break };
        out.push(s..e);
        at = e;
    }
    out
}

/// El general y el de este juego. Sin los ajustes que se esperan, no se toca nada.
fn find(text: &str, game: &Path) -> Res<(String, Option<std::ops::Range<usize>>)> {
    let all = profiles(text);
    let first = all.first().map(|r| text[r.clone()].to_string()).ok_or("ls_format")?;
    if ["Title", "AutoScale", "FrameGeneration", "ScalingType"].iter().any(|t| inside(&first, t).is_none()) {
        return Err("ls_format");
    }
    let (full, name) = (game.to_string_lossy().to_lowercase(), game.file_name().unwrap_or_default().to_string_lossy().to_lowercase());
    let mine = all.into_iter().skip(1).find(|r| get(&text[r.clone()], "Path").is_some_and(|p| {
        let p = p.to_lowercase();
        !p.is_empty() && (p == full || p == name)
    }));
    Ok((first, mine))
}

fn items(first: &str, mine: Option<&str>) -> Vec<Item> {
    TAGS.iter().filter_map(|Tag(tag, name, group, takes)| {
        let normal = get(first, tag)?;
        let value = mine.and_then(|m| get(m, tag)).unwrap_or_else(|| normal.clone());
        let (kind, options, min, max) = match takes {
            Switch => ("bool", vec![], None, None),
            One(l) => ("choice", l.iter().map(|(v, n)| Choice { value: v.to_string(), name: n.to_string() }).collect(), None, None),
            Whole(a, b) => ("int", vec![], Some(*a as f64), Some(*b as f64)),
            Real(a, b) => ("float", vec![], Some(*a), Some(*b)),
        };
        Some(Item { key: tag.to_string(), name: name.to_string(), help: String::new(), group: group.to_string(), kind, value, normal: Some(normal), auto: String::new(), options, min, max, order: 0, numbers: vec![] })
    }).collect()
}

fn good(i: &Item, v: &str) -> bool {
    let between = |n: f64| n.is_finite() && i.min.is_none_or(|m| n >= m) && i.max.is_none_or(|m| n <= m);
    match i.kind {
        "bool" => v == "true" || v == "false",
        "choice" => i.options.iter().any(|o| o.value == v),
        "int" => v.parse::<i64>().is_ok_and(|n| between(n as f64)),
        _ => v.bytes().all(|b| b.is_ascii_digit() || b == b'.') && v.parse::<f64>().is_ok_and(between),
    }
}

/// El archivo con el perfil de este juego puesto al día. Si no tenía, se crea copiando el general.
fn with_profile(text: &str, game: &Path, name: &str, values: &BTreeMap<String, String>) -> Res<String> {
    let (first, mine) = find(text, game)?;
    let mut block = match &mine {
        Some(r) => text[r.clone()].to_string(),
        None => {
            let b = put(&first, "Title", name).ok_or("ls_format")?;
            let path = format!("<Path>{}</Path>", escape(&game.to_string_lossy()));
            match inside(&b, "Path") {
                Some(_) => put(&b, "Path", &game.to_string_lossy()).ok_or("ls_format")?,
                None => b.replacen("</Title>", &format!("</Title>{}      {path}", if text.contains("\r\n") { "\r\n" } else { "\n" }), 1),
            }
        }
    };
    let all = items(&first, Some(&block));
    for (k, v) in values {
        let i = all.iter().find(|i| i.key == *k).ok_or("ms_value")?;
        if !good(i, v) {
            return Err("ms_value");
        }
        block = put(&block, k, v).ok_or("ls_format")?;
    }
    Ok(match mine {
        Some(r) => format!("{}{block}{}", &text[..r.start], &text[r.end..]),
        None => {
            let end = profiles(text).last().ok_or("ls_format")?.end;
            format!("{}{}    {block}{}", &text[..end], if text.contains("\r\n") { "\r\n" } else { "\n" }, &text[end..])
        }
    })
}

fn without_profile(text: &str, game: &Path) -> Res<String> {
    let r = find(text, game)?.1.ok_or("ls_none")?;
    let start = text[..r.start].trim_end().len();
    Ok(format!("{}{}", &text[..start], &text[r.end..]))
}

// ---------- Dónde están ----------

fn lossless() -> Option<PathBuf> {
    let root = crate::steam::steam_root()?;
    crate::steam::installed_games(&root).into_iter().find(|g| g.app_id == LOSSLESS).map(|g| g.install_dir).filter(|d| d.join("LosslessScaling.exe").is_file())
}

fn settings() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Lossless Scaling").join(FILE))
}

fn running(name: &str) -> bool {
    crate::gamefiles::processes().iter().any(|(n, _)| n == name)
}

fn magpie_dir(shelf: &Shelf) -> PathBuf {
    shelf.root().join("herramientas").join("magpie")
}

/// El programa puede venir dentro de una carpeta.
fn magpie(dir: &Path) -> Option<PathBuf> {
    let here = dir.join("Magpie.exe");
    if here.is_file() {
        return Some(here);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join("Magpie.exe")).find(|p| p.is_file())
}

fn read() -> Res<(PathBuf, String)> {
    let path = settings().ok_or("ls_never")?;
    let text = std::fs::read_to_string(&path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "ls_never" } else { "ls_format" })?;
    Ok((path, text))
}

/// Guarda una copia antes del primer cambio. Abierto, lo escribiría él al cerrarse y se perdería.
fn store(shelf: &Shelf, path: &Path, text: &str) -> Res<()> {
    if running(LOSSLESS_EXE) {
        return Err("ls_running");
    }
    let copy = shelf.root().join("copias").join("lossless-settings.xml");
    if !copy.exists() {
        copy.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(path, &copy)).map_err(why)?;
    }
    crate::changes::write_atomic(path, text.as_bytes()).map_err(why)
}

// ---------- Órdenes de la pantalla ----------

#[derive(Serialize)]
pub struct Scaling {
    /// `none`, `new` (instalado y sin abrir nunca), `odd` (su archivo no se entiende) o `ready`.
    lossless: &'static str,
    lossless_on: bool,
    /// Este juego ya tiene perfil.
    profile: bool,
    magpie: Option<String>,
    magpie_on: bool,
}

fn program(spot: &Spot) -> PathBuf {
    spot.dir.join(&spot.exe)
}

#[tauri::command]
pub async fn scaling_state(game: String, exe: String, app: AppHandle) -> Result<Scaling, String> {
    crate::mods::look_at(app, game, exe, |shelf, spot| {
        let found = lossless().map(|_| read().and_then(|(_, t)| find(&t, &program(spot))));
        let dir = magpie_dir(shelf);
        Ok(Scaling {
            lossless: match &found {
                None => "none",
                Some(Ok(_)) => "ready",
                Some(Err("ls_never")) => "new",
                Some(Err(_)) => "odd",
            },
            lossless_on: running(LOSSLESS_EXE),
            profile: matches!(found, Some(Ok((_, Some(_))))),
            magpie: magpie(&dir).map(|_| std::fs::read_to_string(dir.join("version.txt")).unwrap_or_default()),
            magpie_on: running(MAGPIE_EXE),
        })
    })
    .await
}

#[tauri::command]
pub async fn scaling_config(game: String, exe: String, app: AppHandle) -> Result<Vec<Page>, String> {
    crate::mods::look_at(app, game, exe, |_, spot| {
        let text = read()?.1;
        let (first, mine) = find(&text, &program(spot))?;
        Ok(vec![Page { file: FILE.into(), title: String::new(), unreadable: false, items: items(&first, mine.map(|r| &text[r])) }])
    })
    .await
}

/// Crea o cambia el perfil de este juego en Lossless Scaling.
#[tauri::command]
pub async fn scaling_config_set(game: String, exe: String, values: BTreeMap<String, String>, app: AppHandle) -> Result<(), String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let (path, text) = read()?;
        store(shelf, &path, &with_profile(&text, &program(spot), &spot.name, &values)?)
    })
    .await
}

#[tauri::command]
pub async fn scaling_forget(game: String, exe: String, app: AppHandle) -> Result<(), String> {
    crate::mods::look_at(app, game, exe, |shelf, spot| {
        let (path, text) = read()?;
        store(shelf, &path, &without_profile(&text, &program(spot))?)
    })
    .await
}

async fn job<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "mod_failed")?.map_err(String::from)
}

/// `lossless` o `magpie`.
#[tauri::command]
pub async fn scaling_open(what: String, app: AppHandle) -> Result<(), String> {
    let shelf = shelf(&app);
    job(move || {
        let done = match what.as_str() {
            "lossless" => crate::commands::shell_open(&format!("steam://rungameid/{LOSSLESS}")),
            "magpie" => {
                let p = magpie(&magpie_dir(&shelf)).ok_or("kit_gone")?;
                crate::commands::shell_start(&p, "", p.parent())
            }
            _ => false,
        };
        if done { Ok(()) } else { Err("failed") }
    })
    .await
}

#[tauri::command]
pub async fn scaling_page(what: String) -> Result<(), String> {
    job(move || {
        let url = match what.as_str() {
            "lossless" => "https://store.steampowered.com/app/993090/Lossless_Scaling/",
            "magpie" => "https://github.com/Blinue/Magpie",
            _ => return Err("failed"),
        };
        if crate::commands::shell_open(url) { Ok(()) } else { Err("failed") }
    })
    .await
}

fn magpie_list() -> Res<Vec<Version>> {
    Ok(versions(&list_of(MAGPIE)?, false, |n| n.starts_with("Magpie-") && n.ends_with("-x64.zip")))
}

#[tauri::command]
pub async fn magpie_versions() -> Result<Vec<Version>, String> {
    job(magpie_list).await
}

#[tauri::command]
pub async fn magpie_put(version: Option<String>, app: AppHandle) -> Result<(), String> {
    let shelf = shelf(&app);
    crate::mods::alone(move || {
        if running(MAGPIE_EXE) {
            return Err("mg_running");
        }
        tell("search", 0, 0);
        let source = chosen(magpie_list()?, version.as_deref())?;
        let file = shelf.fetch("magpie", &source, ".zip")?;
        let stage = shelf.stage()?;
        crate::packs::unpack(&file, &stage)?;
        magpie(&stage).ok_or("mod_changed")?;
        go_on()?;
        tell("copy", 0, 0);
        std::fs::write(stage.join("version.txt"), &source.version).map_err(why)?;
        let dir = magpie_dir(&shelf);
        clear(&dir)?;
        dir.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(&stage, &dir)).map_err(why)
    })
    .await
}

/// Su carpeta es de la app: dentro solo está el programa.
fn clear(dir: &Path) -> Res<()> {
    if dir.exists() { std::fs::remove_dir_all(dir).map_err(why) } else { Ok(()) }
}

#[tauri::command]
pub async fn magpie_remove(app: AppHandle) -> Result<(), String> {
    let shelf = shelf(&app);
    crate::mods::alone(move || if running(MAGPIE_EXE) { Err("mg_running") } else { clear(&magpie_dir(&shelf)) }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<Settings>\r\n  <GameProfiles>\r\n    <Profile>\r\n      <Title>Default</Title>\r\n      <AutoScale>false</AutoScale>\r\n      <FrameGeneration>Off</FrameGeneration>\r\n      <LSFG3Multiplier>2</LSFG3Multiplier>\r\n      <ScalingType>Off</ScalingType>\r\n      <Nuevo>1</Nuevo>\r\n    </Profile>\r\n  </GameProfiles>\r\n</Settings>";

    fn want(v: &[(&str, &str)]) -> BTreeMap<String, String> {
        v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_profile_is_made_changed_and_taken_away() {
        let game = Path::new(r"D:\Juegos\Tom & Jerry\juego.exe");
        let one = with_profile(XML, game, "Tom & Jerry <2>", &want(&[("FrameGeneration", "LSFG3"), ("AutoScale", "true")])).unwrap();
        assert!(one.contains("<Title>Tom &amp; Jerry &lt;2&gt;</Title>\r\n      <Path>D:\\Juegos\\Tom &amp; Jerry\\juego.exe</Path>"));
        // El general no cambia, y lo que la app no conoce se conserva.
        assert!(one.starts_with(&XML[..XML.find("</Profile>").unwrap()]) && one.matches("<Nuevo>1</Nuevo>").count() == 2);
        let (first, mine) = find(&one, game).unwrap();
        let now = items(&first, mine.map(|r| &one[r]));
        let of = |k: &str| now.iter().find(|i| i.key == k).unwrap();
        assert_eq!((of("FrameGeneration").value.as_str(), of("FrameGeneration").normal.as_deref()), ("LSFG3", Some("Off")));
        let two = with_profile(&one, game, "x", &want(&[("LSFG3Multiplier", "3")])).unwrap();
        assert!(two.matches("<Profile>").count() == 2 && two.contains("<LSFG3Multiplier>3<"));
        assert_eq!(without_profile(&two, game).unwrap(), XML);
        assert_eq!(without_profile(XML, game), Err("ls_none"));
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let game = Path::new(r"D:\a.exe");
        for (k, v) in [("FrameGeneration", "LSFG9"), ("LSFG3Multiplier", "1"), ("AutoScale", "si"), ("Nuevo", "2"), ("Sharpness", "1")] {
            assert_eq!(with_profile(XML, game, "x", &want(&[(k, v)])), Err("ms_value"), "{k}");
        }
        assert_eq!(with_profile("<Settings/>", game, "x", &want(&[])), Err("ls_format"));
        assert_eq!(with_profile("<Profile><Title>a</Title></Profile>", game, "x", &want(&[])), Err("ls_format"));
    }

    /// Solo lee el archivo de este PC y las versiones de Magpie.
    #[test]
    #[ignore]
    fn live_scaling() {
        println!("{:?}", lossless());
        let text = read().unwrap().1;
        let game = Path::new(r"D:\prueba\juego.exe");
        let new = with_profile(&text, game, "Prueba", &want(&[("FrameGeneration", "LSFG3"), ("ScalingType", "LS1"), ("ScaleFactor", "1.5")])).unwrap();
        assert_eq!(without_profile(&new, game).unwrap(), text);
        let all = items(&find(&text, game).unwrap().0, None);
        println!("{} de {}", all.len(), TAGS.len());
        assert!(all.len() == TAGS.len() && all.iter().all(|i| good(i, &i.value)), "{:?}", all.iter().filter(|i| !good(i, &i.value)).collect::<Vec<_>>());
        magpie_list().unwrap().iter().for_each(|v| println!("{v:?}"));
    }
}
