//! Mods que carga Reloaded-II (Persona, Sonic Heroes…): la app los enciende, los apaga y añade nuevos en la
//! carpeta de Reloaded, sin tener que abrirlo. Los archivos del juego no se tocan.

use crate::mods::{key_of, list_files, tell, why, Res, Shelf, Spot};
use crate::store::write_json_atomic;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

pub(crate) struct Home {
    pub(crate) launcher: PathBuf,
    apps: PathBuf,
    mods: PathBuf,
    /// Lo que cada mod guarda para este usuario.
    user: PathBuf,
}

pub(crate) fn read(path: &Path) -> Option<Value> {
    let b = std::fs::read(path).ok().filter(|b| b.len() < 2_000_000)?;
    serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok()
}

fn home_at(config: &Path) -> Option<Home> {
    let v = read(config)?;
    let at = |k: &str| v[k].as_str().map(PathBuf::from).filter(|p| p.is_absolute());
    let launcher = at("LauncherPath")?;
    let user = at("ModUserConfigDirectory").unwrap_or_else(|| launcher.with_file_name("User").join("Mods"));
    Some(Home { launcher, apps: at("ApplicationConfigDirectory")?, mods: at("ModConfigDirectory")?, user }).filter(|h| h.launcher.is_file())
}

/// Dónde está Reloaded-II: lo dice él mismo.
pub(crate) fn home() -> Option<Home> {
    home_at(&PathBuf::from(std::env::var_os("APPDATA")?).join("Reloaded-Mod-Loader-II").join("ReloadedII.json"))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Row {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) author: String,
    pub(crate) version: String,
    pub(crate) on: bool,
    /// Otros mods que necesita y no están.
    pub(crate) missing: Vec<String>,
    pub(crate) picture: bool,
    /// Trae códigos que solo prepara su gestor.
    pub(crate) codes: bool,
    /// Mods encendidos que lo piden: Reloaded lo carga con ellos aunque esté sin marcar.
    pub(crate) used_by: Vec<String>,
    /// Tiene ajustes propios.
    pub(crate) settings: bool,
}

/// Una biblioteca con ajustes, que usan los mods encendidos.
#[derive(Serialize, Debug, PartialEq)]
pub struct Helper {
    id: String,
    name: String,
}

/// Cuándo carga el juego estos mods.
#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Loads {
    Always,
    /// Solo al abrirlo con «Con mods».
    With,
    /// Su cargador no está puesto en el juego.
    No,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct State {
    /// `reloaded`, `samanager` o `hedge`.
    pub(crate) kind: &'static str,
    pub(crate) installed: bool,
    pub(crate) loads: Loads,
    /// Su lista no se puede leer: no se toca.
    pub(crate) unreadable: bool,
    pub(crate) mods: Vec<Row>,
    pub(crate) helpers: Vec<Helper>,
}

/// Reloaded puede dejar su cargador en el juego: entonces los mods van siempre, se abra como se abra.
fn always(dir: &Path) -> bool {
    ["", "scripts", "plugins", "update"].iter().any(|d| dir.join(d).join("Reloaded.Mod.Loader.Bootstrapper.asi").is_file())
}

pub(crate) fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// Un número de mod que puede ser el nombre de una carpeta.
fn good_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 120 && !id.contains("..") && !id.ends_with(['.', ' ']) && id.chars().all(|c| c.is_alphanumeric() || " ._-+&'()[]".contains(c))
}

/// La ficha de este juego en Reloaded, si ya está.
fn config_of(h: &Home, exe: &Path) -> Option<(PathBuf, Value)> {
    let want = key_of(exe);
    std::fs::read_dir(&h.apps).ok()?.flatten().find_map(|e| {
        let p = e.path().join("AppConfig.json");
        let v = read(&p)?;
        (key_of(Path::new(v["AppLocation"].as_str()?)) == want).then_some((p, v))
    })
}

struct Sheet {
    dir: PathBuf,
    id: String,
    v: Value,
}

fn sheets(h: &Home) -> Vec<Sheet> {
    std::fs::read_dir(&h.mods).into_iter().flatten().flatten().filter_map(|e| {
        let v = read(&e.path().join("ModConfig.json"))?;
        Some(Sheet { id: v["ModId"].as_str()?.to_string(), dir: e.path(), v })
    }).collect()
}

fn picture_of(s: &Sheet) -> Option<PathBuf> {
    let named = s.v["ModIcon"].as_str().and_then(crate::mods::inner).map(|p| s.dir.join(p));
    [named, Some(s.dir.join("Preview.png"))].into_iter().flatten().find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() < 8_000_000))
}

