//! Herramientas que piden los mods de algunos juegos: la app dice cuál hace falta, la baja de su página
//! oficial, la comprueba y la pone. Las que van dentro del juego son un mod más: se apagan y se quitan igual.

use crate::mods::{list_files, release, tell, why, Res, Shelf, Spot};
use crate::packs::List;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Sus archivos van junto al juego.
    Inside,
    /// Programa propio, en la carpeta de la app.
    App,
    /// Trae su instalador: lo abre el usuario.
    Setup,
    /// Solo se enseña su página.
    Page,
}

pub(crate) struct Tool {
    id: &'static str,
    name: &'static str,
    /// Su última versión en GitHub.
    api: &'static str,
    page: &'static str,
    how: How,
}

macro_rules! tool {
    ($id:literal, $name:literal, $how:ident, $repo:literal) => {
        Tool { id: $id, name: $name, how: How::$how, api: concat!("https://api.github.com/repos/", $repo, "/releases/latest"), page: concat!("https://github.com/", $repo, "/releases/latest") }
    };
}

pub(crate) const TOOLS: &[Tool] = &[
    tool!("reframework", "REFramework", Inside, "praydog/REFramework-nightly"),
    tool!("ue4ss", "UE4SS", Inside, "UE4SS-RE/RE-UE4SS"),
    tool!("bepinex", "BepInEx", Inside, "BepInEx/BepInEx"),
    tool!("melon", "MelonLoader", Inside, "LavaGang/MelonLoader"),
    tool!("asi", "Ultimate ASI Loader", Inside, "ThirteenAG/Ultimate-ASI-Loader"),
    tool!("ryu", "Shin Ryu Mod Manager", Inside, "SRMM-Studio/ShinRyuModManager"),
    tool!("reloaded", "Reloaded-II", Setup, "Reloaded-Project/Reloaded-II"),
    tool!("hedge", "HedgeModManager", App, "hedge-dev/HedgeModManager"),
    tool!("samanager", "SA Mod Manager", App, "X-Hax/SA-Mod-Manager"),
    tool!("scskiller", "SCSKiller", Setup, "BlueHeisenberg/SCSKiller"),
    Tool { id: "mo2", name: "Mod Organizer 2", api: "", page: "https://github.com/ModOrganizer2/modorganizer/releases/latest", how: How::Page },
    Tool { id: "smapi", name: "SMAPI", api: "", page: "https://smapi.io/", how: How::Page },
];

fn tool(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

/// La herramienta que nombra la página de un mod, aunque diga «nightly» o la versión.
pub(crate) fn called(name: &str, url: &str) -> Option<&'static str> {
    let bare = |s: &str| {
        let low = s.to_lowercase();
        let words = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !["nightly", "latest", "version", "for", "the"].contains(w) && !w.trim_start_matches('v').bytes().all(|b| b.is_ascii_digit()));
        words.collect::<String>()
    };
    let (name, url) = (bare(name), url.to_lowercase());
    let repo = |t: &Tool| t.api.strip_prefix("https://api.github.com/repos/").and_then(|a| a.strip_suffix("/releases/latest")).is_some_and(|r| url.starts_with(&format!("https://github.com/{}", r.to_lowercase())));
    TOOLS.iter().find(|t| bare(t.name) == name || repo(t)).map(|t| t.id)
}

pub(crate) fn page(id: &str) -> Option<&'static str> {
    tool(id).map(|t| t.page)
}

/// ¿Es ese archivo de la última versión el que sirve para este PC y este juego?
fn fits(id: &str, file: &str, wide: bool) -> bool {
    let n = file.to_lowercase();
    match id {
        "reframework" => n == "reframework.zip",
        "ue4ss" => n.starts_with("ue4ss_v") && n.ends_with(".zip"),
        "bepinex" => n.starts_with(if wide { "bepinex_win_x64_" } else { "bepinex_win_x86_" }) && n.ends_with(".zip"),
        "melon" => n == if wide { "melonloader.x64.zip" } else { "melonloader.x86.zip" },
        "asi" => n == if wide { "ultimate-asi-loader-nopdb_x64.zip" } else { "ultimate-asi-loader-nopdb.zip" },
        "ryu" => n.starts_with("shinryumodmanager-windows-") && n.ends_with(".zip") && !n.contains("slim"),
        "reloaded" => n == "setup.exe",
        "hedge" => n == "hedgemodmanager.exe",
        "samanager" => n == "release_x64.zip",
        "scskiller" => n == "scskiller-setup.exe",
        _ => false,
    }
}

