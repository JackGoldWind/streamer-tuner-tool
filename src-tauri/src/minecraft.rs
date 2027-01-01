//! Minecraft no guarda los mods con el programa: cada instalación tiene su carpeta, su versión y su
//! cargador (Forge, Fabric…). Aquí se buscan, y se sabe dónde va cada tipo de archivo.

use crate::mods::{why, Res};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Java,
    Bedrock,
    /// Java instalado, pero nunca abierto: aún no tiene carpeta.
    Unopened,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Craft {
    pub kind: Kind,
    pub version: Option<String>,
    /// `forge`, `neoforge`, `fabric` o `quilt`.
    pub loader: Option<&'static str>,
}

/// Una instalación de Java.
pub struct Home {
    pub name: String,
    pub dir: PathBuf,
    craft: Craft,
}

fn env(k: &str) -> PathBuf {
    std::env::var_os(k).map(PathBuf::from).unwrap_or_default()
}

fn folders(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

fn named(dir: &Path) -> String {
    dir.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn low(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().replace('/', "\\").trim_end_matches('\\').to_string()
}

/// «1.20.1» o «26.1»; nada de instantáneas.
fn is_version(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn loader_of(text: &str) -> Option<&'static str> {
    let t = text.to_lowercase();
    ["neoforge", "forge", "fabric", "quilt"].into_iter().find(|l| t.contains(l))
}

fn java(version: Option<String>, loader: Option<&'static str>) -> Craft {
    Craft { kind: Kind::Java, version: version.filter(|v| is_version(v)), loader }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Curse {
    name: Option<String>,
    game_version: Option<String>,
    base_mod_loader: Option<CurseLoader>,
}

#[derive(Deserialize)]
struct CurseLoader {
    name: Option<String>,
}

fn curseforge(instances: &Path) -> Vec<Home> {
    let one = |dir: PathBuf| {
        let c: Curse = serde_json::from_slice(&std::fs::read(dir.join("minecraftinstance.json")).ok()?).ok()?;
        let loader = c.base_mod_loader.and_then(|l| l.name).and_then(|n| loader_of(&n));
        Some(Home { name: c.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| named(&dir)), craft: java(c.game_version, loader), dir })
    };
    folders(instances).into_iter().filter_map(one).collect()
}

/// Lo que dice el registro de la última partida. Solo salen de aquí la versión y el cargador.
fn from_log(dir: &Path) -> (Option<String>, Option<&'static str>) {
    use std::io::Read;
    let mut b = Vec::new();
    let _ = std::fs::File::open(dir.join("logs").join("latest.log")).map(|f| f.take(64 * 1024).read_to_end(&mut b));
    log_says(&String::from_utf8_lossy(&b))
}

fn log_says(t: &str) -> (Option<String>, Option<&'static str>) {
    let after = |mark: &str| t.split_once(mark).and_then(|x| x.1.split([' ', ',', ']', '\r', '\n']).find(|w| !w.is_empty())).map(String::from).filter(|v| is_version(v));
    if let Some(v) = after("Loading Minecraft ") {
        return (Some(v), t.split_once("Loading Minecraft ").and_then(|x| loader_of(x.1.lines().next()?)));
    }
    let loader = if t.contains("--fml.neoForgeVersion") { Some("neoforge") } else if t.contains("--fml.") { Some("forge") } else { None };
    (after("--fml.mcVersion"), loader)
}

/// «fabric-loader-0.16.9-1.21.1», «1.20.1-forge-47.3.0», «1.21.1».
fn from_id(id: &str, versions: &Path) -> Craft {
    let loader = loader_of(id);
    let json = || -> Option<String> {
        let plain = !id.is_empty() && !id.contains(['/', '\\', ':']) && !id.contains("..");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(plain.then(|| versions.join(id).join(format!("{id}.json")))?).ok()?).ok()?;
        v["inheritsFrom"].as_str().map(String::from)
    };
    // En Fabric y Quilt la versión del juego va al final; en Forge, al principio.
    let from_name = || if matches!(loader, Some("fabric" | "quilt")) { id.rsplit('-').next().map(String::from) } else { id.split('-').next().map(String::from) }.filter(|v| is_version(v));
    java(json().or_else(from_name), loader)
}

/// El lanzador oficial: la última partida que se abrió.
fn official(dir: &Path) -> Option<Home> {
    if !dir.is_dir() {
        return None;
    }
    let versions = dir.join("versions");
    let mut all = Vec::new();
    for f in ["launcher_profiles_microsoft_store.json", "launcher_profiles.json"] {
        let v: serde_json::Value = std::fs::read(dir.join(f)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for p in v["profiles"].as_object().into_iter().flat_map(|o| o.values()) {
            let text = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            all.push((text("lastUsed"), text("lastVersionId"), text("gameDir")));
        }
    }
    all.sort();
    let (_, id, own) = all.pop().unwrap_or_default();
    let id = if id == "latest-release" {
        let v: serde_json::Value = std::fs::read(versions.join("version_manifest_v2.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        v["latest"]["release"].as_str().unwrap_or_default().to_string()
    } else {
        id
    };
    let own = PathBuf::from(own);
    let dir = if own.is_absolute() && own.is_dir() { own } else { dir.to_path_buf() };
    Some(Home { name: "Minecraft: Java Edition".into(), craft: from_id(&id, &versions), dir })
}

fn prism(instances: &Path) -> Vec<Home> {
    let one = |at: PathBuf| {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(at.join("mmc-pack.json")).ok()?).ok()?;
        let parts: BTreeMap<&str, &str> = v["components"].as_array()?.iter().filter_map(|c| Some((c["uid"].as_str()?, c["version"].as_str().unwrap_or_default()))).collect();
        let loader = [("net.neoforged", "neoforge"), ("net.minecraftforge", "forge"), ("net.fabricmc.fabric-loader", "fabric"), ("org.quiltmc.quilt-loader", "quilt")].into_iter().find(|l| parts.contains_key(l.0)).map(|l| l.1);
        let dir = ["minecraft", ".minecraft"].iter().map(|n| at.join(n)).find(|d| d.is_dir())?;
        let name = std::fs::read_to_string(at.join("instance.cfg")).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("name=").map(|n| n.trim_matches('"').to_string())));
        Some(Home { name: name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| named(&at)), craft: java(parts.get("net.minecraft").map(|v| v.to_string()), loader), dir })
    };
    folders(instances).into_iter().filter_map(one).collect()
}