fn rows(h: &Home, exe: &Path) -> Vec<Row> {
    let name = exe.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let on: BTreeSet<String> = config_of(h, exe).map(|(_, v)| strings(&v["EnabledMods"]).into_iter().collect()).unwrap_or_default();
    let all = sheets(h);
    let have: BTreeSet<String> = all.iter().map(|s| s.id.to_lowercase()).collect();
    let text = |s: &Sheet, k: &str| s.v[k].as_str().unwrap_or_default().chars().take(120).collect::<String>();
    let users: Vec<(String, BTreeSet<String>)> = all.iter().filter(|s| on.contains(&s.id)).map(|s| (Some(text(s, "ModName")).filter(|n| !n.is_empty()).unwrap_or_else(|| s.id.clone()), brings(&all, &s.id))).collect();
    let mut out: Vec<Row> = all.iter()
        // Las bibliotecas las enciende Reloaded cuando otro mod las pide.
        .filter(|s| on.contains(&s.id) || (s.v["IsLibrary"] != true && strings(&s.v["SupportedAppId"]).iter().any(|a| a.to_lowercase() == name)))
        .map(|s| Row {
            name: Some(text(s, "ModName")).filter(|n| !n.is_empty()).unwrap_or_else(|| s.id.clone()),
            author: text(s, "ModAuthor"),
            version: text(s, "ModVersion"),
            on: on.contains(&s.id),
            missing: strings(&s.v["ModDependencies"]).into_iter().filter(|d| !have.contains(&d.to_lowercase())).collect(),
            picture: picture_of(s).is_some(),
            codes: false,
            settings: has_settings(h, s),
            used_by: users.iter().filter(|(_, l)| l.contains(&s.id.to_lowercase())).map(|(n, _)| n.clone()).collect(),
            id: s.id.clone(),
        })
        .collect();
    out.sort_by_key(|r| (!r.on, r.name.to_lowercase()));
    out
}

fn offers(h: &Home, s: &Sheet) -> (Vec<crate::modset::Page>, PathBuf) {
    let own = std::fs::read_dir(&h.user).into_iter().flatten().flatten().map(|e| e.path()).find(|p| read(&p.join("ModUserConfig.json")).is_some_and(|v| v["ModId"] == s.id.as_str()));
    crate::modset::offers(&s.dir, &s.v, &own.unwrap_or_else(|| h.user.join(&s.id)))
}

fn has_settings(h: &Home, s: &Sheet) -> bool {
    good_id(&s.id) && !offers(h, s).0.is_empty()
}

/// Todo lo que Reloaded carga con ese mod, sin contarlo a él: lo que pide y lo que piden esos.
fn brings(all: &[Sheet], id: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut wait = vec![id.to_lowercase()];
    while let Some(id) = wait.pop() {
        let Some(s) = all.iter().find(|s| s.id.to_lowercase() == id) else { continue };
        wait.extend(strings(&s.v["ModDependencies"]).into_iter().map(|d| d.to_lowercase()).filter(|d| seen.insert(d.clone())));
    }
    seen.remove(&id.to_lowercase());
    seen
}

/// Las bibliotecas con ajustes que usan los encendidos y no salen en la lista.
fn helpers(h: &Home, listed: &[Row]) -> Vec<Helper> {
    let all = sheets(h);
    let used: BTreeSet<String> = listed.iter().filter(|r| r.on).flat_map(|r| brings(&all, &r.id)).collect();
    let mut out: Vec<Helper> = all.iter()
        .filter(|s| used.contains(&s.id.to_lowercase()) && !listed.iter().any(|r| r.id == s.id) && has_settings(h, s))
        .map(|s| Helper { id: s.id.clone(), name: s.v["ModName"].as_str().filter(|n| !n.is_empty()).unwrap_or(&s.id).chars().take(120).collect() })
        .collect();
    out.sort_by_key(|x| x.name.to_lowercase());
    out
}

fn pages(h: &Home, id: &str) -> Res<Vec<crate::modset::Page>> {
    let s = sheets(h).into_iter().find(|s| s.id == id && good_id(id)).ok_or("mod_missing")?;
    Ok(crate::modset::pages(offers(h, &s)))
}