/// Juegos cuyos mods se hicieron para una herramienta concreta.
pub(crate) fn family(name: &str) -> Option<&'static str> {
    let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let is = |l: &[&str]| l.iter().any(|x| n.contains(x));
    if is(&["skyrim", "fallout 4", "fallout new vegas", "fallout 3", "starfield", "oblivion", "morrowind"]) {
        Some("mo2")
    } else if is(&["persona 3 reload", "persona 4", "persona 5 royal", "persona 3 portable", "sonic heroes", "metaphor refantazio"]) {
        Some("reloaded")
    } else if is(&["sonic adventure"]) {
        Some("samanager")
    } else if is(&["sonic frontiers", "sonic generations", "sonic x shadow", "sonic unleashed", "sonic forces", "sonic lost world"]) {
        Some("hedge")
    // Ishin está hecho con Unreal: sus mods van como los de cualquier otro.
    } else if is(&["yakuza", "like a dragon", "judgment"]) && !n.contains("ishin") {
        Some("ryu")
    } else if is(&["stardew valley"]) {
        Some("smapi")
    } else {
        None
    }
}

/// Las que tienen sentido en este juego. La primera, la suya.
fn for_game(spot: &Spot) -> Vec<&'static str> {
    if crate::minecraft::is_craft(&spot.root) {
        return vec![];
    }
    if let Some(f) = family(&spot.name) {
        return vec![f];
    }
    if crate::packs::is_re(&spot.root) {
        vec!["reframework"]
    } else if crate::gamefiles::is_unreal(&spot.root) {
        vec!["ue4ss"]
    } else if spot.dir.join("GameAssembly.dll").is_file() {
        vec!["melon"]
    } else if spot.dir.join("UnityPlayer.dll").is_file() {
        vec!["bepinex"]
    } else {
        vec![]
    }
}

/// Casi todos los mods de estos juegos la piden; en los demás, solo algunos.
fn is_main(id: &str) -> bool {
    id != "ue4ss"
}

fn has(dir: &Path, all: &[&str]) -> bool {
    all.iter().all(|f| dir.join(f).exists())
}

/// ¿Está ya en el juego, la pusiera quien la pusiera?
fn found(spot: &Spot, id: &str) -> bool {
    match id {
        "reframework" => has(&spot.root, &["dinput8.dll"]),
        "ue4ss" => (has(&spot.dir, &["dwmapi.dll"]) || has(&spot.dir, &["xinput1_3.dll"])) && (has(&spot.dir, &["ue4ss"]) || has(&spot.dir, &["UE4SS.dll"])),
        "bepinex" => has(&spot.dir, &["BepInEx", "winhttp.dll"]),
        "melon" => has(&spot.dir, &["MelonLoader", "version.dll"]),
        "asi" => ["dinput8.dll", "version.dll", "winmm.dll", "dsound.dll"].iter().any(|f| has(&spot.dir, &[f])),
        "ryu" => ryu(&spot.dir).is_some(),
        "hedge" | "samanager" => crate::loaders::there(spot) == Some(id) || crate::loaders::program(spot, id).is_some(),
        "reloaded" => crate::reloaded::home().is_some(),
        "scskiller" => crate::shaders::home().is_some(),
        _ => false,
    }
}

fn program_in(dir: &Path, start: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| {
        let n = n.to_string_lossy().to_lowercase();
        n.starts_with(start) && n.ends_with(".exe")
    }))
}

fn ryu(dir: &Path) -> Option<PathBuf> {
    program_in(dir, "shinryumodmanager").or_else(|| program_in(dir, "ryumodmanager"))
}

fn own_dir(shelf: &Shelf, id: &str) -> PathBuf {
    shelf.root().join("herramientas").join(id)
}

