//! ¿Es el mismo juego? Las sagas repiten casi todo el nombre, así que parecerse no basta:
//! «Resident Evil 0» no es «Resident Evil 4». Si no está claro, decide el usuario.

/// Palabras que cambian entre tiendas sin ser otro juego.
const EXTRA: &[&str] = &[
    "the", "a", "an", "and", "of", "edition", "complete", "goty", "deluxe", "ultimate", "definitive", "special", "enhanced", "gold", "windows", "pc", "demo", "master", "collection", "version", "hd", "free", "trial", "online",
    "legacy", "directors", "cut", "biohazard", "legendary", "game",
];
/// Una tienda puede callar que vende la versión nueva.
const REMADE: &[&str] = &["remaster", "remastered", "remake"];
const CONSOLES: &[&str] = &["switch", "ps1", "ps2", "ps3", "ps4", "psp", "vita", "wii", "3ds", "ds", "gamecube", "xbox", "playstation"];
const ROMAN: &[(&str, &str)] = &[
    ("ii", "2"), ("iii", "3"), ("iv", "4"), ("v", "5"), ("vi", "6"), ("vii", "7"), ("viii", "8"), ("ix", "9"), ("xi", "11"), ("xii", "12"), ("xiii", "13"), ("xiv", "14"), ("xv", "15"), ("xvi", "16"),
];

fn clean(name: &str) -> String {
    name.chars().filter(|c| !"™®©\"*?\\".contains(*c)).map(|c| if "’‘`".contains(c) { '\'' } else { c }).collect::<String>().trim().to_string()
}

fn words(name: &str) -> Vec<String> {
    let low = clean(name).to_lowercase().replace('\'', "");
    let all = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    all.map(|w| ROMAN.iter().find(|r| r.0 == w).map_or(w, |r| r.1).to_string()).collect()
}

/// (nombre, lo que iba entre paréntesis).
fn split(name: &str) -> (String, Vec<String>) {
    let (mut out, mut inside, mut deep) = (String::new(), String::new(), false);
    for c in name.chars() {
        match c {
            '(' => deep = true,
            ')' => {
                deep = false;
                inside.push(' ');
            }
            _ if deep => inside.push(c),
            _ => out.push(c),
        }
    }
    (out, words(&inside))
}

fn core(all: &[String], skip: &[&[&str]]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in all {
        if !skip.iter().any(|s| s.contains(&w.as_str())) && !out.contains(w) {
            out.push(w.clone());
        }
    }
    if out.is_empty() { all.to_vec() } else { out }
}

fn numbers(w: &[String]) -> Vec<&String> {
    w.iter().filter(|w| w.bytes().all(|b| b.is_ascii_digit())).collect()
}

/// Cuánto se parece: 0 es igual. `None`, es otro juego o no está claro.
pub fn rank(mine: &str, other: &str) -> Option<u8> {
    let ((m, m_in), (o, o_in)) = (split(mine), split(other));
    let year = |w: &[String]| w.iter().find(|w| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit())).cloned();
    if let (Some(a), Some(b)) = (year(&m_in), year(&o_in)) {
        if a != b {
            return None;
        }
    }
    let console = o_in.iter().any(|w| CONSOLES.contains(&w.as_str())) as u8;
    let (mw, ow) = (words(&m), words(&o));
    if mw.is_empty() || ow.is_empty() {
        return None;
    }
    let base = if mw.concat() == ow.concat() {
        0
    } else {
        let (mc, oc) = (core(&mw, &[EXTRA]), core(&ow, &[EXTRA]));
        // «Saga 4: subtítulo» vale por «Saga 4» y por el subtítulo.
        let (before, after) = m.split_once(':').map(|x| (core(&words(x.0), &[EXTRA]), words(x.1))).unwrap_or_default();
        if mc == oc {
            2
        } else if mc == core(&ow, &[EXTRA, REMADE]) {
            4
        } else if ow == after || (before == oc && !numbers(&oc).is_empty()) {
            6
        } else {
            return None;
        }
    };
    Some(base + console)
}

fn w_len(m: &[String]) -> usize {
    m.first().map_or(0, |w| w.chars().count())
}

/// De la misma saga: sirve para proponerlo, no para elegirlo.
pub fn related(mine: &str, other: &str) -> bool {
    let (m, o) = (core(&words(&split(mine).0), &[EXTRA]), core(&words(&split(other).0), &[EXTRA]));
    m.first().is_some_and(|w| w.len() > 2 && o.contains(w)) && (m.len() < 3 || w_len(&m) > 6 || m.iter().filter(|w| o.contains(w)).count() > 1)
}

