use super::*;
use std::fs;

fn put(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn names(s: &Sonic) -> Vec<(String, bool)> {
    s.rows().unwrap().into_iter().map(|r| (r.id, r.on)).collect()
}

fn adventure(dir: &Path) {
    put(&dir.join("sonic2app.exe"), "x");
    put(&dir.join(r"mods\HD&Fixes\Main\mod.ini"), "Name=HD\r\nAuthor=Yo\r\nVersion=2\r\nCodes=c.lst\r\n");
    put(&dir.join(r"mods\PS4 Buttons\mod.ini"), "Name=PS4 Buttons\n");
    put(&dir.join(r"mods\.modloader\mod.ini"), "Name=No\n");
}

#[test]
fn the_old_sonic_manager_is_read_and_changed_without_touching_the_rest() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, shelf) = (tmp.path().join("SA2"), Shelf::at(tmp.path().join("app")));
    adventure(&dir);
    let ini = dir.join(r"mods\SA2ModLoader.ini");
    let was = "PauseWhenInactive=False\r\nUpdateTime=1\r\nModUpdateTime=2\r\nMod1=HD&Fixes\\\\Main\r\nCode1=Algo\r\n\r\n";
    put(&ini, was);
    let s = sonic_at(&dir, None).unwrap();
    assert_eq!((s.kind(), s.live), ("samanager", false));
    assert_eq!(names(&s), [("HD&Fixes\\Main".to_string(), true), ("PS4 Buttons".into(), false)]);
    assert!(s.rows().unwrap()[0].codes);
    s.switch(&shelf, Some("PS4 Buttons"), true).unwrap();
    assert_eq!(fs::read_to_string(&ini).unwrap(), "PauseWhenInactive=False\r\nUpdateTime=1\r\nModUpdateTime=2\r\nCode1=Algo\r\nMod1=HD&Fixes\\\\Main\r\nMod2=PS4 Buttons\r\n\r\n");
    s.switch(&shelf, None, false).unwrap();
    assert_eq!(s.on().unwrap(), Vec::<String>::new());
    assert_eq!(s.switch(&shelf, Some("no"), true), Err("mod_missing"));
    let copy = fs::read_dir(shelf.root().join("gestores")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read_to_string(copy).unwrap(), was);
    put(&dir.join(r"resource\gd_PC\DLL\Win32\Data_DLL_orig.dll"), "x");
    assert!(sonic_at(&dir, None).unwrap().live);
}

#[test]
fn an_ini_in_another_writing_keeps_its_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, shelf) = (tmp.path().join("SA2"), Shelf::at(tmp.path().join("app")));
    adventure(&dir);
    let ini = dir.join(r"mods\SA2ModLoader.ini");
    fs::write(&ini, b"Nota=caf\xe9\r\n").unwrap();
    sonic_at(&dir, None).unwrap().switch(&shelf, Some("PS4 Buttons"), true).unwrap();
    assert_eq!(fs::read(&ini).unwrap(), b"Nota=caf\xe9\r\nMod1=PS4 Buttons\r\n");
}

