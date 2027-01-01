//! Mods que el usuario baja por su cuenta: la app los guarda, los pone en el juego y los quita.
//! Antes de cambiar un archivo del juego guarda el original. Lo que hay en el juego es siempre
//! «los originales, más los mods encendidos por orden», así que volver a vainilla es apagarlos todos.

use crate::disks::{self, Kind};
use crate::gamefiles::{ask_file, Ask};
use crate::mods::{clean_up, go_on, hex, inner, key_of, list_files, sha_of, tell, why, Anticheat, Res, Shelf, Spot};
use crate::store::write_json_atomic;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const MAX_UNPACKED: u64 = 60_000_000_000;
const MAX_FILES: usize = 60_000;
const SHOWN: usize = 12;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Pack {
    id: String,
    name: String,
    on: bool,
    /// Rutas desde la carpeta del juego.
    files: Vec<String>,
    added: String,
    /// De dónde salió: «nexus/107» o «gamebanana/442124».
    source: String,
    /// Su carpeta dentro de la de los mods; vacía, la de su número.
    folder: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Placed {
    /// Vacía si es un enlace.
    sha: String,
    by: String,
    /// De dónde salió. Vacía en las listas de la 0.23.
    from: PathBuf,
}

/// Un grupo de mods que se usan juntos.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Profile {
    id: String,
    name: String,
    /// Todos, por orden.
    order: Vec<String>,
    on: BTreeSet<String>,
    /// Los que tenía encendidos en Reloaded-II. Sin dato si el juego no estaba allí.
    reloaded: Option<Vec<String>>,
}

/// Los `.pak` de RE Engine se guardan con su nombre, pero el juego los carga por número, seguidos.
/// El número se decide al ponerlos: así, al apagar uno no queda un hueco.
const PAKS: &str = "re_paks\\";

pub(crate) fn is_re(root: &Path) -> bool {
    root.join("re_chunk_000.pak").is_file()
}

/// Delante del número. Los juegos más nuevos numeran otro archivo.
fn pak_stem(root: &Path) -> &'static str {
    if root.join("re_chunk_000.pak.sub_000.pak").is_file() { "re_chunk_000.pak.sub_000.pak.patch_" } else { "re_chunk_000.pak.patch_" }
}

/// Así empieza el origen de las herramientas que pone `kit.rs`.
const TOOL: &str = "tool/";
const MAX_PROFILES: usize = 30;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub(crate) struct List {
    /// Por orden: si dos cambian lo mismo, manda el último.
    mods: Vec<Pack>,
    /// Archivo tocado (en minúsculas) → si el juego ya lo tenía; la copia está en `originales`.
    originals: BTreeMap<String, bool>,
    placed: BTreeMap<String, Placed>,
    /// Carpetas que no estaban antes.
    folders: BTreeSet<String>,
    /// Enlaces en vez de copias.
    links: bool,
    /// Carpeta de los mods de este juego; `None`, la de la app.
    place: Option<PathBuf>,
    profiles: Vec<Profile>,
    /// El perfil en uso: lo que se encienda o se ordene se guarda en él.
    active: Option<String>,
    /// Desde cuándo REFramework apunta los archivos que carga.
    pub(crate) watched: String,
}

impl List {
    /// Nombre de una herramienta puesta por la app y si está encendida.
    pub(crate) fn tool(&self, id: &str) -> Option<(String, bool)> {
        self.mods.iter().find(|m| m.source.strip_prefix(TOOL) == Some(id)).map(|m| (m.name.clone(), m.on))
    }

    fn save_active(&mut self) {
        let Some(p) = self.profiles.iter_mut().find(|p| Some(&p.id) == self.active.as_ref()) else { return };
        p.order = self.mods.iter().map(|m| m.id.clone()).collect();
        p.on = self.mods.iter().filter(|m| m.on).map(|m| m.id.clone()).collect();
    }

    fn wear(&mut self, id: &str) -> Res<()> {
        let p = self.profiles.iter().find(|p| p.id == id).ok_or("mod_missing")?.clone();
        // Los que se trajeron después de guardarlo van al final, apagados.
        self.mods.sort_by_key(|m| p.order.iter().position(|o| *o == m.id).unwrap_or(usize::MAX));
        // Las herramientas no son de un perfil: sin ellas, los mods de los demás no irían.
        self.mods.iter_mut().filter(|m| !m.source.starts_with(TOOL)).for_each(|m| m.on = p.on.contains(&m.id));
        self.active = Some(p.id);
        Ok(())
    }
}

/// Lo último que eligió el usuario: vale para los juegos que aún no tienen mods.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Wish {
    links: bool,
    /// Carpeta elegida; dentro hay una por juego.
    library: Option<PathBuf>,
}

/// Qué mod pone un archivo, dónde y cómo se llama en la carpeta del mod.
struct Want {
    by: String,
    to: String,
    from: String,
}
type Wanted = BTreeMap<String, Want>;

/// Los mods de un juego.
pub(crate) struct Box {
    home: PathBuf,
    root: PathBuf,
    /// Archivo con lo último que eligió el usuario.
    wish: PathBuf,
}

/// Carpeta con ese nombre, o con un número detrás si ya hay otra.
fn free_folder(parent: &Path, name: &str) -> PathBuf {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(60).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    // Windows no admite algunos nombres, como «con» o «aux».
    let stem = clean.split('.').next().unwrap_or_default().to_lowercase();
    let taken = ["con", "prn", "aux", "nul"].contains(&stem.as_str()) || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")));
    let clean = if clean.is_empty() { "Mod".to_string() } else if taken { format!("{clean} mod") } else { clean.to_string() };
    std::iter::once(clean.clone()).chain((2..).map(|n| format!("{clean} ({n})"))).map(|n| parent.join(n)).find(|p| std::fs::symlink_metadata(p).is_err()).unwrap_or_else(|| parent.join(&clean))
}

/// La misma ruta con las mayúsculas que ya tiene el archivo del juego: así se le deja igual.
fn as_written(path: PathBuf) -> PathBuf {
    let Some((dir, name)) = path.parent().zip(path.file_name()) else { return path };
    let found = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name()).find(|n| n.to_string_lossy().to_lowercase() == name.to_string_lossy().to_lowercase());
    found.map_or(path.clone(), |n| dir.join(n))
}

fn clear(path: &Path) -> Res<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(why(e)),
        _ => Ok(()),
    }
}

fn why_link(e: std::io::Error) -> &'static str {
    match e.raw_os_error() {
        Some(disks::NO_PRIVILEGE) => "mod_link_permission",
        Some(1 | 50 | 1142) => "mod_link_disk",
        _ => why(e),
    }
}

fn is_config(name: &str) -> bool {
    [".ini", ".cfg", ".json", ".toml", ".xml", ".conf", ".yaml", ".yml", ".lua", ".txt"].iter().any(|e| name.to_lowercase().ends_with(e))
}

pub(crate) fn is_doc(path: &str) -> bool {
    if crate::minecraft::placed(path) {
        return false;
    }
    // La ficha que leen Fluffy Mod Manager y la app, no un archivo del juego.
    if path.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("modinfo.ini")) {
        return true;
    }
    let n = path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    ["readme", "read me", "leeme", "changelog", "license", "licence", "credits", "instructions"].iter().any(|s| n.starts_with(s)) || [".url", ".nfo", ".md", ".pdf", ".docx"].iter().any(|e| n.ends_with(e)) || (!path.contains('\\') && [".png", ".jpg", ".jpeg", ".webp", ".txt"].iter().any(|e| n.ends_with(e)))
}

fn is_program(name: &str) -> bool {
    [".exe", ".dll", ".asi", ".bat", ".cmd", ".ps1", ".vbs", ".msi", ".scr", ".js"].iter().any(|e| name.to_lowercase().ends_with(e))
}

impl Box {
    fn new(shelf: &Shelf, root: &Path) -> Self {
        Self { home: shelf.root().join("juegos").join(&hex(&Sha256::digest(key_of(root)))[..16]), root: root.to_path_buf(), wish: shelf.root().join("lugar.json") }
    }

    fn list(&self) -> Res<List> {
        match std::fs::read(self.home.join("lista.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "mod_book"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let w: Wish = std::fs::read(&self.wish).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                Ok(List { links: w.links, place: w.library.map(|l| self.own_folder(&l)), ..Default::default() })
            }
            Err(_) => Err("mod_book"),
        }
    }

    fn keep(&self, l: &List) -> Res<()> {
        write_json_atomic(&self.home.join("lista.json"), l).map_err(|_| "mod_book")
    }

    fn base(&self, l: &List) -> PathBuf {
        l.place.clone().unwrap_or_else(|| self.home.join("mods"))
    }

    fn store(&self, l: &List, m: &Pack) -> PathBuf {
        self.base(l).join(if m.folder.is_empty() { &m.id } else { &m.folder })
    }

    fn came_from(&self, p: &Placed, rel: &str) -> PathBuf {
        if p.from.as_os_str().is_empty() { self.home.join("mods").join(&p.by).join(rel) } else { p.from.clone() }
    }

    /// Carpeta de este juego dentro de la elegida, sin mezclarse con otra que ya exista.
    fn own_folder(&self, library: &Path) -> PathBuf {
        free_folder(library, &self.root.file_name().unwrap_or_default().to_string_lossy())
    }

    fn image(&self, id: &str) -> PathBuf {
        self.home.join("imagenes").join(id)
    }

    fn original(&self, key: &str) -> PathBuf {
        self.home.join("originales").join(key)
    }

