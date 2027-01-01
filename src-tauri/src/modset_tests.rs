use super::*;

const SAMPLE: &[u8] = include_bytes!("../tests/mod-de-ejemplo/Ejemplo.dll");

struct Bench {
    tmp: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let b = Self { tmp: tempfile::tempdir().unwrap() };
        std::fs::create_dir_all(b.at("mod/x64")).unwrap();
        std::fs::write(b.at("mod/x64/Ejemplo.dll"), SAMPLE).unwrap();
        b
    }
    fn at(&self, p: &str) -> PathBuf {
        self.tmp.path().join(p)
    }
    fn offers(&self) -> (Vec<Page>, PathBuf) {
        offers(&self.at("mod"), &json!({ "ModDll": "Ejemplo.dll", "ModR2RManagedDll64": "x64/Ejemplo.dll" }), &self.at("usuario"))
    }
    fn set(&self, file: &str, l: &[(&str, &str)]) -> Res<()> {
        set(self.offers(), file, &l.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), &self.at("copia/Config.json"))
    }
    fn save(&self, text: &str) {
        std::fs::create_dir_all(self.at("usuario")).unwrap();
        std::fs::write(self.at("usuario/Config.json"), text).unwrap();
    }
    fn saved(&self) -> Value {
        read(&self.at("usuario/Config.json")).unwrap()
    }
}

fn one<'a>(all: &'a [Page], key: &str) -> &'a Item {
    all[0].items.iter().find(|i| i.key == key).unwrap()
}

#[test]
fn reads_what_the_mod_offers_without_running_it() {
    let all = pages(Bench::new().offers());
    assert_eq!(all.iter().map(|p| (p.file.as_str(), p.title.as_str())).collect::<Vec<_>>(), [("Config.json", "General"), ("Segundo.json", "Otra página")]);
    let keys: Vec<_> = all[0].items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["First", "Music", "Level", "Marked", "Red", "Big", "Scale", "Exact", "Text", "Empty", "otro_nombre", "Group.IntroSkip"]);
    let music = one(&all, "Music");
    assert_eq!((music.group.as_str(), music.name.as_str(), music.help.as_str()), ("Música", "Más música", "Añade temas.\nVarios."));
    assert_eq!(one(&all, "First").name, "El primero");
    assert_eq!(one(&all, "Level").options[0], Choice { value: "None".into(), name: "Nada de nada".into() });
    assert_eq!((one(&all, "Red").min, one(&all, "Red").max), (Some(0.0), Some(255.0)));
    assert_eq!((one(&all, "Scale").min, one(&all, "Scale").max), (Some(0.5), Some(2.0)));
}

/// Manda lo que pone el programa; la nota del autor, solo si el programa lo calcula.
#[test]
fn knows_how_the_mod_comes() {
    let all = pages(Bench::new().offers());
    for (key, value) in [("Music", "true"), ("Level", "High"), ("Marked", "Low"), ("Red", "200"), ("Big", "70000"), ("Scale", "1.25"), ("Exact", "0.1"), ("Text", "ñandú"), ("Empty", ""), ("otro_nombre", "0"), ("First", "7"), ("Group.IntroSkip", "false")] {
        let i = one(&all, key);
        assert_eq!((i.normal.as_deref(), i.value.as_str()), (Some(value), value), "{key}");
    }
    assert_eq!(all[1].items[0].normal.as_deref(), Some("5"));
}

#[test]
fn shows_what_is_saved() {
    let b = Bench::new();
    b.save("\u{feff}{\"Music\":false,\"Level\":\"Low\",\"Marked\":9,\"Group\":{\"IntroSkip\":true},\"Red\":\"raro\"}");
    let all = pages(b.offers());
    for (key, value) in [("Music", "false"), ("Level", "Low"), ("Marked", "High"), ("Group.IntroSkip", "true"), ("Red", "raro"), ("Big", "70000")] {
        assert_eq!(one(&all, key).value, value, "{key}");
    }
}

#[test]
fn changes_only_what_was_asked_and_keeps_a_copy() {
    let b = Bench::new();
    let before = r#"{"Music":true,"Marked":4,"Futuro":{"a":[1]},"Group":{"Otro":1}}"#;
    b.save(before);
    b.set("Config.json", &[("Music", "false"), ("Level", "None"), ("Marked", "High"), ("Scale", "0.75"), ("Group.IntroSkip", "true")]).unwrap();
    assert_eq!(b.saved(), json!({ "Music": false, "Level": "None", "Marked": 9, "Scale": 0.75, "Futuro": { "a": [1] }, "Group": { "Otro": 1, "IntroSkip": true } }));
    b.set("Config.json", &[("Music", "true")]).unwrap();
    assert_eq!(std::fs::read_to_string(b.at("copia/Config.json")).unwrap(), before);
}

/// Sin archivo todavía: solo se escribe lo cambiado, y el mod pone lo demás.
#[test]
fn starts_the_file_when_there_is_none() {
    let b = Bench::new();
    b.set("Config.json", &[("Red", "9")]).unwrap();
    assert_eq!(b.saved(), json!({ "Red": 9 }));
}

