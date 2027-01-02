//! Juegos que añade el usuario: un programa suelto o una carpeta llena de juegos.
//! `data/exes.tsv` dice de qué juego es cada programa. No se cambia nada de esas carpetas.

use crate::library::{game, never, skip_folder, Game, Store};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};

// ---------- De qué juego es un programa ----------

struct Row {
    app: &'static str,
    name: &'static str,
    folders: &'static str,
}

static ROWS: LazyLock<HashMap<&'static str, Vec<Row>>> = LazyLock::new(|| {
    let mut all: HashMap<_, Vec<Row>> = HashMap::new();
    for l in include_str!("../data/exes.tsv").lines() {
        let mut p = l.split('\t');
        if let (Some(exe), Some(app), Some(name)) = (p.next(), p.next(), p.next()) {
            all.entry(exe).or_default().push(Row { app, name, folders: p.next().unwrap_or_default() });
        }
    }
    all
});

/// Por el nombre de su carpeta: muchos juegos se abren con otro programa que el de la lista.
static NAMES: LazyLock<HashMap<String, Option<(&'static str, &'static str)>>> = LazyLock::new(|| {
    let mut all: HashMap<String, Option<(&str, &str)>> = HashMap::new();
    for r in ROWS.values().flatten() {
        for n in std::iter::once(r.name).chain(r.folders.split('|')).map(plain).filter(|n| n.chars().count() > 3) {
            // Dos juegos con el mismo nombre: no se sabe cuál es.
            all.entry(n).and_modify(|x| *x = x.filter(|x| x.1 == r.app && x.0 == r.name)).or_insert(Some((r.name, r.app)));
        }
    }
    all
});

/// Carpetas corrientes que también son el nombre de algún juego.
const PLACES: &[&str] = &["games", "juegos", "steam", "steamlibrary", "common", "downloads", "descargas", "desktop", "escritorio", "documents", "documentos", "users", "programs", "programfiles", "programfilesx86", "binaries", "content", "data", "tools", "build", "mods", "backup", "epicgames", "goggames", "emulators", "emuladores", "onedrive", "temp", "portable", "windowsnoeditor", "windowsapps", "xboxgames", "steamapps"];

/// Nombres que usan muchos programas distintos: sin su carpeta no dicen nada.
const COMMON: &[&str] = &["game", "start", "launcher", "main", "play", "client", "player", "app", "win", "windows", "run", "nw", "javaw", "java", "python", "pythonw", "dosbox", "scummvm", "engine", "demo", "application", "program", "loader", "release", "retroarch", "ui", "default", "test", "x64", "win64"];

