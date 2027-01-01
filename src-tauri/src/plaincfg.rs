//! Archivos de ajustes sencillos, con una opción por línea: `.ini`, `.cfg`, XML y JSON.
//! Solo se entienden de verdad unas pocas opciones (`vsync`, `blur`…); las demás de gráficos se
//! enseñan con el nombre que les da el juego (`raw:Nombre`) y se cambian por otra del mismo tipo.

use std::ops::Range;

/// Delante del nombre de una opción que la app no sabe explicar.
pub const RAW: &str = "raw:";
const MAX_FIELDS: usize = 60;
const MAX_WORD: usize = 32;

const SWITCHES: [(&str, &[&str]); 4] = [
    ("vsync", &["vsync", "bvsync", "vsyncenabled", "vsyncenable", "enablevsync", "bvsyncenabled", "usevsync", "busevsync", "verticalsync", "waitvsync", "vsyncon"]),
    ("blur", &["motionblur", "bmotionblur", "motionblurenabled", "motionblurenable", "enablemotionblur", "busemotionblur", "postprocessmotionblur"]),
    ("bloom", &["bloom", "bbloom", "bloomenabled", "bloomenable", "enablebloom", "busebloom", "postprocessbloom"]),
    ("dof", &["depthoffield", "bdepthoffield", "depthoffieldenabled", "depthoffieldenable", "enabledepthoffield", "dofenabled", "enabledof"]),
];
const LIMITS: [&str; 10] = ["maxfps", "fpsmax", "fpslimit", "limitfps", "maxframerate", "frameratelimit", "maxfpslimit", "framelimit", "fpscap", "targetfps"];
const GRAPHICS: [&str; 34] = [
    "shadow", "texture", "quality", "antialias", "fxaa", "msaa", "smaa", "aniso", "bloom", "blur", "reflection", "ssao", "ambientocclusion", "fps", "framerate", "vsync", "lod", "distance", "effect",
    "particle", "grass", "detail", "depthoffield", "shader", "lighting", "volumetric", "mesh", "foliage", "raytrac", "dlss", "fsr", "resolutionscal", "upscal", "framelimit",
];
const NOT_GRAPHICS: [&str; 18] =
    ["audio", "sound", "voice", "music", "path", "name", "file", "window", "language", "bind", "token", "password", "secret", "user", "server", "benchmark", "mouse", "camera"];

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// `vsync`, `limit`… o `raw:Nombre`.
    pub key: String,
    pub value: String,
    pub switch: bool,
    at: Range<usize>,
}

fn low(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
}

fn attribute(line: &str, name: &str) -> Option<Range<usize>> {
    let mark = format!(" {name}=\"");
    let start = line.find(&mark)? + mark.len();
    Some(start..start + line[start..].find('"')?)
}

/// Nombre y sitio del valor de una línea.
fn pair(line: &str) -> Option<(&str, Range<usize>)> {
    let body = line.trim_start();
    let skip = line.len() - body.len();
    if body.starts_with([';', '#', '[']) || body.starts_with("//") || body.starts_with("<!") {
        return None;
    }
    if let Some(tag) = body.strip_prefix('<') {
        let value = attribute(line, "value")?;
        // Con más de un valor en la línea no se sabe cuál es cuál.
        if line[value.end..].contains(" value=\"") {
            return None;
        }
        return Some((attribute(line, "name").map_or_else(|| tag.split([' ', '>', '/']).next().unwrap_or(""), |r| &line[r]), value));
    }
    let word = |c: char| c.is_ascii_alphanumeric() || "_.-/".contains(c);
    let (name, rest) = if let Some(q) = body.strip_prefix('"') {
        let end = q.find('"')?;
        (&q[..end], skip + end + 2)
    } else if let Some(eq) = body.find('=') {
        (body[..eq].split_whitespace().last()?, skip + eq)
    } else {
        let set = ["seta ", "set "].iter().find(|s| body.starts_with(**s)).map_or(0, |s| s.len());
        let end = body[set..].find(|c| !word(c))?;
        (&body[set..set + end], skip + set + end)
    };
    let after = &line[rest..];
    let spaced = after.starts_with([' ', '\t']);
    let value = after.trim_start_matches([' ', '\t']);
    let value = match value.strip_prefix([':', '=']) {
        Some(v) => v.trim_start_matches([' ', '\t']),
        None if spaced => value,
        None => return None,
    };
    let start = line.len() - value.len();
    if let Some(q) = value.strip_prefix('"') {
        return Some((name, start + 1..start + 1 + q.find('"')?));
    }
    // Un comentario detrás no es parte del valor.
    let end = [" ;", "\t;", " #", "\t#", " //", "\t//"].iter().filter_map(|m| value.find(m)).min().unwrap_or(value.len());
    Some((name, start..start + value[..end].trim_end_matches([' ', '\t', '\r', '\n', ',', ';']).len()))
}

