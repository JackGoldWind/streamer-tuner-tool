//! Modrinth: mods de Minecraft. Deja buscar y bajar sin cuenta. Se piden los que valen para la
//! versión y el cargador de la instalación, con los otros mods que necesitan.

use crate::minecraft::Craft;
use crate::modsearch::{text, words_of, Found, Order, Page, Site};
use crate::mods::{go_on, hex, tell, why, Res};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha512};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

const PER: u32 = 20;
const MAX_ITEMS: usize = 40;
const MAX_FILE: u64 = 2_000_000_000;
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Sus números son ocho letras; la pantalla trabaja con números.
fn to_number(id: &str) -> Option<u64> {
    (id.len() == 8).then(|| id.bytes().try_fold(0u64, |n, b| Some(n * 62 + LETTERS.iter().position(|l| *l == b)? as u64)))?
}

pub(crate) fn to_id(mut n: u64) -> String {
    let mut out = [b'0'; 8];
    for c in out.iter_mut().rev() {
        *c = LETTERS[(n % 62) as usize];
        n /= 62;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ask(path: &str) -> Res<Value> {
    serde_json::from_slice(&crate::net::modrinth(path).map_err(|_| "network")?).map_err(|_| "network")
}

fn encoded(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Mod,
    Resourcepack,
    Shader,
}

impl What {
    fn of(t: &str) -> Option<Self> {
        Some(match t {
            "mod" => Self::Mod,
            "resourcepack" => Self::Resourcepack,
            "shader" => Self::Shader,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Resourcepack => "resourcepack",
            Self::Shader => "shader",
        }
    }

    pub(crate) fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::Resourcepack => "resourcepacks",
            Self::Shader => "shaderpacks",
        }
    }
}

/// Cargadores que sirven: Quilt abre los de Fabric, y la primera NeoForge, los de Forge.
fn loaders(c: &Craft) -> Res<Vec<&'static str>> {
    Ok(match (c.loader.ok_or("mc_no_loader")?, c.version.as_deref()) {
        ("quilt", _) => vec!["quilt", "fabric"],
        ("neoforge", Some("1.20.1")) => vec!["neoforge", "forge"],
        (l, _) => vec![l],
    })
}

pub(crate) fn search(c: &Craft, what: What, words: &str, order: Order, page: u32) -> Res<Page> {
    let version = c.version.as_deref().ok_or("mc_no_version")?;
    let mut facets = vec![vec![format!("project_type:{}", what.name())], vec![format!("versions:{version}")]];
    if what == What::Mod {
        facets.push(loaders(c)?.iter().map(|l| format!("categories:{l}")).collect());
    }
    let by = match order {
        Order::Likes => "follows",
        Order::Downloads => "downloads",
        Order::Updated => "updated",
    };
    let v = ask(&format!("search?limit={PER}&offset={}&index={by}&facets={}&query={}", page.min(50) * PER, encoded(&json!(facets).to_string()), encoded(&words_of(words))))?;
    let name = format!("Minecraft {version}");
    Ok(Page { games: vec![Site { domain: "minecraft".into(), name, mods: 0, number: 0 }], sure: true, total: v["total_hits"].as_u64().unwrap_or(0), per: PER, mods: found(&v) })
}

fn found(v: &Value) -> Vec<Found> {
    let all = v["hits"].as_array().into_iter().flatten();
    all.filter_map(|m| {
        Some(Found {
            id: to_number(m["project_id"].as_str()?)?,
            name: text(&m["title"]),
            summary: text(&m["description"]).chars().take(300).collect(),
            author: text(&m["author"]),
            version: String::new(),
            downloads: m["downloads"].as_u64().unwrap_or(0),
            likes: m["follows"].as_u64().unwrap_or(0),
            updated: text(&m["date_modified"]).chars().take(10).collect(),
            adult: false,
            slug: None,
            count: 0,
            bytes: 0,
            pic: false,
            needs: vec![],
            image: text(&m["icon_url"]),
        })
    })
    .collect()
}

/// Un archivo que se va a poner.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub(crate) id: u64,
    pub(crate) name: String,
    version: String,
    pub(crate) file: String,
    bytes: u64,
    /// No se pidió: lo necesita el otro.
    needed: bool,
    pub(crate) what: What,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    sha: String,
}

/// Un nombre de archivo de su tipo y nada más.
fn good_file(name: &str, what: What) -> bool {
    let end = if what == What::Mod { ".jar" } else { ".zip" };
    name.len() <= 200 && name.ends_with(end) && !name.starts_with('.') && !name.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
}

/// La última versión terminada o, si no hay, la última.
fn newest(v: &Value) -> Option<&Value> {
    let all = v.as_array()?;
    all.iter().find(|x| x["version_type"] == "release").or_else(|| all.first())
}

