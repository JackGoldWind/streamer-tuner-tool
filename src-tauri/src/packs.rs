//! Mods que el usuario baja por su cuenta: la app los guarda, los pone en el juego y los quita.
//! Antes de cambiar un archivo del juego guarda el original. Lo que hay en el juego es siempre
//! «los originales, más los mods encendidos por orden», así que volver a vainilla es apagarlos todos.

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
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Placed {
    sha: String,
    by: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct List {
    /// Por orden: si dos cambian lo mismo, manda el último.
    mods: Vec<Pack>,
    /// Archivo tocado (en minúsculas) → si el juego ya lo tenía; la copia está en `originales`.
    originals: BTreeMap<String, bool>,
    placed: BTreeMap<String, Placed>,
    /// Carpetas que no estaban antes.
    folders: BTreeSet<String>,
}

/// Los mods de un juego.
struct Box {
    home: PathBuf,
    root: PathBuf,
}

fn is_config(name: &str) -> bool {
    [".ini", ".cfg", ".json", ".toml", ".xml", ".conf", ".yaml", ".yml", ".lua", ".txt"].iter().any(|e| name.to_lowercase().ends_with(e))
}

fn is_doc(path: &str) -> bool {
    let n = path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    ["readme", "read me", "leeme", "changelog", "license", "licence", "credits", "instructions"].iter().any(|s| n.starts_with(s)) || [".url", ".nfo", ".md", ".pdf", ".docx"].iter().any(|e| n.ends_with(e)) || (!path.contains('\\') && [".png", ".jpg", ".jpeg", ".webp", ".txt"].iter().any(|e| n.ends_with(e)))
}

fn is_program(name: &str) -> bool {
    [".exe", ".dll", ".asi", ".bat", ".cmd", ".ps1", ".vbs", ".msi", ".scr", ".js"].iter().any(|e| name.to_lowercase().ends_with(e))
}

impl Box {
    fn new(shelf: &Shelf, root: &Path) -> Self {
        Self { home: shelf.root().join("juegos").join(&hex(&Sha256::digest(key_of(root)))[..16]), root: root.to_path_buf() }
    }

    fn list(&self) -> Res<List> {
        match std::fs::read(self.home.join("lista.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "mod_book"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(List::default()),
            Err(_) => Err("mod_book"),
        }
    }

    fn keep(&self, l: &List) -> Res<()> {
        write_json_atomic(&self.home.join("lista.json"), l).map_err(|_| "mod_book")
    }

    fn store(&self, id: &str) -> PathBuf {
        self.home.join("mods").join(id)
    }

    fn original(&self, key: &str) -> PathBuf {
        self.home.join("originales").join(key)
    }

    /// Deja el juego como dice la lista. Si algo falla a medias, lo ya hecho queda apuntado y se puede repetir.
    fn apply(&self, l: &mut List) -> Res<()> {
        let mut want: BTreeMap<String, (String, String)> = BTreeMap::new();
        for m in l.mods.iter().filter(|m| m.on) {
            for f in &m.files {
                want.insert(f.to_lowercase(), (m.id.clone(), f.clone()));
            }
        }
        // Antes de tocar nada, los originales.
        for (key, (_, rel)) in &want {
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

    fn write_all(&self, l: &mut List, want: &BTreeMap<String, (String, String)>) -> Res<()> {
        let all: BTreeSet<String> = want.keys().chain(l.originals.keys()).cloned().collect();
        let total = all.len() as u64;
        for (n, key) in all.into_iter().enumerate() {
            tell("copy", n as u64, total);
            let rel = want.get(&key).map_or(&key, |(_, r)| r).clone();
            let path = self.root.join(&rel);
            let now = sha_of(&path);
            if now.is_none() && path.exists() {
                return Err("mod_in_use");
            }
            let before = l.placed.get(&key).cloned();
            if let (Some(b), Some(now)) = (&before, &now) {
                if *now != b.sha {
                    let kept = self.store(&b.by).join(&rel);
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
            if let Some((by, _)) = want.get(&key) {
                let from = self.store(by).join(&rel);
                let sha = sha_of(&from).ok_or("mod_missing")?;
                if now.as_ref() != Some(&sha) {
                    self.make_folders(l, &rel)?;
                    std::fs::copy(&from, &path).map_err(why)?;
                }
                l.placed.insert(key, Placed { sha, by: by.clone() });
            } else {
                if l.originals.get(&key) == Some(&true) {
                    let from = self.original(&key);
                    if now.as_ref() != sha_of(&from).as_ref() {
                        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(&from, &path)).map_err(why)?;
                    }
                    let _ = std::fs::remove_file(from);
                } else if now.is_some() {
                    std::fs::remove_file(&path).map_err(why)?;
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
        let old = l.mods.clone();
        edit(&mut l)?;
        self.apply(&mut l).inspect_err(|_| {
            l.mods = old;
            let _ = self.apply(&mut l);
        })
    }

    fn add(&self, name: &str, from: &Path, files: &[(String, String)], added: String) -> Res<()> {
        let id = hex(&Sha256::digest(format!("{name}{added}{}", files.len())))[..12].to_string();
        let store = self.store(&id);
        let _ = std::fs::remove_dir_all(&store);
        for (n, (src, rel)) in files.iter().enumerate() {
            go_on()?;
            tell("store", n as u64, files.len() as u64);
            let to = store.join(rel);
            let (src, moved) = (from.join(src), to.parent().map_or(Ok(()), std::fs::create_dir_all));
            moved.and_then(|()| std::fs::rename(&src, &to).or_else(|_| std::fs::copy(&src, &to).map(|_| ()))).map_err(why)?;
        }
        let pack = Pack { id, name: name.into(), on: true, files: files.iter().map(|f| f.1.clone()).collect(), added };
        self.change(|l| {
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
        l.mods.retain(|m| m.id != id);
        self.keep(&l)?;
        let _ = std::fs::remove_dir_all(self.store(id));
        Ok(())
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
            l.mods.iter_mut().for_each(|m| m.on = false);
            Ok(())
        })
    }

    fn rows(&self) -> Res<Vec<Row>> {
        let l = self.list()?;
        let rows = l.mods.iter().enumerate().map(|(i, m)| {
            let mine: BTreeSet<String> = m.files.iter().map(|f| f.to_lowercase()).collect();
            Row {
                id: m.id.clone(),
                name: m.name.clone(),
                on: m.on,
                added: m.added.clone(),
                count: m.files.len(),
                replaced: mine.iter().filter(|k| l.originals.get(*k) == Some(&true)).count(),
                beaten_by: l.mods[i + 1..].iter().filter(|o| m.on && o.on && o.files.iter().any(|f| mine.contains(&f.to_lowercase()))).map(|o| o.name.clone()).collect(),
                configs: m.files.iter().filter(|f| is_config(f) && !is_doc(f)).take(SHOWN).cloned().collect(),
                broken: m.on && m.files.iter().any(|f| !self.root.join(f).is_file()),
            }
        });
        Ok(rows.collect())
    }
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
    if let Some(t) = real.first().and_then(|f| top(f)).map(|t| format!("{t}\\")) {
        if real.iter().all(|f| f.starts_with(&t) && f[t.len()..].contains('\\')) {
            let inner: BTreeSet<String> = real.iter().filter_map(|f| top(&f[t.len()..]).map(|p| format!("{t}{p}"))).collect();
            return if inner.len() > 1 { inner.into_iter().collect() } else { vec![] };
        }
    }
    let tops: BTreeSet<&str> = real.iter().filter_map(|f| top(f)).collect();
    if tops.len() > 1 && real.iter().all(|f| f.contains('\\')) { tops.into_iter().map(String::from).collect() } else { vec![] }
}

/// Herramienta pensada para ese juego cuando sus mods necesitan algo más que copiar archivos.
fn better(root: &Path, name: &str, files: &[String]) -> Option<&'static str> {
    let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let is = |l: &[&str]| l.iter().any(|x| n.contains(x));
    let low = |e: &str| files.iter().any(|f| f.to_lowercase().ends_with(e) || f.to_lowercase().contains(e));
    if low("fomod\\moduleconfig.xml") || is(&["skyrim", "fallout 4", "fallout new vegas", "fallout 3", "starfield", "oblivion", "morrowind"]) {
        Some("mo2")
    } else if root.join("re_chunk_000.pak").is_file() {
        Some("fluffy")
    } else if is(&["persona 3 reload", "persona 4", "persona 5", "sonic heroes", "metaphor refantazio"]) {
        Some("reloaded")
    } else if is(&["sonic frontiers", "sonic generations", "sonic x shadow", "sonic unleashed"]) {
        Some("hedge")
    } else if is(&["yakuza", "like a dragon", "judgment"]) {
        Some("ryu")
    } else if is(&["stardew valley"]) {
        Some("smapi")
    } else {
        None
    }
}

fn tool_page(id: &str) -> Option<&'static str> {
    Some(match id {
        "mo2" => "https://github.com/ModOrganizer2/modorganizer/releases/latest",
        "fluffy" => "https://www.fluffyquack.com/",
        "reloaded" => "https://github.com/Reloaded-Project/Reloaded-II/releases/latest",
        "hedge" => "https://github.com/hedge-dev/HedgeModManager/releases/latest",
        "ryu" => "https://github.com/SRMM-Studio/ShinRyuModManager/releases/latest",
        "smapi" => "https://smapi.io/",
        "vortex" => "https://www.nexusmods.com/about/vortex/",
        _ => return None,
    })
}

// ---------- Traer un mod ----------

fn unpack(file: &Path, to: &Path) -> Res<()> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    match end.as_str() {
        "zip" => unpack_zip(file, to),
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
    /// Si no está vacía, hay que elegir una antes de seguir.
    parts: Vec<String>,
    part: Option<String>,
    places: Vec<Choice>,
    /// Trae programas o bibliotecas.
    programs: usize,
    /// Instalador con preguntas que esta app no sabe hacer.
    guided: bool,
    tool: Option<&'static str>,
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

fn preview(shelf: &Shelf, spot: &Spot, part: Option<String>) -> Res<Preview> {
    let dir = waiting(shelf);
    let w: Waiting = std::fs::read(dir.join("archivo.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("mod_missing")?;
    if w.game != key_of(&spot.root) {
        return Err("mod_missing");
    }
    let mut files = Vec::new();
    list_files(&dir.join("contenido"), &dir.join("contenido"), &mut files)?;
    let (folders, exe_dir) = (game_folders(&spot.root), spot.dir.strip_prefix(&spot.root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let game = spot.root.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let inside: Vec<String> = match &part {
        Some(p) if files.iter().any(|f| f.starts_with(&format!("{p}\\"))) => files.iter().filter_map(|f| f.strip_prefix(&format!("{p}\\"))).map(String::from).collect(),
        Some(_) => return Err("invalid_value"),
        None => files.clone(),
    };
    let plan = plan(&inside, &exe_dir, &folders, &game);
    let many = if part.is_none() && !plan.places.first().is_some_and(|p| p.sure) { parts(&files) } else { vec![] };
    let packs = Box::new(shelf, &spot.root);
    let (list, ours) = (packs.list()?, shelf.placed_in(&spot.root));
    let places = plan.places.iter().map(|p| {
        let all = pairs(&files, part.as_deref(), &plan.strip, &p.folder);
        let keys: BTreeSet<String> = all.iter().map(|a| a.1.to_lowercase()).collect();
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
        programs: inside.iter().filter(|f| is_program(f)).count(),
        guided: files.iter().any(|f| f.to_lowercase().ends_with("fomod\\moduleconfig.xml")),
        tool: better(&spot.root, &spot.name, &files),
        places: places.filter(|p| p.count > 0).collect(),
        parts: many,
        part,
    })
}

fn bring(shelf: &Shelf, spot: &Spot, file: &Path) -> Res<Preview> {
    let dir = waiting(shelf);
    let _ = std::fs::remove_dir_all(&dir);
    let inside = dir.join("contenido");
    std::fs::create_dir_all(&inside).map_err(why)?;
    let done = unpack(file, &inside).and_then(|()| {
        // Un enlace podría llevar fuera de la carpeta.
        let mut all = Vec::new();
        list_files(&inside, &inside, &mut all)?;
        if all.iter().any(|f| std::fs::symlink_metadata(inside.join(f)).is_ok_and(|m| m.is_symlink())) {
            return Err("mod_damaged");
        }
        if all.is_empty() {
            return Err("mod_damaged");
        }
        write_json_atomic(&dir.join("archivo.json"), &Waiting { name: nice_name(file), game: key_of(&spot.root) }).map_err(why)?;
        preview(shelf, spot, None)
    });
    done.inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })
}

/// «Mejor luz-1234-1-0-1712345678.zip» → «Mejor luz».
fn nice_name(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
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
    broken: bool,
}

#[derive(Serialize, Debug)]
pub struct Packs {
    mods: Vec<Row>,
    /// Algo puesto por la app: se puede volver a vainilla.
    changed: bool,
    tool: Option<&'static str>,
    anticheat: Option<Anticheat>,
}

#[tauri::command]
pub async fn packs_list(game: String, exe: String, app: AppHandle) -> Result<Packs, String> {
    crate::mods::look_at(app, game, exe, |shelf, spot| {
        let mods = Box::new(shelf, &spot.root).rows()?;
        Ok(Packs { changed: mods.iter().any(|m| m.on) || !shelf.placed_in(&spot.root).is_empty(), tool: better(&spot.root, &spot.name, &[]), anticheat: spot.anticheat_now(shelf), mods })
    })
    .await
}

/// El usuario elige el archivo que bajó. `None` si cierra el explorador.
#[tauri::command]
pub async fn packs_pick(game: String, exe: String, window: tauri::WebviewWindow, app: AppHandle) -> Result<Option<Preview>, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let downloads = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")).filter(|p| p.is_dir());
    let picked = tauri::async_runtime::spawn_blocking(move || crate::gamefiles::ask_file(owner, downloads, true)).await.map_err(|_| "mod_failed")?;
    let Some(file) = picked else { return Ok(None) };
    crate::mods::change(app, game, exe, move |shelf, spot| bring(shelf, spot, &file).map(Some)).await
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
    let mut files = Vec::new();
    list_files(&content, &content, &mut files)?;
    let inside: Vec<String> = part.as_ref().map_or(files.clone(), |p| files.iter().filter_map(|f| f.strip_prefix(&format!("{p}\\"))).map(String::from).collect());
    let exe_dir = spot.dir.strip_prefix(&spot.root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let strip = plan(&inside, &exe_dir, &game_folders(&spot.root), &spot.root.file_name().unwrap_or_default().to_string_lossy()).strip;
    Box::new(shelf, &spot.root).add(&name, &content, &pairs(&files, part.as_deref(), &strip, folder), chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string())?;
    let _ = std::fs::remove_dir_all(waiting(shelf));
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

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    On,
    Off,
    Earlier,
    Later,
    Remove,
}

#[tauri::command]
pub async fn packs_do(game: String, exe: String, id: String, act: Act, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        match act {
            Act::On => {
                spot.accepted(shelf, accept)?;
                let ours: BTreeSet<String> = shelf.placed_in(&spot.root).iter().map(|p| p.to_lowercase()).collect();
                if b.list()?.mods.iter().any(|m| m.id == id && m.files.iter().any(|f| ours.contains(&f.to_lowercase()))) {
                    return Err("mod_clash");
                }
                b.switch(&id, true)
            }
            Act::Off => b.switch(&id, false),
            Act::Earlier => b.up(&id, false),
            Act::Later => b.up(&id, true),
            Act::Remove => b.remove(&id),
        }
    })
    .await
}

/// Apaga todos los mods y quita los de imagen: el juego queda con sus archivos.
#[tauri::command]
pub async fn packs_vanilla(game: String, exe: String, app: AppHandle) -> Result<usize, String> {
    crate::mods::change(app, game, exe, |shelf, spot| {
        let left = clean_up(shelf, &spot.root)?;
        Box::new(shelf, &spot.root).vanilla().map(|()| left)
    })
    .await
}

/// Abre en el Bloc de notas un archivo de ajustes de un mod puesto.
#[tauri::command]
pub async fn packs_config(game: String, exe: String, id: String, file: String, app: AppHandle) -> Result<(), String> {
    crate::mods::look_at(app, game, exe, move |shelf, spot| {
        let b = Box::new(shelf, &spot.root);
        let m = b.list()?.mods.into_iter().find(|m| m.id == id).ok_or("mod_missing")?;
        let rel = m.files.iter().find(|f| **f == file && is_config(f)).ok_or("invalid_value")?;
        let path = if m.on { b.root.join(rel) } else { b.store(&m.id).join(rel) };
        if !path.is_file() {
            return Err("mod_missing");
        }
        std::process::Command::new("notepad.exe").arg(path).spawn().map(|_| ()).map_err(why)
    })
    .await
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