#[derive(Debug, PartialEq, Clone)]
pub(crate) struct Known {
    pub name: String,
    pub app: Option<String>,
    /// La carpeta del juego, si se llama como él.
    dir: Option<PathBuf>,
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub(crate) fn identify(exe: &Path) -> Option<Known> {
    let stem = exe.file_stem()?.to_str()?.to_lowercase();
    let stem = ["-win64-shipping", "-wingdk-shipping", "-win32-shipping"].iter().find_map(|e| stem.strip_suffix(e)).unwrap_or(&stem);
    let rows = ROWS.get(stem).map(Vec::as_slice).unwrap_or_default();
    let of = |r: &Row, dir: Option<PathBuf>| Known { name: r.name.into(), app: (!r.app.is_empty()).then(|| r.app.into()), dir };
    // Su carpeta manda: hay programas de juegos distintos que se llaman igual.
    for dir in exe.ancestors().skip(1) {
        let Some(folder) = dir.file_name().map(|n| plain(&n.to_string_lossy())).filter(|f| f.len() > 1) else { continue };
        // «Resident Evil 4 (2023)» y «Resident Evil 4 v1.2» son el mismo nombre con algo detrás.
        let called = |r: &&Row| std::iter::once(r.name).chain(r.folders.split('|')).any(|n| plain(n) == folder);
        if let Some(r) = rows.iter().find(called) {
            return Some(of(r, Some(dir.to_path_buf())));
        }
    }
    let app = exe.ancestors().skip(1).take(4).find_map(|d| std::fs::read_to_string(d.join("steam_appid.txt")).ok());
    if let Some(r) = app.and_then(|a| rows.iter().find(|r| !r.app.is_empty() && r.app == a.trim())) {
        return Some(of(r, None));
    }
    let folder = exe.ancestors().skip(1).take(6).find_map(|d| {
        let n = plain(&d.file_name()?.to_string_lossy());
        if COMMON.contains(&n.as_str()) || PLACES.contains(&n.as_str()) {
            return None;
        }
        NAMES.get(&n).copied().flatten().map(|(name, app)| Known { name: name.into(), app: (!app.is_empty()).then(|| app.into()), dir: Some(d.into()) })
    });
    if folder.is_some() {
        return folder;
    }
    (rows.len() == 1 && stem.chars().count() > 2 && !COMMON.contains(&stem)).then(|| of(&rows[0], None))
}

/// La carpeta del juego: la de su nombre o, si no se sabe, la que queda al salir de `Binaries\Win64` y parecidas.
fn home(exe: &Path, known: Option<&Known>) -> PathBuf {
    if let Some(d) = known.and_then(|k| k.dir.clone()) {
        return d;
    }
    let mut dir = exe.parent().unwrap_or(exe);
    let mut unreal = false;
    while let Some(up) = dir.parent().filter(|u| u.file_name().is_some()) {
        let name = dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if !["binaries", "bin", "win64", "win32", "wingdk", "x64", "x86", "bin64", "bin32", "retail", "release", "system"].contains(&name.as_str()) {
            break;
        }
        unreal |= name == "binaries";
        dir = up;
    }
    match dir.parent() {
        Some(up) if unreal && up.join("Engine").is_dir() => up.into(),
        _ => dir.into(),
    }
}

// ---------- Lo que añadió el usuario ----------

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Book {
    games: Vec<Mine>,
    folders: Vec<PathBuf>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Mine {
    exe: PathBuf,
    /// Lo escribió el usuario, o es el de la lista.
    name: String,
    #[serde(default)]
    app: Option<String>,
}

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
/// Lo encontrado en las carpetas: recorrerlas cuesta, y la lista se pide a menudo.
static FOUND: Mutex<Option<Vec<Game>>> = Mutex::new(None);

pub(crate) fn start(root: PathBuf) {
    let _ = ROOT.set(root);
}

fn read(root: &Path) -> Result<Book, &'static str> {
    match std::fs::read(root.join("juegos.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|_| "add_failed"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Book::default()),
        Err(_) => Err("add_failed"),
    }
}

fn change<T>(root: &Path, f: impl FnOnce(&mut Book) -> Result<T, &'static str>) -> Result<T, &'static str> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut b = read(root)?;
    let r = f(&mut b)?;
    std::fs::create_dir_all(root).map_err(|_| "add_failed")?;
    crate::changes::write_atomic(&root.join("juegos.json"), &serde_json::to_vec_pretty(&b).map_err(|_| "add_failed")?).map_err(|_| "add_failed")?;
    Ok(r)
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn entry(exe: &Path, name: String, app: Option<String>, known: Option<&Known>, by: Added) -> Game {
    Game { known: vec![exe.into()], app, added: Some(by), alone: known.is_none_or(|k| k.dir.is_none()), ..game(name, Store::Added, home(exe, known)) }
}

/// De dónde salió.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Added {
    Hand,
    Folder,
}

const DEEP: usize = 5;
const MAX_LOOKED: usize = 4000;

/// Los juegos reconocidos de una carpeta: uno por cada carpeta de dentro.
fn scan(top: &Path) -> Vec<Game> {
    let mut out: Vec<Game> = vec![];
    let mut queue = std::collections::VecDeque::from([(top.to_path_buf(), 0)]);
    let mut looked = 0;
    while let Some((dir, depth)) = queue.pop_front() {
        looked += 1;
        if looked > MAX_LOOKED {
            break;
        }
        // Dentro de un juego ya reconocido no hay otro.
        if out.iter().any(|g| dir.starts_with(&g.dir) && g.dir != top) {
            continue;
        }
        let mut subs = vec![];
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (Ok(kind), name) = (e.file_type(), e.file_name().to_string_lossy().to_lowercase()) else { continue };
            if kind.is_dir() {
                if depth < DEEP && !skip_folder(&name) {
                    subs.push((e.path(), depth + 1));
                }
            } else if let Some(k) = name.strip_suffix(".exe").filter(|s| !never(s)).and_then(|_| identify(&e.path())) {
                // Sin una carpeta con su nombre, un parecido casual no basta.
                let sure = k.dir.as_ref().is_some_and(|d| d.starts_with(top)) || k.app.is_some();
                if sure && !out.iter().any(|g| g.name == k.name) {
                    out.push(entry(&e.path(), k.name.clone(), k.app.clone(), Some(&k), Added::Folder));
                }
            }
        }
        queue.extend(subs);
    }
    out
}

fn games_in(root: &Path, again: bool) -> Vec<Game> {
    let Ok(b) = read(root) else { return vec![] };
    let mut out: Vec<Game> = b.games.into_iter().filter(|m| m.exe.is_file()).map(|m| {
        let k = identify(&m.exe);
        entry(&m.exe, m.name, m.app, k.as_ref(), Added::Hand)
    }).collect();
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if again || found.is_none() {
        *found = Some(b.folders.iter().flat_map(|f| scan(f)).collect());
    }
    out.extend(found.iter().flatten().cloned());
    out
}

/// Lo añadido. `again` vuelve a recorrer las carpetas.
pub(crate) fn games(again: bool) -> Vec<Game> {
    ROOT.get().map(|r| games_in(r, again)).unwrap_or_default()
}

// ---------- Órdenes de la pantalla ----------

#[derive(Serialize, Debug)]
pub struct Done {
    /// El de la lista. Puede ser el de una tienda, si el programa era suyo.
    id: String,
    name: String,
    /// Está en la lista de juegos conocidos.
    known: bool,
}

fn put(root: &Path, exe: PathBuf) -> Result<Done, &'static str> {
    let stem = exe.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let is_exe = exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let file = exe.file_name().unwrap_or_default().to_string_lossy().to_string();
    if !is_exe || crate::gamefiles::off_limits(&exe) || never(&stem.to_lowercase()) || crate::share::game_name(&file).is_none() {
        return Err("add_not_game");
    }
    let k = identify(&exe);
    let name = k.as_ref().map_or_else(|| tidy(&stem, &home(&exe, None)), |k| k.name.clone());
    change(root, |b| {
        b.games.retain(|m| !same(&m.exe, &exe));
        b.games.push(Mine { exe: exe.clone(), name: name.clone(), app: k.as_ref().and_then(|k| k.app.clone()) });
        Ok(())
    })?;
    Ok(Done { id: String::new(), name, known: k.is_some() })
}