    /// ¿Lo que hay ahí lo puso la app y nadie lo ha cambiado?
    fn is_ours(&self, l: &List, key: &str, path: &Path) -> bool {
        l.placed.get(key).is_some_and(|p| {
            disks::links_to(path, &p.from) || (!p.sha.is_empty() && p.from.metadata().ok().map(|m| m.len()) == path.metadata().ok().map(|m| m.len()) && sha_of(path).as_ref() == Some(&p.sha))
        })
    }

    /// Primer número libre detrás de los que trae el juego.
    fn first_pak(&self, l: &List) -> usize {
        let stem = pak_stem(&self.root);
        let names = std::fs::read_dir(&self.root).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase());
        let taken = names.filter_map(|n| n.strip_prefix(stem)?.strip_suffix(".pak")?.parse::<usize>().ok().map(|i| (i, n.clone())));
        taken.filter(|(_, n)| !self.is_ours(l, n, &self.root.join(n))).map(|(i, _)| i).max().unwrap_or(0) + 1
    }

    /// Deja el juego como dice la lista. Si algo falla a medias, lo ya hecho queda apuntado y se puede repetir.
    fn apply(&self, l: &mut List) -> Res<()> {
        let mut want = Wanted::new();
        let mut pak = if l.mods.iter().any(|m| m.on && m.files.iter().any(|f| f.starts_with(PAKS))) { self.first_pak(l) } else { 1 };
        for m in l.mods.iter().filter(|m| m.on) {
            for f in &m.files {
                let to = if f.starts_with(PAKS) {
                    pak += 1;
                    format!("{}{:03}.pak", pak_stem(&self.root), pak - 1)
                } else {
                    f.clone()
                };
                want.insert(to.to_lowercase(), Want { by: m.id.clone(), to, from: f.clone() });
            }
        }
        // Antes de tocar nada, los originales.
        for (key, Want { to: rel, .. }) in &want {
            if !l.originals.contains_key(key) {
                let from = self.root.join(rel);
                if from.is_dir() {
                    return Err("mod_failed");
                }
                let had = from.is_file();
                if had {
                    self.back_up(key, &from)?;
                }
                l.originals.insert(key.clone(), had);
            }
        }
        self.keep(l)?;
        let done = self.write_all(l, &want);
        // Si no se puede apuntar, al menos se dice.
        self.keep(l).and(done)
    }

    fn back_up(&self, key: &str, from: &Path) -> Res<()> {
        let to = self.original(key);
        to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(from, &to)).map_err(why)?;
        if sha_of(&to) == sha_of(from) { Ok(()) } else { Err("mod_failed") }
    }

    fn write_all(&self, l: &mut List, want: &Wanted) -> Res<()> {
        let all: BTreeSet<String> = want.keys().chain(l.originals.keys()).cloned().collect();
        let total = all.len() as u64;
        for (n, key) in all.into_iter().enumerate() {
            tell("copy", n as u64, total);
            let rel = want.get(&key).map_or(&key, |w| &w.to).clone();
            let path = as_written(self.root.join(&rel));
            let before = l.placed.get(&key).cloned();
            // Un enlace nuestro no es del juego, aunque su disco no esté conectado.
            let linked = before.as_ref().is_some_and(|b| disks::links_to(&path, &self.came_from(b, &rel)));
            let now = if linked { None } else { sha_of(&path) };
            if !linked && now.is_none() && path.exists() {
                return Err("mod_in_use");
            }
            if let (Some(b), Some(now)) = (&before, &now) {
                let kept = self.came_from(b, &rel);
                if *now != b.sha && sha_of(&kept).as_ref() != Some(now) {
                    if is_config(&key) && kept.exists() {
                        // El usuario cambió los ajustes del mod: se guardan con él.
                        std::fs::copy(&path, &kept).map_err(why)?;
                    } else {
                        // Lo cambió una actualización del juego: ese es ahora el original.
                        self.back_up(&key, &path)?;
                        l.originals.insert(key.clone(), true);
                    }
                }
            }
            if let Some(Want { by, from: inside, .. }) = want.get(&key) {
                let m = l.mods.iter().find(|m| m.id == *by).ok_or("mod_missing")?;
                let from = self.store(l, m).join(inside);
                if !from.is_file() {
                    return Err("mod_missing");
                }
                let sha = if l.links { String::new() } else { sha_of(&from).ok_or("mod_missing")? };
                let right = if l.links { disks::links_to(&path, &from) } else { !linked && now.as_ref() == Some(&sha) };
                if !right {
                    self.make_folders(l, &rel)?;
                    // Escribir encima de un enlace cambiaría el mod guardado.
                    clear(&path)?;
                    if l.links { disks::link(&from, &path).map_err(why_link)? } else { std::fs::copy(&from, &path).map(|_| ()).map_err(why)? }
                }
                l.placed.insert(key, Placed { sha, by: by.clone(), from });
            } else {
                if l.originals.get(&key) == Some(&true) {
                    let from = self.original(&key);
                    if linked || now.as_ref() != sha_of(&from).as_ref() {
                        clear(&path)?;
                        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(&from, &path)).map_err(why)?;
                    }
                    let _ = std::fs::remove_file(from);
                } else {
                    clear(&path)?;
                }
                l.placed.remove(&key);
                l.originals.remove(&key);
            }
        }
        let mut folders: Vec<String> = l.folders.iter().cloned().collect();
        folders.sort_by_key(|f| std::cmp::Reverse(f.len()));
        for f in folders {
            // Solo se van las que quedaron vacías.
            let p = self.root.join(&f);
            if !p.exists() || std::fs::remove_dir(&p).is_ok() {
                l.folders.remove(&f);
            }
        }
        Ok(())
    }

    fn make_folders(&self, l: &mut List, rel: &str) -> Res<()> {
        for p in Path::new(rel).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
            if !self.root.join(p).exists() {
                l.folders.insert(p.to_string_lossy().into_owned());
            }
        }
        self.root.join(rel).parent().map_or(Ok(()), std::fs::create_dir_all).map_err(why)
    }

    /// Aplica el cambio y, si falla, vuelve a la lista de antes.
    fn change(&self, edit: impl FnOnce(&mut List) -> Res<()>) -> Res<()> {
        let mut l = self.list()?;
        let old = l.clone();
        edit(&mut l)?;
        l.save_active();
        self.apply(&mut l).inspect_err(|_| {
            l.mods = old.mods;
            l.profiles = old.profiles;
            l.active = old.active;
            let _ = self.apply(&mut l);
        })
    }

    fn add(&self, name: &str, from: &Path, files: &[(String, String)], picture: PathBuf, source: &str, added: String) -> Res<()> {
        let id = hex(&Sha256::digest(format!("{name}{added}{}", files.len())))[..12].to_string();
        let now = self.list()?;
        let store = free_folder(&self.base(&now), name);
        let folder = store.file_name().unwrap_or_default().to_string_lossy().into_owned();
        for (n, (src, rel)) in files.iter().enumerate() {
            go_on()?;
            tell("store", n as u64, files.len() as u64);
            let to = store.join(rel);
            let (src, moved) = (from.join(src), to.parent().map_or(Ok(()), std::fs::create_dir_all));
            moved.and_then(|()| std::fs::rename(&src, &to).or_else(|_| std::fs::copy(&src, &to).map(|_| ()))).map_err(why).inspect_err(|_| {
                let _ = std::fs::remove_dir_all(&store);
            })?;
        }
        if picture.is_file() {
            let to = self.image(&id);
            let _ = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(picture, to));
        }
        let pack = Pack { source: source.to_string(), id, name: name.into(), on: true, files: files.iter().map(|f| f.1.clone()).collect(), added, folder };
        self.change(|l| {
            // La carpeta de un juego nuevo se decide una sola vez.
            l.place = now.place;
            l.mods.push(pack);
            Ok(())
        })
        .inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&store);
        })
    }

    fn remove(&self, id: &str) -> Res<()> {
        self.switch(id, false)?;
        let mut l = self.list()?;
        let gone: Vec<PathBuf> = l.mods.iter().filter(|m| m.id == id).map(|m| self.store(&l, m)).collect();
        l.mods.retain(|m| m.id != id);
        for p in &mut l.profiles {
            p.order.retain(|o| o != id);
            p.on.remove(id);
        }
        self.keep(&l)?;
        let _ = std::fs::remove_file(self.image(id));
        for dir in gone {
            let _ = std::fs::remove_dir_all(dir);
        }
        Ok(())
    }

    /// Cambia de copias a enlaces, o de carpeta. Lo guardado en la de antes se borra al final.
    fn relocate(&self, links: bool, place: Option<PathBuf>) -> Res<()> {
        let mut l = self.list()?;
        // Antes, lo que el usuario haya cambiado en los ajustes de sus mods.
        self.apply(&mut l)?;
        let old = l.clone();
        let (from, to) = (self.base(&l), place.clone().unwrap_or_else(|| self.home.join("mods")));
        let moving = from != to;
        let undo = |made: &[PathBuf]| made.iter().for_each(|d| drop(std::fs::remove_dir_all(d)));
        let mut made = Vec::new();
        if moving {
            let mut all = Vec::new();
            for m in &mut l.mods {
                let was = self.store(&old, m);
                let dir = free_folder(&to, &m.name);
                m.folder = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // Se reserva ya: dos mods pueden llamarse igual.
                made.push(dir.clone());
                std::fs::create_dir_all(&dir).map_err(why).inspect_err(|_| undo(&made))?;
                all.extend(m.files.iter().map(|f| (was.join(f), dir.join(f))));
            }
            for (n, (a, b)) in all.iter().enumerate() {
                tell("store", n as u64, all.len() as u64);
                let copied = go_on().and_then(|()| {
                    b.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::hard_link(a, b).or_else(|_| std::fs::copy(a, b).map(|_| ()))).map_err(|e| if a.is_file() { why(e) } else { "mod_missing" })
                });
                copied.inspect_err(|_| undo(&made))?;
            }
        }
        l.links = links;
        l.place = place;
        self.apply(&mut l).inspect_err(|_| {
            l.mods = old.mods.clone();
            l.links = old.links;
            l.place = old.place.clone();
            if self.apply(&mut l).is_ok() {
                undo(&made);
            }
        })?;
        if moving {
            for m in &old.mods {
                let _ = std::fs::remove_dir_all(self.store(&old, m));
            }
            let _ = std::fs::remove_dir(from);
        }
        Ok(())
    }

    fn whereabouts(&self, l: &List, symlinks: bool) -> Where {
        let base = self.base(l);
        let same = disks::volume(&self.root).is_some_and(|v| disks::volume(&base) == Some(v));
        Where { links: l.links, app: l.place.is_none(), folder: base.to_string_lossy().into_owned(), game_disk: disks::kind(&self.root), mods_disk: disks::kind(&base), same, symlinks }
    }

    fn switch(&self, id: &str, on: bool) -> Res<()> {
        self.change(|l| {
            l.mods.iter_mut().find(|m| m.id == id).ok_or("mod_missing")?.on = on;
            Ok(())
        })
    }

    fn up(&self, id: &str, later: bool) -> Res<()> {
        self.change(|l| {
            let i = l.mods.iter().position(|m| m.id == id).ok_or("mod_missing")?;
            let j = if later { (i + 1).min(l.mods.len() - 1) } else { i.saturating_sub(1) };
            l.mods.swap(i, j);
            Ok(())
        })
    }

    fn vanilla(&self) -> Res<()> {
        self.change(|l| {
            // El perfil en uso se queda como estaba, para volver a él.
            l.active = None;
            l.mods.iter_mut().for_each(|m| m.on = false);
            Ok(())
        })
    }

    /// Nuevo, con los mods tal como están ahora o, en blanco, con todos apagados.
    fn new_profile(&self, name: &str, blank: bool) -> Res<()> {
        let mut l = self.list()?;
        let name: String = name.trim().chars().take(40).collect();
        if name.is_empty() || l.profiles.len() >= MAX_PROFILES {
            return Err("invalid_value");
        }
        if l.profiles.iter().any(|p| p.name.to_lowercase() == name.to_lowercase()) {
            return Err("mod_same_name");
        }
        let id = (1..).map(|n| format!("p{n}")).find(|i| l.profiles.iter().all(|p| p.id != *i)).unwrap_or_default();
        l.profiles.push(Profile { id: id.clone(), name, ..Default::default() });
        l.active = Some(id.clone());
        l.save_active();
        if !blank {
            return self.keep(&l);
        }
        let fresh = l.profiles.pop().map(|p| Profile { on: BTreeSet::new(), reloaded: Some(vec![]), ..p }).ok_or("mod_failed")?;
        self.change(|l| {
            l.profiles.push(fresh);
            l.wear(&id)
        })
    }

    /// Los mods se quedan como están.
    fn drop_profile(&self, id: &str) -> Res<()> {
        let mut l = self.list()?;
        l.profiles.retain(|p| p.id != id);
        l.active = l.active.filter(|a| a != id);
        self.keep(&l)
    }

    fn rows(&self) -> Res<Vec<Row>> {
        let l = self.list()?;
        let last = if is_re(&self.root) { crate::kit::last_used(&self.root).filter(|u| !l.watched.is_empty() && u.0 > l.watched) } else { None };
        let rows = l.mods.iter().enumerate().map(|(i, m)| {
            // Dos `.pak` nunca se pisan: cada uno tiene su número.
            let mine: BTreeSet<String> = m.files.iter().filter(|f| !f.starts_with(PAKS)).map(|f| f.to_lowercase()).collect();
            let there = |f: &String| {
                if !f.starts_with(PAKS) {
                    return self.root.join(f).is_file();
                }
                let from = self.store(&l, m).join(f);
                l.placed.iter().any(|(k, p)| p.from == from && self.root.join(k).is_file())
            };
            Row {
                id: m.id.clone(),
                name: m.name.clone(),
                on: m.on,
                added: m.added.clone(),
                count: m.files.len(),
                replaced: mine.iter().filter(|k| l.originals.get(*k) == Some(&true)).count(),
                beaten_by: l.mods[i + 1..].iter().filter(|o| m.on && o.on && o.files.iter().any(|f| mine.contains(&f.to_lowercase()))).map(|o| o.name.clone()).collect(),
                configs: m.files.iter().filter(|f| is_config(f) && !is_doc(f)).take(SHOWN).cloned().collect(),
                picture: self.image(&m.id).is_file(),
                source: m.source.clone(),
                broken: m.on && !m.files.iter().all(there),
                used: self.used(&l, m, last.as_ref()),
            }
        });
        Ok(rows.collect())
    }
}

