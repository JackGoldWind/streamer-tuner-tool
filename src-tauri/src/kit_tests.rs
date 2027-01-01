use super::*;
use std::fs;

fn game(files: &[&str]) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    for f in files {
        let p = tmp.path().join("juego").join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }
    tmp
}

fn own(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

#[test]
fn every_tool_comes_from_an_allowed_page() {
    for t in TOOLS.iter().filter(|t| t.how != How::Page) {
        assert!(crate::net::allowed(t.api), "{}", t.id);
        assert!(t.page.starts_with("https://github.com/"));
    }
}

#[test]
fn picks_the_right_file() {
    let pick = |id: &str, wide: bool, all: &[&'static str]| all.iter().copied().filter(|f| fits(id, f, wide)).collect::<Vec<_>>();
    assert_eq!(pick("ue4ss", true, &["zDEV-UE4SS_v4.0.0.zip", "UE4SS_v4.0.0.zip", "zCustomGameConfigs.zip"]), ["UE4SS_v4.0.0.zip"]);
    assert_eq!(pick("bepinex", true, &["BepInEx_win_x86_5.4.23.6.zip", "BepInEx_win_x64_5.4.23.6.zip", "BepInEx_linux_x64_5.4.23.6.zip"]), ["BepInEx_win_x64_5.4.23.6.zip"]);
    assert_eq!(pick("melon", false, &["MelonLoader.x64.zip", "MelonLoader.x86.zip", "MelonLoader.Linux.x64.zip"]), ["MelonLoader.x86.zip"]);
    assert_eq!(pick("ryu", true, &["ShinRyuModManager-Windows-Slim-5.zip", "ShinRyuModManager-Windows-5.zip", "ShinRyuModManager-Linux-5.zip"]), ["ShinRyuModManager-Windows-5.zip"]);
}

#[test]
fn each_game_gets_its_tool() {
    let of = |files: &[&str], dir: &str, name: &str| {
        let g = game(files);
        for_game(&Spot::test(&g.path().join("juego"), dir, name))
    };
    assert_eq!(of(&["re_chunk_000.pak"], "", "RESIDENT EVIL 2"), ["reframework"]);
    assert_eq!(of(&["UNION/Content/Paks/a.pak"], "UNION/Binaries/Win64", "Sonic Racing: CrossWorlds"), ["ue4ss"]);
    assert_eq!(of(&["UnityPlayer.dll"], "", "Hollow Knight"), ["bepinex"]);
    assert_eq!(of(&["UnityPlayer.dll", "GameAssembly.dll"], "", "Otro"), ["melon"]);
    assert_eq!(of(&["x"], "", "Persona 5 Royal"), ["reloaded"]);
    assert_eq!(of(&["x"], "", "Yakuza Kiwami 2"), ["ryu"]);
    assert_eq!(of(&["LAD/Content/Paks/a.pak"], "", "Like a Dragon: Ishin!"), ["ue4ss"]);
    assert_eq!(of(&["x"], "", "SONIC X SHADOW GENERATIONS"), ["hedge"]);
    assert_eq!(of(&["x"], "", "Sonic Adventure 2"), ["samanager"]);
    assert!(of(&["x"], "", "Otro juego").is_empty());
}

#[test]
fn says_what_a_mod_is_missing() {
    let re = game(&["re_chunk_000.pak"]);
    let spot = Spot::test(&re.path().join("juego"), "", "RESIDENT EVIL 4");
    assert_eq!(missing(&spot, &own(&["natives\\a.tex"])), Some("reframework"));
    assert_eq!(missing(&spot, &own(&["traje.pak"])), None);
    fs::write(re.path().join("juego/dinput8.dll"), "x").unwrap();
    assert_eq!(missing(&spot, &own(&["natives\\a.tex"])), None);
    let ue = game(&["A/Content/Paks/a.pak"]);
    let spot = Spot::test(&ue.path().join("juego"), "A/Binaries/Win64", "Juego");
    assert_eq!(missing(&spot, &own(&["Camara\\Scripts\\main.lua"])), Some("ue4ss"));
    assert_eq!(missing(&spot, &own(&["luz_P.pak"])), None);
}

#[test]
fn loose_files_are_turned_on_once_and_cleaned() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join(FW_CONFIG);
    loose_on(tmp.path()).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "LooseFileLoader_Enabled=true\nLooseFileLoader_LogLooseFiles=true\n");
    loose_off(tmp.path());
    assert!(!file.exists());
    fs::write(&file, "Otra=1\nLooseFileLoader_Enabled=false\n").unwrap();
    assert!(loose_on(tmp.path()).unwrap());
    assert!(!loose_on(tmp.path()).unwrap());
    assert_eq!(fs::read_to_string(&file).unwrap(), "Otra=1\nLooseFileLoader_Enabled=true\nLooseFileLoader_LogLooseFiles=true\n");
    loose_off(tmp.path());
    assert!(file.exists());
}

#[test]
fn reads_what_the_game_loaded() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(last_used(tmp.path()).is_none());
    fs::write(tmp.path().join(LOG), "[2027-01-01 08:54:12.862] [LooseFileLoader2] [info] LooseFileLoader constructed\n[2027-01-01 08:55:01.100] [LooseFileLoader2] [info] natives/STM/_Chainsaw/A b.tex.143221013\n").unwrap();
    let (when, files) = last_used(tmp.path()).unwrap();
    assert_eq!((when.as_str(), files.into_iter().collect::<Vec<_>>()), ("2027-01-01 08:54:12", own(&["natives\\stm\\_chainsaw\\a b.tex.143221013"])));
}

#[test]
fn tools_are_known_by_name_or_repo() {
    assert_eq!(called("REFramework (nightly) v1.5", ""), Some("reframework"));
    assert_eq!(called("REFramework Direct2D", ""), None);
    assert_eq!(called("x", "https://github.com/UE4SS-RE/RE-UE4SS/releases"), Some("ue4ss"));
    assert_eq!(called("", ""), None);
}

#[test]
fn only_the_needed_files_go_in() {
    let p = |id: &str, all: &[&str], dir: &str| places(id, &own(all), dir);
    assert_eq!(p("reframework", &["DELETE_OPENVR.txt", "dinput8.dll", "openvr_api.dll"], ""), [("dinput8.dll".to_string(), "dinput8.dll".to_string())]);
    assert_eq!(p("ue4ss", &["dwmapi.dll", "ue4ss\\UE4SS.dll"], "A\\Win64")[1].1, "A\\Win64\\ue4ss\\UE4SS.dll");
    assert_eq!(p("ryu", &["SRMM\\ShinRyuModManager.exe", "SRMM\\a.dll"], "m")[0], ("SRMM\\ShinRyuModManager.exe".to_string(), "m\\ShinRyuModManager.exe".to_string()));
}

#[test]
#[ignore = "pregunta a GitHub por la última versión de cada herramienta"]
fn live_sources() {
    for t in TOOLS.iter().filter(|t| t.how != How::Page) {
        let json = crate::net::get_bytes(t.api).unwrap();
        for wide in [true, false] {
            println!("{} {wide} {:?}", t.id, release(&json, |n| fits(t.id, n, wide)).map(|s| (s.version, s.url)));
        }
    }
}