fn on(v: &str, digits: bool) -> Option<bool> {
    match v.to_lowercase().as_str() {
        "true" | "on" => Some(true),
        "false" | "off" => Some(false),
        "1" if digits => Some(true),
        "0" if digits => Some(false),
        _ => None,
    }
}

fn is_number(v: &str) -> bool {
    let body = v.strip_prefix('-').unwrap_or(v);
    !body.is_empty() && v.len() <= 12 && body.chars().all(|c| c.is_ascii_digit() || c == '.') && v.parse::<f64>().is_ok() && !body.ends_with('.')
}

/// ¿Se puede poner `new` donde ponía `old`? Un número por otro igual de entero, una palabra por otra.
pub fn same_kind(old: &str, new: &str) -> bool {
    let word = |v: &str| !v.is_empty() && v.len() <= MAX_WORD && v.trim() == v && v.chars().all(|c| c.is_ascii_alphanumeric() || "_ .-".contains(c));
    if is_number(old) {
        return is_number(new) && (old.contains('.') || !new.contains('.'));
    }
    word(old) && word(new) && !is_number(new)
}

pub fn entries(text: &str) -> Vec<Entry> {
    let mut found: Vec<(String, Entry)> = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let Some((name, place)) = pair(line) else { continue };
        let value = line[place.clone()].to_string();
        let plain = low(name);
        let known = |list: &[&str]| list.contains(&plain.as_str());
        let limit = || known(&LIMITS) && value.parse::<u32>().is_ok_and(|n| (24..=1000).contains(&n));
        let graphics = || name.len() <= 48 && GRAPHICS.iter().any(|g| plain.contains(g)) && !NOT_GRAPHICS.iter().any(|g| plain.contains(g)) && same_kind(&value, &value);
        let (key, switch) = match SWITCHES.iter().find(|(_, names)| known(names)).filter(|_| on(&value, true).is_some()) {
            Some((k, _)) => (k.to_string(), true),
            None if limit() => ("limit".into(), false),
            None if graphics() => (format!("{RAW}{name}"), on(&value, false).is_some()),
            None => continue,
        };
        found.push((name.to_lowercase(), Entry { key, value, switch, at: start + place.start..start + place.end }));
    }
    // Repetida en varias secciones no se sabe cuál usa el juego.
    let names: Vec<String> = found.iter().map(|(n, _)| n.clone()).collect();
    let mut out: Vec<Entry> = Vec::new();
    for (name, mut e) in found {
        if names.iter().filter(|n| **n == name).count() > 1 {
            continue;
        }
        if out.iter().any(|o| o.key == e.key) {
            e.key = format!("{RAW}{name}");
        }
        out.push(e);
    }
    out.truncate(MAX_FIELDS);
    out
}

pub fn is_on(e: &Entry) -> bool {
    on(&e.value, true) == Some(true)
}

/// Escribe el valor con las mismas palabras que ya usa esa línea.
pub fn put(text: &mut String, key: &str, v: &str) -> Option<()> {
    let e = entries(text).into_iter().find(|e| e.key == key)?;
    let new = if e.switch {
        let (yes, no) = match e.value.to_lowercase().as_str() {
            "true" | "false" => ("true", "false"),
            "on" | "off" => ("on", "off"),
            _ => ("1", "0"),
        };
        let w = if v == "on" { yes } else { no };
        let mut letters = e.value.chars();
        match (letters.next().is_some_and(char::is_uppercase), letters.next().is_some_and(char::is_uppercase)) {
            (true, true) => w.to_uppercase(),
            (true, false) => w[..1].to_uppercase() + &w[1..],
            _ => w.to_string(),
        }
    } else {
        v.to_string()
    };
    text.replace_range(e.at, &new);
    Some(())
}