impl Box {
    /// ¿Lo usó el juego la última vez? Solo se sabe con REFramework y archivos sueltos.
    fn used(&self, l: &List, m: &Pack, last: Option<&(String, BTreeSet<String>)>) -> Option<Used> {
        let mine: Vec<String> = m.files.iter().map(|f| f.to_lowercase()).filter(|f| f.starts_with("natives\\")).collect();
        if !m.on || mine.is_empty() || !is_re(&self.root) {
            return None;
        }
        Some(match last.filter(|u| u.0 > m.added) {
            Some((when, files)) => Used { state: if mine.iter().any(|f| files.contains(f)) { "yes" } else { "no" }, when: when.clone(), count: mine.iter().filter(|f| files.contains(*f)).count(), of: mine.len() },
            None => Used { state: if l.watched.is_empty() { "off" } else { "wait" }, when: String::new(), count: 0, of: mine.len() },
        })
    }
}

/// Pone una herramienta, o cambia la que había por la nueva.
pub(crate) fn put_tool(shelf: &Shelf, spot: &Spot, id: &str, name: &str, from: &Path, files: &[(String, String)]) -> Res<()> {
    let (b, source) = (Box::new(shelf, &spot.root), format!("{TOOL}{id}"));
    let ours: BTreeSet<String> = shelf.placed_in(&spot.root).iter().map(|p| p.to_lowercase()).collect();
    if files.iter().any(|f| ours.contains(&f.1.to_lowercase())) {
        return Err("mod_clash");
    }
    let before: Vec<String> = b.list()?.mods.iter().filter(|m| m.source == source).map(|m| m.id.clone()).collect();
    b.add(name, from, files, PathBuf::new(), &source, today())?;
    before.iter().try_for_each(|old| b.remove(old))
}

/// ¿Hay algún mod encendido con archivos ahí dentro?
pub(crate) fn uses(l: &List, top: &str) -> bool {
    l.mods.iter().any(|m| m.on && m.files.iter().any(|f| f.to_lowercase().starts_with(top)))
}

pub(crate) fn listed(shelf: &Shelf, root: &Path) -> Res<List> {
    Box::new(shelf, root).list()
}

/// A partir de ahora se puede saber qué mods usó el juego.
pub(crate) fn watch(shelf: &Shelf, root: &Path, mut l: List) -> Res<()> {
    l.watched = today();
    Box::new(shelf, root).keep(&l)
}

/// Archivos del juego que ahora son de estos mods.
pub(crate) fn taken(shelf: &Shelf, root: &Path) -> Vec<PathBuf> {
    Box::new(shelf, root).list().map(|l| l.placed.into_keys().map(|k| root.join(k)).collect()).unwrap_or_default()
}

// ---------- Dónde va cada mod ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Spotted {
    /// Carpeta de destino desde la del juego. Vacía: la del juego.
    folder: String,
    /// Se reconoció su forma; si no, es una suposición y decide el usuario.
    sure: bool,
}

struct Plan {
    /// Lo que sobra delante de cada ruta.
    strip: String,
    places: Vec<Spotted>,
}

const ROOT_FOLDERS: &[&str] = &["bepinex", "natives", "reframework", "r6", "red4ext", "melonloader", "ue4ss"];
const EXE_FILES: &[&str] = &["dxgi.dll", "d3d11.dll", "d3d12.dll", "d3d9.dll", "dinput8.dll", "winmm.dll", "version.dll", "winhttp.dll", "xinput1_3.dll", "xinput1_4.dll", "dsound.dll", "dwmapi.dll", "bink2w64.dll"];

fn top(path: &str) -> Option<&str> {
    path.split_once('\\').map(|p| p.0)
}

/// Carpetas del juego, sin entrar muy adentro.
fn game_folders(root: &Path) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut queue = std::collections::VecDeque::from([(String::new(), 0)]);
    while let Some((rel, depth)) = queue.pop_front() {
        for e in std::fs::read_dir(root.join(&rel)).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let n = e.file_name().to_string_lossy().into_owned();
            let p = if rel.is_empty() { n } else { format!("{rel}\\{n}") };
            if depth < 4 {
                queue.push_back((p.clone(), depth + 1));
            }
            out.push(p);
            if out.len() > 4000 {
                return out;
            }
        }
    }
    out
}