#[test]
fn refuses_what_does_not_fit() {
    let b = Bench::new();
    for (k, v) in [("Red", "256"), ("Red", "1.5"), ("Scale", "3"), ("Scale", "NaN"), ("Level", "Otra"), ("Music", "1"), ("Hidden", "2"), ("NoEsta", "1")] {
        assert_eq!(b.set("Config.json", &[(k, v)]), Err("ms_value"), "{k}={v}");
    }
    assert_eq!(b.set("../Config.json", &[]), Err("mod_missing"));
    assert!(!b.at("usuario").exists());
    b.save("{roto");
    assert!(pages(b.offers())[0].unreadable);
    assert_eq!(b.set("Config.json", &[("Red", "9")]), Err("ms_unreadable"));
    assert_eq!(std::fs::read_to_string(b.at("usuario/Config.json")).unwrap(), "{roto");
}

/// Un archivo cortado o con basura no puede tumbar la app.
#[test]
fn survives_damaged_programs() {
    for n in (0..SAMPLE.len()).step_by(37) {
        assert!(Assembly::new(SAMPLE[..n].to_vec()).is_none_or(|a| from_program(&a).len() < 9));
        let mut b = SAMPLE.to_vec();
        b[n] ^= 0xff;
        b[(n * 7) % SAMPLE.len()] = 0xff;
        let _ = Assembly::new(b).map(|a| (from_program(&a), a.implements("x")));
    }
}

#[test]
fn reads_the_sheet_of_native_mods() {
    let b = Bench::new();
    std::fs::write(b.at("mod/ConfigSchema.json"), r#"{"Configurations":[{"FileName":"Config.json","Enums":[{"Name":"E","Members":[{"Name":"A","DisplayName":"Uno"},{"Name":"B"}]}],"Properties":[
        {"Name":"Mode","Type":"E","DefaultValue":"B"},{"Name":"Inline","Values":["X","Y"]},{"Name":"On","Type":"bool","DisplayName":"Encendido","DefaultValue":true},{"Name":"Vol","Type":"float","Slider":{"Maximum":2}}]},
        {"FileName":"../fuera.json","Properties":[{"Name":"On","Type":"bool"}]}]}"#).unwrap();
    let all = pages(b.offers());
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].items.iter().map(|i| (i.key.as_str(), i.kind, i.value.as_str())).collect::<Vec<_>>(), [("Mode", "choice", "B"), ("Inline", "choice", "X"), ("On", "bool", "true"), ("Vol", "float", "0")]);
    assert_eq!((one(&all, "Vol").min, one(&all, "Vol").max), (Some(0.0), Some(2.0)));
    b.set("Config.json", &[("Mode", "A")]).unwrap();
    assert_eq!(b.saved(), json!({ "Mode": "A" }));
}

/// Cambia una copia de los ajustes reales de un mod y mira que lo demás siga igual.
#[test]
#[ignore]
fn live_copy() {
    let root = PathBuf::from(std::env::var("STT_RELOADED").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    for (id, key, value) in [("p5r.enhance.cbt", "_030_enableCustomColors", "true"), ("p5rpc.modloader", "P5RConfig.IntroSkip", "false")] {
        let (from, user) = (root.join("Mods").join(id), tmp.path().join(id));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::copy(root.join("User/Mods").join(id).join("Config.json"), user.join("Config.json")).unwrap();
        let sheet = read(&from.join("ModConfig.json")).unwrap();
        let before = pages(offers(&from, &sheet, &user));
        set(offers(&from, &sheet, &user), "Config.json", &BTreeMap::from([(key.to_string(), value.to_string())]), &tmp.path().join("copia")).unwrap();
        let after = pages(offers(&from, &sheet, &user));
        let changed: Vec<_> = before[0].items.iter().zip(&after[0].items).filter(|(a, b)| a != b).map(|(a, b)| format!("{}: {} -> {}", a.key, a.value, b.value)).collect();
        println!("{id}: {} ajustes, cambió {changed:?}", before[0].items.len());
        assert_eq!(changed.len(), 1);
    }
}

/// Lee los ajustes de los mods reales. No cambia nada.
#[test]
#[ignore]
fn live_pages() {
    let root = PathBuf::from(std::env::var("STT_RELOADED").unwrap());
    for e in std::fs::read_dir(root.join("Mods")).unwrap().flatten() {
        let Some(sheet) = read(&e.path().join("ModConfig.json")) else { continue };
        let t = std::time::Instant::now();
        let all = pages(offers(&e.path(), &sheet, &root.join("User/Mods").join(e.file_name())));
        println!("== {} {:?}", sheet["ModId"], t.elapsed());
        if std::env::var("STT_TEXTS").is_ok() {
            println!("@{}", serde_json::to_string(&all).unwrap());
        }
        for p in all {
            println!("  [{} | {}] ilegible={}", p.file, p.title, p.unreadable);
            p.items.iter().for_each(|i| println!("    {} | {} | {} | {} = {:?} (de fábrica {:?}) {:?} {:?}-{:?} | {}", i.group, i.key, i.name, i.kind, i.value, i.normal, i.options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), i.min, i.max, i.help));
        }
    }
}
