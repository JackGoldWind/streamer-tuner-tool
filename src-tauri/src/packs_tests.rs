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
        put(&root.join("Nombre.PAK"), "con mayúsculas");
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
        self.b.add(name, &from, &all, PathBuf::new(), "", self.n.get().to_string()).unwrap();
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
    assert!(x.b.add("A", &from, &all, PathBuf::new(), "", "1".into()).is_err());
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
    let p = bring(&shelf, &spot, &file, Known::default()).unwrap();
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
    assert_eq!(bring(&shelf, &spot, &file, Known::default()).err(), Some("mod_damaged"));
    assert!(!tmp.path().join("app/fuera.dll").exists() && !waiting(&shelf).exists());
    assert_eq!(unpack(Path::new("instalar.exe"), tmp.path()), Err("mod_is_program"));
}

fn read(p: PathBuf) -> String {
    fs::read_to_string(p).unwrap()
}

#[test]
fn links_come_and_go_and_never_touch_the_stored_mod() {
    let x = Bench::new();
    let before = x.game();
    let a = x.add("A", &[("data.pak", "A"), ("mod.ini", "k=1")]);
    let b = x.add("B", &[("data.pak", "B")]);
    let library = x.tmp.path().join("Mis mods");
    let place = x.b.own_folder(&library);
    x.b.relocate(true, Some(place.clone())).unwrap();
    assert_eq!(place, library.join("juego"));
    assert!(!x.b.home.join("mods").exists());
    assert!(disks::links_to(&x.b.root.join("data.pak"), &place.join("B\\data.pak")));
    // Cambiar quién gana y restaurar no escribe a través del enlace.
    x.b.up(&a, true).unwrap();
    assert_eq!((x.game()["data.pak"].as_str(), read(place.join("B\\data.pak")).as_str()), ("A", "B"));
    fs::write(x.b.root.join("mod.ini"), "k=9").unwrap();
    x.b.vanilla().unwrap();
    assert_eq!(x.game(), before);
    assert_eq!((read(place.join("A\\data.pak")), read(place.join("B\\data.pak")), read(place.join("A\\mod.ini"))), ("A".into(), "B".into(), "k=9".into()));
    // De vuelta a copias en la carpeta de la app.
    x.b.switch(&a, true).unwrap();
    x.b.relocate(false, None).unwrap();
    assert!(!place.exists() && x.b.root.join("data.pak").is_file());
    let l = x.b.list().unwrap();
    assert!(!disks::links_to(&x.b.root.join("data.pak"), &x.b.store(&l, &l.mods[1]).join("data.pak")));
    assert_eq!((x.game()["data.pak"].as_str(), x.game()["mod.ini"].as_str()), ("A", "k=9"));
    x.b.remove(&a).unwrap();
    x.b.remove(&b).unwrap();
    assert_eq!(x.game(), before);
}

#[test]
fn a_disconnected_disk_still_lets_the_game_go_back() {
    let x = Bench::new();
    let before = x.game();
    x.add("A", &[("data.pak", "A"), ("nuevo.pak", "n")]);
    let place = x.tmp.path().join("otro");
    x.b.relocate(true, Some(place.clone())).unwrap();
    fs::rename(&place, x.tmp.path().join("desconectado")).unwrap();
    let symbolic = fs::read_link(x.b.root.join("data.pak")).is_ok();
    assert_eq!(x.b.rows().unwrap()[0].broken, symbolic);
    x.b.vanilla().unwrap();
    if symbolic {
        assert_eq!(x.game(), before);
    }
    assert!(x.b.list().unwrap().placed.is_empty());
}

#[test]
fn a_game_update_over_a_link_becomes_the_original() {
    let x = Bench::new();
    let a = x.add("A", &[("data.pak", "A")]);
    x.b.relocate(true, None).unwrap();
    fs::remove_file(x.b.root.join("data.pak")).unwrap();
    fs::write(x.b.root.join("data.pak"), "parche 2").unwrap();
    x.b.switch(&a, false).unwrap();
    assert_eq!(x.game()["data.pak"], "parche 2");
}