fn configure(h: &Home, shelf: &Shelf, id: &str, file: &str, values: &BTreeMap<String, String>) -> Res<()> {
    let s = sheets(h).into_iter().find(|s| s.id == id && good_id(id)).ok_or("mod_missing")?;
    crate::modset::set(offers(h, &s), file, values, &shelf.root().join("reloaded").join("ajustes").join(id).join(file))
}

pub(crate) fn state(spot: &Spot) -> Option<State> {
    let fits = crate::kit::family(&spot.name) == Some("reloaded");
    let exe = spot.dir.join(&spot.exe);
    let loads = if always(&spot.dir) { Loads::Always } else { Loads::With };
    match home() {
        Some(h) if fits || config_of(&h, &exe).is_some() => {
            let mods = rows(&h, &exe);
            Some(State { kind: "reloaded", installed: true, loads, unreadable: false, helpers: helpers(&h, &mods), mods })
        },
        None if fits => Some(State { kind: "reloaded", installed: false, loads, unreadable: false, mods: vec![], helpers: vec![] }),
        _ => None,
    }
}

/// ¿Está listo para abrir el juego con mods?
pub(crate) fn can_launch(exe: &Path) -> Option<PathBuf> {
    let h = home()?;
    config_of(&h, exe).map(|_| h.launcher)
}

/// Archivos del paquete, si son mods de Reloaded-II.
pub(crate) fn count(content: &Path, files: &[String]) -> Option<usize> {
    (!found(content, files).is_empty()).then(|| files.iter().filter(|f| !f.ends_with('\\')).count())
}

/// Carpetas del paquete que son un mod, con su número.
fn found(content: &Path, files: &[String]) -> Vec<(PathBuf, String)> {
    files.iter().filter(|f| f.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("ModConfig.json"))).filter_map(|f| {
        let p = content.join(f);
        let id = read(&p)?["ModId"].as_str().filter(|i| good_id(i))?.to_string();
        Some((p.parent()?.to_path_buf(), id))
    }).collect()
}

/// Con Reloaded abierto, al cerrarse escribiría lo suyo encima.
fn closed(h: &Home) -> Res<()> {
    let name = h.launcher.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if crate::gamefiles::processes().iter().any(|(n, _)| *n == name) { Err("rl_open") } else { Ok(()) }
}

/// Guarda la ficha, con una copia de cómo estaba la primera vez.
fn save(shelf: &Shelf, path: &Path, v: &Value) -> Res<()> {
    let id = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    let copy = shelf.root().join("reloaded").join(format!("{id}.json"));
    if path.is_file() && !copy.exists() {
        copy.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(path, &copy)).map_err(why)?;
    }
    write_json_atomic(path, v).map_err(why)
}

fn config_for(h: &Home, exe: &Path, name: &str) -> (PathBuf, Value) {
    config_of(h, exe).unwrap_or_else(|| {
        let id = exe.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let v = json!({
            "AppId": id, "AppName": name, "AppLocation": exe.to_string_lossy(), "AppArguments": "", "AppIcon": "Icon.png", "AutoInject": false,
            "EnabledMods": [], "WorkingDirectory": exe.parent().unwrap_or(exe).to_string_lossy(), "PluginData": {}, "SortedMods": [],
            "PreserveDisabledModOrder": true, "DontInject": false, "IsMsStore": false,
        });
        (h.apps.join(&id).join("AppConfig.json"), v)
    })
}

fn turn(v: &mut Value, id: &str, on: bool) {
    let mut all = strings(&v["EnabledMods"]);
    all.retain(|m| m != id);
    if on {
        all.push(id.into());
        let mut order = strings(&v["SortedMods"]);
        if !order.iter().any(|m| m == id) {
            order.push(id.into());
            v["SortedMods"] = json!(order);
        }
    }
    v["EnabledMods"] = json!(all);
}

