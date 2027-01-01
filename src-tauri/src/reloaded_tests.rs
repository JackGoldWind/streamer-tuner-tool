use super::*;
use std::fs;

struct Bench {
    tmp: tempfile::TempDir,
    h: Home,
    exe: PathBuf,
    shelf: Shelf,
}

fn put_file(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn bench() -> Bench {
    let tmp = tempfile::tempdir().unwrap();
    let at = |n: &str| tmp.path().join(n);
    put_file(&at("R/Reloaded-II.exe"), "x");
    put_file(&at("juego/P5R.exe"), "x");
    let config = json!({ "LauncherPath": at("R/Reloaded-II.exe"), "ApplicationConfigDirectory": at("R/Apps"), "ModConfigDirectory": at("R/Mods") });
    // Algunas versiones la guardan con esta marca delante.
    put_file(&at("c.json"), &format!("\u{feff}{config}"));
    let mods = [("lib", r#"{"ModId":"lib","ModName":"Biblioteca","IsLibrary":true,"SupportedAppId":["p5r.exe"]}"#), ("a", r#"{"ModId":"mod.a","ModName":"A","SupportedAppId":["P5R.exe"],"ModDependencies":["LIB","otra"]}"#), ("b", r#"{"ModId":"mod.b","ModName":"B","SupportedAppId":["p3r.exe"]}"#)];
    for (d, t) in mods {
        put_file(&at("R/Mods").join(d).join("ModConfig.json"), t);
    }
    Bench { h: home_at(&at("c.json")).unwrap(), exe: at("juego/p5r.exe"), shelf: Shelf::at(at("app")), tmp }
}

fn on(b: &Bench) -> Vec<String> {
    config_of(&b.h, &b.exe).map(|(_, v)| strings(&v["EnabledMods"])).unwrap_or_default()
}

/// Lo que piden los encendidos se carga con ellos: no está apagado.
#[test]
fn tells_which_ones_load_because_others_ask() {
    let b = bench();
    let sheet = |id: &str, deps: &str| put_file(&b.h.mods.join(id).join("ModConfig.json"), &format!(r#"{{"ModId":"{id}","ModName":"El {id}","SupportedAppId":["p5r.exe"],"ModDependencies":[{deps}]}}"#));
    sheet("uno", r#""MEDIO""#);
    sheet("medio", r#""fondo","uno""#);
    sheet("fondo", "");
    sheet("suelto", "");
    let used = || rows(&b.h, &b.exe).into_iter().filter(|r| !r.used_by.is_empty()).map(|r| (r.id, r.used_by)).collect::<Vec<_>>();
    assert!(used().is_empty());
    switch(&b.h, &b.shelf, &b.exe, "P5R", Some("uno"), true).unwrap();
    assert_eq!(used(), [("fondo".to_string(), vec!["El uno".to_string()]), ("medio".to_string(), vec!["El uno".to_string()])]);
}

#[test]
fn shows_only_this_game_and_what_is_missing() {
    let b = bench();
    let r = rows(&b.h, &b.exe);
    assert_eq!(r.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["mod.a"]);
    assert_eq!((r[0].on, r[0].missing.clone()), (false, vec!["otra".to_string()]));
}

#[test]
fn turns_on_and_off_and_keeps_the_rest() {
    let b = bench();
    let path = b.h.apps.join("p5r.exe").join("AppConfig.json");
    put_file(&path, &json!({ "AppId": "p5r.exe", "AppLocation": b.exe, "EnabledMods": ["mod.x"], "SortedMods": ["mod.x"], "PluginData": { "G": 1 } }).to_string());
    switch(&b.h, &b.shelf, &b.exe, "P5R", Some("mod.a"), true).unwrap();
    assert_eq!(on(&b), ["mod.x", "mod.a"]);
    assert_eq!(read(&path).unwrap()["PluginData"]["G"], 1);
    switch(&b.h, &b.shelf, &b.exe, "P5R", Some("mod.a"), false).unwrap();
    assert_eq!(on(&b), ["mod.x"]);
    assert_eq!(switch(&b.h, &b.shelf, &b.exe, "P5R", Some("no"), true), Err("mod_missing"));
    switch(&b.h, &b.shelf, &b.exe, "P5R", None, false).unwrap();
    assert!(on(&b).is_empty());
    // La copia es la de antes de tocar nada.
    assert_eq!(strings(&read(&b.shelf.root().join("reloaded").join("p5r.exe.json")).unwrap()["EnabledMods"]), ["mod.x"]);
}

#[test]
fn a_profile_leaves_only_its_mods() {
    let b = bench();
    let wear = |l: &[&str]| wear_in(&b.h, &b.shelf, &b.exe, "P5R", &l.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
    switch(&b.h, &b.shelf, &b.exe, "P5R", Some("mod.b"), true).unwrap();
    wear(&["mod.a", "borrado"]);
    assert_eq!(on(&b), ["mod.a"]);
    wear(&[]);
    assert!(on(&b).is_empty());
}

#[test]
fn a_new_mod_goes_in_and_an_update_replaces_it() {
    let b = bench();
    let content = b.tmp.path().join("entra");
    put_file(&content.join("x/ModConfig.json"), r#"{"ModId":"mod.a","ModName":"A","ModVersion":"2","SupportedAppId":["p5r.exe"]}"#);
    put_file(&content.join("x/P5REssentials/CPK/a.bin"), "2");
    put_file(&b.h.mods.join("a/viejo.txt"), "1");
    let mut files = vec![];
    list_files(&content, &content, &mut files).unwrap();
    assert_eq!(count(&content, &files), Some(2));
    put_in(&b.h, &b.shelf, &b.exe, "Persona 5 Royal", &content).unwrap();
    assert_eq!(on(&b), ["mod.a"]);
    assert!(b.h.mods.join("a/P5REssentials/CPK/a.bin").is_file() && !b.h.mods.join("a/viejo.txt").exists());
    assert_eq!(fs::read_dir(&b.h.mods).unwrap().count(), 3);
    assert!(can(&b));
    fs::write(content.join("x/ModConfig.json"), r#"{"ModId":"..\\fuera"}"#).unwrap();
    assert_eq!(count(&content, &files), None);
}

fn can(b: &Bench) -> bool {
    config_of(&b.h, &b.exe).is_some()
}

#[test]
#[ignore = "lee el Reloaded-II de este PC"]
fn live_rows() {
    let h = home().unwrap();
    for e in fs::read_dir(&h.apps).unwrap().flatten() {
        let exe = PathBuf::from(read(&e.path().join("AppConfig.json")).unwrap()["AppLocation"].as_str().unwrap());
        rows(&h, &exe).iter().for_each(|r| println!("{:?}", r));
    }
}