/// El programa que se abre con «Abrir».
fn program(shelf: &Shelf, spot: &Spot, id: &str) -> Option<PathBuf> {
    match id {
        "ryu" => ryu(&spot.dir),
        "hedge" => program_in(&own_dir(shelf, id), "hedgemodmanager").or_else(|| crate::loaders::program(spot, id)),
        "samanager" => program_in(&own_dir(shelf, id), "samodmanager").or_else(|| crate::loaders::program(spot, id)),
        "reloaded" => crate::reloaded::home().map(|h| h.launcher),
        "scskiller" => crate::shaders::home().map(|h| h.join("SCSKiller.exe")),
        _ => None,
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Shown {
    id: &'static str,
    name: &'static str,
    how: How,
    /// `none`, `put` (la puso la app), `off` (la puso la app y está apagada) o `there` (ya estaba).
    state: &'static str,
    version: Option<String>,
    /// La piden casi todos los mods de este juego.
    main: bool,
    opens: bool,
}

pub(crate) fn shown(shelf: &Shelf, spot: &Spot, l: &List) -> Vec<Shown> {
    let mut ids = for_game(spot);
    for t in TOOLS.iter().filter(|t| t.how == How::Inside && !ids.contains(&t.id)).filter(|t| l.tool(t.id).is_some()).collect::<Vec<_>>() {
        ids.push(t.id);
    }
    ids.into_iter().filter_map(tool).map(|t| {
        let ours = l.tool(t.id);
        let opens = program(shelf, spot, t.id).is_some();
        let state = match (&ours, t.how) {
            (Some((_, true)), _) => "put",
            (Some(_), _) => "off",
            (None, How::App) if own_dir(shelf, t.id).join("version.txt").is_file() => "put",
            _ if found(spot, t.id) => "there",
            _ => "none",
        };
        let version = match t.how {
            How::App => std::fs::read_to_string(own_dir(shelf, t.id).join("version.txt")).ok(),
            _ => ours.and_then(|(n, _)| n.rsplit_once(' ').map(|p| p.1.to_string())),
        };
        Shown { id: t.id, name: t.name, how: t.how, state, version, main: is_main(t.id), opens }
    }).collect()
}

/// La herramienta que pide ese mod y el juego aún no tiene.
pub(crate) fn missing(spot: &Spot, files: &[String]) -> Option<&'static str> {
    let low: Vec<String> = files.iter().map(|f| format!("\\{}", f.to_lowercase())).collect();
    let any = |f: &dyn Fn(&str) -> bool| low.iter().any(|x| f(x));
    let brings = |n: &str| any(&|f| f.ends_with(n));
    let need = match family(&spot.name) {
        Some(f) => Some(f),
        None if crate::packs::is_re(&spot.root) => (any(&|f| f.contains("\\natives\\") || f.contains("\\reframework\\")) && !brings("\\dinput8.dll")).then_some("reframework"),
        None if any(&|f| f.ends_with(".asi")) => (!["\\dinput8.dll", "\\version.dll", "\\winmm.dll", "\\dsound.dll"].iter().any(|n| brings(n))).then_some("asi"),
        None if crate::gamefiles::is_unreal(&spot.root) => (any(&|f| f.ends_with("\\scripts\\main.lua") || f.contains("\\logicmods\\") || f.ends_with("\\dlls\\main.dll")) && !brings("\\dwmapi.dll")).then_some("ue4ss"),
        None => (any(&|f| f.ends_with(".dll")) && !brings("\\winhttp.dll") && !brings("\\version.dll")).then(|| for_game(spot).first().copied()).flatten(),
    }?;
    (tool(need)?.how != How::Page && !found(spot, need) && !["hedge", "samanager", "reloaded"].contains(&need)).then_some(need)
}

// ---------- REFramework ----------

const FW_CONFIG: &str = "re2_fw_config.txt";
/// Cargar archivos sueltos, y apuntar cuáles cargó en `LOG`.
const LOOSE: [&str; 2] = ["LooseFileLoader_Enabled", "LooseFileLoader_LogLooseFiles"];
const LOG: &str = "reframework_loose_files.txt";

/// REFramework trae apagado el cargar archivos sueltos, y así van muchos mods.
/// Dice si cambió algo.
fn loose_on(root: &Path) -> Res<bool> {
    let path = root.join(FW_CONFIG);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let want = LOOSE.map(|k| format!("{k}=true"));
    if want.iter().all(|w| text.lines().any(|l| l.replace(' ', "") == *w)) {
        return Ok(false);
    }
    let mut all: Vec<&str> = text.lines().filter(|l| !l.split_once('=').is_some_and(|(k, _)| LOOSE.contains(&k.trim()))).collect();
    all.extend(want.iter().map(String::as_str));
    std::fs::write(path, all.join("\n") + "\n").map_err(why)?;
    Ok(true)
}

/// Lo que REFramework apuntó la última vez que se abrió el juego: cuándo, y los archivos sueltos que cargó.
pub(crate) fn last_used(root: &Path) -> Option<(String, std::collections::BTreeSet<String>)> {
    let bytes = std::fs::read(root.join(LOG)).ok().filter(|b| b.len() < 50_000_000)?;
    let text = String::from_utf8_lossy(&bytes);
    // «[2027-01-01 08:54:12.862] [LooseFileLoader2] [info] natives/stm/…»
    let when = text.lines().next()?.strip_prefix('[')?.get(..19)?.to_string();
    let files = text.lines().filter_map(|l| {
        let p = l.splitn(4, "] ").nth(3)?.trim().to_lowercase().replace('/', "\\");
        Some(p[p.find("natives\\")?..].to_string())
    });
    Some((when, files.collect()))
}

/// Borra el archivo si solo tiene lo que escribió la app.
pub(crate) fn loose_off(root: &Path) {
    let path = root.join(FW_CONFIG);
    if std::fs::read_to_string(&path).is_ok_and(|t| t.lines().all(|l| LOOSE.iter().any(|k| l.trim() == format!("{k}=true")))) {
        let _ = std::fs::remove_file(path);
    }
}

/// Lo que falta hacer cuando se enciende un mod.
pub(crate) fn after(shelf: &Shelf, spot: &Spot) -> Res<()> {
    if crate::packs::is_re(&spot.root) && crate::packs::uses(&crate::packs::listed(shelf, &spot.root)?, "natives\\") {
        let l = crate::packs::listed(shelf, &spot.root)?;
        if loose_on(&spot.root)? || l.watched.is_empty() {
            crate::packs::watch(shelf, &spot.root, l)?;
        }
    }
    Ok(())
}

// ---------- Poner y abrir ----------

/// Archivos del paquete y dónde va cada uno, contado desde la carpeta del juego.
fn places(id: &str, all: &[String], exe_dir: &str) -> Vec<(String, String)> {
    let at = |f: &str| if exe_dir.is_empty() { f.to_string() } else { format!("{exe_dir}\\{f}") };
    let one = |to: String| all.iter().filter(|f| f.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("dinput8.dll"))).take(1).map(|f| (f.clone(), to.clone())).collect();
    match id {
        // Lo demás que trae solo sirve en realidad virtual.
        "reframework" => one("dinput8.dll".into()),
        "asi" => one(at("dinput8.dll")),
        _ => {
            // Una sola carpeta que lo envuelve todo: sobra.
            let first = all.first().and_then(|f| f.split_once('\\')).map(|p| format!("{}\\", p.0)).filter(|t| all.iter().all(|f| f.starts_with(t.as_str()))).unwrap_or_default();
            all.iter().filter(|f| !crate::packs::is_doc(f)).map(|f| (f.clone(), at(&f[first.len()..]))).collect()
        }
    }
}