#[test]
fn a_failed_move_leaves_everything_as_it_was() {
    let x = Bench::new();
    x.add("A", &[("data.pak", "A"), ("b.pak", "b")]);
    let (game, l) = (x.game(), x.b.list().unwrap());
    fs::remove_file(x.b.store(&l, &l.mods[0]).join("b.pak")).unwrap();
    let to = x.tmp.path().join("otro");
    assert!(x.b.relocate(true, Some(to.clone())).is_err());
    assert_eq!(x.game(), game);
    assert!(!to.join("A").exists() && !x.b.list().unwrap().links);
}

#[test]
fn the_last_choice_is_used_for_games_without_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let shelf = Shelf::at(tmp.path().join("app"));
    let spot = |n: &str| {
        put(&tmp.path().join(n).join("juego.exe"), "x");
        Spot::at(&tmp.path().join(n), "", "juego.exe")
    };
    let (one, two) = (spot("Uno"), spot("Dos"));
    let library = tmp.path().join("Mods");
    settle(&shelf, &one, true, To::Picked, Some(library.clone())).unwrap();
    let l = Box::new(&shelf, &two.root).list().unwrap();
    assert_eq!((l.links, l.place), (true, Some(library.join("Dos"))));
    // Ni dentro del juego ni en Windows.
    assert_eq!(settle(&shelf, &one, false, To::Picked, Some(one.root.join("mods"))), Err("mod_bad_folder"));
    assert_eq!(good_library(Path::new("C:\\Windows\\Temp"), &one), Err("mod_bad_folder"));
    settle(&shelf, &one, false, To::App, None).unwrap();
    assert_eq!(Box::new(&shelf, &two.root).list().unwrap().place, None);
}

#[test]
fn folder_names_are_safe() {
    let t = tempfile::tempdir().unwrap();
    let n = |s: &str| free_folder(t.path(), s).file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!([n("Luz: mejor?"), n("..\\.."), n("aux"), n("Fin. ")], ["Luz  mejor", "Mod", "aux mod", "Fin"].map(String::from));
    fs::create_dir(t.path().join("A")).unwrap();
    assert_eq!(n("A"), "A (2)");
}

#[test]
fn game_files_keep_their_capital_letters() {
    for links in [false, true] {
        let x = Bench::new();
        let before = x.game();
        x.b.relocate(links, None).unwrap();
        let a = x.add("A", &[("nombre.pak", "A")]);
        assert_eq!(x.game()["Nombre.PAK"], "A");
        x.b.remove(&a).unwrap();
        assert_eq!(x.game(), before);
    }
}

#[test]
fn a_bundle_is_added_folder_by_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let (shelf, root) = (Shelf::at(tmp.path().join("app")), tmp.path().join("Juego"));
    put(&root.join("juego.exe"), "x");
    fs::create_dir_all(root.join("mods")).unwrap();
    let spot = Spot::at(&root, "", "juego.exe");
    let file = tmp.path().join("Paquete.zip");
    zipped(&file, &[("Luz/a.bin", "a"), ("Niebla/b.bin", "b")]);
    assert_eq!(bring(&shelf, &spot, &file, Known::default()).unwrap().parts, ["Luz", "Niebla"]);
    add(&shelf, &spot, "Luz", Some("Luz".into()), "mods").unwrap();
    let rest = preview(&shelf, &spot, None).unwrap();
    assert!(rest.parts.is_empty() && rest.places[0].count == 1);
    add(&shelf, &spot, "Niebla", None, "mods").unwrap();
    assert!(root.join("mods/a.bin").is_file() && !waiting(&shelf).exists());
    assert_eq!(Box::new(&shelf, &root).rows().unwrap().len(), 2);
}

#[test]
fn profiles_swap_mods_that_do_not_get_along() {
    for links in [false, true] {
        let x = Bench::new();
        let before = x.game();
        x.b.relocate(links, None).unwrap();
        let a = x.add("A", &[("data.pak", "A"), ("a.ini", "k=1")]);
        x.b.new_profile("Terror", false).unwrap();
        assert_eq!(x.b.new_profile("terror", false), Err("mod_same_name"));
        x.b.new_profile("Bonito", false).unwrap();
        // En «Bonito» se apaga A y se trae B: «Terror» no cambia.
        x.b.switch(&a, false).unwrap();
        let b = x.add("B", &[("data.pak", "B")]);
        let wear = |id: &str| x.b.change(|l| l.wear(id));
        wear("p1").unwrap();
        fs::write(x.b.root.join("a.ini"), "k=7").unwrap();
        assert_eq!(x.game()["data.pak"], "A");
        wear("p2").unwrap();
        assert_eq!(x.game()["data.pak"], "B");
        assert!(!x.b.root.join("a.ini").exists());
        // Vainilla no estropea el perfil que se usaba.
        x.b.vanilla().unwrap();
        assert_eq!((x.game(), x.b.list().unwrap().active), (before.clone(), None));
        wear("p1").unwrap();
        assert_eq!((x.game()["data.pak"].as_str(), x.game()["a.ini"].as_str()), ("A", "k=7"));
        x.b.remove(&b).unwrap();
        wear("p2").unwrap();
        x.b.drop_profile("p2").unwrap();
        assert_eq!((x.game(), x.b.list().unwrap().profiles.len()), (before, 1));
        assert!(wear("p2").is_err());
    }
}