/// Un mod de RE Engine: carpetas del juego o un `.pak`, dentro de las que lo envuelvan.
fn plan_re(files: &[String]) -> Option<Plan> {
    let real: Vec<&str> = files.iter().map(String::as_str).filter(|f| !is_doc(f)).collect();
    let mut strip = String::new();
    for _ in 0..4 {
        let rest: Vec<String> = real.iter().filter_map(|f| f.strip_prefix(strip.as_str())).map(str::to_lowercase).collect();
        let tops: BTreeSet<&str> = rest.iter().filter_map(|f| top(f)).collect();
        if tops.contains("natives") || tops.contains("reframework") || rest.iter().any(|f| top(f).is_none() && (f.ends_with(".pak") || f == "dinput8.dll")) {
            return Some(Plan { strip, places: vec![Spotted { folder: String::new(), sure: true }] });
        }
        // Con las mayúsculas de verdad.
        let first = real.first()?.strip_prefix(strip.as_str()).and_then(top)?;
        if tops.len() != 1 || rest.iter().any(|f| top(f).is_none()) {
            return None;
        }
        strip = format!("{strip}{first}\\");
    }
    None
}

/// Carpeta propia dentro de `mods`, como la leen HedgeModManager, SA Mod Manager y Shin Ryu Mod Manager.
fn plan_named(files: &[String], base: &str, mark: Option<&str>, name: &str) -> Option<Plan> {
    let real: Vec<&str> = files.iter().map(String::as_str).filter(|f| !is_doc(f)).collect();
    let strip = match mark {
        // La ficha del mod dice cuál es su carpeta.
        Some(m) => {
            let at = real.iter().filter(|f| f.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case(m))).min_by_key(|f| f.matches('\\').count())?;
            at[..at.len() - m.len()].to_string()
        }
        None => {
            if real.iter().any(|f| is_program(f)) {
                return None;
            }
            let mut strip = String::new();
            for _ in 0..2 {
                let tops: BTreeSet<Option<&str>> = real.iter().map(|f| f.strip_prefix(strip.as_str()).and_then(top)).collect();
                match tops.into_iter().next() {
                    Some(Some(t)) if real.iter().all(|f| f.strip_prefix(strip.as_str()).is_some_and(|r| top(r) == Some(t))) => strip = format!("{strip}{t}\\"),
                    _ => break,
                }
                if !strip.to_lowercase().ends_with("mods\\") {
                    break;
                }
            }
            strip
        }
    };
    let own = strip.trim_end_matches('\\').rsplit('\\').next().filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("mods")).unwrap_or(name);
    let own = clean_name(own);
    (!own.is_empty()).then(|| Plan { strip, places: vec![Spotted { folder: under(base, &format!("mods\\{own}")), sure: true }] })
}

fn clean_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c)).take(60).collect();
    n.trim().trim_end_matches('.').to_string()
}

fn under(base: &str, rest: &str) -> String {
    if base.is_empty() { rest.to_string() } else { format!("{base}\\{rest}") }
}

/// Un mod de UE4SS: una carpeta con `Scripts\\main.lua` o `dlls\\main.dll`. Si ya trae su ruta completa, vale la general.
fn plan_script(files: &[String], exe_dir: &str, name: &str) -> Option<Plan> {
    let low = |f: &String| format!("\\{}", f.to_lowercase());
    if files.iter().any(|f| low(f).contains("\\ue4ss\\") || low(f).contains("\\binaries\\win64\\") || [".pak", ".ucas", "\\dwmapi.dll"].iter().any(|e| low(f).ends_with(e))) {
        return None;
    }
    let (f, tail) = files.iter().find_map(|f| ["\\scripts\\main.lua", "\\dlls\\main.dll"].iter().find(|e| low(f).ends_with(**e)).map(|e| (f, e.len())))?;
    // Sin la barra que se le puso delante para comparar.
    let strip = f[..(f.len() + 1 - tail)].to_string();
    let own = strip.trim_end_matches('\\').rsplit('\\').next().filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("mods")).map_or_else(|| clean_name(name), String::from);
    (!own.is_empty()).then(|| Plan { strip, places: vec![Spotted { folder: under(exe_dir, &format!("ue4ss\\Mods\\{own}")), sure: true }] })
}

/// Un mod de Unity suelto: BepInEx lee `BepInEx\\plugins` y MelonLoader, `Mods`.
fn plan_unity(files: &[String], exe_dir: &str, native: bool, name: &str) -> Option<Plan> {
    let real: Vec<&str> = files.iter().map(String::as_str).filter(|f| !is_doc(f)).collect();
    let loose = real.iter().any(|f| top(f).is_none() && f.to_lowercase().ends_with(".dll") && !EXE_FILES.contains(&f.to_lowercase().as_str()));
    let known = real.iter().filter_map(|f| top(f)).any(|t| ["bepinex", "melonloader", "mods", "plugins", "userlibs"].contains(&t.to_lowercase().as_str()));
    let own = clean_name(name);
    if !loose || known || own.is_empty() {
        return None;
    }
    let folder = if native { "Mods".to_string() } else { format!("BepInEx\\plugins\\{own}") };
    Some(Plan { strip: String::new(), places: vec![Spotted { folder: under(exe_dir, &folder), sure: true }] })
}

/// En Minecraft ya se ordenó al abrirlo. `name`: el del mod, por si no trae carpeta propia.
fn plan_for(spot: &Spot, files: &[String], folders: &[String], name: &str) -> Plan {
    let root = &spot.root;
    let exe_dir = spot.dir.strip_prefix(root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if crate::minecraft::is_craft(root) {
        return Plan { strip: String::new(), places: vec![Spotted { folder: String::new(), sure: true }] };
    }
    let own = match crate::kit::family(&spot.name) {
        _ if is_re(root) => plan_re(files),
        Some("hedge" | "samanager") => plan_named(files, "", Some("mod.ini"), name),
        Some("ryu") => plan_named(files, &exe_dir, None, name),
        Some(_) => None,
        None if crate::gamefiles::is_unreal(root) => plan_script(files, &exe_dir, name),
        None if spot.dir.join("UnityPlayer.dll").is_file() => plan_unity(files, &exe_dir, spot.dir.join("GameAssembly.dll").is_file(), name),
        None => None,
    };
    own.unwrap_or_else(|| plan(files, &exe_dir, folders, &root.file_name().unwrap_or_default().to_string_lossy()))
}

fn plan(files: &[String], exe_dir: &str, folders: &[String], game: &str) -> Plan {
    let real: Vec<&str> = files.iter().map(String::as_str).filter(|f| !is_doc(f)).collect();
    let has = |f: &str| folders.iter().any(|x| x.eq_ignore_ascii_case(f));
    let join = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { format!("{a}\\{b}") };
    // Dónde cuelga en el juego una carpeta que se llama igual.
    let home_of = |name: &str| folders.iter().filter(|f| f.rsplit('\\').next().is_some_and(|l| l.eq_ignore_ascii_case(name))).min_by_key(|f| f.matches('\\').count()).map(|f| f.rsplit_once('\\').map_or(String::new(), |p| p.0.to_string()));
    let mut strip = String::new();
    let mut places: Vec<Spotted> = Vec::new();
    for _ in 0..4 {
        let rest: Vec<&str> = real.iter().filter_map(|f| f.strip_prefix(strip.as_str())).collect();
        let tops: BTreeSet<&str> = rest.iter().filter_map(|f| top(f)).collect();
        let loose: Vec<String> = rest.iter().filter(|f| top(f).is_none()).map(|f| f.to_lowercase()).collect();
        let ends = |e: &[&str]| rest.iter().any(|f| e.iter().any(|x| f.to_lowercase().ends_with(x)));
        let paks = folders.iter().find(|f| f.to_lowercase().ends_with("content\\paks"));
        let found = if loose.iter().any(|f| EXE_FILES.contains(&f.as_str()) || f.ends_with(".asi")) || tops.iter().any(|t| ROOT_FOLDERS.contains(&t.to_lowercase().as_str())) {
            Some(exe_dir.to_string())
        } else if let Some(h) = tops.iter().filter(|t| t.len() > 2 && !t.eq_ignore_ascii_case(game)).find_map(|t| home_of(t)) {
            Some(h)
        } else if let (Some(p), true) = (paks, ends(&[".pak", ".ucas", ".utoc"])) {
            let inside = |n: &str| tops.iter().any(|t| t.eq_ignore_ascii_case(n));
            Some(if inside("~mods") || inside("LogicMods") { p.clone() } else { join(p, "~mods") }).filter(|_| !loose.is_empty() || inside("~mods") || inside("LogicMods"))
        } else if ends(&[".archive"]) && has("archive\\pc") && !loose.is_empty() {
            Some("archive\\pc\\mod".into())
        } else if loose.iter().any(|f| [".esp", ".esm", ".esl", ".bsa", ".ba2"].iter().any(|e| f.ends_with(e))) && has("Data") {
            Some("Data".into())
        } else if !loose.is_empty() && loose.iter().any(|f| f.ends_with(".dll")) && has(&join(exe_dir, "BepInEx\\plugins")) {
            Some(join(exe_dir, "BepInEx\\plugins"))
        } else {
            None
        };
        if let Some(folder) = found {
            places.push(Spotted { folder, sure: true });
            break;
        }
        // Una sola carpeta que lo envuelve todo: sobra.
        match (tops.iter().next(), tops.len(), loose.is_empty()) {
            (Some(t), 1, true) => strip = format!("{strip}{t}\\"),
            _ => break,
        }
    }
    if places.is_empty() {
        strip.clear();
    }
    for folder in [exe_dir.to_string(), String::new()].into_iter().chain(folders.iter().filter(|f| f.rsplit('\\').next().is_some_and(|l| ["mods", "mod", "~mods", "plugins", "data"].contains(&l.to_lowercase().as_str()))).take(6).cloned()) {
        if !places.iter().any(|p| p.folder.eq_ignore_ascii_case(&folder)) {
            places.push(Spotted { folder, sure: false });
        }
    }
    Plan { strip, places }
}

/// Carpetas entre las que hay que elegir cuando el mod trae varias versiones.
fn parts(files: &[String]) -> Vec<String> {
    let real: Vec<&str> = files.iter().map(String::as_str).filter(|f| !is_doc(f)).collect();
    // Carpetas del propio juego o de su herramienta: van todas juntas.
    if real.iter().any(|f| f.split('\\').take(2).any(|d| ROOT_FOLDERS.contains(&d.to_lowercase().as_str()))) {
        return vec![];
    }
    if let Some(t) = real.first().and_then(|f| top(f)).map(|t| format!("{t}\\")) {
        if real.iter().all(|f| f.starts_with(&t) && f[t.len()..].contains('\\')) {
            let inner: BTreeSet<String> = real.iter().filter_map(|f| top(&f[t.len()..]).map(|p| format!("{t}{p}"))).collect();
            return if inner.len() > 1 { inner.into_iter().collect() } else { vec![] };
        }
    }
    let tops: BTreeSet<&str> = real.iter().filter_map(|f| top(f)).collect();
    if tops.len() > 1 && real.iter().all(|f| f.contains('\\')) { tops.into_iter().map(String::from).collect() } else { vec![] }
}

/// Instalador con preguntas: esta app no sabe hacerlas.
fn is_guided(files: &[String]) -> bool {
    files.iter().any(|f| f.to_lowercase().ends_with("fomod\\moduleconfig.xml"))
}

fn tool_page(id: &str) -> Option<&'static str> {
    Some(match id {
        "vortex" => "https://www.nexusmods.com/about/vortex/",
        _ => return crate::kit::page(id),
    })
}