/// Cómo buscarlo: el nombre tal cual y, si no sale, formas más cortas.
pub fn spellings(name: &str) -> Vec<String> {
    let full = clean(name);
    let bare = clean(&split(&full).0);
    let mut out = vec![full, bare.clone()];
    let until = |stop: &[&str]| bare.split_whitespace().take_while(|w| !stop.contains(&w.to_lowercase().trim_matches(':'))).collect::<Vec<_>>().join(" ").trim_end_matches([':', '-', ' ']).to_string();
    out.push(until(&["version", "demo", "free"]));
    out.push(until(&["version", "demo", "free", "online", "remastered", "definitive", "complete", "goty", "edition", "deluxe", "enhanced", "ultimate", "legendary", "director's", "-"]));
    for cut in [" - ", " – ", ":"] {
        if let Some((a, _)) = bare.split_once(cut) {
            out.push(a.trim().to_string());
        }
    }
    // «Resident Evil 7 Biohazard» → «Resident Evil 7».
    let all: Vec<&str> = bare.split_whitespace().collect();
    if let Some(i) = all.iter().position(|w| w.trim_matches(':').bytes().all(|b| b.is_ascii_digit())).filter(|i| *i > 0) {
        out.push(all[..=i].join(" ").trim_end_matches(':').to_string());
    }
    // «ProjectZomboid» → «Project Zomboid».
    if !bare.contains(' ') {
        let mut s = String::new();
        let mut small = false;
        for c in bare.chars() {
            if small && c.is_uppercase() {
                s.push(' ');
            }
            small = c.is_lowercase();
            s.push(c);
        }
        out.push(s);
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|s| s.chars().count() >= 2 && seen.insert(s.to_lowercase()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Casos vistos con juegos de verdad en Nexus Mods y GameBanana.
    #[test]
    fn another_game_of_the_saga_is_not_the_same_game() {
        for (a, b) in [
            ("Resident Evil 0", "Resident Evil 4 (2023)"),
            ("METAL GEAR SOLID: Peace Walker - Master Collection Version", "Metal Gear Solid V: The Phantom Pain"),
            ("METAL GEAR SOLID - Master Collection Version", "Metal Gear Solid Delta: Snake Eater"),
            ("METAL GEAR SOLID - Master Collection Version", "Metal Gear Solid 2: Sons of Liberty - Master Collection"),
            ("METAL GEAR SOLID: MASTER COLLECTION Vol.1 BONUS CONTENT", "Metal Gear Solid"),
            ("Castlevania: Belmont's Curse", "Castlevania Judgement"),
            ("Age of Mythology: Retold", "Age of Mythology: The Titans"),
            ("Five Nights at Freddy's: Into the Pit", "Five Nights at Freddy's"),
            ("Gal Guardians: Servants of the Dark", "Marvel's Guardians of the Galaxy"),
            ("LIV", "Paralives"),
            ("Special K", "Skyrim Special Edition"),
            ("silence", "Eternal Silence"),
            ("Momodora: Reverie Under the Moonlight", "Momodora III"),
            ("Mega Man X Legacy Collection", "Mega Man X Legacy Collection 2"),
            ("FINAL FANTASY XV", "Final Fantasy XVI"),
            ("FINAL FANTASY VII (2013)", "Final Fantasy VII Rebirth"),
            ("Resident Evil 4 (2005)", "Resident Evil 4 (2023)"),
            ("FINAL FANTASY VII EVER CRISIS", "Final Fantasy VII"),
            ("Like a Dragon: Ishin!", "Yakuza: Like a Dragon"),
            ("Shadow Man Remastered", "Shadow Man"),
            ("Dead Rising 2", "Dead Rising 2: Off the Record"),
            ("Alan Wake", "Alan Wake 2"),
        ] {
            assert_eq!(rank(a, b), None, "{a} / {b}");
        }
    }

    #[test]
    fn the_same_game_with_another_spelling() {
        for (a, b) in [
            ("SILENT HILL 2", "Silent Hill 2 (2024)"),
            ("Fallout: New Vegas", "Fallout New Vegas"),
            ("ProjectZomboid", "Project Zomboid"),
            ("FINAL FANTASY XV", "Final Fantasy XV: Windows Edition"),
            ("Grand Theft Auto IV: The Complete Edition", "Grand Theft Auto IV"),
            ("The Elder Scrolls V: Skyrim Special Edition", "Skyrim Special Edition"),
            ("The Elder Scrolls V: Skyrim Special Edition", "The Elder Scrolls V: Skyrim"),
            ("Resident Evil 0", "Resident Evil 0 biohazard 0 HD REMASTER"),
            ("Resident Evil 7 Biohazard", "Resident Evil 7"),
            ("METAL GEAR SOLID - Master Collection Version", "Metal Gear Solid"),
            ("DEATH STRANDING DIRECTOR'S CUT", "Death Stranding"),
            ("Resident Evil 4 (2005)", "Resident Evil 4"),
            ("Travis Strikes Again: No More Heroes Complete Edition", "Travis Strikes Again: No More Heroes"),
            ("Marvel’s Spider-Man™ Remastered", "Marvel's Spider-Man Remastered"),
        ] {
            assert!(rank(a, b).is_some(), "{a} / {b}");
        }
        assert!(rank("Undertale", "UNDERTALE") < rank("Undertale", "UNDERTALE (Switch)"));
        assert!(rank("Alan Wake", "Alan Wake") < rank("Alan Wake", "Alan Wake Remastered"));
        assert!(related("Castlevania: Belmont's Curse", "Castlevania Judgement") && !related("LIV", "Milki Delivery") && !related("Gal Guardians: Servants of the Dark", "Marvel's Guardians of the Galaxy"));
    }

    #[test]
    fn shorter_names_to_search() {
        assert_eq!(spellings("Marvel’s Spider-Man™ Remastered"), ["Marvel's Spider-Man Remastered", "Marvel's Spider-Man"]);
        assert!(spellings("Resident Evil 7 Biohazard").contains(&"Resident Evil 7".to_string()));
        assert!(spellings("ProjectZomboid").contains(&"Project Zomboid".to_string()));
        assert!(spellings("METAL GEAR SOLID: Peace Walker - Master Collection Version").contains(&"METAL GEAR SOLID: Peace Walker - Master Collection".to_string()));
        assert_eq!(spellings("NieR:Automata™")[1], "NieR");
        assert!(spellings("***").is_empty());
    }
}