/// Sin estar en la lista, lo más parecido a un nombre: la carpeta si se parece al programa, o el programa.
fn tidy(stem: &str, dir: &Path) -> String {
    let folder = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (f, s) = (plain(&folder), plain(stem));
    if COMMON.contains(&s.as_str()) || (s.len() > 2 && f.contains(&s)) { folder } else { stem.to_string() }
}

async fn job<T: Send + 'static>(f: impl FnOnce(&Path) -> Result<T, &'static str> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(ROOT.get().ok_or("add_failed")?)).await.map_err(|_| "add_failed")?.map_err(String::from)
}

/// El usuario señala el programa de un juego. `None` si lo cierra sin elegir.
#[tauri::command]
pub async fn game_add(window: tauri::WebviewWindow) -> Result<Option<Done>, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    job(move |root| crate::gamefiles::ask_file(owner, None, crate::gamefiles::Ask::Program).map(|p| {
        let done = put(root, p.clone())?;
        crate::library::refresh();
        let (id, name) = crate::library::owner(&p).ok_or("add_failed")?;
        Ok(Done { id, name, ..done })
    }).transpose()).await
}

/// El usuario señala una carpeta con juegos. Devuelve cuántos se reconocieron.
#[tauri::command]
pub async fn games_add_folder(window: tauri::WebviewWindow) -> Result<Option<usize>, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    job(move |root| {
        let Some(dir) = crate::gamefiles::ask_file(owner, None, crate::gamefiles::Ask::Folder) else { return Ok(None) };
        if crate::gamefiles::off_limits(&dir) || dir.parent().is_none() {
            return Err("add_folder");
        }
        let n = scan(&dir).len();
        if n > 0 {
            change(root, |b| {
                b.folders.retain(|f| !same(f, &dir));
                b.folders.push(dir.clone());
                Ok(())
            })?;
        }
        Ok(Some(n))
    })
    .await
}

/// Cambia el nombre de un juego añadido o, sin nombre, lo quita de la lista. El juego no se toca.
#[tauri::command]
pub async fn game_added_set(id: String, name: Option<String>) -> Result<(), String> {
    job(move |root| {
        let g = crate::library::added(&id).ok_or("game_gone")?;
        let exe = g.known.first().ok_or("game_gone")?;
        edit(root, exe, name)
    })
    .await
}