#[test]
fn each_mod_keeps_its_picture() {
    let tmp = tempfile::tempdir().unwrap();
    let (shelf, root) = (Shelf::at(tmp.path().join("app")), tmp.path().join("Juego"));
    put(&root.join("juego.exe"), "x");
    let spot = Spot::at(&root, "", "juego.exe");
    let file = tmp.path().join("Luz.zip");
    zipped(&file, &[("dinput8.dll", "x"), ("foto.png", "no es imagen"), ("Preview.png", "\u{89}"), ("otra.jpg", "GIF89a")]);
    assert!(bring(&shelf, &spot, &file, Known::default()).unwrap().picture);
    add(&shelf, &spot, "Luz", None, "").unwrap();
    let b = Box::new(&shelf, &root);
    let r = b.rows().unwrap();
    assert!(r[0].picture && !root.join("otra.jpg").exists());
    b.remove(&r[0].id).unwrap();
    assert!(!b.image(&r[0].id).exists());
    let id = |n: &str| nexus_id(Path::new(n));
    assert_eq!((id("Mejor luz-1234-1-0-1712345678.zip"), id("Luz-2.zip"), id("Spider-Man-88-2-1712345678.7z")), (Some(1234), None, Some(88)));
}

#[test]
fn remembers_where_each_mod_came_from() {
    let tmp = tempfile::tempdir().unwrap();
    let (shelf, root) = (Shelf::at(tmp.path().join("app")), tmp.path().join("Juego"));
    put(&root.join("juego.exe"), "x");
    let spot = Spot::at(&root, "", "juego.exe");
    let file = tmp.path().join("raro_v3.zip");
    zipped(&file, &[("dinput8.dll", "x")]);
    let known = Known { name: Some("Luz".into()), source: Some("gamebanana/7".into()), picture: Some(b"GIF89a".to_vec()) };
    let p = bring(&shelf, &spot, &file, known).unwrap();
    assert!(p.picture && p.name == "Luz" && file.is_file());
    add(&shelf, &spot, &p.name, None, "").unwrap();
    let r = Box::new(&shelf, &root).rows().unwrap();
    assert_eq!((r[0].source.as_str(), r[0].picture), ("gamebanana/7", true));
}

#[test]
fn a_dropped_folder_keeps_its_name_and_the_screen_only_gets_names() {
    let tmp = tempfile::tempdir().unwrap();
    let (from, to) = (tmp.path().join("natives"), tmp.path().join("out"));
    std::fs::create_dir_all(from.join("stm")).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("stm/a.tex"), "x").unwrap();
    unpack(&from, &to).unwrap();
    assert!(to.join("natives/stm/a.tex").is_file() && from.join("stm/a.tex").is_file());
    assert_eq!(unpack(Path::new("C:\\"), &to), Err("mod_damaged"));
    assert_eq!(nice_name(&from), "natives");
    let d = dragged(&tauri::DragDropEvent::Drop { paths: vec![from], position: Default::default() }).unwrap();
    assert_eq!(d, Dragged { phase: "drop", names: vec!["natives".into()] });
}

/// Abre de verdad un mod bajado (`MOD_FILE`) para un juego de mentira en una carpeta temporal.
#[test]
#[ignore]
fn live_bring() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("juego");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("re_chunk_000.pak"), "x").unwrap();
    std::fs::write(root.join("juego.exe"), "x").unwrap();
    let (shelf, spot) = (Shelf::at(tmp.path().join("app")), Spot::at(&root, "", "juego.exe"));
    let file = PathBuf::from(std::env::var("MOD_FILE").unwrap());
    println!("{:#?}", bring(&shelf, &spot, &file, Known { picture: Some(vec![]), ..Default::default() }));
}

