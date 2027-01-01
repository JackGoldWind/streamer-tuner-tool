use super::*;
use std::fs;
use std::io::Write;

fn put(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn snapshot(dir: &Path) -> BTreeMap<String, String> {
    let mut l = vec![];
    list_files(dir, dir, &mut l).unwrap();
    l.into_iter().map(|f| (f.clone(), fs::read_to_string(dir.join(&f)).unwrap())).collect()
}

struct Bench {
    tmp: tempfile::TempDir,
    b: Box,
    n: std::cell::Cell<u32>,
}

impl Bench {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("juego");
        put(&root.join("data.pak"), "original");
        put(&root.join("ajustes.ini"), "del juego");
        let b = Box::new(&Shelf::at(tmp.path().join("app")), &root);
        Self { tmp, b, n: std::cell::Cell::new(0) }
    }

    fn add(&self, name: &str, files: &[(&str, &str)]) -> String {
        let from = self.tmp.path().join("entra");
        for (f, t) in files {
            put(&from.join(f), t);
        }
        self.n.set(self.n.get() + 1);
        let all: Vec<(String, String)> = files.iter().map(|f| (f.0.to_string(), f.0.to_string())).collect();
        self.b.add(name, &from, &all, self.n.get().to_string()).unwrap();
        self.b.list().unwrap().mods.last().unwrap().id.clone()
    }

    fn game(&self) -> BTreeMap<String, String> {
        snapshot(&self.b.root)
    }
}

#[test]
fn two_mods_over_the_same_file_come_off_in_any_order() {
    for first_out in [0, 1] {
        let x = Bench::new();
        let before = x.game();
        let ids = [x.add("A", &[("data.pak", "A"), ("nuevo\\a.txt", "a")]), x.add("B", &[("DATA.PAK", "B")])];
        assert_eq!(x.game()["data.pak"], "B");
        let rows = x.b.rows().unwrap();
        assert_eq!((rows[0].beaten_by.clone(), rows[0].replaced, rows[1].beaten_by.len()), (vec!["B".to_string()], 1, 0));
        x.b.remove(&ids[first_out]).unwrap();
        assert_eq!(x.game()["data.pak"], ["B", "A"][first_out]);
        x.b.remove(&ids[1 - first_out]).unwrap();
        assert_eq!(x.game(), before);
        assert!(!x.b.root.join("nuevo").exists());
        assert!(x.b.list().unwrap().originals.is_empty());
    }
}

#[test]
fn order_and_switches_decide_who_wins_and_vanilla_brings_all_back() {
    let x = Bench::new();
    let before = x.game();
    let a = x.add("A", &[("data.pak", "A")]);
    let b = x.add("B", &[("data.pak", "B")]);
    x.b.up(&a, true).unwrap();
    assert_eq!(x.game()["data.pak"], "A");
    x.b.switch(&a, false).unwrap();
    assert_eq!(x.game()["data.pak"], "B");
    x.b.vanilla().unwrap();
    assert_eq!(x.game(), before);
    // Siguen guardados: se vuelven a encender.
    x.b.switch(&b, true).unwrap();
    assert_eq!(x.game()["data.pak"], "B");
}

#[test]
fn settings_changed_by_the_user_stay_with_the_mod() {
    let x = Bench::new();
    let a = x.add("A", &[("mod.ini", "brillo=1")]);
    fs::write(x.b.root.join("mod.ini"), "brillo=9").unwrap();
    x.b.switch(&a, false).unwrap();
    assert!(!x.b.root.join("mod.ini").exists());
    x.b.switch(&a, true).unwrap();
    assert_eq!(x.game()["mod.ini"], "brillo=9");
}

#[test]
fn a_game_update_becomes_the_new_original() {
    let x = Bench::new();
    let a = x.add("A", &[("data.pak", "A")]);
    fs::write(x.b.root.join("data.pak"), "parche 2").unwrap();
    x.b.switch(&a, false).unwrap();
    assert_eq!(x.game()["data.pak"], "parche 2");
}

#[test]
fn a_failure_goes_back_to_how_it_was() {
    let x = Bench::new();
    let before = x.game();
    fs::create_dir_all(x.b.root.join("zzz")).unwrap();
    let from = x.tmp.path().join("entra");
    put(&from.join("data.pak"), "A");
    put(&from.join("zzz"), "x");
    let all = ["data.pak", "zzz"].map(|f| (f.to_string(), f.to_string()));
    assert!(x.b.add("A", &from, &all, "1".into()).is_err());
    assert_eq!(x.game(), before);
    assert!(x.b.list().unwrap().mods.is_empty());
}