fn put_in(h: &Home, shelf: &Shelf, exe: &Path, name: &str, content: &Path) -> Res<()> {
    let mut files = vec![];
    list_files(content, content, &mut files)?;
    let all = found(content, &files);
    if all.is_empty() {
        return Err("mod_damaged");
    }
    std::fs::create_dir_all(&h.mods).map_err(why)?;
    let (path, mut config) = config_for(h, exe, name);
    for (i, (dir, id)) in all.iter().enumerate() {
        tell("copy", i as u64, all.len() as u64);
        let (new, old) = (h.mods.join(format!(".nuevo-{id}")), h.mods.join(format!(".antes-{id}")));
        let to = sheets(h).into_iter().find(|s| s.id == *id).map_or_else(|| h.mods.join(id), |s| s.dir);
        let _ = std::fs::remove_dir_all(&new);
        let mut inside = vec![];
        list_files(dir, dir, &mut inside)?;
        for f in &inside {
            let at = new.join(f);
            at.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(dir.join(f), &at)).map_err(why)?;
        }
        // Una versión nueva entra entera o se queda la de antes.
        if to.exists() {
            let _ = std::fs::remove_dir_all(&old);
            std::fs::rename(&to, &old).map_err(why)?;
        }
        if let Err(e) = std::fs::rename(&new, &to) {
            let _ = std::fs::rename(&old, &to);
            return Err(why(e));
        }
        let _ = std::fs::remove_dir_all(&old);
        let library = read(&to.join("ModConfig.json")).is_some_and(|v| v["IsLibrary"] == true);
        if !library {
            turn(&mut config, id, true);
        }
    }
    save(shelf, &path, &config)
}

/// Los que este juego tiene encendidos, si ya está en Reloaded.
pub(crate) fn enabled(spot: &Spot) -> Option<Vec<String>> {
    config_of(&home()?, &spot.dir.join(&spot.exe)).map(|(_, v)| strings(&v["EnabledMods"]))
}

pub(crate) fn ready() -> Res<()> {
    closed(&home().ok_or("rl_missing")?)
}

/// Deja encendidos solo esos.
pub(crate) fn wear(shelf: &Shelf, spot: &Spot, want: &[String]) -> Res<()> {
    let h = home().ok_or("rl_missing")?;
    closed(&h)?;
    wear_in(&h, shelf, &spot.dir.join(&spot.exe), &spot.name, want)
}

fn wear_in(h: &Home, shelf: &Shelf, exe: &Path, name: &str, want: &[String]) -> Res<()> {
    let have: BTreeSet<String> = sheets(h).into_iter().map(|s| s.id).collect();
    let (path, mut v) = config_for(h, exe, name);
    v["EnabledMods"] = json!([]);
    want.iter().filter(|m| have.contains(*m)).for_each(|m| turn(&mut v, m, true));
    save(shelf, &path, &v)
}

pub(crate) fn put(shelf: &Shelf, spot: &Spot, content: &Path) -> Res<()> {
    let h = home().ok_or("rl_missing")?;
    closed(&h)?;
    put_in(&h, shelf, &spot.dir.join(&spot.exe), &spot.name, content)
}

fn switch(h: &Home, shelf: &Shelf, exe: &Path, name: &str, id: Option<&str>, on: bool) -> Res<()> {
    let (path, mut v) = config_for(h, exe, name);
    match id {
        Some(id) => {
            if !sheets(h).iter().any(|s| s.id == id) {
                return Err("mod_missing");
            }
            turn(&mut v, id, on);
        }
        None => v["EnabledMods"] = json!([]),
    }
    save(shelf, &path, &v)
}

/// Enciende o apaga uno. Sin número, los apaga todos.
#[tauri::command]
pub async fn reloaded_switch(game: String, exe: String, id: Option<String>, on: bool, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        if on {
            spot.accepted(shelf, accept)?;
        }
        if let Some(done) = crate::loaders::switch(shelf, spot, id.as_deref(), on) {
            return done;
        }
        let h = home().ok_or("rl_missing")?;
        closed(&h)?;
        switch(&h, shelf, &spot.dir.join(&spot.exe), &spot.name, id.as_deref(), on)
    })
    .await
}

/// Los ajustes propios de un mod.
#[tauri::command]
pub async fn reloaded_config(id: String) -> Result<Vec<crate::modset::Page>, String> {
    let work = move || pages(&home().ok_or("rl_missing")?, &id);
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "failed".to_string())?.map_err(String::from)
}

#[tauri::command]
pub async fn reloaded_config_set(game: String, exe: String, id: String, file: String, values: BTreeMap<String, String>, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, _| configure(&home().ok_or("rl_missing")?, shelf, &id, &file, &values)).await
}

/// Vacía si no hay.
#[tauri::command]
pub async fn reloaded_image(id: String) -> Result<tauri::ipc::Response, String> {
    let find = move || {
        let s = sheets(&home()?).into_iter().find(|s| s.id == id)?;
        std::fs::read(picture_of(&s)?).ok().filter(|b| crate::net::is_picture(b))
    };
    Ok(tauri::ipc::Response::new(tauri::async_runtime::spawn_blocking(find).await.ok().flatten().unwrap_or_default()))
}

#[cfg(test)]
#[path = "reloaded_tests.rs"]
mod tests;