fn put(shelf: &Shelf, spot: &Spot, id: &str) -> Res<()> {
    let t = tool(id).filter(|t| t.how != How::Page).ok_or("not_allowed")?;
    tell("search", 0, 0);
    let json = crate::net::get_bytes(t.api).map_err(|_| "network")?;
    let source = release(&json, |n| fits(id, n, spot.wide)).ok_or("mod_changed")?;
    let end = if source.url.ends_with(".exe") { ".exe" } else { ".zip" };
    let file = shelf.fetch(id, &source, end)?;
    match t.how {
        How::Setup => {
            tell("installer", 0, 0);
            if crate::commands::shell_start(&file, "", None) { Ok(()) } else { Err("cancelled") }
        }
        How::App => {
            let dir = own_dir(shelf, id);
            std::fs::create_dir_all(&dir).map_err(why)?;
            if end == ".exe" {
                std::fs::copy(&file, dir.join("HedgeModManager.exe")).map_err(why)?;
            } else {
                crate::packs::unpack(&file, &dir)?;
            }
            std::fs::write(dir.join("version.txt"), &source.version).map_err(why)
        }
        _ => {
            let stage = shelf.stage()?;
            crate::packs::unpack(&file, &stage)?;
            let mut all = vec![];
            list_files(&stage, &stage, &mut all)?;
            let exe_dir = spot.dir.strip_prefix(&spot.root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let files = places(id, &all, &exe_dir);
            if files.is_empty() {
                return Err("mod_changed");
            }
            tell("copy", 0, 0);
            let r = crate::packs::put_tool(shelf, spot, id, &format!("{} {}", t.name, source.version), &stage, &files);
            let _ = std::fs::remove_dir_all(&stage);
            r?;
            after(shelf, spot)
        }
    }
}

#[tauri::command]
pub async fn kit_put(game: String, exe: String, id: String, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        if tool(&id).is_some_and(|t| t.how == How::Inside) {
            spot.accepted(shelf, accept)?;
        }
        put(shelf, spot, &id)
    })
    .await
}

#[tauri::command]
pub async fn kit_open(game: String, exe: String, id: String, app: AppHandle) -> Result<(), String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let p = program(shelf, spot, &id).ok_or("kit_gone")?;
        if crate::commands::shell_start(&p, "", p.parent()) { Ok(()) } else { Err("failed") }
    })
    .await
}

#[cfg(test)]
#[path = "kit_tests.rs"]
mod tests;