/// Un Minecraft de mentira: baja un mod de verdad, lo pone, lo repite y lo quita.
/// Con `JARS`, además dice cuánto tarda en mirar una carpeta de mods real (solo lectura).
#[test]
#[ignore]
fn live_minecraft() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join(".minecraft");
    put(&root.join("options.txt"), "x");
    let (shelf, spot) = (Shelf::at(tmp.path().join("app")), Spot::at(&root, "", "javaw.exe"));
    let c = crate::minecraft::Craft { kind: crate::minecraft::Kind::Java, version: Some("1.21.1".into()), loader: Some("fabric") };
    let id = crate::modrinth::search(&c, crate::modrinth::What::Mod, "mod menu", crate::modsearch::Order::Downloads, 0).unwrap().mods[0].id;
    let dir = tmp.path().join("baja");
    for ours in [false, true] {
        let all = crate::modrinth::plan(&c, &root, id, ours).unwrap();
        println!("{:?}", all.iter().map(|i| &i.file).collect::<Vec<_>>());
        crate::modrinth::fetch(&all, &dir).unwrap();
        put_items(&shelf, &spot, &all, &dir).unwrap();
    }
    assert_eq!(crate::modrinth::plan(&c, &root, id, false), Err("mc_have"));
    let b = Box::new(&shelf, &root);
    let mods = b.list().unwrap().mods;
    println!("{:?} {:?}", mods.iter().map(|m| (&m.name, &m.source)).collect::<Vec<_>>(), std::fs::read_dir(root.join("mods")).unwrap().count());
    for m in &mods {
        b.remove(&m.id).unwrap();
    }
    println!("{:?}", std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    if let Ok(real) = std::env::var("JARS") {
        let c = crate::minecraft::about(Path::new(&real)).unwrap();
        for w in ["create addition", "sodium", "jei", "ambientsounds", "waystones"] {
            let t = std::time::Instant::now();
            let m = crate::modrinth::search(&c, crate::modrinth::What::Mod, w, crate::modsearch::Order::Downloads, 0).unwrap().mods.remove(0);
            println!("{} {:?} {:?}", m.name, crate::modrinth::plan(&c, Path::new(&real), m.id, false).map(|l| l.iter().map(|i| i.file.clone()).collect::<Vec<_>>()), t.elapsed());
        }
    }
}