pub fn homes() -> Vec<Home> {
    let data = env("APPDATA");
    let mut out: Vec<Home> = official(&data.join(".minecraft")).into_iter().collect();
    let mut packs = curseforge(&env("USERPROFILE").join("curseforge").join("minecraft").join("Instances"));
    packs.extend(prism(&data.join("PrismLauncher").join("instances")));
    packs.extend(folders(&data.join("ModrinthApp").join("profiles")).into_iter().map(|dir| Home { name: named(&dir), craft: java(None, None), dir }));
    for h in &mut packs {
        h.name = format!("Minecraft · {}", h.name.trim());
    }
    out.extend(packs);
    for h in &mut out {
        if h.craft.version.is_none() {
            let (v, l) = from_log(&h.dir);
            h.craft.version = v;
            h.craft.loader = h.craft.loader.or(l);
        }
    }
    out
}

/// La carpeta del lanzador oficial.
pub fn is_official(dir: &Path) -> bool {
    low(dir).ends_with("\\.minecraft")
}

/// Carpeta de los paquetes de Bedrock.
pub fn bedrock() -> Option<PathBuf> {
    Some(env("APPDATA").join(r"Minecraft Bedrock\Users\Shared\games\com.mojang")).filter(|p| p.is_dir())
}

/// Solo por la ruta: rápido.
pub fn is_craft(dir: &Path) -> bool {
    let p = low(dir);
    is_bedrock(dir) || p.ends_with("\\.minecraft") || ["\\curseforge\\minecraft\\instances\\", "\\prismlauncher\\instances\\", "\\modrinthapp\\profiles\\"].iter().any(|x| p.contains(x))
}

pub fn is_bedrock(dir: &Path) -> bool {
    low(dir).ends_with("\\games\\com.mojang")
}

pub fn about(dir: &Path) -> Option<Craft> {
    let empty = |kind| Some(Craft { kind, version: None, loader: None });
    if is_bedrock(dir) {
        return empty(Kind::Bedrock);
    }
    if is_stub(dir) {
        return empty(Kind::Unopened);
    }
    homes().into_iter().find(|h| low(&h.dir) == low(dir)).map(|h| h.craft)
}