fn place(files: &[&str], exe: &str, folders: &[&str]) -> (String, String, bool) {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let p = plan(&own(files), exe, &own(folders), "Juego");
    (p.strip, p.places[0].folder.clone(), p.places[0].sure)
}

#[test]
fn each_mod_finds_its_folder() {
    let ue = ["", "SHProto", "SHProto\\Binaries", "SHProto\\Binaries\\Win64", "SHProto\\Content", "SHProto\\Content\\Paks"];
    let exe = "SHProto\\Binaries\\Win64";
    let s = |a: &str, b: &str, c| (a.to_string(), b.to_string(), c);
    assert_eq!(place(&["Mod\\luz_P.pak", "Mod\\luz_P.utoc", "readme.txt"], exe, &ue), s("Mod\\", "SHProto\\Content\\Paks\\~mods", true));
    assert_eq!(place(&["~mods\\luz_P.pak"], exe, &ue), s("", "SHProto\\Content\\Paks", true));
    assert_eq!(place(&["SHProto\\Content\\Paks\\x.pak"], exe, &ue), s("", "", true));
    assert_eq!(place(&["Mi mod\\Content\\Paks\\x.pak"], exe, &ue), s("Mi mod\\", "SHProto", true));
    assert_eq!(place(&["dinput8.dll", "scripts\\a.asi"], exe, &ue), s("", exe, true));
    assert_eq!(place(&["x\\BepInEx\\plugins\\a.dll"], "", &[""]), s("x\\", "", true));
    assert_eq!(place(&["luz.archive"], "bin\\x64", &["", "archive", "archive\\pc", "bin", "bin\\x64"]), s("", "archive\\pc\\mod", true));
    assert_eq!(place(&["natives\\stm\\a.tex"], "", &[""]), s("", "", true));
    // No se reconoce: decide el usuario.
    assert!(!place(&["cosas\\a.bin"], "", &[""]).2);
}

#[test]
fn several_versions_are_offered() {
    let own = |l: &[&str]| parts(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(own(&["A\\x.pak", "B\\x.pak", "readme.txt"]), ["A", "B"]);
    assert_eq!(own(&["Mod\\A\\x.pak", "Mod\\B\\x.pak"]), ["Mod\\A", "Mod\\B"]);
    assert!(own(&["A\\x.pak"]).is_empty() && own(&["A\\x.pak", "x.pak"]).is_empty());
}

#[test]
fn names_lose_the_numbers_of_nexus() {
    let n = |s: &str| nice_name(Path::new(s));
    assert_eq!(n("C:\\x\\Mejor_luz-1234-1-0-1712345678.zip"), "Mejor luz");
    assert_eq!(n("Spider-Man traje.7z"), "Spider-Man traje");
}

fn zipped(path: &Path, files: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (n, t) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn a_downloaded_zip_is_previewed_added_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let (shelf, root) = (Shelf::at(tmp.path().join("app")), tmp.path().join("Juego"));
    put(&root.join("bin/juego.exe"), "x");
    put(&root.join("bin/dinput8.dll"), "del juego");
    let before = snapshot(&root);
    let spot = Spot::at(&root, "bin", "juego.exe");
    let file = tmp.path().join("Cargador-99-1-2.zip");
    zipped(&file, &[("dinput8.dll", "mod"), ("plugins/a.ini", "k=1"), ("README.txt", "hola")]);
    let p = bring(&shelf, &spot, &file).unwrap();
    assert_eq!((p.name.as_str(), p.places[0].folder.as_str(), p.places[0].count, p.places[0].replaces.clone(), p.programs), ("Cargador", "bin", 2, vec!["bin\\dinput8.dll".to_string()], 1));
    assert_eq!(add(&shelf, &spot, "Cargador", None, "C:\\"), Err("invalid_value"));
    add(&shelf, &spot, "Cargador", None, "bin").unwrap();
    let b = Box::new(&shelf, &root);
    assert_eq!(snapshot(&root)["bin\\dinput8.dll"], "mod");
    assert_eq!(b.rows().unwrap()[0].configs, ["bin\\plugins\\a.ini"]);
    b.vanilla().unwrap();
    assert_eq!(snapshot(&root), before);
    // Un archivo que intenta salirse no entra.
    zipped(&file, &[("../fuera.dll", "x")]);
    assert_eq!(bring(&shelf, &spot, &file).err(), Some("mod_damaged"));
    assert!(!tmp.path().join("app/fuera.dll").exists() && !waiting(&shelf).exists());
    assert_eq!(unpack(Path::new("instalar.exe"), tmp.path()), Err("mod_is_program"));
}
