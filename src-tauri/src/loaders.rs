//! Mods que el usuario ya tenía en otro gestor. Los de Sonic se llevan aquí: SA Mod Manager (también el antiguo,
//! que guarda su lista en un .ini) y HedgeModManager. Los de Reloaded-II, en `reloaded`.

use crate::mods::{key_of, why, Res, Shelf, Spot};
use crate::reloaded::{Loads, Row, State};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Dónde apunta cada gestor los mods encendidos.
#[derive(Debug, PartialEq)]
enum Book {
    /// SA Mod Manager: «Mod1=carpeta». Manda el último.
    Old(PathBuf),
    /// SA Mod Manager de ahora: el perfil en uso. Manda el último.
    Json(PathBuf),
    /// HedgeModManager. Manda el primero.
    Hedge(PathBuf),
}

struct Sonic {
    book: Book,
    /// Su carpeta de mods.
    mods: PathBuf,
    /// El juego lo carga al abrirse.
    live: bool,
}

// ---------- Archivos .ini ----------

/// El texto y cómo volver a escribirlo: en UTF-8, o byte a byte si está en otra escritura.
struct Text {
    lines: Vec<String>,
    utf8: bool,
    mark: bool,
}

fn open(path: &Path) -> Option<Text> {
    let all = std::fs::read(path).ok().filter(|b| b.len() < 4_000_000)?;
    let bytes = all.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&all);
    let (text, utf8) = match std::str::from_utf8(bytes) {
        Ok(t) => (t.to_string(), true),
        Err(_) => (bytes.iter().map(|b| *b as char).collect(), false),
    };
    Some(Text { lines: text.lines().map(String::from).collect(), utf8, mark: bytes.len() != all.len() })
}

impl Text {
    fn bytes(&self) -> Res<Vec<u8>> {
        let text = self.lines.iter().map(|l| format!("{l}\r\n")).collect::<String>();
        let mut out = if self.mark { b"\xef\xbb\xbf".to_vec() } else { vec![] };
        if self.utf8 {
            out.extend(text.bytes());
        } else {
            for c in text.chars() {
                out.push(u8::try_from(c as u32).map_err(|_| "lm_unreadable")?);
            }
        }
        Ok(out)
    }

    /// Las claves de un apartado; sin nombre, las de antes del primero.
    fn part(&self, name: &str) -> Vec<(&str, &str)> {
        let mut here = name.is_empty();
        let mut out = vec![];
        for l in self.lines.iter().map(|l| l.trim()) {
            if let Some(n) = l.strip_prefix('[').and_then(|l| l.split(']').next()) {
                here = n.eq_ignore_ascii_case(name);
            } else if let Some((k, v)) = l.split_once('=').filter(|_| here && !l.starts_with(';')) {
                out.push((k.trim(), v.trim()));
            }
        }
        out
    }

    fn get(&self, part: &str, key: &str) -> Option<String> {
        self.part(part).into_iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim_matches('"').to_string())
    }

    /// Cambia las claves que cumplen `old` por esas líneas, al final de su apartado. Lo demás no se toca.
    fn swap(&mut self, part: &str, old: impl Fn(&str) -> bool, new: Vec<String>) {
        let title = |l: &str| l.trim().strip_prefix('[').and_then(|l| l.split(']').next()).map(String::from);
        let start = if part.is_empty() { 0 } else {
            match self.lines.iter().position(|l| title(l).is_some_and(|t| t.eq_ignore_ascii_case(part))) {
                Some(i) => i + 1,
                None => {
                    self.lines.push(format!("[{part}]"));
                    self.lines.len()
                }
            }
        };
        let end = self.lines[start..].iter().position(|l| title(l).is_some()).map_or(self.lines.len(), |i| start + i);
        let mut inside: Vec<String> = self.lines[start..end].iter().filter(|l| !l.split_once('=').is_some_and(|(k, _)| old(k.trim()))).cloned().collect();
        let at = inside.iter().rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
        inside.splice(at..at, new);
        self.lines.splice(start..end, inside);
    }
}

/// «Mod12» con `start` «Mod».
fn number(key: &str, start: &str) -> Option<usize> {
    key.get(..start.len()).filter(|k| k.eq_ignore_ascii_case(start)).and_then(|_| key[start.len()..].parse().ok())
}

fn numbered(all: &[(&str, &str)], start: &str) -> Vec<String> {
    let mut l: Vec<(usize, &str)> = all.iter().filter_map(|(k, v)| Some((number(k, start)?, *v))).collect();
    l.sort_by_key(|x| x.0);
    l.into_iter().map(|x| x.1.trim_matches('"').to_string()).collect()
}

