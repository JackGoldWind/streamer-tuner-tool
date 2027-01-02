use super::*;
use std::fs;

fn put(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn values(v: &[(&str, &str)]) -> Values {
    v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// Todo lo que hay en una carpeta: nombre y contenido.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut l = vec![];
    list_files(dir, dir, &mut l).unwrap();
    l.into_iter().map(|f| (f.clone(), fs::read(dir.join(&f)).unwrap())).collect()
}

struct Bench {
    _tmp: tempfile::TempDir,
    shelf: Shelf,
    game: PathBuf,
}

fn bench() -> Bench {
    let tmp = tempfile::tempdir().unwrap();
    let (shelf, game) = (Shelf { root: tmp.path().join("app") }, tmp.path().join("juego"));
    put(&game.join("juego.exe"), "programa");
    put(&game.join("libxess.dll"), "la del juego");
    Bench { shelf, game, _tmp: tmp }
}

fn spot_of(b: &Bench) -> Spot {
    Spot { dir: b.game.clone(), exe: "juego.exe".into(), wide: true, old: false, root: b.game.clone(), app: Some("2124490".into()), name: "SILENT HILL 2".into() }
}

const OPTI_INI: &str = "[Upscalers]\r\n; xess, dlss\r\nDx12Upscaler=auto\r\nDx11Upscaler=auto\r\nVulkanUpscaler=auto\r\n\r\n[Plugins]\r\nLoadReshade=auto\r\n";

fn seven(b: &Bench, files: &[(&str, &str)]) -> PathBuf {
    let src = b._tmp.path().join("src");
    let _ = fs::remove_dir_all(&src);
    for (n, t) in files {
        put(&src.join(n), t);
    }
    let to = b._tmp.path().join("opti.7z");
    sevenz_rust2::compress_to_path(&src, &to).unwrap();
    to
}

fn opti(b: &Bench) -> PathBuf {
    seven(b, &[("OptiScaler.dll", "opti"), ("OptiScaler.ini", OPTI_INI), ("libxess.dll", "la del mod"), ("D3D12_Optiscaler/D3D12Core.dll", "x"), ("Licenses/a.txt", "x"), ("setup_windows.bat", "x"), ("!! README.txt", "x")])
}

#[test]
fn opti_goes_in_with_settings_and_comes_out_leaving_all_as_it_was() {
    let b = bench();
    let before = snapshot(&b.game);
    b.shelf.install_opti(&b.game, &opti(&b), "1.0", "winmm.dll", &values(&[("upscaler", "dlss")])).unwrap();
    let now = snapshot(&b.game);
    assert_eq!(now.keys().collect::<Vec<_>>(), ["D3D12_Optiscaler\\D3D12Core.dll", "Licenses\\a.txt", "OptiScaler.ini", "juego.exe", "libxess.dll", "winmm.dll"]);
    assert_eq!(now["libxess.dll"], b"la del mod");
    let ini = String::from_utf8(now["OptiScaler.ini"].clone()).unwrap();
    assert!(ini.contains("Dx12Upscaler=dlss\r\nDx11Upscaler=dlss\r\nVulkanUpscaler=dlss") && ini.contains("; xess, dlss"));
    // El mod escribe su registro y el usuario cambia algo desde el juego.
    put(&b.game.join("OptiScaler.log"), "x");
    put(&b.game.join("OptiScaler.ini"), "[Upscalers]\r\nDx12Upscaler=fsr22\r\n");
    assert_eq!(b.shelf.remove(&b.game, Mod::Optiscaler), Ok(0));
    assert_eq!(snapshot(&b.game), before);
    assert!(!b.game.join("Licenses").exists());
    assert_eq!(snapshot(&b.shelf.backups()).len(), 0);
}

#[test]
fn updating_keeps_what_was_changed_and_the_first_backup() {
    let b = bench();
    let before = snapshot(&b.game);
    b.shelf.install_opti(&b.game, &opti(&b), "1.0", "dxgi.dll", &Values::new()).unwrap();
    let path = b.game.join("OptiScaler.ini");
    fs::write(&path, fs::read_to_string(&path).unwrap().replace("Dx12Upscaler=auto", "Dx12Upscaler=fsr22")).unwrap();
    b.shelf.install_opti(&b.game, &opti(&b), "1.1", "dxgi.dll", &values(&[("upscaler", "custom")])).unwrap();
    assert_eq!(ini_line(&fs::read_to_string(&path).unwrap(), "Upscalers", "Dx12Upscaler"), Some("fsr22"));
    assert_eq!(b.shelf.entry(&b.game, Mod::Optiscaler).unwrap().unwrap().version, "1.1");
    b.shelf.remove(&b.game, Mod::Optiscaler).unwrap();
    assert_eq!(snapshot(&b.game), before);
}

#[test]
fn files_the_game_updated_later_are_left_alone() {
    let b = bench();
    b.shelf.install_opti(&b.game, &opti(&b), "1.0", "dxgi.dll", &Values::new()).unwrap();
    fs::write(b.game.join("libxess.dll"), "nueva del juego").unwrap();
    assert_eq!(b.shelf.remove(&b.game, Mod::Optiscaler), Ok(1));
    assert_eq!(fs::read(b.game.join("libxess.dll")).unwrap(), b"nueva del juego");
}

#[test]
fn a_taken_name_or_a_bad_setting_changes_nothing() {
    let b = bench();
    put(&b.game.join("dxgi.dll"), "de otro");
    let before = snapshot(&b.game);
    assert_eq!(b.shelf.install_opti(&b.game, &opti(&b), "1", "dxgi.dll", &Values::new()), Err("mod_name_taken"));
    assert_eq!(b.shelf.install_opti(&b.game, &opti(&b), "1", "winmm.dll", &values(&[("upscaler", "x\r\n[Otro]")])), Err("invalid_value"));
    assert_eq!(snapshot(&b.game), before);
    assert!(b.shelf.book().unwrap().places.is_empty());
}

#[test]
fn a_copy_that_fails_half_way_is_undone() {
    let b = bench();
    let before = snapshot(&b.game);
    // Una carpeta con el nombre de un archivo del mod: no se puede copiar encima.
    fs::create_dir_all(b.game.join("zzz.dll")).unwrap();
    let file = seven(&b, &[("OptiScaler.dll", "opti"), ("OptiScaler.ini", OPTI_INI), ("libxess.dll", "la del mod"), ("zzz.dll", "x")]);
    assert!(b.shelf.install_opti(&b.game, &file, "1", "dxgi.dll", &Values::new()).is_err());
    fs::remove_dir(b.game.join("zzz.dll")).unwrap();
    assert_eq!(snapshot(&b.game), before);
}

fn reno(b: &Bench) {
    let setup = b._tmp.path().join("reshade.bin");
    let mut z = zip::ZipWriter::new(fs::File::create(&setup).unwrap());
    z.start_file("ReShade64.dll", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(b"reshade").unwrap();
    z.finish().unwrap();
    let addon = b._tmp.path().join("a.bin");
    fs::write(&addon, "reno").unwrap();
    let s = Settings { what: Mod::Renodx, nits: "Tpgu".into() };
    b.shelf.install_reno(&spot_of(b), &setup, (&addon, "renodx-silenthill2remake.addon64"), "2026-12-31", &s, ("dxgi.dll", &values(&[("peak", "800")]))).unwrap();
}

#[test]
fn renodx_and_optiscaler_live_together_in_any_order() {
    for reno_first in [true, false] {
        for opti_out_first in [true, false] {
            let b = bench();
            let before = snapshot(&b.game);
            let put_opti = || b.shelf.install_opti(&b.game, &opti(&b), "1", "dxgi.dll", &Values::new()).unwrap();
            if reno_first {
                reno(&b);
                assert_eq!(fs::read(b.game.join("dxgi.dll")).unwrap(), b"reshade");
                put_opti();
            } else {
                put_opti();
                reno(&b);
            }
            assert_eq!(fs::read(b.game.join("dxgi.dll")).unwrap(), b"opti");
            assert_eq!(fs::read(b.game.join("ReShade64.dll")).unwrap(), b"reshade");
            let ini = |f: &str| fs::read_to_string(b.game.join(f)).unwrap();
            assert_eq!(ini_line(&ini("OptiScaler.ini"), "Plugins", "LoadReshade"), Some("true"));
            assert_eq!(ini_line(&ini("ReShade.ini"), PRESET, "ToneMapPeakNits"), Some("800.0"));
            if opti_out_first {
                b.shelf.remove(&b.game, Mod::Optiscaler).unwrap();
                assert_eq!(fs::read(b.game.join("dxgi.dll")).unwrap(), b"reshade");
                assert!(!b.game.join("ReShade64.dll").exists());
                b.shelf.remove(&b.game, Mod::Renodx).unwrap();
            } else {
                b.shelf.remove(&b.game, Mod::Renodx).unwrap();
                assert_eq!(ini_line(&ini("OptiScaler.ini"), "Plugins", "LoadReshade"), Some("auto"));
                b.shelf.remove(&b.game, Mod::Optiscaler).unwrap();
            }
            assert_eq!(snapshot(&b.game), before, "{reno_first} {opti_out_first}");
        }
    }
}

#[test]
fn enabler_is_tracked_around_its_own_installer() {
    let b = bench();
    put(&b.game.join("unins000.exe"), "el del juego");
    let before = snapshot(&b.game);
    // El usuario lo cierra sin instalar.
    assert_eq!(b.shelf.install_enabler(&b.game, "1", &Values::new(), || Ok(())), Err("mod_not_finished"));
    assert_eq!(snapshot(&b.game), before);
    assert!(b.shelf.book().unwrap().places.is_empty());
    let g = b.game.clone();
    b.shelf
        .install_enabler(&b.game, "1", &values(&[("upscaler", "dlss")]), move || {
            for (n, t) in [("unins001.exe", "x"), ("version.dll", "enabler"), ("libxess.dll", "la del mod"), ("nvngx.ini", OPTI_INI)] {
                put(&g.join(n), t);
            }
            Ok(())
        })
        .unwrap();
    assert!(fs::read_to_string(b.game.join("nvngx.ini")).unwrap().contains("Dx12Upscaler=dlss"));
    let card = |s: &str| b.shelf.cards(&spot_of(&b), None).unwrap().into_iter().find(|c| serde_json::to_value(c.id).unwrap() == s).unwrap();
    assert_eq!((card("enabler").state, card("optiscaler").blocked), ("installed", Some("other")));
    // Su desinstalador quita lo suyo, pero no devuelve la del juego.
    for n in ["unins001.exe", "version.dll", "nvngx.ini"] {
        fs::remove_file(b.game.join(n)).unwrap();
    }
    b.shelf.take_out(&b.game, Mod::Enabler).unwrap();
    assert_eq!(snapshot(&b.game), before);
}

#[test]
fn settings_are_read_back_and_unknown_ones_are_custom() {
    let s = Settings { what: Mod::Optiscaler, nits: String::new() };
    let get = |t: &str, k: &str| s.read(t).into_iter().find(|f| f.key == k).unwrap().value;
    assert!(s.read("").iter().all(|f| f.value == AUTO));
    let t = s.write("", &values(&[("sharpen", "medium"), ("limit", "60"), ("menu_key", "home"), ("frames", "dlssg_fsr")])).unwrap();
    assert_eq!((get(&t, "sharpen"), get(&t, "limit"), get(&t, "menu_key"), get(&t, "frames")), ("medium".into(), "60".into(), "home".into(), "dlssg_fsr".into()));
    // OptiScaler guarda los números a su manera.
    let saved = t.replace("Sharpness=0.5", "Sharpness=0.500000").replace("ShortcutKey=0x24", "ShortcutKey=36");
    assert_eq!((get(&saved, "sharpen"), get(&saved, "menu_key")), ("medium".into(), "home".into()));
    assert_eq!(get("[Upscalers]\nDx12Upscaler=fsr21\n", "upscaler"), "custom");
    for bad in [("limit", "5"), ("limit", "60\n[x]"), ("nada", "1"), ("upscaler", "custom")] {
        assert_eq!(s.write("", &values(&[bad])), Err("invalid_value"));
    }
    let back = s.write(&t, &values(&[("sharpen", AUTO), ("limit", AUTO)])).unwrap();
    assert_eq!((get(&back, "sharpen"), get(&back, "limit")), (AUTO.into(), AUTO.into()));
}

#[test]
fn renodx_uses_the_names_of_each_game() {
    let s = Settings { what: Mod::Renodx, nits: "tpg".into() };
    assert_eq!(s.read("").iter().map(|f| f.key).collect::<Vec<_>>(), ["peak", "game", "menu_key"]);
    let t = s.write("[GENERAL]\r\na=1\r\n", &values(&[("peak", "1000"), ("game", "203")])).unwrap();
    assert!(t.contains("a=1") && t.contains("[renodx-preset1]") && t.contains("toneMapPeakNits=1000.0") && t.contains("toneMapGameNits=203.0"));
    assert!(!s.write(&t, &values(&[("peak", AUTO)])).unwrap().contains("toneMapPeakNits"));
}

#[test]
fn lists_find_games_by_number_or_name() {
    assert_eq!(listed_anticheat(Some("251570"), "otro nombre").as_deref(), Some("Easy Anti-Cheat"));
    assert!(listed_anticheat(None, "ELDEN RING™").unwrap().contains("Easy Anti-Cheat"));
    assert_eq!(listed_anticheat(Some("2124490"), "SILENT HILL 2"), None);
    assert_eq!(listed_anticheat(None, "™"), None);
    let a = |app, n, u| addon_for(app, n, u).map(|a| a.slug);
    assert_eq!(a(Some("2124490"), "x", true), Some("silenthill2remake"));
    assert_eq!(a(None, "Persona 5 Royal", false), Some("p5r"));
    assert_eq!(a(Some("883710"), "Resident Evil 2", false), Some("re7-2r-3r-village"));
    assert_eq!((a(None, "Cualquiera", true), a(None, "Cualquiera", false), a(None, "™", false)), (Some("unrealengine"), None, None));
    assert!(ANTICHEAT.lines().all(|l| l.split('\t').count() == 3) && RENODX.lines().all(|l| l.split('\t').count() == 7));
}

#[test]
fn releases_are_read_with_their_checksum() {
    let sha = "a".repeat(64);
    let j = |digest: &str| format!(r#"{{"tag_name":"v0.9.5","assets":[{{"name":"Optiscaler_0.9.5.7z","size":7,"digest":"{digest}","updated_at":"2026-11-16T00:00:00Z","browser_download_url":"https://x"}}]}}"#);
    let pick = |n: &str| n.ends_with(".7z");
    assert_eq!(release(j(&format!("sha256:{sha}")).as_bytes(), pick).unwrap(), Source { url: "https://x".into(), sha, size: 7, version: "0.9.5".into() });
    assert_eq!(release(j("").as_bytes(), pick), None);
}

#[test]
fn versions_come_newest_first_and_only_with_checksum() {
    let one = |tag: &str, pre: bool, day: &str, n: u8, digest: bool| format!(r#"{{"tag_name":"{tag}","prerelease":{pre},"published_at":"{day}T00:00:00Z","assets":[{{"name":"a.7z","size":7,"digest":{},"updated_at":"{day}T00:00:00Z","browser_download_url":"https://x/{n}"}}]}}"#, if digest { format!("\"sha256:{}\"", format!("{n:02x}").repeat(32)) } else { "null".into() });
    let j = format!("[{}]", [one("nightly", true, "2027-01-01", 1, true), one("v0.9.4", false, "2026-07-18", 2, true), one("v0.9.5", false, "2026-11-16", 3, true), one("v0.9.9-pre1", false, "2026-12-01", 4, true), one("v0.7.0", false, "2024-01-01", 5, false)].join(","));
    let names = |v: &[Version]| v.iter().map(|v| v.name.clone()).collect::<Vec<_>>();
    let all = versions(j.as_bytes(), false, |n| n == "a.7z");
    assert_eq!(names(&all), ["0.9.5", "0.9.4"]);
    assert_eq!(chosen(all.clone(), None).unwrap().url, "https://x/3");
    assert_eq!(chosen(all.clone(), Some("v0.9.4")).unwrap().version, "0.9.4");
    assert_eq!(chosen(all, Some("v0.1")), Err("mod_changed"));
    // RenoDX: la diaria de hoy va antes que la otra; la misma repetida, una vez.
    let j = format!("[{}]", [one("snapshot", true, "2026-12-24", 1, true), one("nightly-20270102", true, "2027-01-02", 2, true), one("nightly-20270101", true, "2027-01-01", 2, true)].join(","));
    let all = versions(j.as_bytes(), true, |n| n == "a.7z");
    assert_eq!((names(&all), all[0].daily, all[1].daily), (vec!["2027-01-02".into(), "2026-12-24".into()], true, false));
    assert!(versions(b"{}", true, |_| true).is_empty());
}

#[test]
fn every_setting_of_the_file_can_be_changed() {
    let b = bench();
    b.shelf.install_opti(&b.game, &opti(&b), "1.0", "winmm.dll", &values(&[])).unwrap();
    let set = |k: &str, v: &str| b.shelf.set_config(&b.game, Mod::Optiscaler, &values(&[(k, v)]));
    set("Upscalers|Dx12Upscaler", "dlss").unwrap();
    assert!(fs::read_to_string(b.game.join("OptiScaler.ini")).unwrap().contains("Dx12Upscaler=dlss\r\nDx11Upscaler=auto"));
    assert_eq!(set("Upscalers|Nada", "1"), Err("ms_value"));
    assert_eq!(b.shelf.set_config(&b.game, Mod::Renodx, &values(&[])), Err("mod_missing"));
}

#[test]
fn paths_never_leave_the_folder() {
    assert_eq!(inner("a/b.dll"), Some(PathBuf::from("a\\b.dll")));
    for bad in ["../x", "a/../../x", "/x", "C:\\x", "", "\\\\srv\\x"] {
        assert_eq!(inner(bad), None, "{bad}");
    }
}

#[test]
fn the_folder_tells_anticheat_and_upscalers() {
    let b = bench();
    put(&b.game.join("Engine/Plugins/nvngx_dlss.dll"), "");
    assert_eq!(look(&b.game, &[b.game.join("libxess.dll")]).tech, ["dlss"]);
    assert_eq!(look(&b.game, &[]).anticheat, None);
    fs::create_dir_all(b.game.join("EasyAntiCheat")).unwrap();
    assert_eq!(look(&b.game, &[]).anticheat, Some("Easy Anti-Cheat"));
}

/// Con los archivos de verdad, en una carpeta temporal: `MODS_DIR=… cargo test live_mods -- --ignored --nocapture`
#[test]
#[ignore]
fn live_mods() {
    let from = PathBuf::from(std::env::var("MODS_DIR").unwrap());
    let file = |start: &str| fs::read_dir(&from).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with(start)).unwrap();
    let b = bench();
    let before = snapshot(&b.game);
    let start = std::time::Instant::now();
    b.shelf.install_opti(&b.game, &file("Optiscaler"), "0.9.5", "dxgi.dll", &values(&[("upscaler", "dlss"), ("frames", "dlssg_fsr"), ("counter", "graph")])).unwrap();
    println!("OptiScaler en {:?}", start.elapsed());
    let text = fs::read_to_string(b.game.join("OptiScaler.ini")).unwrap();
    // Todas las claves que usa la app existen en el archivo de verdad.
    for (_, kind) in OPTI {
        match kind {
            Kind::Number { section, key, .. } => assert!(ini_line(&text, section, key).is_some(), "{key}"),
            Kind::Choice(all) => all.iter().flat_map(|(_, k)| k.iter()).for_each(|(s, k, _)| assert!(ini_line(&text, s, k).is_some(), "{s} {k}")),
        }
    }
    let s = Settings { what: Mod::Renodx, nits: "Tpgu".into() };
    b.shelf.install_reno(&spot_of(&b), &file("ReShade"), (&file("renodx"), "renodx-silenthill2remake.addon64"), "1", &s, ("dxgi.dll", &values(&[("peak", "1000")]))).unwrap();
    assert_eq!(is_wide(&b.game.join("ReShade64.dll")), Some(true));
    assert!(is_from(&b.game.join("ReShade64.dll"), "ReShade") && is_from(&b.game.join("dxgi.dll"), "OptiScaler"));
    for c in b.shelf.cards(&spot_of(&b), spot_of(&b).addon().as_ref()).unwrap() {
        println!("{:?} {} {} {:?}", c.id, c.state, c.version, c.fields.iter().map(|f| (f.key, &f.value)).collect::<Vec<_>>());
    }
    println!("{:?}", snapshot(&b.game).iter().map(|(n, b)| (n.clone(), b.len())).collect::<Vec<_>>());
    b.shelf.remove(&b.game, Mod::Optiscaler).unwrap();
    b.shelf.remove(&b.game, Mod::Renodx).unwrap();
    assert_eq!(snapshot(&b.game), before);
    println!("{:?}", screen());
}

/// Solo lee la información de las tres páginas.
#[test]
#[ignore]
fn live_sources() {
    for (m, a) in [(Mod::Optiscaler, None), (Mod::Enabler, None), (Mod::Renodx, Some("renodx-silenthill2remake.addon64"))] {
        let l = versions_of(m, a).unwrap();
        println!("{m:?}");
        l.iter().for_each(|v| println!("  {} {} {} {} {}", v.id, v.name, v.date, v.daily, v.source.url));
        assert!(!l.is_empty());
    }
}

#[test]
#[ignore = "lee los juegos de este PC"]
fn live_managers() {
    tauri::async_runtime::block_on(crate::library::games_installed()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let shelf = Shelf::at(tmp.path().into());
    for (id, name, exe) in crate::library::listed() {
        if !["persona", "sonic"].iter().any(|w| name.to_lowercase().contains(w)) {
            continue;
        }
        let t = std::time::Instant::now();
        match spot(&id, &exe) {
            Ok(s) => println!("{name} | {exe} | {:?} | {:?} | {:?} | {:?}", s.dir, crate::kit::shown(&shelf, &s, &Default::default()), crate::loaders::state(&s), t.elapsed()),
            Err(e) => println!("{name} | {exe} | ERROR {e}"),
        }
    }
}