#[test]
fn a_minecraft_pack_ends_in_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("games").join("com.mojang");
    fs::create_dir_all(&root).unwrap();
    let (shelf, spot) = (Shelf::at(tmp.path().join("app")), Spot::at(&root, "", "minecraft.windows.exe"));
    let file = tmp.path().join("Mi pack.mcaddon");
    let zip = |to: &mut dyn std::io::Write, files: &[(&str, &[u8])]| {
        let mut b = std::io::Cursor::new(vec![]);
        let mut z = zip::ZipWriter::new(&mut b);
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t).unwrap();
        }
        z.finish().unwrap();
        to.write_all(b.get_ref()).unwrap();
    };
    let mut inner = vec![];
    zip(&mut inner, &[("manifest.json", br#"{"modules":[{"type":"resources"}]}"#), ("texts/credits.txt", b"x")]);
    zip(&mut fs::File::create(&file).unwrap(), &[("rp.mcpack", &inner)]);
    let p = bring(&shelf, &spot, &file, Known::default()).unwrap();
    assert_eq!((p.places.len(), p.places[0].folder.as_str(), p.places[0].count), (1, "", 2));
}

#[test]
fn a_blank_profile_starts_with_everything_off() {
    let x = Bench::new();
    let before = x.game();
    let tools = tempfile::tempdir().unwrap();
    put(&tools.path().join("dinput8.dll"), "herramienta");
    let spot = Spot::test(&x.b.root, "", "Juego");
    let shelf = Shelf::at(x.tmp.path().join("app"));
    put_tool(&shelf, &spot, "reframework", "REFramework 1", tools.path(), &[("dinput8.dll".into(), "dinput8.dll".into())]).unwrap();
    let a = x.add("A", &[("data.pak", "A")]);
    x.b.new_profile("Con A", false).unwrap();
    x.b.new_profile("Vacío", true).unwrap();
    // Los mods se apagan; la herramienta se queda para los que se enciendan luego.
    let mut want = before.clone();
    want.insert("dinput8.dll".into(), "herramienta".into());
    assert_eq!(x.game(), want);
    let l = x.b.list().unwrap();
    assert_eq!((l.active.clone(), l.tool("reframework")), (Some("p2".into()), Some(("REFramework 1".into(), true))));
    x.b.change(|l| l.wear("p1")).unwrap();
    assert_eq!(x.game()["data.pak"], "A");
    x.b.change(|l| l.wear("p2")).unwrap();
    assert_eq!(x.game()["data.pak"], "original");
    // Otra versión de la herramienta ocupa el sitio de la de antes.
    put(&tools.path().join("dinput8.dll"), "nueva");
    put_tool(&shelf, &spot, "reframework", "REFramework 2", tools.path(), &[("dinput8.dll".into(), "dinput8.dll".into())]).unwrap();
    assert_eq!((x.game()["dinput8.dll"].as_str(), x.b.list().unwrap().mods.len()), ("nueva", 2));
    x.b.remove(&a).unwrap();
    x.b.vanilla().unwrap();
    assert_eq!(x.game(), before);
}

#[test]
fn says_if_the_game_used_a_mod() {
    let x = Bench::new();
    put(&x.b.root.join("re_chunk_000.pak"), "0");
    x.add("A", &[("natives\\STM\\x.tex", "a"), ("natives\\STM\\y.tex", "b"), ("modinfo.ini", "c")]);
    x.add("B", &[("natives\\STM\\z.tex", "a")]);
    let state = || x.b.rows().unwrap().iter().map(|r| r.used.as_ref().map(|u| (u.state, u.count, u.of)).unwrap()).collect::<Vec<_>>();
    assert_eq!(state(), [("off", 0, 2), ("off", 0, 1)]);
    let mut l = x.b.list().unwrap();
    l.watched = "2026-01-01 00:00:00".into();
    l.mods.iter_mut().for_each(|m| m.added = "2026-01-01 00:00:00".into());
    x.b.keep(&l).unwrap();
    assert_eq!(state(), [("wait", 0, 2), ("wait", 0, 1)]);
    let log = |day: &str| std::fs::write(x.b.root.join("reframework_loose_files.txt"), format!("[{day} 08:54:12.862] [LooseFileLoader2] [info] LooseFileLoader constructed\n[{day} 08:55:01.100] [LooseFileLoader2] [info] natives/stm/X.tex\n")).unwrap();
    log("2025-12-31");
    assert_eq!(state()[0].0, "wait");
    log("2026-01-02");
    assert_eq!(state(), [("yes", 1, 2), ("no", 0, 1)]);
}

#[test]
fn re_engine_paks_are_numbered_without_gaps() {
    let x = Bench::new();
    for n in ["re_chunk_000.pak", "re_chunk_000.pak.patch_001.pak", "re_chunk_000.pak.patch_002.pak"] {
        put(&x.b.root.join(n), "del juego");
    }
    let before = x.game();
    let p = |n: &str| format!("re_chunk_000.pak.patch_{n}.pak");
    let a = x.add("A", &[("re_paks\\a.pak", "A"), ("natives\\x.tex", "a")]);
    let b = x.add("B", &[("re_paks\\a.pak", "B")]);
    let now = x.game();
    assert_eq!((now[&p("003")].as_str(), now[&p("004")].as_str(), now["natives\\x.tex"].as_str()), ("A", "B", "a"));
    assert!(x.b.rows().unwrap().iter().all(|r| !r.broken && r.beaten_by.is_empty()));
    // Al apagar el primero, el segundo ocupa su número.
    x.b.switch(&a, false).unwrap();
    assert_eq!((x.game()[&p("003")].as_str(), x.game().contains_key(&p("004"))), ("B", false));
    x.b.switch(&a, true).unwrap();
    assert_eq!(x.game()[&p("004")], "B");
    x.b.remove(&b).unwrap();
    x.b.vanilla().unwrap();
    assert_eq!(x.game(), before);
}

#[test]
fn a_game_update_keeps_its_own_pak() {
    let x = Bench::new();
    put(&x.b.root.join("re_chunk_000.pak"), "del juego");
    x.add("A", &[("re_paks\\a.pak", "A")]);
    let first = x.b.root.join("re_chunk_000.pak.patch_001.pak");
    assert_eq!(fs::read_to_string(&first).unwrap(), "A");
    // Steam trae un parche con ese mismo número.
    fs::remove_file(&first).unwrap();
    fs::write(&first, "parche nuevo del juego").unwrap();
    let b = x.add("B", &[("nuevo.txt", "b")]);
    assert_eq!(x.game()["re_chunk_000.pak.patch_001.pak"], "parche nuevo del juego");
    assert_eq!(x.game()["re_chunk_000.pak.patch_002.pak"], "A");
    x.b.remove(&b).unwrap();
    x.b.vanilla().unwrap();
    assert_eq!(x.game()["re_chunk_000.pak.patch_001.pak"], "parche nuevo del juego");
    assert!(!x.game().contains_key("re_chunk_000.pak.patch_002.pak"));
}

#[test]
fn mods_of_each_manager_find_their_folder() {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let at = |spot: &Spot, files: &[&str]| {
        let p = plan_for(spot, &own(files), &game_folders(&spot.root), "Mi mod");
        (p.strip, p.places[0].folder.clone(), p.places[0].sure)
    };
    let s = |a: &str, b: &str| (a.to_string(), b.to_string(), true);
    let tmp = tempfile::tempdir().unwrap();
    let dir = |n: &str, files: &[&str]| {
        let root = tmp.path().join(n);
        files.iter().for_each(|f| put(&root.join(f), ""));
        root
    };
    let re = dir("re", &["re_chunk_000.pak"]);
    let re = Spot::test(&re, "", "RESIDENT EVIL 4");
    assert_eq!(at(&re, &["Traje\\modinfo.ini", "Traje\\natives\\stm\\a.tex", "Traje\\foto.png"]), s("Traje\\", ""));
    assert_eq!(at(&re, &["Traje\\modinfo.ini", "Traje\\traje.pak"]), s("Traje\\", ""));
    assert_eq!(pairs_for(&re.root, &own(&["Traje\\modinfo.ini", "Traje\\traje.pak"]), None, "Traje\\", ""), [("Traje\\traje.pak".to_string(), "re_paks\\traje.pak".to_string())]);
    assert!(parts(&own(&["natives\\a", "reframework\\b"])).is_empty());
    let sonic = Spot::test(&dir("sonic", &["a"]), "", "SONIC X SHADOW GENERATIONS");
    assert_eq!(at(&sonic, &["Luz\\mod.ini", "Luz\\raw\\a.pac"]), s("Luz\\", "mods\\Luz"));
    assert_eq!(at(&sonic, &["mod.ini", "raw\\a.pac"]), s("", "mods\\Mi mod"));
    let kiryu = Spot::test(&dir("kiryu", &["runtime\\media\\a"]), "runtime\\media", "Yakuza: Like a Dragon");
    assert_eq!(at(&kiryu, &["Traje\\chara\\a.bin"]), s("Traje\\", "runtime\\media\\mods\\Traje"));
    assert_eq!(at(&kiryu, &["mods\\Traje\\chara\\a.bin"]), s("mods\\Traje\\", "runtime\\media\\mods\\Traje"));
    let ue = Spot::test(&dir("ue", &["UNION\\Content\\Paks\\a.pak", "UNION\\Binaries\\Win64\\x"]), "UNION\\Binaries\\Win64", "Sonic Racing: CrossWorlds");
    assert_eq!(at(&ue, &["luz_P.pak"]), s("", "UNION\\Content\\Paks\\~mods"));
    assert_eq!(at(&ue, &["Camara\\enabled.txt", "Camara\\Scripts\\main.lua"]), s("Camara\\", "UNION\\Binaries\\Win64\\ue4ss\\Mods\\Camara"));
    assert_eq!(at(&ue, &["Scripts\\main.lua"]), s("", "UNION\\Binaries\\Win64\\ue4ss\\Mods\\Mi mod"));
    let mono = Spot::test(&dir("mono", &["UnityPlayer.dll"]), "", "Uno");
    assert_eq!(at(&mono, &["Mapa.dll"]), s("", "BepInEx\\plugins\\Mi mod"));
    let native = Spot::test(&dir("nat", &["UnityPlayer.dll", "GameAssembly.dll"]), "", "Otro");
    assert_eq!(at(&native, &["Mapa.dll"]), s("", "Mods"));
}