/// El gestor antiguo escribe «\\» por cada «\» y «\;» por «;».
fn plain(v: &str) -> String {
    let mut out = String::new();
    let mut c = v.chars();
    while let Some(x) = c.next() {
        out.push(if x == '\\' { c.next().unwrap_or('\\') } else { x });
    }
    out
}

fn escaped(v: &str) -> String {
    v.replace('\\', "\\\\").replace(';', "\\;")
}

// ---------- Encontrarlos ----------

fn profile(dir: &Path, folder: &str) -> Option<PathBuf> {
    let v: Value = crate::reloaded::read(&dir.join("Profiles.json"))?;
    let name = v["ProfilesList"][v["ProfileIndex"].as_u64().unwrap_or(0) as usize]["Filename"].as_str()?;
    Some(dir.join(folder).join(crate::mods::inner(name)?)).filter(|p| p.is_file())
}

/// `local`: la carpeta donde guardaban sus ajustes algunas versiones.
fn sonic_at(dir: &Path, local: Option<&Path>) -> Option<Sonic> {
    let mods = dir.join("mods");
    let two = dir.join("sonic2app.exe").is_file();
    if two || dir.join("system").join("CHRMODELS.dll").is_file() {
        let (id, old, kept) = if two { ("SA2", "SA2ModLoader.ini", r"resource\gd_PC\DLL\Win32\Data_DLL_orig.dll") } else { ("SADX", "SADXModLoader.ini", r"system\CHRMODELS_orig.dll") };
        let live = dir.join(kept).is_file();
        let places = [Some(mods.join(".modloader").join("profiles")), Some(dir.join("SAManager").join(id)), local.map(|l| l.join("SAManager").join(id))];
        let json = places.into_iter().flatten().find_map(|p| profile(&p, "")).map(Book::Json);
        let book = json.or_else(|| Some(mods.join(old)).filter(|p| p.is_file()).map(Book::Old))?;
        return Some(Sonic { book, mods, live });
    }
    let config = open(&dir.join("cpkredir.ini"))?;
    let base = config.get("CPKREDIR", "ModsDbIni").filter(|p| p.to_lowercase().ends_with(".ini")).map(|p| dir.join(p))?;
    let mods = base.parent().filter(|p| p.is_dir())?.to_path_buf();
    Some(Sonic { live: config.get("CPKREDIR", "Enabled").is_none_or(|v| v != "0"), book: Book::Hedge(base), mods })
}

fn sonic(spot: &Spot) -> Option<Sonic> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    sonic_at(&spot.dir, local.as_deref()).or_else(|| sonic_at(&spot.root, local.as_deref()))
}

/// El gestor que este juego ya tiene en uso.
pub(crate) fn there(spot: &Spot) -> Option<&'static str> {
    sonic(spot).map(|s| s.kind())
}