fn item(id: u64, name: String, what: What, v: &Value, needed: bool) -> Res<Item> {
    let files = v["files"].as_array().ok_or("mod_damaged")?;
    let f = files.iter().find(|f| f["primary"] == true).or_else(|| files.first()).ok_or("mod_damaged")?;
    let i = Item { id, name, version: text(&v["version_number"]), file: text(&f["filename"]), bytes: f["size"].as_u64().unwrap_or(0), needed, what, url: text(&f["url"]), sha: text(&f["hashes"]["sha512"]).to_lowercase() };
    if good_file(&i.file, what) && i.sha.len() == 128 && i.bytes <= MAX_FILE { Ok(i) } else { Err("mod_damaged") }
}

/// Los mods que ya hay en la carpeta.
struct Here(Vec<(String, u64, PathBuf)>);

fn plain(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

fn here(dir: &Path) -> Here {
    let jars = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")));
    Here(jars.map(|j| (plain(&j.file_stem().unwrap_or_default().to_string_lossy()), j.metadata().map_or(0, |m| m.len()), j)).collect())
}

fn sha_of(p: &Path) -> Option<String> {
    let mut h = Sha512::new();
    std::io::copy(&mut std::fs::File::open(p).ok()?, &mut h).ok()?;
    Some(hex(&h.finalize()))
}

/// Lo que puede seguir al nombre del mod en su archivo: «sodium-fabric-0.8», «create-1.20.1».
fn only_version(rest: &str) -> bool {
    let digit = |s: &str| s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit());
    digit(rest) || ["neoforge", "forge", "fabric", "quilt", "mc", "v"].iter().any(|x| rest.strip_prefix(x).is_some_and(|y| digit(y) || y.strip_prefix("mc").is_some_and(digit)))
}

impl Here {
    /// El mismo archivo de alguna de sus versiones o, si vino de otra página, el mismo nombre.
    fn has(&self, slug: &str, versions: &Value) -> bool {
        let slug = plain(slug);
        let files = || versions.as_array().into_iter().flatten().flat_map(|v| v["files"].as_array().into_iter().flatten());
        self.0.iter().any(|(name, size, path)| {
            // Solo se lee el que ocupa lo mismo.
            let same: Vec<&str> = files().filter(|f| f["size"].as_u64() == Some(*size)).filter_map(|f| f["hashes"]["sha512"].as_str()).collect();
            (!slug.is_empty() && name.strip_prefix(&slug).is_some_and(only_version)) || (!same.is_empty() && sha_of(path).is_some_and(|s| same.contains(&s.as_str())))
        })
    }
}

/// Qué hay que bajar para ese mod: primero lo que necesita y al final él.
/// `ours`: lo puso la app, así que se puede cambiar por otra versión.
pub(crate) fn plan(c: &Craft, root: &Path, id: u64, ours: bool) -> Res<Vec<Item>> {
    let version = c.version.as_deref().ok_or("mc_no_version")?;
    let mut out: Vec<Item> = Vec::new();
    let mut seen = BTreeSet::from([id]);
    let mut queue = std::collections::VecDeque::from([id]);
    let mut mine: Option<Here> = None;
    while let Some(n) = queue.pop_front() {
        let p = ask(&format!("project/{}", to_id(n)))?;
        let what = What::of(&text(&p["project_type"])).ok_or("mc_not_mod")?;
        let mut path = format!("project/{}/version?include_changelog=false&game_versions={}", to_id(n), encoded(&json!([version]).to_string()));
        if what == What::Mod {
            path += &format!("&loaders={}", encoded(&json!(loaders(c)?).to_string()));
        }
        let all = ask(&path)?;
        let needed = n != id;
        if what == What::Mod && !(ours && !needed) && mine.get_or_insert_with(|| here(&root.join("mods"))).has(&text(&p["slug"]), &all) {
            if needed {
                continue;
            }
            // Dos copias del mismo mod no dejan abrir el juego.
            return Err("mc_have");
        }
        let v = newest(&all).ok_or("mc_no_match")?;
        out.push(item(n, text(&p["title"]), what, v, needed)?);
        for d in v["dependencies"].as_array().into_iter().flatten().filter(|d| what == What::Mod && d["dependency_type"] == "required") {
            let of = |x: &Value| x.as_str().and_then(to_number);
            let who = match (of(&d["project_id"]), of(&d["version_id"])) {
                (Some(p), _) => Some(p),
                (None, Some(v)) => of(&ask(&format!("version/{}", to_id(v)))?["project_id"]),
                _ => None,
            };
            if let Some(w) = who.filter(|w| seen.insert(*w)) {
                queue.push_back(w);
            }
        }
        if out.len() > MAX_ITEMS {
            return Err("mod_too_big");
        }
    }
    out.reverse();
    Ok(out)
}