#[test]
fn the_new_sonic_manager_uses_its_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, shelf) = (tmp.path().join("SA2"), Shelf::at(tmp.path().join("app")));
    adventure(&dir);
    put(&dir.join(r"mods\SA2ModLoader.ini"), "");
    let at = dir.join(r"mods\.modloader\profiles");
    put(&at.join("Profiles.json"), r#"{"ProfileIndex":1,"ProfilesList":[{"Name":"Default","Filename":"Default.json"},{"Name":"Dos","Filename":"Dos.json"}]}"#);
    put(&at.join("Dos.json"), r#"{"Graphics":{"W":640},"EnabledMods":["PS4 Buttons"]}"#);
    let s = sonic_at(&dir, None).unwrap();
    assert_eq!(s.book, Book::Json(at.join("Dos.json")));
    s.switch(&shelf, Some("HD&Fixes\\Main"), true).unwrap();
    assert_eq!(s.on().unwrap(), ["PS4 Buttons", "HD&Fixes\\Main"]);
    assert_eq!(crate::reloaded::read(&at.join("Dos.json")).unwrap()["Graphics"]["W"], 640);
    put(&at.join("Dos.json"), "roto");
    assert!(s.on().is_err() && s.switch(&shelf, None, false).is_err());
    assert_eq!(fs::read_to_string(at.join("Dos.json")).unwrap(), "roto");
}

#[test]
fn hedge_keeps_its_codes_and_the_newest_mod_goes_first() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, shelf) = (tmp.path().join("SF"), Shelf::at(tmp.path().join("app")));
    put(&dir.join("cpkredir.ini"), "[CPKREDIR]\nEnabled=1\nModsDbIni=\"mods\\ModsDB.ini\"\n");
    put(&dir.join(r"mods\A\mod.ini"), "[Main]\nCodeFile=\"\"\n[Desc]\nTitle=\"Mod A\"\nAuthor=\"Yo\"\n");
    put(&dir.join(r"mods\B\mod.ini"), "[Main]\nCodeFile=\"b.hmm\"\n[Desc]\nTitle=\"Mod B\"\n");
    let base = dir.join(r"mods\ModsDB.ini");
    let s = sonic_at(&dir, None).unwrap();
    assert!(s.live && s.on().unwrap().is_empty());
    put(&base, "[Main]\r\nManifestVersion=1.1\r\nActiveModCount=1\r\nActiveMod0=\"id-a\"\r\nFavoriteModCount=0\r\n\r\n[Mods]\r\nid-a=\"C:\\x\\mods\\A\\mod.ini\"\r\n\r\n[Codes]\r\nCodeCount=1\r\nCode0=\"Uno\"\r\n");
    assert_eq!(names(&s), [("A".to_string(), true), ("B".into(), false)]);
    s.switch(&shelf, Some("B"), true).unwrap();
    assert_eq!(s.on().unwrap(), ["B", "A"]);
    let r = s.rows().unwrap();
    assert_eq!((r[0].name.as_str(), r[0].codes, r[1].codes), ("Mod B", true, false));
    let t = open(&base).unwrap();
    assert_eq!((t.get("Main", "ActiveModCount").unwrap(), t.get("Codes", "Code0").unwrap(), t.get("Main", "ManifestVersion").unwrap()), ("2".into(), "Uno".into(), "1.1".into()));
    assert_eq!(t.part("Mods").len(), 2);
    s.switch(&shelf, Some("A"), false).unwrap();
    assert_eq!(s.on().unwrap(), ["B"]);
}

#[test]
fn a_mod_that_arrives_is_on_and_one_that_leaves_is_forgotten() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, shelf) = (tmp.path().join("SA2"), Shelf::at(tmp.path().join("app")));
    adventure(&dir);
    put(&dir.join(r"mods\SA2ModLoader.ini"), "Mod1=PS4 Buttons\r\n");
    let s = sonic_at(&dir, None).unwrap();
    s.follow(&shelf, || { put(&dir.join(r"mods\Nuevo\mod.ini"), "Name=N"); Ok(()) }).unwrap();
    assert_eq!(s.on().unwrap(), ["PS4 Buttons", "Nuevo"]);
    s.follow(&shelf, || fs::remove_dir_all(dir.join(r"mods\PS4 Buttons")).map_err(why)).unwrap();
    assert_eq!(s.on().unwrap(), ["Nuevo"]);
}

/// STT_SA2: la carpeta del juego de verdad. Solo se lee; se cambia una copia de su lista y de sus fichas.
#[test]
#[ignore = "lee el Sonic Adventure 2 de este PC"]
fn live_copy() {
    let real = PathBuf::from(std::env::var("STT_SA2").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let (dir, shelf) = (tmp.path().join("SA2"), Shelf::at(tmp.path().join("app")));
    put(&dir.join("sonic2app.exe"), "x");
    let list = r"mods\SA2ModLoader.ini";
    fs::create_dir_all(dir.join("mods")).unwrap();
    fs::copy(real.join(list), dir.join(list)).unwrap();
    for f in folders(&real.join("mods")) {
        put(&dir.join("mods").join(&f).join("x"), "");
        fs::copy(real.join("mods").join(&f).join("mod.ini"), dir.join("mods").join(&f).join("mod.ini")).unwrap();
    }
    let s = sonic_at(&dir, None).unwrap();
    s.rows().unwrap().iter().for_each(|r| println!("{r:?}"));
    let off = s.rows().unwrap().into_iter().find(|r| !r.on).unwrap().id;
    s.switch(&shelf, Some(&off), true).unwrap();
    println!("{}", fs::read_to_string(dir.join(list)).unwrap());
    s.switch(&shelf, Some(&off), false).unwrap();
    let sorted = |p: PathBuf| { let t = fs::read_to_string(p).unwrap(); let mut l: Vec<String> = t.lines().filter(|l| !l.is_empty()).map(String::from).collect(); l.sort(); l };
    assert_eq!(sorted(dir.join(list)), sorted(real.join(list)));
}

#[test]
fn a_game_without_a_manager_has_none() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(sonic_at(tmp.path(), None).is_none());
    put(&tmp.path().join("sonic2app.exe"), "x");
    assert!(sonic_at(tmp.path(), None).is_none());
}