// ---------- Traer un mod ----------

/// Una carpeta ya descomprimida. Conserva su nombre: puede ser la del juego donde va el mod.
fn copy_folder(from: &Path, to: &Path) -> Res<()> {
    let to = to.join(from.file_name().ok_or("mod_damaged")?);
    let (mut all, mut queue, mut total) = (Vec::new(), vec![from.to_path_buf()], 0u64);
    while let Some(dir) = queue.pop() {
        go_on()?;
        for e in std::fs::read_dir(dir).map_err(why)?.flatten() {
            let m = std::fs::symlink_metadata(e.path()).map_err(why)?;
            if m.is_symlink() {
                return Err("mod_damaged");
            }
            if m.is_dir() {
                queue.push(e.path());
            } else {
                total += m.len();
                all.push((e.path(), m.len()));
            }
            if total > MAX_UNPACKED || all.len() > MAX_FILES || queue.len() > MAX_FILES {
                return Err("mod_too_big");
            }
        }
    }
    let mut done = 0;
    for (f, size) in all {
        go_on()?;
        let path = to.join(f.strip_prefix(from).map_err(|_| "mod_damaged")?);
        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(&f, &path)).map_err(why)?;
        done += size;
        tell("unpack", done, total);
    }
    Ok(())
}

pub(crate) fn unpack(file: &Path, to: &Path) -> Res<()> {
    if file.is_dir() {
        return copy_folder(file, to);
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    match end.as_str() {
        "zip" | "mcpack" | "mcaddon" => unpack_zip(file, to),
        "7z" => unpack_seven(file, to),
        // Windows sabe abrirlos: su `tar` no deja salir de la carpeta.
        "rar" => {
            use std::os::windows::process::CommandExt;
            tell("unpack", 0, 0);
            let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\tar.exe");
            let ok = std::process::Command::new(tar).arg("-xf").arg(file).arg("-C").arg(to).creation_flags(0x0800_0000).status().is_ok_and(|s| s.success());
            if ok { Ok(()) } else { Err("mod_rar") }
        }
        "exe" | "msi" | "bat" | "cmd" | "ps1" => Err("mod_is_program"),
        _ => std::fs::copy(file, to.join(name)).map(|_| ()).map_err(why),
    }
}

fn unpack_zip(file: &Path, to: &Path) -> Res<()> {
    let mut zip = std::fs::File::open(file).map_err(why).and_then(|f| zip::ZipArchive::new(f).map_err(|_| "mod_damaged"))?;
    if zip.len() > MAX_FILES {
        return Err("mod_too_big");
    }
    let (mut done, total) = (0u64, zip.decompressed_size().unwrap_or(0) as u64);
    if total > MAX_UNPACKED {
        return Err("mod_too_big");
    }
    for i in 0..zip.len() {
        go_on()?;
        let mut f = zip.by_index(i).map_err(|_| "mod_damaged")?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(|_| "mod_damaged")?.into_owned();
        write_one(&name, &mut f, to, &mut done, total)?;
    }
    Ok(())
}

fn unpack_seven(file: &Path, to: &Path) -> Res<()> {
    let a = sevenz_rust2::Archive::open(file).map_err(|_| "mod_damaged")?;
    let total = a.files.iter().map(|f| f.size()).sum::<u64>();
    if total > MAX_UNPACKED || a.files.len() > MAX_FILES {
        return Err("mod_too_big");
    }
    let (mut done, mut bad) = (0, None);
    let r = sevenz_rust2::decompress_file_with_extract_fn(file, to, |e, r, _| {
        let one = go_on().and_then(|()| if e.is_directory() { Ok(()) } else { write_one(e.name(), r, to, &mut done, total) });
        bad = one.err();
        Ok(bad.is_none())
    });
    bad.map_or(r.map_err(|_| "mod_damaged"), Err)
}

fn write_one(name: &str, r: &mut (impl std::io::Read + ?Sized), to: &Path, done: &mut u64, total: u64) -> Res<()> {
    use std::io::Read;
    let path = to.join(inner(name).ok_or("mod_damaged")?);
    let n = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::io::copy(&mut r.take(MAX_UNPACKED - *done), &mut std::fs::File::create(&path)?)).map_err(why)?;
    *done += n;
    tell("unpack", *done, total);
    if *done >= MAX_UNPACKED { Err("mod_too_big") } else { Ok(()) }
}

#[derive(Serialize, Debug)]
pub struct Preview {
    name: String,
    picture: bool,
    /// Si no está vacía, hay que elegir una antes de seguir.
    parts: Vec<String>,
    /// Cómo llama el autor a cada una; vacío si no lo dice.
    labels: Vec<String>,
    part: Option<String>,
    places: Vec<Choice>,
    /// Trae programas o bibliotecas.
    programs: usize,
    /// Instalador con preguntas que esta app no sabe hacer.
    guided: bool,
    /// Herramienta que este mod necesita y el juego aún no tiene.
    needs: Option<&'static str>,
    /// De dónde salió, para mirar en su página qué más pide.
    source: String,
    /// Lo lleva Reloaded-II, en su carpeta.
    reloaded: bool,
}

#[derive(Serialize, Debug)]
pub struct Choice {
    folder: String,
    sure: bool,
    count: usize,
    /// Archivos del juego que cambiaría, los primeros.
    replaces: Vec<String>,
    replaced: usize,
    /// Mods ya puestos que cambian lo mismo.
    clashes: Vec<String>,
    /// Pisa algo de OptiScaler, DLSS Enabler o RenoDX puestos desde la app.
    blocked: bool,
}

/// El archivo abierto que espera a que el usuario confirme.
#[derive(Serialize, Deserialize)]
struct Waiting {
    name: String,
    game: String,
    #[serde(default)]
    source: String,
}