/// Los baja todos a `dir` y comprueba que llegaron enteros.
pub(crate) fn fetch(all: &[Item], dir: &Path) -> Res<()> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(why)?;
    let (mut got, total) = (0, all.iter().map(|i| i.bytes).sum());
    for i in all {
        let mut out = std::fs::File::create(dir.join(&i.file)).map_err(why)?;
        let (mut h, mut mine) = (Sha512::new(), 0);
        crate::net::modrinth_file(&i.url, |chunk| {
            go_on()?;
            mine += chunk.len() as u64;
            if mine > i.bytes {
                return Err("mod_damaged");
            }
            h.update(chunk);
            out.write_all(chunk).map_err(why)?;
            tell("download", got + mine, total);
            Ok(())
        })?;
        got += mine;
        if hex(&h.finalize()) != i.sha {
            return Err("mod_damaged");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minecraft::Kind;

    fn craft(version: &str, loader: Option<&'static str>) -> Craft {
        Craft { kind: Kind::Java, version: Some(version.into()), loader }
    }

    #[test]
    fn numbers_go_and_come_back() {
        for id in ["P7dR8mSH", "AANobbMI", "00000000", "zzzzzzzz"] {
            let n = to_number(id).unwrap();
            assert!(to_id(n) == id && n < 1 << 53);
        }
        assert!(to_number("corto").is_none() && to_number("../../..").is_none());
    }

    #[test]
    fn picks_a_finished_version_and_refuses_odd_files() {
        let f = |name: &str| json!({ "version_number": "1", "version_type": "release", "files": [{ "filename": name, "size": 3, "url": "https://cdn.modrinth.com/data/a", "hashes": { "sha512": "a".repeat(128) } }] });
        let all = json!([{ "version_type": "beta" }, f("a.jar")]);
        assert_eq!(item(1, "A".into(), What::Mod, newest(&all).unwrap(), false).unwrap().file, "a.jar");
        for bad in ["..\\a.jar", "a.exe", "a/b.jar", "a.zip"] {
            assert!(item(1, "A".into(), What::Mod, &f(bad), false).is_err(), "{bad}");
        }
        assert!(item(1, "A".into(), What::Shader, &f("a.zip"), false).is_ok());
        assert_eq!(loaders(&craft("1.21.1", None)), Err("mc_no_loader"));
        assert_eq!(loaders(&craft("1.21.1", Some("quilt"))).unwrap(), ["quilt", "fabric"]);
    }

    #[test]
    fn knows_what_is_already_there() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["geckolib-forge-1.20.1-4.4.jar", "createaddition-1.20.1.jar", "raro.jar"] {
            std::fs::write(tmp.path().join(n), n).unwrap();
        }
        let h = here(tmp.path());
        let none = json!([]);
        assert!(h.has("geckolib", &none) && !h.has("create", &none) && !h.has("fabric-api", &none));
        let same = json!([{ "files": [{ "size": 8, "hashes": { "sha512": hex(&Sha512::digest("raro.jar")) } }] }]);
        assert!(h.has("otro-nombre", &same));
    }

    /// Busca y, con `MODRINTH_FILE=1`, baja a una carpeta temporal.
    #[test]
    #[ignore]
    fn live_modrinth() {
        let tmp = tempfile::tempdir().unwrap();
        for c in [craft("1.20.1", Some("forge")), craft("1.21.1", Some("fabric"))] {
            for what in [What::Mod, What::Resourcepack, What::Shader] {
                let p = search(&c, what, "", Order::Downloads, 0).unwrap();
                println!("{:?} {:?} {}: {:?}", c.loader, what, p.total, p.mods.iter().take(4).map(|m| &m.name).collect::<Vec<_>>());
                println!("   {:?}", plan(&c, tmp.path(), p.mods[1].id, false).map(|l| l.into_iter().map(|i| (i.name, i.file, i.needed)).collect::<Vec<_>>()));
            }
        }
        if std::env::var("MODRINTH_FILE").is_ok() {
            let c = craft("1.21.1", Some("fabric"));
            let p = search(&c, What::Mod, "mod menu", Order::Downloads, 0).unwrap();
            println!("imagen: {:?}", crate::net::image(&p.mods[0].image).map(|b| b.len()));
            let l = plan(&c, tmp.path(), p.mods[0].id, false).unwrap();
            println!("{:?} {:?}", l.iter().map(|i| &i.file).collect::<Vec<_>>(), fetch(&l, &tmp.path().join("d")));
        }
    }
}