fn edit(root: &Path, exe: &Path, name: Option<String>) -> Result<(), &'static str> {
    let name = name.map(|n| n.trim().to_string());
    if name.as_ref().is_some_and(|n| n.is_empty() || n.chars().count() > 80 || n.chars().any(char::is_control)) {
        return Err("add_name");
    }
    change(root, |b| {
        let at = b.games.iter().position(|m| same(&m.exe, exe));
        match (name, at) {
            (Some(n), Some(k)) => {
                // Con otro nombre ya no es el juego de la lista: su número tampoco vale.
                let app = identify(exe).filter(|k| crate::gamematch::rank(&n, &k.name).is_some()).and_then(|k| k.app);
                b.games[k].app = app;
                b.games[k].name = n;
            }
            (Some(n), None) => b.games.push(Mine { exe: exe.into(), name: n, app: identify(exe).and_then(|k| k.app) }),
            (None, Some(k)) => {
                b.games.remove(k);
            }
            // Salió de una carpeta: se deja de mirar esa carpeta.
            (None, None) => b.folders.retain(|f| !exe.starts_with(f)),
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn exe(p: PathBuf) -> PathBuf {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"MZ").unwrap();
        p
    }

    #[test]
    fn a_program_tells_its_game() {
        let d = tempfile::tempdir().unwrap();
        let of = |p: &str| identify(&exe(d.path().join(p)));
        assert_eq!(of(r"juegos\P3R\P3R.exe").unwrap().name, "Persona 3 Reload");
        // En cualquier carpeta, y el ejecutable de verdad de Unreal también.
        assert_eq!(of(r"x\P3R-Win64-Shipping.exe").unwrap().app.as_deref(), Some("2161700"));
        // Tres juegos usan sb.exe: decide la carpeta.
        assert_eq!(of(r"Stellar Blade\SB.exe").unwrap().name, "Stellar Blade");
        assert_eq!(of(r"otra\SB.exe"), None);
        fs::write(d.path().join("otra").join("steam_appid.txt"), "3489700\n").unwrap();
        assert_eq!(identify(&d.path().join(r"otra\SB.exe")).unwrap().name, "Stellar Blade");
        assert!(of(r"otra\game.exe").is_none() && of(r"otra\no-existe-este.exe").is_none());
    }

    #[test]
    fn games_are_added_renamed_and_taken_away() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("app");
        let p3r = exe(d.path().join(r"P3R\P3R\Binaries\Win64\P3R.exe"));
        let own = exe(d.path().join(r"Mi Juego\bin\mijuego.exe"));
        assert!(put(&root, p3r.clone()).unwrap().known);
        let b = put(&root, own.clone()).unwrap();
        assert_eq!((b.known, b.name.as_str()), (false, "Mi Juego"));
        let all = games_in(&root, true);
        assert_eq!(all.iter().map(|g| (g.name.as_str(), g.dir.file_name().unwrap().to_str().unwrap(), g.alone)).collect::<Vec<_>>(), [("Persona 3 Reload", "P3R", false), ("Mi Juego", "Mi Juego", true)]);
        edit(&root, &own, Some(" Otro ".into())).unwrap();
        assert_eq!(games_in(&root, false)[1].name, "Otro");
        assert_eq!(edit(&root, &own, Some(" ".into())), Err("add_name"));
        edit(&root, &p3r, None).unwrap();
        assert_eq!(games_in(&root, false).len(), 1);
        assert!(p3r.is_file());
        for bad in ["setup.exe", "obs64.exe", "nota.txt"] {
            assert_eq!(put(&root, exe(d.path().join(bad))).unwrap_err(), "add_not_game", "{bad}");
        }
    }

    #[test]
    fn a_folder_gives_only_what_is_known() {
        let d = tempfile::tempdir().unwrap();
        let top = d.path().join("Juegos");
        exe(top.join(r"Persona 3 Reload\P3R.exe"));
        exe(top.join(r"Persona 3 Reload\P3R\Binaries\Win64\P3R-Win64-Shipping.exe"));
        exe(top.join(r"Stellar Blade\SB.exe"));
        exe(top.join(r"Raro\raro-del-todo.exe"));
        let mut names: Vec<String> = scan(&top).into_iter().map(|g| g.name).collect();
        names.sort();
        assert_eq!(names, ["Persona 3 Reload", "Stellar Blade"]);
    }

    /// Cuántos de los juegos de este PC reconoce por su programa (solo lectura).
    #[test]
    #[ignore]
    fn live_known() {
        let (mut yes, mut no, mut bad) = (0, 0, 0);
        for (name, exe) in crate::library::with_programs() {
            match identify(&exe) {
                Some(k) if crate::gamematch::rank(&name, &k.name).is_some() => yes += 1,
                Some(k) => { bad += 1; println!("DISTINTO {name} -> {} ({})", k.name, exe.file_name().unwrap().to_string_lossy()) }
                None => { no += 1; println!("no {name} ({})", exe.file_name().unwrap().to_string_lossy()) }
            }
        }
        println!("bien {yes}, sin reconocer {no}, distintos {bad}");
    }
}