/// Cuánto parece ser el archivo de ajustes de gráficos del juego. `None`: no tiene nada que tocar.
pub fn score(file: &str, text: &str) -> Option<i32> {
    let all = entries(text);
    if all.is_empty() {
        return None;
    }
    let raw = all.iter().filter(|e| e.key.starts_with(RAW)).count() as i32;
    let has = |words: &[&str]| words.iter().any(|w| file.to_lowercase().contains(w));
    let good = if has(&["setting", "config", "option", "graphic", "video", "prefs", "display"]) { 15 } else { 0 };
    let bad = if has(&["editor", "default", "input", "server", "lightmass", "console", "log", "bot", "test", ".vr."]) { 60 } else { 0 };
    Some((all.len() as i32 - raw) * 10 + raw.min(20) + good - bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<(String, String)> {
        entries(text).into_iter().map(|e| (e.key, e.value)).collect()
    }
    fn p(k: &str, v: &str) -> (String, String) {
        (k.into(), v.into())
    }

    #[test]
    fn reads_one_option_per_line_in_several_formats() {
        assert_eq!(all("[Video]\r\nVSync = true\r\nSHADOW_QUALITY = SHADOW_HIGH ; nota\r\n; Bloom=1\r\nVolume=3\r\n"), [p("vsync", "true"), p("raw:SHADOW_QUALITY", "SHADOW_HIGH")]);
        assert_eq!(all("vsync 1\nshadowQuality 2\nresolution 1920 1080 60\n"), [p("vsync", "1"), p("raw:shadowQuality", "2")]);
        assert_eq!(all("\"wait_vsync\" \"0\"\n\"limit_fps\" \"60\"\nseta r_shadowquality \"2\"\n"), [p("vsync", "0"), p("limit", "60"), p("raw:r_shadowquality", "2")]);
        assert_eq!(all("  <Vsync value=\"0\" />\n<Property name=\"ShadowDetail\" value=\"High\" />\n"), [p("vsync", "0"), p("raw:ShadowDetail", "High")]);
        assert_eq!(all("{\n  \"VSync\": 0,\n  \"DisplayQuality\": 2\n}"), [p("vsync", "0"), p("raw:DisplayQuality", "2")]);
        assert_eq!(all("VIDEO      VSYNC=OFF\nFps\t2\nSSAO\t1"), [p("vsync", "OFF"), p("raw:Fps", "2"), p("raw:SSAO", "1")]);
    }

    #[test]
    fn what_it_does_not_understand_is_left_alone() {
        // Al revés, con otro significado, o con más de dos valores.
        assert_eq!(all("no_vsync 0\nVSync=2\nFrameRateLimit=2\n"), [p("raw:no_vsync", "0"), p("raw:VSync", "2"), p("raw:FrameRateLimit", "2")]);
        // Repetidas, sonido, rutas y claves.
        assert_eq!(all("Bloom=1\n[b]\nBloom=0\nAudioQuality=2\nTexturePath=abc\nShadowColor=(R=0,G=1)\nserver_token_quality=abc\n"), []);
    }

    #[test]
    fn keeps_the_rest_of_the_file_and_its_style() {
        let old = "[a]\r\nVSYNC=ON\r\nMotionBlur=False ; gusto\r\nMaxFPS=240\r\nShadowQuality=3\r\n";
        let mut t = old.to_string();
        for (k, v) in [("vsync", "off"), ("blur", "on"), ("limit", "60"), ("raw:ShadowQuality", "1")] {
            put(&mut t, k, v).unwrap();
        }
        assert_eq!(t, "[a]\r\nVSYNC=OFF\r\nMotionBlur=True ; gusto\r\nMaxFPS=60\r\nShadowQuality=1\r\n");
    }

    #[test]
    fn a_value_is_only_swapped_for_one_of_its_kind() {
        assert!(same_kind("2", "3") && same_kind("1.5", "2") && same_kind("HIGH", "VERY_LOW"));
        assert!(!same_kind("2", "alto") && !same_kind("2", "1.5") && !same_kind("HIGH", "3") && !same_kind("HIGH", "a\nb") && !same_kind("HIGH", "x\"y") && !same_kind("2", ""));
    }

    #[test]
    fn prefers_the_settings_file() {
        let t = "VSync=1\nShadowQuality=2\n";
        assert!(score("graphics.ini", t) > score("KidEditor.ini", t) && score("a.ini", "Volume=1").is_none());
    }
}