/// Lo que la Microsoft Store instala como «Minecraft: Java Edition» solo abre el lanzador.
pub fn is_stub(dir: &Path) -> bool {
    dir.join("MCPlaceholderStub.exe").is_file()
}

fn find_java(dir: &Path, depth: u8) -> Option<PathBuf> {
    let here = dir.join("javaw.exe");
    if here.is_file() {
        return Some(here);
    }
    if depth == 0 { None } else { folders(dir).into_iter().find_map(|d| find_java(&d, depth - 1)) }
}

/// El programa que abre una instalación.
pub fn java_for(dir: &Path) -> Option<PathBuf> {
    let (data, local) = (env("APPDATA"), env("LOCALAPPDATA"));
    let curse = env("USERPROFILE").join("curseforge").join("minecraft").join("Install");
    let mut all = vec![local.join(r"Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe\LocalCache\Local\runtime"), data.join(r".minecraft\runtime"), env("ProgramFiles(x86)").join(r"Minecraft Launcher\runtime"), curse.join("java"), curse.join("runtime"), data.join(r"PrismLauncher\java"), data.join(r"ModrinthApp\meta\java_versions")];
    // Primero, el de su propio lanzador.
    let p = low(dir);
    all.sort_by_key(|j| !["curseforge", "prismlauncher", "modrinthapp"].iter().any(|l| p.contains(l) && low(j).contains(l)));
    all.iter().find_map(|d| find_java(d, 5))
}

pub fn is_java(exe: &Path) -> bool {
    let p = low(exe);
    (p.ends_with("\\javaw.exe") || p.ends_with("\\java.exe")) && ["minecraft", "4297127d64ec6", "curseforge", "prismlauncher", "modrinthapp"].iter().any(|x| p.contains(x))
}

pub fn running(dir: &Path, all: &[(String, Option<PathBuf>)]) -> bool {
    if is_bedrock(dir) {
        return all.iter().any(|(n, _)| n == "minecraft.windows.exe");
    }
    all.iter().any(|(_, p)| p.as_ref().is_some_and(|p| is_java(p)))
}

// ---------- Cada archivo a su sitio ----------

const TARGETS: &[&str] = &["mods\\", "resourcepacks\\", "shaderpacks\\", "resource_packs\\", "behavior_packs\\", "skin_packs\\"];

/// Ya está colocado: ningún archivo sobra, aunque se llame «credits».
pub fn placed(path: &str) -> bool {
    TARGETS[1..].iter().any(|t| path.starts_with(t)) || path.ends_with(".jar")
}

fn shift(from: &Path, to: &Path) -> Res<()> {
    to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(from, to)).map_err(why)
}

fn safe(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(60).collect();
    let n = n.trim().trim_end_matches(['.', ' ']).to_string();
    if n.is_empty() { "Pack".into() } else { n }
}

/// Deja lo descomprimido como va en la carpeta del juego.
pub fn arrange(kind: Kind, content: &Path, name: &str, open: impl Fn(&Path, &Path) -> Res<()>) -> Res<()> {
    let sorted = content.with_file_name("ordenado");
    let _ = std::fs::remove_dir_all(&sorted);
    std::fs::create_dir_all(&sorted).map_err(why)?;
    let done = match kind {
        Kind::Bedrock => arrange_bedrock(content, &sorted, name, open),
        _ => arrange_java(content, &sorted, name),
    };
    if done.is_ok_and(|n| n > 0) {
        // Un paquete entero se movió de una vez: su carpeta ya no está.
        let gone = if content.exists() { std::fs::remove_dir_all(content) } else { Ok(()) };
        gone.and_then(|()| std::fs::rename(&sorted, content)).map_err(why)
    } else {
        let _ = std::fs::remove_dir_all(&sorted);
        done.and(Err("mc_not_mod"))
    }
}