fn waited(shelf: &Shelf) -> Res<Waiting> {
    std::fs::read(waiting(shelf).join("archivo.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("mod_missing")
}

fn waiting(shelf: &Shelf) -> PathBuf {
    shelf.root().join("entrada")
}

/// Qué archivo va a dónde: (ruta en el mod, ruta en el juego).
fn pairs(files: &[String], part: Option<&str>, strip: &str, folder: &str) -> Vec<(String, String)> {
    let start = part.map(|p| format!("{p}\\")).unwrap_or_default() + strip;
    let all = files.iter().filter(|f| f.starts_with(&start));
    let real = all.filter(|f| !is_doc(&f[start.len()..]));
    real.map(|f| (f.clone(), if folder.is_empty() { f[start.len()..].to_string() } else { format!("{folder}\\{}", &f[start.len()..]) })).collect()
}

/// Lo mismo, con los `.pak` de RE Engine apuntados para numerarlos al ponerlos.
fn pairs_for(root: &Path, files: &[String], part: Option<&str>, strip: &str, folder: &str) -> Vec<(String, String)> {
    let mut all = pairs(files, part, strip, folder);
    if is_re(root) {
        for (_, to) in all.iter_mut().filter(|(_, to)| !to.contains('\\') && to.to_lowercase().ends_with(".pak")) {
            *to = format!("{PAKS}{to}");
        }
    }
    all
}

/// Un dato de la ficha `modinfo.ini` de esa carpeta.
fn sheet(dir: &Path, key: &str) -> Option<String> {
    let text = std::fs::read(dir.join("modinfo.ini")).ok().filter(|b| b.len() < 200_000)?;
    let text = String::from_utf8_lossy(&text).into_owned();
    let line = text.lines().filter_map(|l| l.trim_start_matches('\u{feff}').split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case(key))?;
    let v: String = line.1.trim().chars().filter(|c| !c.is_control()).take(80).collect();
    (!v.is_empty()).then_some(v)
}

fn preview(shelf: &Shelf, spot: &Spot, part: Option<String>) -> Res<Preview> {
    let dir = waiting(shelf);
    let w = waited(shelf)?;
    if w.game != key_of(&spot.root) {
        return Err("mod_missing");
    }
    let mut files = Vec::new();
    list_files(&dir.join("contenido"), &dir.join("contenido"), &mut files)?;
    let content = dir.join("contenido");
    if let Some(n) = crate::reloaded::count(&content, &files) {
        let place = Choice { folder: "Reloaded-II".into(), sure: true, count: n, replaces: vec![], replaced: 0, clashes: vec![], blocked: false };
        return Ok(Preview {
            needs: crate::reloaded::home().is_none().then_some("reloaded"),
            picture: dir.join("imagen").is_file(),
            programs: files.iter().filter(|f| is_program(f)).count(),
            reloaded: true,
            source: w.source,
            name: w.name,
            parts: vec![],
            labels: vec![],
            part: None,
            places: vec![place],
            guided: false,
        });
    }
    let folders = game_folders(&spot.root);
    let inside: Vec<String> = match &part {
        Some(p) if files.iter().any(|f| f.starts_with(&format!("{p}\\"))) => files.iter().filter_map(|f| f.strip_prefix(&format!("{p}\\"))).map(String::from).collect(),
        Some(_) => return Err("invalid_value"),
        None => files.clone(),
    };
    let plan = plan_for(spot, &inside, &folders, &w.name);
    let many = if part.is_none() && !plan.places.first().is_some_and(|p| p.sure) { parts(&files) } else { vec![] };
    let packs = Box::new(shelf, &spot.root);
    let (list, ours) = (packs.list()?, shelf.placed_in(&spot.root));
    let places = plan.places.iter().map(|p| {
        let all = pairs_for(&spot.root, &files, part.as_deref(), &plan.strip, &p.folder);
        let keys: BTreeSet<String> = all.iter().filter(|a| !a.1.starts_with(PAKS)).map(|a| a.1.to_lowercase()).collect();
        let replaces: Vec<String> = all.iter().filter(|(_, to)| spot.root.join(to).is_file()).map(|a| a.1.clone()).collect();
        Choice {
            folder: p.folder.clone(),
            sure: p.sure,
            count: all.len(),
            replaced: replaces.len(),
            replaces: replaces.into_iter().take(SHOWN).collect(),
            clashes: list.mods.iter().filter(|m| m.on && m.files.iter().any(|f| keys.contains(&f.to_lowercase()))).map(|m| m.name.clone()).collect(),
            blocked: ours.iter().any(|o| keys.contains(&o.to_lowercase())),
        }
    });
    Ok(Preview {
        name: w.name,
        picture: dir.join("imagen").is_file(),
        programs: inside.iter().filter(|f| is_program(f)).count(),
        guided: is_guided(&files),
        needs: if many.is_empty() { crate::kit::missing(spot, &inside) } else { None },
        reloaded: false,
        source: w.source,
        labels: if many.iter().any(|p| sheet(&content.join(p), "name").is_some()) { many.iter().map(|p| sheet(&content.join(p), "name").unwrap_or_default()).collect() } else { vec![] },
        places: places.filter(|p| p.count > 0).collect(),
        parts: many,
        part,
    })
}

/// Lo que ya se sabe de un mod al traerlo.
#[derive(Default)]
struct Known {
    name: Option<String>,
    source: Option<String>,
    picture: Option<Vec<u8>>,
}

fn bring(shelf: &Shelf, spot: &Spot, file: &Path, known: Known) -> Res<Preview> {
    let dir = waiting(shelf);
    let _ = std::fs::remove_dir_all(&dir);
    let inside = dir.join("contenido");
    std::fs::create_dir_all(&inside).map_err(why)?;
    let done = unpack(file, &inside).and_then(|()| {
        if crate::minecraft::is_craft(&spot.root) {
            let kind = if crate::minecraft::is_bedrock(&spot.root) { crate::minecraft::Kind::Bedrock } else { crate::minecraft::Kind::Java };
            crate::minecraft::arrange(kind, &inside, &nice_name(file), unpack_zip)?;
        }
        // Un enlace podría llevar fuera de la carpeta.
        let mut all = Vec::new();
        list_files(&inside, &inside, &mut all)?;
        if all.iter().any(|f| std::fs::symlink_metadata(inside.join(f)).is_ok_and(|m| m.is_symlink())) {
            return Err("mod_damaged");
        }
        if all.is_empty() {
            return Err("mod_damaged");
        }
        write_json_atomic(&dir.join("archivo.json"), &Waiting { name: known.name.or_else(|| sheet_name(&inside, &all)).unwrap_or_else(|| nice_name(file)), game: key_of(&spot.root), source: known.source.or_else(|| nexus_id(file).map(|i| format!("nexus/{i}"))).unwrap_or_default() }).map_err(why)?;
        if let Some(b) = known.picture.or_else(|| picture_inside(&inside, &all)).or_else(|| {
            tell("image", 0, 0);
            crate::modsearch::picture_of(&spot.name, nexus_id(file)?)
        }) {
            let _ = std::fs::write(dir.join("imagen"), b);
        }
        preview(shelf, spot, None)
    });
    done.inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })
}

const MAX_PICTURE: u64 = 8_000_000;

fn small_picture(p: &Path) -> Option<Vec<u8>> {
    (p.metadata().ok()?.len() <= MAX_PICTURE).then(|| std::fs::read(p).ok())?.filter(|b| crate::net::is_picture(b))
}

/// Cómo lo llama su ficha, si solo trae una.
fn sheet_name(dir: &Path, files: &[String]) -> Option<String> {
    let mut all = files.iter().filter(|f| f.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("modinfo.ini")));
    let one = all.next().filter(|_| all.next().is_none())?;
    sheet(dir.join(one).parent()?, "name")
}

/// La que el autor metió para enseñar el mod, no una textura del juego.
fn picture_inside(dir: &Path, files: &[String]) -> Option<Vec<u8>> {
    let score = |f: &str| {
        let (f, name) = (f.to_lowercase(), f.rsplit('\\').next().unwrap_or(f).to_lowercase());
        let image = [".jpg", ".jpeg", ".png", ".webp"].iter().any(|e| name.ends_with(e));
        let shows = ["preview", "thumb", "screenshot", "cover", "banner"].iter().any(|w| name.contains(w)) || f.contains("fomod\\");
        image.then_some(if shows { 0 } else { 1 + f.matches('\\').count() }).filter(|s| *s <= 2)
    };
    let mut all: Vec<(usize, &String)> = files.iter().filter_map(|f| Some((score(f)?, f))).collect();
    all.sort();
    all.into_iter().take(5).find_map(|(_, f)| small_picture(&dir.join(f)))
}

/// Número del mod en los archivos de Nexus: «nombre-NÚMERO-versión-fecha».
fn nexus_id(file: &Path) -> Option<u64> {
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let words: Vec<&str> = stem.split('-').collect();
    let number = |w: &&str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    // Acaban con la fecha en segundos; sin ella, no son de Nexus.
    words.last().filter(|w| number(w) && w.len() == 10)?;
    words[..words.len() - 1].iter().skip(1).find(|w| number(w))?.parse().ok()
}

/// «Mejor luz-1234-1-0-1712345678.zip» → «Mejor luz».
fn nice_name(file: &Path) -> String {
    let stem = if file.is_dir() { file.file_name() } else { file.file_stem() }.unwrap_or_default().to_string_lossy().into_owned();
    let words: Vec<&str> = stem.split('-').collect();
    let keep = words.iter().skip(1).position(|w| w.len() >= 1 && w.bytes().all(|b| b.is_ascii_digit())).map_or(words.len(), |i| i + 1);
    let name = words[..keep].join("-").replace('_', " ").trim().chars().take(80).collect::<String>();
    if name.is_empty() { stem } else { name }
}

// ---------- Órdenes de la pantalla ----------

#[derive(Serialize, Debug)]
pub struct Row {
    id: String,
    name: String,
    on: bool,
    added: String,
    count: usize,
    /// Archivos del juego con copia guardada.
    replaced: usize,
    /// Mods posteriores que le ganan en algún archivo.
    beaten_by: Vec<String>,
    configs: Vec<String>,
    picture: bool,
    source: String,
    broken: bool,
    used: Option<Used>,
}

/// Si el juego cargó los archivos de un mod la última vez que se abrió.
#[derive(Serialize, Debug, PartialEq)]
pub struct Used {
    /// `off` (no se apunta), `wait` (aún no se ha jugado desde entonces), `yes` o `no`.
    state: &'static str,
    when: String,
    count: usize,
    of: usize,
}

/// Dónde se guardan los mods de un juego y cómo llegan a él.
#[derive(Serialize, Debug)]
pub struct Where {
    links: bool,
    /// En la carpeta de la app.
    app: bool,
    folder: String,
    game_disk: Option<Kind>,
    mods_disk: Option<Kind>,
    same: bool,
    /// Windows deja crear enlaces simbólicos.
    symlinks: bool,
}

#[derive(Serialize, Debug)]
pub struct Named {
    id: String,
    name: String,
    /// Mods encendidos.
    count: usize,
}

