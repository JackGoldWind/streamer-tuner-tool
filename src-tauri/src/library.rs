//! Juegos instalados de cualquier tienda y qué programa abre cada uno (solo lectura).
//! La pantalla recibe un identificador, nunca rutas.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use sha2::{Digest, Sha256};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};

use crate::share::game_name;
use crate::steam;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Ubisoft,
    Ea,
    Xbox,
    BattleNet,
    Riot,
    Rockstar,
    /// Una instalación de Minecraft: Java Edition.
    Minecraft,
    /// Lo reconoció la Barra de juegos de Windows.
    Windows,
    /// Lo añadió el usuario.
    Added,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Game {
    pub(crate) name: String,
    pub(crate) store: Store,
    pub(crate) dir: PathBuf,
    /// Programas que la tienda o Windows ya dicen que son los del juego.
    pub(crate) known: Vec<PathBuf>,
    /// Número del juego en Steam, para su carátula.
    pub(crate) app: Option<String>,
    pub(crate) played: Option<u64>,
    /// Dirección con la que Epic lo abre.
    pub(crate) address: Option<String>,
    pub(crate) added: Option<crate::added::Added>,
    /// Su carpeta puede tener otras cosas: solo valen los programas de `known`.
    pub(crate) alone: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Installed {
    id: String,
    name: String,
    store: Store,
    /// Última vez que se jugó, en segundos desde 1970; solo lo dice Steam.
    played: Option<u64>,
    added: Option<crate::added::Added>,
}

// ---------- Registro ----------

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn reg_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` y `bytes` viven durante la llamada y `bytes` dice su tamaño real.
    let rc = unsafe { RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut bytes)) };
    if rc.0 != 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
    (!s.trim().is_empty()).then(|| s.trim().to_string())
}

fn reg_children(root: HKEY, key: &str) -> Vec<String> {
    let path = wide(key);
    let mut h = HKEY::default();
    let mut out = Vec::new();
    // SAFETY: la clave se abre solo para leer y se cierra al final; el búfer vive en cada llamada.
    unsafe {
        if RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, KEY_READ, &mut h).0 != 0 {
            return out;
        }
        for i in 0..10_000 {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            if RegEnumKeyExW(h, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None).0 != 0 {
                break;
            }
            out.push(format!("{key}\\{}", String::from_utf16_lossy(&buf[..len as usize])));
        }
        let _ = RegCloseKey(h);
    }
    out
}

// ---------- Tiendas ----------

fn path(s: &str) -> PathBuf {
    PathBuf::from(s.trim().trim_matches('"').replace('/', "\\"))
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|l| l.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

pub(crate) fn game(name: impl Into<String>, store: Store, dir: PathBuf) -> Game {
    Game { name: name.into(), store, dir, known: Vec::new(), app: None, played: None, address: None, added: None, alone: store == Store::Windows }
}

/// Herramientas que Steam lista como si fueran juegos.
fn steam_tool(name: &str) -> bool {
    let n = name.to_lowercase();
    ["steamworks common", "proton ", "steam linux runtime", "steamvr", "dedicated server", "soundtrack"].iter().any(|x| n.contains(x))
}

fn steam_games() -> Vec<Game> {
    let all = steam::steam_root().map(|r| steam::installed_games(&r)).unwrap_or_default();
    let named = |g: steam::SteamGame| {
        // Algunas fichas solo traen el número: la carpeta dice más.
        let name = if g.name.starts_with("appid_") { folder_name(&g.install_dir) } else { g.name };
        Game { app: Some(g.app_id), played: g.played, ..game(name, Store::Steam, g.install_dir) }
    };
    all.into_iter().map(named).filter(|g| !steam_tool(&g.name)).collect()
}

/// Ficha `.item` del lanzador de Epic.
fn epic_item(text: &str) -> Option<Game> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let get = |k| v.get(k).and_then(|x| x.as_str()).filter(|s| !s.is_empty());
    let dir = path(get("InstallLocation")?);
    let known = get("LaunchExecutable").map(|e| dir.join(path(e))).into_iter().collect();
    let plain = |k| get(k).filter(|s: &&str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)));
    let address = plain("CatalogNamespace").zip(plain("CatalogItemId")).zip(plain("AppName")).map(|((n, i), a)| format!("com.epicgames.launcher://apps/{n}%3A{i}%3A{a}?action=launch&silent=true"));
    Some(Game { known, address, ..game(get("DisplayName")?, Store::Epic, dir) })
}

fn epic_games(program_data: &Path, program_files: &Path) -> Vec<Game> {
    let items = std::fs::read_dir(program_data.join(r"Epic\EpicGamesLauncher\Data\Manifests")).map(|l| l.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    let mut out: Vec<Game> = items.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("item"))).filter_map(|p| epic_item(&std::fs::read_to_string(p).ok()?)).collect();
    // Sin fichas (lanzador reinstalado) quedan las carpetas de siempre.
    let tools = ["launcher", "directxredist", "epic online services"];
    out.extend(subfolders(&program_files.join("Epic Games")).into_iter().filter(|d| !tools.contains(&folder_name(d).to_lowercase().as_str())).map(|d| game(folder_name(&d), Store::Epic, d)));
    out
}

fn gog_games() -> Vec<Game> {
    let one = |key: String| {
        let get = |n| reg_text(HKEY_LOCAL_MACHINE, &key, n);
        // Los DLC salen aparte y dependen de otro juego.
        if get("dependsOn").is_some() {
            return None;
        }
        Some(Game { known: get("exe").map(|e| path(&e)).into_iter().collect(), ..game(get("gameName")?, Store::Gog, path(&get("path")?)) })
    };
    reg_children(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\Games").into_iter().filter_map(one).collect()
}

fn ubisoft_games() -> Vec<Game> {
    let keys = reg_children(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs");
    keys.iter().filter_map(|k| reg_text(HKEY_LOCAL_MACHINE, k, "InstallDir")).map(|d| path(&d)).map(|d| game(folder_name(&d), Store::Ubisoft, d)).collect()
}

/// Tienda a la que pertenece un programa desinstalable, por quien lo desinstala.
fn store_of_uninstaller(command: &str) -> Option<Store> {
    let c = command.to_lowercase().replace('/', "\\");
    if c.contains("blizzard uninstaller.exe") {
        return (!c.contains("--uid=battle.net")).then_some(Store::BattleNet);
    }
    if c.contains("\\eainstaller\\") {
        return Some(Store::Ea);
    }
    (c.contains("rockstar games\\launcher") && c.contains("uninstall=")).then_some(Store::Rockstar)
}

/// Battle.net, EA y Rockstar solo dejan rastro en la lista de programas de Windows.
fn uninstall_games() -> Vec<Game> {
    let lists = [(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"), (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"), (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall")];
    let one = |root, key: &str| {
        let get = |n| reg_text(root, key, n);
        Some(game(get("DisplayName")?, store_of_uninstaller(&get("UninstallString")?)?, path(&get("InstallLocation")?)))
    };
    lists.iter().flat_map(|(root, list)| reg_children(*root, list).into_iter().filter_map(move |k| one(*root, &k))).collect()
}

fn riot_games(program_data: &Path) -> Vec<Game> {
    let client = std::fs::read_to_string(program_data.join(r"Riot Games\RiotClientInstalls.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.get("rc_default")?.as_str().map(path));
    // …\Riot Games\Riot Client\RiotClientServices.exe: los juegos están al lado.
    let Some(root) = client.as_deref().and_then(Path::parent).and_then(Path::parent).map(Path::to_path_buf) else { return Vec::new() };
    if folder_name(&root).to_lowercase() != "riot games" {
        return Vec::new();
    }
    subfolders(&root).into_iter().filter(|d| !folder_name(d).eq_ignore_ascii_case("Riot Client")).map(|d| game(folder_name(&d), Store::Riot, d)).filter(|g| !programs(g).is_empty()).collect()
}

/// `.GamingRoot`: "RGBX", número de carpetas y sus nombres en UTF-16.
fn gaming_folders(bytes: &[u8]) -> Vec<String> {
    let Some(rest) = bytes.strip_prefix(b"RGBX").and_then(|b| b.get(4..)) else { return Vec::new() };
    let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    units.split(|c| *c == 0).map(String::from_utf16_lossy).filter(|s| !s.is_empty() && !s.contains("..")).collect()
}

/// Valor de un atributo en el `MicrosoftGame.config`, después de `tag`.
fn attribute(xml: &str, tag: &str, name: &str) -> Option<String> {
    let from = xml.find(&format!("<{tag} "))?;
    let element = &xml[from..from + xml[from..].find('>')?];
    let at = element.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = &element[at..at + element[at..].find('"')?];
    (!value.is_empty() && !value.starts_with("ms-resource")).then(|| value.replace("&amp;", "&").replace("&apos;", "'"))
}

fn xbox_game(dir: &Path) -> Option<Game> {
    xbox_at(dir, dir.join("Content"))
}

fn xbox_at(dir: &Path, content: PathBuf) -> Option<Game> {
    let config = std::fs::read_to_string(content.join("MicrosoftGame.config")).ok()?;
    let known: Vec<PathBuf> = attribute(&config, "Executable", "Name").map(|e| content.join(path(&e))).into_iter().collect();
    let bedrock = known_as(&known, "minecraft.windows.exe").then(crate::minecraft::bedrock).flatten();
    // Bedrock guarda sus paquetes en la carpeta del usuario.
    Some(Game { known, ..game(attribute(&config, "ShellVisuals", "DefaultDisplayName").unwrap_or_else(|| folder_name(dir)), Store::Xbox, bedrock.unwrap_or(content)) })
}

fn known_as(known: &[PathBuf], exe: &str) -> bool {
    known.iter().any(|k| folder_name(k).eq_ignore_ascii_case(exe))
}

fn minecraft_games() -> Vec<Game> {
    crate::minecraft::homes().into_iter().map(|h| Game { known: crate::minecraft::java_for(&h.dir).into_iter().collect(), ..game(h.name, Store::Minecraft, h.dir) }).collect()
}

/// El lanzador no es un juego, y lo de la tienda sobra si ya se ve la instalación de verdad.
fn without_launchers(mut all: Vec<Game>) -> Vec<Game> {
    let java = all.iter().any(|g| g.store == Store::Minecraft && crate::minecraft::is_official(&g.dir));
    all.retain(|g| g.store != Store::Xbox || !(g.name == "Minecraft Launcher" || (java && crate::minecraft::is_stub(&g.dir))));
    all
}

fn xbox_games() -> Vec<Game> {
    let drives = (b'A'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char)));
    // Los juegos de la tienda que admiten mods podían ir antes a esta otra carpeta.
    let old = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("ModifiableWindowsApps")).map(|p| subfolders(&p)).unwrap_or_default();
    let mut out: Vec<Game> = old.into_iter().filter_map(|d| xbox_at(&d, d.clone())).collect();
    out.extend(drives.flat_map(|d| std::fs::read(d.join(".GamingRoot")).map(|b| gaming_folders(&b)).unwrap_or_default().into_iter().map(move |f| d.join(f))).flat_map(|f| subfolders(&f)).filter_map(|d| xbox_game(&d)));
    out
}

/// Programas que la Barra de juegos de Windows ha visto funcionar como juegos.
fn seen_by_windows() -> Vec<PathBuf> {
    let keys = reg_children(HKEY_CURRENT_USER, r"System\GameConfigStore\Children");
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    keys.iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, k, "MatchedExeFullPath")).map(|p| path(&p)).filter(|p| {
        let full = p.to_string_lossy().to_lowercase();
        !full.starts_with(&windows) && !full.contains("oculus-client") && p.is_file()
    }).collect()
}

fn low(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string()
}

/// Une las listas: sin carpetas repetidas ni desaparecidas, y con lo que vio Windows en su juego.
fn merge(all: Vec<Game>, seen: Vec<PathBuf>) -> Vec<Game> {
    let mut dirs = HashSet::new();
    let (mine, shops): (Vec<Game>, Vec<Game>) = all.into_iter().partition(|g| g.store == Store::Added);
    let mut out: Vec<Game> = shops.into_iter().filter(|g| !g.name.trim().is_empty() && g.dir.is_dir() && dirs.insert(low(&g.dir))).collect();
    let mut exes = HashSet::new();
    for g in mine {
        let Some(exe) = g.known.first().cloned().filter(|e| exes.insert(low(e))) else { continue };
        // El de una tienda ya está en la lista: solo se aprende su programa.
        match out.iter_mut().find(|o| o.store != Store::Added && low(&exe).starts_with(&(low(&o.dir) + "\\"))) {
            Some(o) => o.known.insert(0, exe),
            None => out.push(g),
        }
    }
    let mut loose: HashMap<String, Game> = HashMap::new();
    for exe in seen {
        let full = low(&exe);
        if crate::minecraft::is_java(&exe) || out.iter().any(|g| crate::minecraft::is_craft(&g.dir) && g.known.iter().any(|k| low(k) == full)) {
            continue;
        }
        if let Some(g) = out.iter_mut().filter(|g| if g.alone { g.known.iter().any(|k| low(k) == full) } else { full.starts_with(&(low(&g.dir) + "\\")) }).max_by_key(|g| g.dir.as_os_str().len()) {
            g.known.push(exe);
        } else if let (Some(dir), false) = (exe.parent(), full.contains("\\steamapps\\common\\")) {
            let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let found = crate::added::identify(&exe);
            let (name, app) = found.map_or((name, None), |k| (k.name, k.app));
            loose.entry(full).or_insert_with(|| Game { known: vec![exe.clone()], app, ..game(name, Store::Windows, dir.to_path_buf()) });
        }
    }
    out.extend(loose.into_values());
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

fn all() -> Vec<Game> {
    all_with(crate::added::games(false))
}

fn all_with(mine: Vec<Game>) -> Vec<Game> {
    let var = |k: &str, or: &str| PathBuf::from(std::env::var_os(k).unwrap_or_else(|| or.into()));
    let (data, files) = (var("ProgramData", r"C:\ProgramData"), var("ProgramFiles", r"C:\Program Files"));
    merge(without_launchers([steam_games(), epic_games(&data, &files), gog_games(), ubisoft_games(), uninstall_games(), riot_games(&data), xbox_games(), minecraft_games(), mine].concat()), seen_by_windows())
}

// ---------- Programa principal ----------

const MAX_DEPTH: usize = 7;
const MAX_FOLDERS: usize = 1500;
const MAX_SHOWN: usize = 12;

/// Instaladores, avisos de fallo y antitrampas: nunca son el juego.
pub(crate) fn never(stem: &str) -> bool {
    ["unins", "crash", "redist", "setup", "install", "easyanticheat", "eac_", "beservice", "battleye", "webhelper", "cefprocess", "cefsharp", "ue4prereq", "ueprereq", "dxsetup", "reportclient", "bugreport", "touchup", "cleanup", "dotnet", "notification_helper", "quicksfv", "7z", "unrealcef", "createdump", "jabswitch", "bssnd", "bugsplat", "oculus", "vconsole", "updater", "ffmpeg", "steamerrorreporter"].iter().any(|x| stem.contains(x))
}

pub(crate) fn skip_folder(name: &str) -> bool {
    let n = name.to_lowercase();
    ["_commonredist", "commonredist", "redist", "directx", "easyanticheat", "battleye", "__installer", "dotnet", "mono", "extras", "thirdparty", "crashreporter", "node_modules", "locales"].iter().any(|x| n.contains(x))
}

/// Palabras y siglas del nombre: "Persona 3 Reload" → ["persona3reload", "p3r"].
fn spellings(name: &str) -> [String; 2] {
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    [words.concat(), words.iter().filter_map(|w| w.chars().next()).collect()]
}

fn score(rel: &Path, size: u64, name: &str) -> i64 {
    let stem = rel.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let place = rel.to_string_lossy().to_lowercase();
    let plain: String = stem.chars().filter(|c| c.is_alphanumeric()).collect();
    let [full, short] = spellings(name);
    let mut n = (size / 1_000_000).min(60) as i64;
    if stem.contains("-shipping") {
        n += 120;
    } else if place.contains(r"binaries\win64\") {
        n += 60;
    }
    if plain.len() >= 3 && (full.contains(&plain) || plain.contains(&full)) {
        n += 50;
    } else if short.len() >= 2 && plain.starts_with(&short) {
        n += 30;
    }
    if ["launcher", "config", "settings", "editor", "server", "benchmark", "tool", "helper", "service", "viewer", "language", "trainer", "patch", "mod organizer", "modorganizer", "modmanager", "x360ce", "backup", "original", "uploader", "downloader", "artbook", "art book", "soundtrack", "sound and art", "skif_", "nvse_", "skse", "java"].iter().any(|x| stem.contains(x)) {
        n -= 100;
    }
    if place.contains("win32") || place.contains("x86") {
        n -= 20;
    }
    n - 4 * rel.components().count() as i64
}

/// Programas del juego, el más probable primero.
fn ranked(g: &Game) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(i64, String, PathBuf)> = Vec::new();
    let mut add = |exe: &Path, bonus: i64| {
        let Ok(meta) = exe.metadata() else { return };
        let Some(name) = exe.file_name().and_then(|n| game_name(&n.to_string_lossy())) else { return };
        found.push((bonus + score(exe.strip_prefix(&g.dir).unwrap_or(exe), meta.len(), &g.name), name, exe.to_path_buf()));
    };
    for exe in &g.known {
        add(exe, 200);
    }
    // En «visto por Windows» la carpeta puede ser cualquiera: vale solo ese programa.
    let mut queue = VecDeque::from(if g.alone || crate::minecraft::is_craft(&g.dir) { vec![] } else { vec![(g.dir.clone(), 0)] });
    let mut visited = 0;
    while let Some((dir, depth)) = queue.pop_front() {
        visited += 1;
        if visited > MAX_FOLDERS {
            break;
        }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (Ok(kind), name) = (e.file_type(), e.file_name().to_string_lossy().into_owned()) else { continue };
            if kind.is_dir() {
                if depth < MAX_DEPTH && !skip_folder(&name) {
                    queue.push_back((e.path(), depth + 1));
                }
            } else if let Some(stem) = name.to_lowercase().strip_suffix(".exe") {
                if !never(stem) {
                    add(&e.path(), 0);
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut once = HashSet::new();
    found.into_iter().map(|(_, n, p)| (n, p)).filter(|(n, _)| once.insert(n.clone())).take(MAX_SHOWN).collect()
}

fn programs(g: &Game) -> Vec<String> {
    ranked(g).into_iter().map(|(n, _)| n).collect()
}

/// Dónde está uno de los programas del juego.
pub fn program_path(id: &str, exe: &str) -> Option<PathBuf> {
    ranked(all().iter().find(|g| id_of(g) == id)?).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(exe)).map(|(_, p)| p)
}

fn id_of(g: &Game) -> String {
    let main = if matches!(g.store, Store::Windows | Store::Added) { g.known.first().map(|p| low(p)) } else { None };
    Sha256::digest(main.unwrap_or_else(|| low(&g.dir))).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Vuelve a mirar qué hay instalado.
pub(crate) fn refresh() -> Vec<Game> {
    let list = all_with(crate::added::games(true));
    if let Ok(mut last) = LAST.lock() {
        *last = list.iter().map(|g| (id_of(g), g.clone())).collect();
    }
    list
}

/// Identificador y nombre del juego de ese programa.
pub(crate) fn owner(exe: &Path) -> Option<(String, String)> {
    LAST.lock().ok()?.iter().find(|(_, g)| g.known.iter().any(|k| low(k) == low(exe))).map(|(id, g)| (id.clone(), g.name.clone()))
}

#[tauri::command]
pub async fn games_installed() -> Result<Vec<Installed>, String> {
    let list = tauri::async_runtime::spawn_blocking(refresh).await.map_err(|_| "games_failed")?;
    Ok(list.into_iter().map(|g| Installed { id: id_of(&g), name: g.name, store: g.store, played: g.played, added: g.added }).collect())
}

// ---------- Carátulas ----------

/// Los juegos de la última lista, para no recorrer todo cada vez.
static LAST: LazyLock<Mutex<HashMap<String, Game>>> = LazyLock::new(Default::default);

/// Un juego de la última lista.
pub struct Chosen {
    pub id: String,
    /// Su número en Steam.
    pub app: Option<String>,
    pub dir: PathBuf,
    pub name: String,
}

pub fn chosen(id: &str) -> Option<Chosen> {
    LAST.lock().ok()?.get(id).map(|g| Chosen { id: id.into(), app: g.app.clone(), dir: g.dir.clone(), name: g.name.clone() })
}

/// Uno de los que añadió el usuario.
pub(crate) fn added(id: &str) -> Option<Game> {
    LAST.lock().ok()?.get(id).filter(|g| g.added.is_some()).cloned()
}

#[cfg(test)]
pub(crate) fn with_programs() -> Vec<(String, PathBuf)> {
    all().iter().filter_map(|g| Some((g.name.clone(), ranked(g).into_iter().next()?.1))).collect()
}

/// Cómo se abre un juego.
#[derive(Debug, PartialEq)]
pub enum Start {
    /// Se lo pide a su tienda.
    Address(String),
    Program(PathBuf),
    /// Su programa, directamente.
    Exe,
    /// Solo desde su propio lanzador.
    Launcher,
}

fn start_of(g: &Game) -> Start {
    match g.store {
        Store::Steam => g.app.as_ref().filter(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit())).map_or(Start::Exe, |a| Start::Address(format!("steam://rungameid/{a}"))),
        Store::Epic => g.address.clone().map_or(Start::Exe, Start::Address),
        _ if crate::minecraft::is_bedrock(&g.dir) => Start::Address("minecraft://".into()),
        Store::Minecraft => Start::Launcher,
        // Los de la tienda de Microsoft traen este programa para abrirlos.
        Store::Xbox => Some(g.dir.join("gamelaunchhelper.exe")).filter(|p| p.is_file()).map_or(Start::Launcher, Start::Program),
        _ => Start::Exe,
    }
}

pub fn start(id: &str) -> Option<Start> {
    LAST.lock().ok()?.get(id).map(start_of)
}

const MAX_COVER: u64 = 8_000_000;

/// Imagen que Steam ya guardó en el PC: la carátula o, con `wide`, el fondo ancho. No descarga nada.
fn cover(cache: &Path, app: &str, wide: bool) -> Option<Vec<u8>> {
    if app.is_empty() || !app.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let dir = cache.join(app);
    // Steam guarda unas sueltas y otras dentro de una carpeta con nombre propio.
    let folders: Vec<PathBuf> = std::iter::once(dir.clone()).chain(subfolders(&dir)).collect();
    let names: &[&str] = if wide { &["library_hero.jpg"] } else { &["library_600x900.jpg", "library_capsule.jpg"] };
    names.iter().flat_map(|n| folders.iter().map(move |f| f.join(n))).find_map(|p| {
        let size = p.metadata().ok()?.len();
        let bytes = (size <= MAX_COVER).then(|| std::fs::read(&p).ok())??;
        (bytes.starts_with(&[0xFF, 0xD8]) || bytes.starts_with(b"\x89PNG")).then_some(bytes)
    })
}

#[cfg(test)]
/// Los juegos de la última lista con su programa principal.
#[cfg(test)]
pub(crate) fn listed() -> Vec<(String, String, String)> {
    LAST.lock().unwrap().iter().map(|(id, g)| (id.clone(), g.name.clone(), programs(g).into_iter().next().unwrap_or_default())).collect()
}

#[cfg(test)]
pub(crate) fn all_names() -> Vec<String> {
    all().into_iter().map(|g| g.name).collect()
}

/// Vacío si no hay imagen.
#[tauri::command]
pub async fn game_cover(id: String, wide: bool) -> Result<tauri::ipc::Response, String> {
    let find = move || {
        let app = LAST.lock().ok()?.get(&id)?.app.clone()?;
        cover(&steam::steam_root()?.join(r"appcache\librarycache"), &app, wide)
    };
    let bytes = tauri::async_runtime::spawn_blocking(find).await.map_err(|_| "games_failed")?;
    Ok(tauri::ipc::Response::new(bytes.unwrap_or_default()))
}

#[tauri::command]
pub async fn game_programs(id: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || all().iter().find(|g| id_of(g) == id).map(programs).ok_or("game_gone")).await.map_err(|_| "games_failed")?.map_err(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: PathBuf, size: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![0; size]).unwrap();
    }

    #[test]
    fn finds_the_real_program_of_an_unreal_game() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().to_path_buf();
        file(d.join("Juego.exe"), 200);
        file(d.join(r"SHProto\Binaries\Win64\SHProto-Win64-Shipping.exe"), 5000);
        file(d.join(r"Engine\Extras\Redist\UEPrereqSetup_x64.exe"), 9000);
        file(d.join(r"EasyAntiCheat\EasyAntiCheat_Setup.exe"), 9000);
        file(d.join("UnityCrashHandler64.exe"), 9000);
        file(d.join("GameLauncher.exe"), 9000);
        let list = programs(&game("Silent Hill 2", Store::Steam, d));
        assert_eq!(list, ["shproto-win64-shipping.exe", "juego.exe", "gamelauncher.exe"]);
    }

    #[test]
    fn what_windows_saw_wins_and_repeats_are_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("Mi Juego");
        file(d.join(r"bin\raro.exe"), 10);
        file(d.join("mijuego.exe"), 10);
        let loose = tmp.path().join("emu").join("emulador.exe");
        file(loose.clone(), 10);
        let gone = game("Borrado", Store::Epic, tmp.path().join("no existe"));
        let twice = game("Otra vez", Store::Ea, tmp.path().join("MI JUEGO"));
        let list = merge(vec![game("Mi Juego", Store::Steam, d.clone()), twice, gone], vec![d.join(r"bin\raro.exe"), loose.clone(), loose]);
        assert_eq!(list.iter().map(|g| (g.name.as_str(), g.store)).collect::<Vec<_>>(), [("emulador", Store::Windows), ("Mi Juego", Store::Steam)]);
        assert_eq!((programs(&list[0]), programs(&list[1])), (vec!["emulador.exe".to_string()], vec!["raro.exe".to_string(), "mijuego.exe".to_string()]));
        assert_ne!(id_of(&list[0]), id_of(&list[1]));
    }

    #[test]
    fn covers_come_only_from_the_steam_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let c = tmp.path().join("cache");
        let put = |p: &str, b: &[u8]| {
            let p = tmp.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        };
        put("cache/1/library_600x900.jpg", b"\xFF\xD8a");
        put("cache/1/abc/library_hero.jpg", b"\xFF\xD8b");
        put("cache/2/abc/library_capsule.jpg", b"\xFF\xD8c");
        put("cache/3/library_600x900.jpg", b"<html>");
        put("library_600x900.jpg", b"\xFF\xD8z");
        assert_eq!((cover(&c, "1", false), cover(&c, "1", true)), (Some(b"\xFF\xD8a".to_vec()), Some(b"\xFF\xD8b".to_vec())));
        assert_eq!((cover(&c, "2", false), cover(&c, "2", true)), (Some(b"\xFF\xD8c".to_vec()), None));
        assert!([cover(&c, "3", false), cover(&c, "9", false), cover(&c, "..", false), cover(&c, "", false)].iter().all(Option::is_none));
    }

    /// Carátulas reales de este PC (solo lectura).
    #[test]
    #[ignore]
    fn live_covers() {
        let cache = steam::steam_root().unwrap().join(r"appcache\librarycache");
        let mut list = steam_games();
        list.sort_by_key(|g| std::cmp::Reverse(g.played));
        let has = |g: &Game, w| cover(&cache, g.app.as_deref().unwrap_or(""), w).map(|b| b.len());
        for g in list.iter().take(25) {
            println!("{:?} | {} | {:?} | {:?}", g.played, g.name, has(g, false), has(g, true));
        }
        println!("{} de {} con carátula", list.iter().filter(|g| has(g, false).is_some()).count(), list.len());
    }

    #[test]
    fn each_store_opens_its_game() {
        let of = |store, app: Option<&str>| start_of(&Game { app: app.map(String::from), ..game("X", store, PathBuf::from("C:\\X")) });
        assert_eq!(of(Store::Steam, Some("42")), Start::Address("steam://rungameid/42".into()));
        assert_eq!(of(Store::Steam, Some("4&2")), Start::Exe);
        assert_eq!((of(Store::Gog, None), of(Store::Xbox, None), of(Store::Minecraft, None)), (Start::Exe, Start::Launcher, Start::Launcher));
        let epic = |id: &str| epic_item(&format!(r#"{{"DisplayName":"A","InstallLocation":"C:\\\\A","CatalogNamespace":"n","CatalogItemId":"i","AppName":"{id}"}}"#)).map(|g| start_of(&g)).unwrap();
        assert_eq!(epic("Fortnite"), Start::Address("com.epicgames.launcher://apps/n%3Ai%3AFortnite?action=launch&silent=true".into()));
        assert_eq!(epic("a b&c"), Start::Exe);
    }

    #[test]
    fn reads_each_store() {
        let e = epic_item(r#"{"DisplayName":"Fortnite","InstallLocation":"C:\\Juegos/Fortnite","LaunchExecutable":"Bin/F.exe"}"#).unwrap();
        assert_eq!((e.name.as_str(), e.known), ("Fortnite", vec![PathBuf::from(r"C:\Juegos\Fortnite\Bin\F.exe")]));
        assert!(epic_item("{}").is_none() && epic_item("x").is_none());
        assert_eq!(store_of_uninstaller(r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --uid=heroes"#), Some(Store::BattleNet));
        assert_eq!(store_of_uninstaller(r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --uid=battle.net"#), None);
        assert_eq!(store_of_uninstaller(r#""C:\Program Files\Common Files\EAInstaller\Juego\Cleanup.exe" uninstall_game"#), Some(Store::Ea));
        assert_eq!(store_of_uninstaller(r#""C:\Program Files\Rockstar Games\Launcher\Launcher.exe" -uninstall=rdr2"#), Some(Store::Rockstar));
        assert_eq!(store_of_uninstaller("msiexec /x"), None);
        let mut root = b"RGBX\x02\0\0\0".to_vec();
        root.extend("Xbox\0Games\0..\\x\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(gaming_folders(&root), ["Xbox", "Games"]);
        assert!(gaming_folders(b"RG").is_empty() && gaming_folders(b"").is_empty());
        let xml = r#"<Game><ExecutableList><Executable Name="Bin\J&amp;K.exe" Id="Game"/></ExecutableList></Game>"#;
        assert_eq!(attribute(xml, "Executable", "Name").as_deref(), Some(r"Bin\J&K.exe"));
        let tmp = tempfile::tempdir().unwrap();
        let halo = tmp.path().join("Halo- Uno");
        file(halo.join(r"Content\halo.exe"), 10);
        std::fs::write(halo.join(r"Content\MicrosoftGame.config"), "<Game><Executable Name=\"halo.exe\"/><ShellVisuals DefaultDisplayName=\"Halo: Uno\"\n PublisherDisplayName=\"x\"/></Game>").unwrap();
        assert_eq!(xbox_game(&halo).unwrap().name, "Halo: Uno");
        assert_eq!((attribute(xml, "Executable", "Alias"), attribute(xml, "Otro", "Name")), (None, None));
    }

    /// Lista real de este PC (solo lectura).
    #[test]
    #[ignore]
    fn live_list() {
        let t = std::time::Instant::now();
        let list = all();
        println!("{} juegos en {:?}", list.len(), t.elapsed());
        let t = std::time::Instant::now();
        for g in &list {
            let one = std::time::Instant::now();
            let p = programs(g);
            println!("{:?} | {} | {:?} | {} ms", g.store, g.name, &p[..p.len().min(4)], one.elapsed().as_millis());
        }
        println!("programas en {:?}", t.elapsed());
    }
}