fn arrange_java(content: &Path, to: &Path, name: &str) -> Res<usize> {
    // Una sola carpeta que lo envuelve todo: sobra.
    let mut at = content.to_path_buf();
    for _ in 0..3 {
        let all: Vec<PathBuf> = std::fs::read_dir(&at).map_err(why)?.flatten().map(|e| e.path()).collect();
        let known = at.join("pack.mcmeta").is_file() || at.join("shaders").is_dir();
        match all.as_slice() {
            [one] if one.is_dir() && !known && !["mods", "resourcepacks", "shaderpacks", "config"].contains(&named(one).to_lowercase().as_str()) => at = one.clone(),
            _ => break,
        }
    }
    if at.join("pack.mcmeta").is_file() && at.join("assets").is_dir() {
        return shift(&at, &to.join("resourcepacks").join(safe(name))).map(|()| 1);
    }
    if at.join("shaders").is_dir() {
        return shift(&at, &to.join("shaderpacks").join(safe(name))).map(|()| 1);
    }
    let mut n = 0;
    for e in std::fs::read_dir(&at).map_err(why)?.flatten() {
        let (p, file) = (e.path(), named(&e.path()));
        if p.is_file() && file.to_lowercase().ends_with(".jar") {
            shift(&p, &to.join("mods").join(file))?;
            n += 1;
        } else if p.is_dir() && ["mods", "resourcepacks", "shaderpacks", "config"].contains(&file.to_lowercase().as_str()) {
            shift(&p, &to.join(file.to_lowercase()))?;
            n += 1;
        }
    }
    Ok(n)
}

/// Un `.mcaddon` lleva dentro paquetes, a veces comprimidos otra vez. Cada uno dice qué es en su `manifest.json`.
fn arrange_bedrock(content: &Path, to: &Path, name: &str, open: impl Fn(&Path, &Path) -> Res<()>) -> Res<usize> {
    let mut queue = vec![(content.to_path_buf(), 0)];
    let mut found: Vec<(PathBuf, &str)> = Vec::new();
    while let Some((dir, depth)) = queue.pop() {
        if let Some(kind) = pack_kind(&dir) {
            found.push((dir, kind));
            continue;
        }
        for e in std::fs::read_dir(&dir).map_err(why)?.flatten() {
            let p = e.path();
            let end = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if p.is_dir() && depth < 4 {
                queue.push((p, depth + 1));
            } else if p.is_file() && ["mcpack", "mcaddon", "zip"].contains(&end.as_str()) && depth < 4 {
                let inside = p.with_extension("abierto");
                std::fs::create_dir_all(&inside).map_err(why)?;
                open(&p, &inside)?;
                queue.push((inside, depth + 1));
            }
        }
    }
    let many = found.len() > 1;
    for (i, (dir, kind)) in found.iter().enumerate() {
        let folder = if many { format!("{} {}", safe(name), i + 1) } else { safe(name) };
        shift(dir, &to.join(kind).join(folder))?;
    }
    Ok(found.len())
}