#[derive(Serialize, Debug)]
pub struct Packs {
    place: Where,
    profiles: Vec<Named>,
    active: Option<String>,
    mods: Vec<Row>,
    /// Algo puesto por la app: se puede volver a vainilla.
    changed: bool,
    tools: Vec<crate::kit::Shown>,
    reloaded: Option<crate::reloaded::State>,
    anticheat: Option<Anticheat>,
    craft: Option<crate::minecraft::Craft>,
}

#[tauri::command]
pub async fn packs_list(game: String, exe: String, app: AppHandle) -> Result<Packs, String> {
    crate::mods::look_at(app, game, exe, |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        let mods = b.rows()?;
        let l = b.list()?;
        let profiles = l.profiles.iter().map(|p| Named { id: p.id.clone(), name: p.name.clone(), count: l.mods.iter().filter(|m| p.on.contains(&m.id) && !m.source.starts_with(TOOL)).count() + if Some(&p.id) == l.active.as_ref() { crate::loaders::enabled(spot).map_or(0, |r| r.len()) } else { p.reloaded.as_ref().map_or(0, Vec::len) } }).collect();
        Ok(Packs { craft: crate::minecraft::about(&spot.root), profiles, active: l.active.clone(), place: b.whereabouts(&l, disks::symlinks_allowed(shelf.root())), changed: mods.iter().any(|m| m.on) || !shelf.placed_in(&spot.root).is_empty(), tools: crate::kit::shown(shelf, spot, &l), reloaded: crate::loaders::state(spot), anticheat: spot.anticheat_now(shelf), mods })
    })
    .await
}

/// El usuario elige el archivo que bajó. `None` si cierra el explorador.
#[tauri::command]
pub async fn packs_pick(game: String, exe: String, window: tauri::WebviewWindow, app: AppHandle) -> Result<Option<Preview>, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let downloads = crate::downloads::folder();
    let picked = tauri::async_runtime::spawn_blocking(move || ask_file(owner, downloads, Ask::Mod)).await.map_err(|_| "mod_failed")?;
    let Some(file) = picked else { return Ok(None) };
    crate::mods::change(app, game, exe, move |shelf, spot| bring(shelf, spot, &file, Known::default()).map(Some)).await
}

/// Trae un mod que el navegador acaba de bajar, de los que ofreció `downloads_look`.
#[tauri::command]
pub async fn packs_take(game: String, exe: String, name: String, site: String, app: AppHandle) -> Result<Preview, String> {
    let (file, id) = crate::downloads::path_of(&name).ok_or("mod_missing")?;
    crate::mods::change(app, game, exe, move |shelf, spot| bring(shelf, spot, &file, Known { source: id.map(|i| format!("nexus/{i}")), picture: id.and_then(|i| crate::modsearch::picture_now(&format!("{site}/{i}"))), name: None })).await
}

/// Lo último que el usuario soltó en la ventana. La pantalla solo recibe los nombres.
static DROPPED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Dragged {
    /// `over`, `drop` o `leave`.
    phase: &'static str,
    names: Vec<String>,
}

pub(crate) fn dragged(e: &tauri::DragDropEvent) -> Option<Dragged> {
    use tauri::DragDropEvent::{Drop, Enter, Leave};
    let of = |phase, l: &[PathBuf]| Some(Dragged { phase, names: l.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect() });
    match e {
        Enter { paths, .. } if !paths.is_empty() => of("over", paths),
        Drop { paths, .. } => {
            *DROPPED.lock().unwrap_or_else(|e| e.into_inner()) = paths.clone();
            of("drop", paths)
        }
        Leave => of("leave", &[]),
        _ => None,
    }
}

/// Trae uno de los que se soltaron, por su puesto en la lista.
#[tauri::command]
pub async fn packs_dropped(game: String, exe: String, at: usize, app: AppHandle) -> Result<Preview, String> {
    let file = DROPPED.lock().unwrap_or_else(|e| e.into_inner()).get(at).cloned().filter(|p| p.exists()).ok_or("mod_missing")?;
    crate::mods::change(app, game, exe, move |shelf, spot| bring(shelf, spot, &file, Known::default())).await
}

/// Baja un mod de GameBanana y lo deja listo para revisar.
#[tauri::command]
pub async fn packs_banana(game: String, exe: String, id: u64, file: u64, name: String, app: AppHandle) -> Result<Preview, String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        let dir = shelf.root().join("descargas").join("gamebanana");
        let name = name.trim().chars().take(80).collect::<String>();
        let done = crate::banana::fetch(id, file, &dir).and_then(|f| {
            bring(shelf, spot, &f, Known { name: (!name.is_empty()).then_some(name), source: Some(format!("gamebanana/{id}")), picture: crate::modsearch::picture_now(&format!("gamebanana/{id}")) })
        });
        let _ = std::fs::remove_dir_all(dir);
        done
    })
    .await
}

/// Qué se bajaría de Modrinth para ese mod, con lo que necesita. No baja nada.
#[tauri::command]
pub async fn packs_modrinth_plan(game: String, exe: String, id: u64, app: AppHandle) -> Result<Vec<crate::modrinth::Item>, String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| modrinth_plan(shelf, spot, id)).await
}

/// Lo baja y lo pone en su carpeta. Si ya estaba, cambia la versión.
#[tauri::command]
pub async fn packs_modrinth(game: String, exe: String, id: u64, accept: bool, app: AppHandle) -> Result<usize, String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        spot.accepted(shelf, accept)?;
        tell("search", 0, 0);
        let all = modrinth_plan(shelf, spot, id)?;
        let dir = shelf.root().join("descargas").join("modrinth");
        let done = crate::modrinth::fetch(&all, &dir).and_then(|()| put_items(shelf, spot, &all, &dir));
        let _ = std::fs::remove_dir_all(dir);
        done.map(|()| all.len())
    })
    .await
}

fn modrinth_plan(shelf: &Shelf, spot: &Spot, id: u64) -> Res<Vec<crate::modrinth::Item>> {
    let source = format!("modrinth/{id}");
    let ours = Box::new(shelf, &spot.root).list()?.mods.iter().any(|m| m.source == source);
    crate::modrinth::plan(&crate::minecraft::about(&spot.root).ok_or("mc_not_mod")?, &spot.root, id, ours)
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn put_items(shelf: &Shelf, spot: &Spot, all: &[crate::modrinth::Item], dir: &Path) -> Res<()> {
    let b = Box::new(shelf, &spot.root);
    for i in all {
        let source = format!("modrinth/{}", i.id);
        let before: Vec<String> = b.list()?.mods.iter().filter(|m| m.source == source).map(|m| m.id.clone()).collect();
        let picture = dir.join("imagen");
        let _ = std::fs::remove_file(&picture);
        if let Some(p) = crate::modsearch::picture_now(&source) {
            let _ = std::fs::write(&picture, p);
        }
        let files = [(i.file.clone(), format!("{}\\{}", i.what.folder(), i.file))];
        b.add(&i.name, dir, &files, picture, &source, today())?;
        for old in before {
            b.remove(&old)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn packs_preview(game: String, exe: String, part: Option<String>, app: AppHandle) -> Result<Preview, String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| preview(shelf, spot, part)).await
}

#[tauri::command]
pub async fn packs_drop(app: AppHandle) {
    let dir = waiting(&crate::mods::shelf(&app));
    let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(dir)).await;
}

fn add(shelf: &Shelf, spot: &Spot, name: &str, part: Option<String>, folder: &str) -> Res<()> {
    let p = preview(shelf, spot, part.clone())?;
    let name: String = name.trim().chars().take(80).collect();
    let choice = p.places.iter().find(|c| c.folder == folder).filter(|_| p.parts.is_empty() && !name.is_empty()).ok_or("invalid_value")?;
    if choice.blocked {
        return Err("mod_clash");
    }
    let content = waiting(shelf).join("contenido");
    if p.reloaded {
        crate::reloaded::put(shelf, spot, &content)?;
        let _ = std::fs::remove_dir_all(waiting(shelf));
        return Ok(());
    }
    let mut files = Vec::new();
    list_files(&content, &content, &mut files)?;
    let inside: Vec<String> = part.as_ref().map_or(files.clone(), |p| files.iter().filter_map(|f| f.strip_prefix(&format!("{p}\\"))).map(String::from).collect());
    let strip = plan_for(spot, &inside, &game_folders(&spot.root), &waited(shelf)?.name).strip;
    let all = pairs_for(&spot.root, &files, part.as_deref(), &strip, folder);
    crate::loaders::follow(shelf, spot, || Box::new(shelf, &spot.root).add(&name, &content, &all, waiting(shelf).join("imagen"), &waited(shelf)?.source, today()))?;
    crate::kit::after(shelf, spot)?;
    // Si traía varias carpetas, las demás esperan por si también las quiere.
    if part.is_none() {
        let _ = std::fs::remove_dir_all(waiting(shelf));
    }
    Ok(())
}

#[tauri::command]
pub async fn packs_add(game: String, exe: String, name: String, part: Option<String>, folder: String, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        spot.accepted(shelf, accept)?;
        add(shelf, spot, &name, part, &folder)
    })
    .await
}

/// Ninguno de esos mods pisa a OptiScaler, DLSS Enabler o RenoDX puestos desde la app.
fn no_clash(shelf: &Shelf, spot: &Spot, l: &List, pick: impl Fn(&Pack) -> bool) -> Res<()> {
    let ours: BTreeSet<String> = shelf.placed_in(&spot.root).iter().map(|p| p.to_lowercase()).collect();
    if l.mods.iter().any(|m| pick(m) && m.files.iter().any(|f| ours.contains(&f.to_lowercase()))) { Err("mod_clash") } else { Ok(()) }
}