/// El programa del gestor, si está junto al juego.
pub(crate) fn program(spot: &Spot, id: &str) -> Option<PathBuf> {
    let names: &[&str] = match id {
        "samanager" => &["SAModManager.exe", "SA2ModManager.exe", "SADXModManager.exe"],
        "hedge" => &["HedgeModManager.exe"],
        _ => &[],
    };
    [&spot.dir, &spot.root].into_iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

/// Carpetas con ficha, desde la de mods. Algunos guardan varios mods dentro de una.
fn folders(mods: &Path) -> Vec<String> {
    fn walk(base: &Path, rel: &str, depth: usize, out: &mut Vec<String>) {
        for e in std::fs::read_dir(base.join(rel)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !e.path().is_dir() {
                continue;
            }
            let here = if rel.is_empty() { name } else { format!("{rel}\\{name}") };
            if e.path().join("mod.ini").is_file() {
                out.push(here);
            } else if depth < 2 {
                walk(base, &here, depth + 1, out);
            }
        }
    }
    let mut out = vec![];
    walk(mods, "", 0, &mut out);
    out.sort_by_key(|f| f.to_lowercase());
    out
}

impl Sonic {
    fn kind(&self) -> &'static str {
        if matches!(self.book, Book::Hedge(_)) { "hedge" } else { "samanager" }
    }

    fn path(&self) -> &Path {
        match &self.book {
            Book::Old(p) | Book::Json(p) | Book::Hedge(p) => p,
        }
    }

    /// Los encendidos, en su orden y por su carpeta.
    fn on(&self) -> Res<Vec<String>> {
        if let Book::Json(p) = &self.book {
            let v = crate::reloaded::read(p).ok_or("lm_unreadable")?;
            return Ok(crate::reloaded::strings(&v["EnabledMods"]).iter().map(|m| m.replace('/', "\\")).collect());
        }
        // HedgeModManager puede no haberla guardado aún.
        let Some(t) = open(self.path()) else { return if self.path().exists() { Err("lm_unreadable") } else { Ok(vec![]) } };
        Ok(match &self.book {
            Book::Hedge(_) => {
                let all = t.part("Mods");
                numbered(&t.part("Main"), "ActiveMod").into_iter().map(|id| all.iter().find(|(k, _)| k.eq_ignore_ascii_case(&id)).and_then(|(_, v)| folder_of(v)).unwrap_or(id)).collect()
            }
            _ => numbered(&t.part(""), "Mod").iter().map(|m| plain(m).replace('/', "\\")).collect(),
        })
    }

    fn write(&self, shelf: &Shelf, want: &[String]) -> Res<()> {
        let path = self.path();
        let bytes = match &self.book {
            Book::Json(p) => {
                let mut v = crate::reloaded::read(p).ok_or("lm_unreadable")?;
                v["EnabledMods"] = json!(want);
                serde_json::to_vec_pretty(&v).map_err(|_| "mod_failed")?
            }
            Book::Old(p) => {
                let mut t = open(p).ok_or("lm_unreadable")?;
                t.swap("", |k| number(k, "Mod").is_some(), want.iter().enumerate().map(|(i, m)| format!("Mod{}={}", i + 1, escaped(m))).collect());
                t.bytes()?
            }
            Book::Hedge(p) => {
                let mut t = open(p).unwrap_or(Text { lines: vec![], utf8: true, mark: false });
                let known: Vec<(String, String)> = t.part("Mods").into_iter().map(|(k, v)| (k.to_string(), folder_of(v).unwrap_or_default())).collect();
                let (mut ids, mut new) = (vec![], vec![]);
                for m in want {
                    let id = known.iter().find(|(k, f)| f.eq_ignore_ascii_case(m) || k.eq_ignore_ascii_case(m)).map(|(k, _)| k.clone()).unwrap_or_else(|| {
                        let id = guid(m);
                        new.push(format!("{id}=\"{}\"", self.mods.join(m).join("mod.ini").to_string_lossy()));
                        id
                    });
                    ids.push(id);
                }
                let mut main = vec![format!("ActiveModCount={}", ids.len())];
                main.extend(ids.iter().enumerate().map(|(i, id)| format!("ActiveMod{i}=\"{id}\"")));
                t.swap("Main", |k| k.eq_ignore_ascii_case("ActiveModCount") || number(k, "ActiveMod").is_some(), main);
                t.swap("Mods", |_| false, new);
                t.bytes()?
            }
        };
        // Una copia de cómo estaba antes de que la app lo tocara.
        let copy = shelf.root().join("gestores").join(format!("{}-{}", &hash(&key_of(path))[..16], path.file_name().unwrap_or_default().to_string_lossy()));
        if path.is_file() && !copy.exists() {
            copy.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(path, &copy)).map_err(why)?;
        }
        let new = path.with_extension("nuevo");
        std::fs::write(&new, bytes).and_then(|()| std::fs::rename(&new, path)).map_err(|e| {
            let _ = std::fs::remove_file(&new);
            why(e)
        })
    }

    fn rows(&self) -> Res<Vec<Row>> {
        let on = self.on()?;
        let is_on = |f: &str| on.iter().position(|m| m.eq_ignore_ascii_case(f));
        let mut out: Vec<(Option<usize>, Row)> = folders(&self.mods).into_iter().map(|f| {
            let t = open(&self.mods.join(&f).join("mod.ini")).unwrap_or(Text { lines: vec![], utf8: true, mark: false });
            let hedge = self.kind() == "hedge";
            let say = |keys: &[&str]| {
                let of = |p: &str| keys.iter().find_map(|k| t.get(p, k)).filter(|v| !v.is_empty());
                let v = if hedge { of("Desc").or_else(|| of("Details")) } else { of("").map(|v| plain(&v)) };
                v.unwrap_or_default().chars().take(120).collect::<String>()
            };
            let codes = if hedge { t.get("Main", "CodeFile") } else { t.get("", "Codes") }.is_some_and(|c| !c.is_empty());
            let at = is_on(&f);
            (at, Row { name: Some(say(&["Title", "Name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| f.clone()), author: say(&["Author", "Author0"]), version: say(&["Version"]), on: at.is_some(), missing: vec![], picture: false, codes, used_by: vec![], settings: false, id: f })
        }).collect();
        out.sort_by_key(|(at, r)| (at.is_none(), at.unwrap_or(0), r.name.to_lowercase()));
        Ok(out.into_iter().map(|x| x.1).collect())
    }

    /// El recién encendido manda sobre los demás.
    fn add(&self, l: &mut Vec<String>, id: &str) {
        l.retain(|m| !m.eq_ignore_ascii_case(id));
        if self.kind() == "hedge" { l.insert(0, id.into()) } else { l.push(id.into()) }
    }

    fn switch(&self, shelf: &Shelf, id: Option<&str>, on: bool) -> Res<()> {
        let mut l = self.on()?;
        match id {
            Some(id) if !folders(&self.mods).iter().any(|f| f == id) => return Err("mod_missing"),
            Some(id) if on => self.add(&mut l, id),
            Some(id) => l.retain(|m| !m.eq_ignore_ascii_case(id)),
            None => l.clear(),
        }
        self.write(shelf, &l)
    }

    /// Hace el cambio, enciende los mods que han llegado y olvida los que ya no están.
    fn follow<T>(&self, shelf: &Shelf, work: impl FnOnce() -> Res<T>) -> Res<T> {
        let before: BTreeSet<String> = folders(&self.mods).into_iter().collect();
        let done = work()?;
        let after: BTreeSet<String> = folders(&self.mods).into_iter().collect();
        if before != after {
            let mut l = self.on()?;
            l.retain(|m| !before.difference(&after).any(|g| g.eq_ignore_ascii_case(m)));
            after.difference(&before).for_each(|f| self.add(&mut l, f));
            self.write(shelf, &l)?;
        }
        Ok(done)
    }
}

/// «C:\…\mods\Nombre\mod.ini» → «Nombre».
fn folder_of(path: &str) -> Option<String> {
    Path::new(path.trim_matches('"')).parent()?.file_name().map(|n| n.to_string_lossy().into_owned())
}

fn hash(text: &str) -> String {
    crate::mods::hex(&Sha256::digest(text))
}

fn guid(text: &str) -> String {
    let h = hash(text);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ---------- Lo que usa la app, sea cual sea el gestor ----------

/// Con el gestor abierto, al guardar escribiría lo suyo encima.
fn closed() -> Res<()> {
    let open = |n: &str| ["hedgemodmanager", "samodmanager", "sa2modmanager", "sadxmodmanager"].iter().any(|m| n.starts_with(m));
    if crate::gamefiles::processes().iter().any(|(n, _)| open(n)) { Err("lm_open") } else { Ok(()) }
}

pub(crate) fn state(spot: &Spot) -> Option<State> {
    let Some(s) = sonic(spot) else { return crate::reloaded::state(spot) };
    let rows = s.rows();
    Some(State { kind: s.kind(), installed: true, loads: if s.live { Loads::Always } else { Loads::No }, unreadable: rows.is_err(), helpers: vec![], mods: rows.unwrap_or_default() })
}

pub(crate) fn enabled(spot: &Spot) -> Option<Vec<String>> {
    sonic(spot).map_or_else(|| crate::reloaded::enabled(spot), |s| s.on().ok())
}

pub(crate) fn ready(spot: &Spot) -> Res<()> {
    if sonic(spot).is_some() { closed() } else { crate::reloaded::ready() }
}

pub(crate) fn wear(shelf: &Shelf, spot: &Spot, want: &[String]) -> Res<()> {
    let Some(s) = sonic(spot) else { return crate::reloaded::wear(shelf, spot, want) };
    closed()?;
    let have = folders(&s.mods);
    s.write(shelf, &want.iter().filter(|m| have.iter().any(|f| f.eq_ignore_ascii_case(m))).cloned().collect::<Vec<_>>())
}

/// `None` si este juego no es de estos gestores.
pub(crate) fn switch(shelf: &Shelf, spot: &Spot, id: Option<&str>, on: bool) -> Option<Res<()>> {
    sonic(spot).map(|s| closed().and_then(|()| s.switch(shelf, id, on)))
}

/// Un cambio en la carpeta de mods, con la lista del gestor al día.
pub(crate) fn follow<T>(shelf: &Shelf, spot: &Spot, work: impl FnOnce() -> Res<T>) -> Res<T> {
    let Some(s) = sonic(spot) else { return work() };
    closed()?;
    s.on()?;
    s.follow(shelf, work)
}

#[cfg(test)]
#[path = "loaders_tests.rs"]
mod tests;