fn pack_kind(dir: &Path) -> Option<&'static str> {
    let b = std::fs::read(dir.join("manifest.json")).ok()?;
    let t = String::from_utf8_lossy(&b).to_lowercase();
    // Muchos llevan comentarios: no siempre es JSON del todo correcto.
    let has = |k: &str| t.split("\"type\"").skip(1).any(|x| x.trim_start_matches([' ', ':', '\t', '\r', '\n']).starts_with(&format!("\"{k}\"")));
    if has("resources") || has("client_data") {
        Some("resource_packs")
    } else if has("data") || has("script") {
        Some("behavior_packs")
    } else if has("skin_pack") {
        Some("skin_packs")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(p: PathBuf, t: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }

    #[test]
    fn knows_version_and_loader() {
        let none = Path::new("no existe");
        assert_eq!(from_id("fabric-loader-0.16.9-1.21.1", none), java(Some("1.21.1".into()), Some("fabric")));
        assert_eq!(from_id("1.20.1-forge-47.3.0", none), java(Some("1.20.1".into()), Some("forge")));
        assert_eq!(from_id("1.21.1", none), java(Some("1.21.1".into()), None));
        assert_eq!(from_id("25w46a", none).version, None);
        assert_eq!(log_says("x [, --accessToken, secreto, --fml.forgeVersion, 47.4.0, --fml.mcVersion, 1.20.1, --z]"), (Some("1.20.1".into()), Some("forge")));
        assert_eq!(log_says("Loading Minecraft 1.21.1 with Fabric Loader 0.16.9\r\n"), (Some("1.21.1".into()), Some("fabric")));
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        put(d.join("versions/neoforge-21.1.90/neoforge-21.1.90.json"), r#"{"inheritsFrom":"1.21.1"}"#);
        put(d.join("launcher_profiles.json"), r#"{"profiles":{"a":{"lastUsed":"2026-01-01","lastVersionId":"1.8.9"},"b":{"lastUsed":"2026-02-01","lastVersionId":"neoforge-21.1.90"}}}"#);
        assert_eq!(official(d).unwrap().craft, java(Some("1.21.1".into()), Some("neoforge")));
        put(d.join("i/Uno/minecraftinstance.json"), r#"{"name":"Mi pack","gameVersion":"1.20.1","baseModLoader":{"name":"forge-47.4.0"},"installedAddons":[]}"#);
        put(d.join("i/Dos/otra.json"), "{}");
        let c = curseforge(&d.join("i"));
        assert_eq!((c.len(), c[0].name.as_str(), &c[0].craft), (1, "Mi pack", &java(Some("1.20.1".into()), Some("forge"))));
        put(d.join("p/X/mmc-pack.json"), r#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"org.quiltmc.quilt-loader","version":"0.1"}]}"#);
        put(d.join("p/X/minecraft/options.txt"), "");
        assert_eq!(prism(&d.join("p"))[0].craft, java(Some("1.21.1".into()), Some("quilt")));
    }

    #[test]
    fn every_file_goes_to_its_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let c = tmp.path().join("contenido");
        let go = |kind| arrange(kind, &c, "Mi: pack", |from, to| std::fs::copy(from, to.join("manifest.json")).map(|_| ()).map_err(why));
        put(c.join("sodium.jar"), "x");
        go(Kind::Java).unwrap();
        assert!(c.join("mods/sodium.jar").is_file());
        std::fs::remove_dir_all(&c).unwrap();
        put(c.join("Faithful/pack.mcmeta"), "{}");
        put(c.join("Faithful/assets/minecraft/texts/credits.json"), "{}");
        go(Kind::Java).unwrap();
        assert!(c.join("resourcepacks/Mi  pack/assets/minecraft/texts/credits.json").is_file());
        std::fs::remove_dir_all(&c).unwrap();
        put(c.join("shaders/final.fsh"), "x");
        go(Kind::Java).unwrap();
        assert!(c.join("shaderpacks/Mi  pack/shaders/final.fsh").is_file());
        std::fs::remove_dir_all(&c).unwrap();
        put(c.join("leeme.txt"), "x");
        assert_eq!(go(Kind::Java), Err("mc_not_mod"));
        std::fs::remove_dir_all(&c).unwrap();
        put(c.join("RP/manifest.json"), r#"{"modules":[{"type": "resources"}]}"#);
        put(c.join("BP.mcpack"), "{\"modules\":[{\"type\":\"data\"}]} // hola");
        go(Kind::Bedrock).unwrap();
        assert_eq!((folders(&c.join("resource_packs")).len(), folders(&c.join("behavior_packs")).len()), (1, 1));
        assert!(placed("resourcepacks\\a\\credits.json") && placed("mods\\CreditsMod.jar") && !placed("readme.txt"));
    }

    #[test]
    fn recognizes_folders_and_programs() {
        assert!(is_craft(Path::new(r"C:\Users\x\AppData\Roaming\.minecraft")) && is_craft(Path::new(r"C:\Users\x\curseforge\minecraft\Instances\A")));
        assert!(!is_craft(Path::new(r"C:\Juegos\Minecraft Dungeons")));
        let p = |s: &str| vec![("javaw.exe".to_string(), Some(PathBuf::from(s)))];
        let dir = Path::new(r"C:\Users\x\AppData\Roaming\.minecraft");
        assert!(running(dir, &p(r"C:\Users\x\curseforge\minecraft\Install\java\Jre_21\bin\javaw.exe")) && !running(dir, &p(r"C:\Program Files\Java\bin\javaw.exe")));
    }

    /// Instalaciones reales de este PC (solo lectura).
    #[test]
    #[ignore]
    fn live_homes() {
        for h in homes() {
            println!("{} | {:?} | {:?}", h.name, h.craft, java_for(&h.dir));
        }
        println!("{:?}", bedrock());
    }
}