/// Cambia de perfil también en Reloaded-II. `want`: los que quedan encendidos allí; sin dato, los de ahora.
fn with_reloaded(shelf: &Shelf, spot: &Spot, want: Option<Vec<String>>, work: impl FnOnce() -> Res<()>) -> Res<()> {
    let Some(now) = crate::loaders::enabled(spot) else { return work() };
    let want = want.unwrap_or_else(|| now.clone());
    if want != now {
        crate::loaders::ready(spot)?;
    }
    let b = Box::new(shelf, &spot.root);
    let note = |on: &[String]| {
        let mut l = b.list()?;
        let active = l.active.clone();
        let Some(p) = l.profiles.iter_mut().find(|p| Some(&p.id) == active.as_ref()) else { return Ok(()) };
        p.reloaded = Some(on.to_vec());
        b.keep(&l)
    };
    // El que se deja recuerda los suyos.
    note(&now)?;
    work()?;
    if want != now {
        crate::loaders::wear(shelf, spot, &want)?;
    }
    note(&want)
}

/// Cambia al perfil elegido: apaga unos mods y enciende otros.
#[tauri::command]
pub async fn packs_wear(game: String, exe: String, id: String, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        let l = b.list()?;
        let on = l.profiles.iter().find(|p| p.id == id).ok_or("mod_missing")?.on.clone();
        let other = l.profiles.iter().find(|p| p.id == id).and_then(|p| p.reloaded.clone());
        if !on.is_empty() || other.as_ref().is_some_and(|r| !r.is_empty()) {
            spot.accepted(shelf, accept)?;
        }
        no_clash(shelf, spot, &l, |m| on.contains(&m.id))?;
        with_reloaded(shelf, spot, other, || crate::loaders::follow(shelf, spot, || b.change(|l| l.wear(&id))))?;
        crate::kit::after(shelf, spot)
    })
    .await
}

#[tauri::command]
pub async fn packs_profile_new(game: String, exe: String, name: String, blank: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| with_reloaded(shelf, spot, blank.then(Vec::new), || crate::loaders::follow(shelf, spot, || Box::new(shelf, &spot.root).new_profile(&name, blank)))).await
}

#[tauri::command]
pub async fn packs_profile_drop(game: String, exe: String, id: String, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| Box::new(shelf, &spot.root).drop_profile(&id)).await
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    On,
    Off,
    Earlier,
    Later,
    Remove,
    /// Que REFramework apunte qué archivos carga.
    Watch,
}

#[tauri::command]
pub async fn packs_do(game: String, exe: String, id: String, act: Act, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        match act {
            Act::On => {
                spot.accepted(shelf, accept)?;
                no_clash(shelf, spot, &b.list()?, |m| m.id == id)?;
                crate::loaders::follow(shelf, spot, || b.switch(&id, true))?;
                crate::kit::after(shelf, spot)
            }
            Act::Off => crate::loaders::follow(shelf, spot, || b.switch(&id, false)),
            Act::Earlier => b.up(&id, false),
            Act::Later => b.up(&id, true),
            Act::Remove => crate::loaders::follow(shelf, spot, || b.remove(&id)),
            Act::Watch => crate::kit::after(shelf, spot),
        }
    })
    .await
}

/// Apaga todos los mods y quita los de imagen: el juego queda con sus archivos.
#[tauri::command]
pub async fn packs_vanilla(game: String, exe: String, app: AppHandle) -> Result<usize, String> {
    crate::mods::change(app, game, exe, |shelf, spot| {
        let left = clean_up(shelf, &spot.root)?;
        crate::loaders::follow(shelf, spot, || Box::new(shelf, &spot.root).vanilla())?;
        crate::kit::loose_off(&spot.root);
        Ok(left)
    })
    .await
}

/// Imagen de un mod; sin número, la del que se está añadiendo. Vacía si no hay.
#[tauri::command]
pub async fn packs_image(game: String, exe: String, id: String, app: AppHandle) -> Result<tauri::ipc::Response, String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        let path = if id.is_empty() {
            waiting(shelf).join("imagen")
        } else {
            b.image(&b.list()?.mods.iter().find(|m| m.id == id).ok_or("mod_missing")?.id)
        };
        Ok(tauri::ipc::Response::new(small_picture(&path).unwrap_or_default()))
    })
    .await
}

/// El usuario pone su propia imagen a un mod. `false` si cierra el explorador.
#[tauri::command]
pub async fn packs_image_pick(game: String, exe: String, id: String, window: tauri::WebviewWindow, app: AppHandle) -> Result<bool, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let picked = tauri::async_runtime::spawn_blocking(move || ask_file(owner, None, Ask::Picture)).await.map_err(|_| "mod_failed")?;
    let Some(file) = picked else { return Ok(false) };
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        let l = b.list()?;
        let m = l.mods.iter().find(|m| m.id == id).ok_or("mod_missing")?;
        let (bytes, to) = (small_picture(&file).ok_or("mod_bad_picture")?, b.image(&m.id));
        to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(to, bytes)).map_err(why)?;
        Ok(true)
    })
    .await
}

/// Abre en el Bloc de notas un archivo de ajustes de un mod puesto.
#[tauri::command]
pub async fn packs_config(game: String, exe: String, id: String, file: String, app: AppHandle) -> Result<(), String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        let l = b.list()?;
        let m = l.mods.iter().find(|m| m.id == id).ok_or("mod_missing")?;
        let rel = m.files.iter().find(|f| **f == file && is_config(f)).ok_or("invalid_value")?;
        let path = if m.on { b.root.join(rel) } else { b.store(&l, m).join(rel) };
        if !path.is_file() {
            return Err("mod_missing");
        }
        std::process::Command::new("notepad.exe").arg(path).spawn().map(|_| ()).map_err(why)
    })
    .await
}

/// Carpeta señalada que espera a que el usuario la confirme.
static PICKED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Vale como carpeta de mods: fuera del juego y de Windows, y se puede escribir.
fn good_library(dir: &Path, spot: &Spot) -> Res<PathBuf> {
    // La raíz de un disco no: se llenaría de carpetas sueltas.
    let dir = if dir.parent().is_none() { dir.join("Mods") } else { dir.to_path_buf() };
    let inside = format!("{}\\", key_of(&dir)).starts_with(&format!("{}\\", key_of(&spot.root)));
    if inside || crate::gamefiles::off_limits(&dir.join("x")) {
        return Err("mod_bad_folder");
    }
    std::fs::create_dir_all(&dir).map_err(why)?;
    let probe = dir.join("prueba-de-escritura.tmp");
    std::fs::write(&probe, b"").map_err(why)?;
    let _ = std::fs::remove_file(probe);
    Ok(dir)
}

/// El usuario elige dónde guardar sus mods. Aún no mueve nada.
#[tauri::command]
pub async fn packs_place_pick(game: String, exe: String, window: tauri::WebviewWindow, app: AppHandle) -> Result<Option<Where>, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let picked = tauri::async_runtime::spawn_blocking(move || ask_file(owner, None, Ask::Folder)).await.map_err(|_| "mod_failed")?;
    let Some(dir) = picked else { return Ok(None) };
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let dir = good_library(&dir, spot)?;
        let b = Box::new(shelf, &spot.root);
        let l = List { place: Some(b.own_folder(&dir)), ..b.list()? };
        *PICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
        Ok(Some(b.whereabouts(&l, disks::symlinks_allowed(shelf.root()))))
    })
    .await
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum To {
    Keep,
    App,
    Picked,
}

fn settle(shelf: &Shelf, spot: &Spot, links: bool, to: To, picked: Option<PathBuf>) -> Res<()> {
    let b = Box::new(shelf, &spot.root);
    let now = b.list()?;
    let library = match to {
        To::Keep => now.place.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf),
        To::App => None,
        To::Picked => Some(good_library(&picked.ok_or("invalid_value")?, spot)?),
    };
    let place = match (to, &library) {
        (To::Keep, _) => now.place.clone(),
        (_, Some(l)) => Some(b.own_folder(l)),
        _ => None,
    };
    if links {
        // Se comprueba antes de tocar el juego.
        let w = b.whereabouts(&List { place: place.clone(), ..Default::default() }, disks::symlinks_allowed(shelf.root()));
        if !w.symlinks && !w.same {
            return Err("mod_link_permission");
        }
    }
    b.relocate(links, place)?;
    write_json_atomic(&b.wish, &Wish { links, library }).map_err(|_| "mod_book")
}

#[tauri::command]
pub async fn packs_place_set(game: String, exe: String, links: bool, to: To, app: AppHandle) -> Result<(), String> {
    let picked = PICKED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    crate::mods::change(app, game, exe, move |shelf, spot| settle(shelf, spot, links, to, picked)).await
}

/// Página de Windows donde el usuario activa el modo de desarrollador.
#[tauri::command]
pub async fn packs_developers() -> Result<(), String> {
    let open = tauri::async_runtime::spawn_blocking(|| crate::commands::shell_open("ms-settings:developers")).await;
    if open.unwrap_or(false) { Ok(()) } else { Err("failed".into()) }
}

#[tauri::command]
pub async fn packs_tool(id: String) -> Result<(), String> {
    let url = tool_page(&id).ok_or("not_allowed")?;
    let open = tauri::async_runtime::spawn_blocking(move || crate::commands::shell_open(url)).await;
    if open.unwrap_or(false) { Ok(()) } else { Err("failed".into()) }
}

#[cfg(test)]
#[path = "packs_tests.rs"]
mod tests;
