//! Archivos de ajustes sencillos, con una opción por línea: `.ini`, `.cfg`, XML y JSON.
//! Solo se entienden de verdad unas pocas opciones (`vsync`, `blur`…); las demás llevan el nombre que
//! les da el juego (`raw:Nombre`), que la pantalla traduce, y se cambian por otra del mismo tipo.
//! Lo que no es un ajuste (versiones, identificadores, teclas, claves…) no se enseña.

use std::ops::Range;

/// Delante del nombre de una opción que la app no sabe explicar.
pub const RAW: &str = "raw:";
/// Entre la sección y el nombre, cuando el nombre se repite en varias.
const IN: &str = " › ";
const MAX_FIELDS: usize = 1000;
const MAX_NUMBER: usize = 24;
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
const NOT_GRAPHICS: [&str; 7] = ["audio", "sound", "voice", "music", "language", "mouse", "camera"];
/// Palabras de cosas que no son un ajuste, o que son privadas.
const JUNK: [&str; 53] = [
    "version", "hash", "guid", "uuid", "serial", "vendor", "revision", "description", "driver", "crash", "sentinel", "token", "password", "passwd", "secret", "auth", "session", "cookie", "login", "account",
    "email", "username", "user", "name", "path", "file", "filename", "folder", "directory", "url", "host", "server", "port", "ip", "address", "key", "keys", "bind", "binding", "class", "package", "packages", "adapter",
    "luid", "crc", "telemetry", "id", "ids", "uid", "timestamp", "debug", "editor", "developer",
];
const JUNK_PARTS: [&str; 24] = [
    "benchmark", "lastuserconfirmed", "lastconfirmed", "lastrecommended", "desiredscreen", "windowpos", "displaymodecount", "subsys", "lastopened", "firstboot", "firstopen", "hasseen", "hasshown", "password", "secret",
    "steamid", "preexecute", "metadata", "maxgraphicdetail", "windowleft", "windowtop", "windowright", "windowbottom", "sessionid",
];
const JUNK_NAMES: [&str; 28] = [
    "left", "right", "up", "down", "start", "back", "lt", "rt", "lb", "rb", "posx", "posy", "windowx", "windowy", "mainx", "mainy", "screenleft", "screentop", "date", "protocol", "map", "deviceid", "devicehash",
    "guidversion", "gpu", "secondarygpu", "capability", "shaderwarmed",
];
const JUNK_VALUES: [&str; 7] = ["KEY_", "KB_", "KP_", "MOUSE_", "GAMEPAD_", "IK_", "LocKey#"];
/// Delante del nombre, dicen que es de encender y apagar.
const VERBS: [&str; 14] = ["enable", "enabled", "use", "allow", "show", "is", "has", "disable", "hide", "invert", "no", "skip", "do", "mute"];
const STATES: [&str; 10] = ["enable", "enabled", "disable", "disabled", "on", "active", "invert", "inverted", "toggle", "mute"];
/// Opciones que van por escalones.
const STEPS: [&str; 14] = ["quality", "level", "detail", "setting", "option", "type", "mode", "preset", "lod", "antialiasing", "msaa", "aa", "style", "filtering"];
/// Cantidades: un 0 o un 1 no quiere decir apagado o encendido.
const AMOUNTS: [&str; 62] = [
    "count", "number", "num", "size", "distance", "dist", "scale", "radius", "bias", "index", "width", "height", "factor", "multiplier", "mult", "range", "speed", "time", "volume", "brightness", "gamma", "contrast",
    "saturation", "intensity", "strength", "amount", "min", "max", "minimum", "maximum", "limit", "resolution", "x", "y", "z", "fov", "fps", "rate", "framerate", "refresh", "opacity", "alpha", "sensitivity", "sharpness",
    "language", "monitor", "display", "screen", "threads", "memory", "angle", "percent", "offset", "power", "delay", "difficulty", "region", "output", "denom", "axis", "threshold", "deadzone",
];
const RUNGS: [(&str, u8); 11] =
    [("lowest", 0), ("very_low", 1), ("low", 2), ("normal", 3), ("medium", 3), ("standard", 3), ("high", 4), ("very_high", 5), ("highest", 6), ("ultra", 7), ("epic", 7)];
const PAIRS: [(&str, &str); 7] = [("true", "false"), ("on", "off"), ("yes", "no"), ("enabled", "disabled"), ("enable", "disable"), ("1", "0"), ("active", "inactive")];

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// `vsync`, `limit`… o `raw:Nombre`.
    pub key: String,
    /// En las de encender y apagar, `on`, `off` u otro número que tuviera.
    pub value: String,
    pub switch: bool,
    /// Valores habituales. El juego puede admitir otros.
    pub suggest: Vec<String>,
    /// De gráficos: lo que distingue el archivo que se busca.
    graphic: bool,
    at: Range<usize>,
}

fn low(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
}

/// Palabras de un nombre: `bUseVSync_DX11` → `b use v sync dx 11`.
fn words(name: &str) -> Vec<String> {
    let c: Vec<char> = name.chars().collect();
    let mut out = vec![String::new()];
    for (i, x) in c.iter().enumerate() {
        let before = i.checked_sub(1).map(|p| c[p]);
        let starts = x.is_ascii_uppercase() && (before.is_some_and(|b| b.is_ascii_lowercase()) || (before.is_some_and(|b| b.is_ascii_uppercase()) && c.get(i + 1).is_some_and(char::is_ascii_lowercase)));
        if !x.is_ascii_alphanumeric() || starts || before.is_some_and(|b| b.is_ascii_digit() != x.is_ascii_digit()) {
            out.push(String::new());
        }
        if x.is_ascii_alphanumeric() {
            out.last_mut().unwrap().push(x.to_ascii_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// ¿Es algo que no toca a la imagen, al sonido ni a los controles?
fn junk(name: &str, value: &str) -> bool {
    let plain = low(name);
    let numbered = |p: &str| plain.strip_prefix(p).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    let code = || value.split('.').count() > 1 && !is_number(value) && value.starts_with(|c: char| c.is_ascii_alphabetic());
    plain.len() < 2
        || name.len() > 64
        || JUNK_NAMES.contains(&plain.as_str())
        || JUNK_PARTS.iter().any(|p| plain.contains(p))
        || words(name).iter().any(|w| JUNK.contains(&w.as_str()))
        || numbered("kb")
        || numbered("displaymode")
        || ["button", "lstick", "rstick"].iter().any(|p| plain.starts_with(p))
        || value == "-2147483648"
        || JUNK_VALUES.iter().any(|p| value.starts_with(p))
        || code()
}

/// Si el nombre dice que es de encender y apagar. Sin contar las que lo son solo a veces.
fn switch_name(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    let mut c = last.chars();
    let mut w = words(last);
    w.retain(|w| !w.starts_with(|c: char| c.is_ascii_digit()));
    (c.next() == Some('b') && c.next().is_some_and(|c| c.is_ascii_uppercase())) || w.first().is_some_and(|f| VERBS.contains(&f.as_str())) || (w.len() > 1 && STATES.contains(&w[w.len() - 1].as_str()))
}

/// Valores habituales para elegir sin escribir. `standard`: el archivo es de los que usan esa palabra.
fn suggest(name: &str, value: &str, standard: bool, seen: &[String]) -> Vec<String> {
    let w = words(name);
    let has = |l: &[&str]| w.iter().any(|x| l.contains(&x.as_str()) || (x.len() > 5 && l.iter().any(|y| y.len() > 4 && x.ends_with(y))));
    if let Some(n) = value.parse::<u32>().ok().filter(|n| *n <= 64 && n.to_string() == value) {
        let ends = w.iter().rev().find(|x| !x.starts_with(|c: char| c.is_ascii_digit())).is_some_and(|x| ["quality", "level", "mode", "preset", "type", "style", "option"].contains(&x.as_str()));
        let list = |l: &[u32]| l.iter().map(u32::to_string).collect();
        if name.ends_with(" Use Native") {
            return list(&[0, 1]);
        }
        if name == "Screenmanager Fullscreen mode" {
            return list(&[0, 1, 3]);
        }
        if low(name).contains("aniso") && [4, 8, 16].contains(&n) {
            return list(&[1, 2, 4, 8, 16]);
        }
        if n <= 10 && has(&STEPS) && !has(&["fov", "volume", "brightness", "gamma", "contrast", "index"]) && (ends || !has(&["bias", "count", "size", "distance", "sharpness", "scale", "rate", "min", "max"])) {
            return (0..=(n + 1).max(4)).map(|n| n.to_string()).collect();
        }
        return if n <= 1 && !has(&AMOUNTS) { list(&[0, 1]) } else { vec![] };
    }
    // `SHADOW_QUALITY_HIGH`: delante va el nombre de la opción.
    let lower = value.to_lowercase();
    let Some((rung, _)) = RUNGS.iter().filter(|(r, _)| lower == *r || lower == r.replace('_', "") || lower.ends_with(&format!("_{r}"))).max_by_key(|(r, _)| r.len()) else { return vec![] };
    let joined = !lower.ends_with(rung);
    let (head, now) = value.split_at(value.len() - if joined { rung.len() - 1 } else { rung.len() });
    let mut all: Vec<&str> = if standard { vec!["lowest", "low", "standard", "high", "highest"] } else { vec!["low", "medium", "high"] };
    if !standard {
        all.extend(["lowest", "very_low", "very_high", "highest", "ultra"].iter().filter(|r| seen.iter().any(|s| s == *r || *s == r.replace('_', ""))));
    }
    all.push(rung);
    all.sort_by_key(|r| RUNGS.iter().find(|x| x.0 == *r).map(|x| x.1));
    all.dedup();
    let rank = |r: &str| RUNGS.iter().find(|x| x.0 == r).map(|x| x.1);
    all.retain(|r| r == rung || rank(r) != rank(rung));
    let style = |r: &str| {
        let r = if joined || !now.contains('_') { r.replace('_', "") } else { r.to_string() };
        if now.chars().all(|c| !c.is_ascii_lowercase()) {
            r.to_uppercase()
        } else if now.starts_with(|c: char| c.is_ascii_uppercase()) {
            r[..1].to_uppercase() + &r[1..]
        } else {
            r
        }
    };
    all.into_iter().map(|r| if r == *rung { value.to_string() } else { format!("{head}{}", style(r)) }).collect()
}

fn attribute(line: &str, name: &str) -> Option<Range<usize>> {
    let mark = format!(" {name}=\"");
    let start = line.find(&mark)? + mark.len();
    Some(start..start + line[start..].find('"')?)
}

/// Nombre y sitio del valor de una línea.
pub(crate) fn pair(line: &str) -> Option<(&str, Range<usize>)> {
    let body = line.trim_start();
    let skip = line.len() - body.len();
    if body.starts_with([';', '#', '[']) || body.starts_with("//") || body.starts_with("<!") {
        return None;
    }
    if let Some(tag) = body.strip_prefix('<') {
        let Some(value) = attribute(line, "value") else {
            // `<VSync>1</VSync>`
            let name = tag.split([' ', '>', '/']).next().unwrap_or("");
            let from = skip + 1 + tag.find('>')? + 1;
            let to = from + line[from..].find(&format!("</{name}>"))?;
            let text = &line[from..to];
            return (!text.contains('<')).then(|| (name, from + (text.len() - text.trim_start().len())..from + text.trim_end().len()));
        };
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
        // `iSize W`, de los juegos de Bethesda, es un nombre de dos palabras.
        let name = body[..eq].trim_end();
        (if name.starts_with("iSize ") { name } else { name.split_whitespace().last()? }, skip + eq)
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

pub fn is_limit(name: &str) -> bool {
    LIMITS.contains(&low(name).as_str())
}

pub fn on(v: &str, digits: bool) -> Option<bool> {
    let v = v.to_lowercase();
    let (yes, _) = PAIRS.iter().filter(|p| digits || p.0 != "1").find(|p| v == p.0 || v == p.1)?;
    Some(v == *yes)
}

fn is_number(v: &str) -> bool {
    let body = v.strip_prefix('-').unwrap_or(v);
    !body.is_empty() && v.len() <= MAX_NUMBER && body.chars().all(|c| c.is_ascii_digit() || c == '.') && v.parse::<f64>().is_ok() && !body.ends_with('.')
}

/// ¿Se puede poner `new` donde ponía `old`? Un número por otro igual de entero (con decimales si los
/// tenía), una palabra por otra.
pub fn same_kind(old: &str, new: &str) -> bool {
    let word = |v: &str| !v.is_empty() && v.len() <= MAX_WORD && v.trim() == v && v.chars().all(|c| c.is_ascii_alphanumeric() || "_ .-".contains(c));
    if is_number(old) {
        return is_number(new) && old.contains('.') == new.contains('.');
    }
    word(old) && word(new) && !is_number(new)
}

/// Secciones de un `.ini`, o ramas de un XML o un JSON, según se va leyendo.
#[derive(Default)]
struct Place {
    open: Vec<String>,
}

impl Place {
    /// `false`: la línea abre una rama y no es una opción.
    fn step(&mut self, line: &str) -> bool {
        let l = line.trim().trim_end_matches(',');
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.split_once(']')) {
            if !s.0.is_empty() {
                self.open = vec![s.0.to_string()];
            }
            return false;
        }
        if l.starts_with("</") || l.starts_with('}') || l.starts_with(']') {
            self.open.pop();
            return false;
        }
        if l.ends_with('{') || l.ends_with('[') {
            self.open.push(l.strip_prefix('"').and_then(|q| q.split_once('"')).map_or_else(String::new, |q| q.0.to_string()));
            return false;
        }
        if l.starts_with('<') && !l.starts_with("<!") && !l.starts_with("<?") && l.ends_with('>') && !l.ends_with("/>") && !l.contains("</") {
            let tag = l[1..].split([' ', '>']).next().unwrap_or("");
            self.open.push(attribute(line, "name").map_or(tag, |r| &line[r]).to_string());
            return false;
        }
        true
    }

    fn name(&self) -> &str {
        self.open.last().map_or("", String::as_str)
    }
}

/// Opciones de un JSON escrito en una sola línea, como los que guarda Unity: rama, nombre y sitio del valor.
fn packed(text: &str) -> Vec<(String, &str, Range<usize>)> {
    let b = text.as_bytes();
    let (mut out, mut open) = (Vec::new(), Vec::<String>::new());
    let (mut i, mut name): (usize, Option<&str>) = (0, None);
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => {
                open.push(name.take().unwrap_or("").to_string());
                i += 1;
            }
            b'}' | b']' => {
                open.pop();
                name = None;
                i += 1;
            }
            b'"' => {
                let from = i + 1;
                i = from;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                let to = i.min(b.len());
                i = to + 1;
                let after = text.get(i..).map_or("", str::trim_start);
                if name.is_none() && after.starts_with(':') {
                    name = text.get(from..to);
                } else if let Some(n) = name.take() {
                    out.push((open.last().cloned().unwrap_or_default(), n, from..to));
                }
            }
            c if c.is_ascii_alphanumeric() || c == b'-' => {
                let from = i;
                while i < b.len() && !matches!(b[i], b',' | b'}' | b']') && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                if let Some(n) = name.take() {
                    out.push((open.last().cloned().unwrap_or_default(), n, from..i));
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// ¿Es un JSON con varias opciones en la misma línea?
fn is_packed(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('{') && t.lines().any(|l| l.matches("\":").count() > 2) && serde_json::from_str::<serde_json::Value>(text).is_ok()
}

pub fn entries(text: &str) -> Vec<Entry> {
    read(text, true, &[])
}

/// `known`: reconocer las que la app explica. Sin `skip`, que son las que ya se leen de otra forma.
pub fn read(text: &str, known: bool, skip: &[&str]) -> Vec<Entry> {
    let mut all = Vec::new();
    let (mut at, mut place) = (0, Place::default());
    let one_line = is_packed(text);
    if one_line {
        for (section, name, r) in packed(text) {
            let value = &text[r.clone()];
            if !skip.iter().any(|s| s.eq_ignore_ascii_case(name)) && same_kind(value, value) && !junk(name, value) {
                all.push((section, name, value, r));
            }
        }
    }
    for line in text.split_inclusive('\n').filter(|_| !one_line) {
        let start = at;
        at += line.len();
        if !place.step(line) {
            continue;
        }
        let Some((name, r)) = pair(line) else { continue };
        let value = &line[r.clone()];
        if !skip.iter().any(|s| s.eq_ignore_ascii_case(name)) && same_kind(value, value) && !junk(name, value) {
            all.push((place.name().to_string(), name, value, start + r.start..start + r.end));
        }
    }
    let seen: Vec<String> = all.iter().map(|x| x.2.to_lowercase()).collect();
    let standard = seen.iter().any(|s| s == "standard") || text.contains("Capability=DirectX");
    let mut times = std::collections::BTreeMap::<String, Vec<String>>::new();
    for (section, name, ..) in &all {
        times.entry(name.to_lowercase()).or_default().push(section.to_lowercase());
    }
    let mut out: Vec<Entry> = Vec::new();
    for (section, name, value, at) in all {
        let (sections, here) = (&times[&name.to_lowercase()], section.to_lowercase());
        let mut title = name.to_string();
        if sections.len() > 1 {
            // Unreal Engine 3 repite sus ajustes en otras secciones, pero usa esta.
            let main = "systemsettings";
            let usual = sections.iter().filter(|s| *s == main).count() == 1;
            if usual && here.starts_with(main) && here != main || sections.iter().filter(|s| **s == here).count() > 1 {
                continue;
            }
            if !usual || here != main {
                title = format!("{section}{IN}{name}");
            }
        }
        let plain = low(name);
        let whole = value.parse::<u32>().ok().filter(|n| n.to_string() == value);
        let concept = SWITCHES.iter().find(|(_, names)| names.contains(&plain.as_str())).map(|s| s.0);
        let worded = on(value, false).is_some();
        let switch = worded || ((concept.is_some() || switch_name(name)) && whole.is_some_and(|n| n <= 9));
        let limit = is_limit(name) && whole.is_some_and(|n| n <= 1000);
        let mut key = match concept.filter(|_| switch).or(limit.then_some("limit")).filter(|_| known && !title.contains(IN)) {
            Some(k) => k.to_string(),
            None => format!("{RAW}{title}"),
        };
        if out.iter().any(|o| o.key == key) {
            key = format!("{RAW}{title}");
        }
        if out.iter().any(|o| o.key == key) {
            continue;
        }
        let shown = match on(value, true).filter(|_| switch) {
            Some(true) => "on".to_string(),
            Some(false) => "off".into(),
            None => value.to_string(),
        };
        let graphic = concept.is_some() || limit || (GRAPHICS.iter().any(|g| plain.contains(g)) && !NOT_GRAPHICS.iter().any(|g| plain.contains(g)));
        let suggest = if switch || limit { vec![] } else { suggest(name, value, standard, &seen) };
        out.push(Entry { key, value: shown, switch, suggest, graphic, at });
    }
    out.truncate(MAX_FIELDS);
    out
}

/// Escribe el valor con las mismas palabras que ya usa esa línea.
pub fn put(text: &mut String, all: &[Entry], key: &str, v: &str) -> Option<()> {
    let e = all.iter().find(|e| e.key == key)?;
    let old = text.get(e.at.clone())?;
    let new = if e.switch && (v == "on" || v == "off") {
        let (yes, no) = PAIRS.iter().find(|p| old.eq_ignore_ascii_case(p.0) || old.eq_ignore_ascii_case(p.1)).unwrap_or(&("1", "0"));
        let w = if v == "on" { yes } else { no };
        let mut letters = old.chars();
        match (letters.next().is_some_and(char::is_uppercase), letters.next().is_some_and(char::is_uppercase)) {
            (true, true) => w.to_uppercase(),
            (true, false) => w[..1].to_uppercase() + &w[1..],
            _ => w.to_string(),
        }
    } else {
        v.to_string()
    };
    text.replace_range(e.at.clone(), &new);
    Some(())
}

/// ¿Es otro archivo con ajustes de ese juego? No tiene por qué ser el de los gráficos.
pub fn useful(file: &str, text: &str) -> bool {
    let file = file.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| file.contains(w));
    let all = entries(text);
    !has(&["editor", "default", "server", "lightmass", "console", "log", "crash", "test", "save", "backup", "achievement", "package", "manifest", "shader", "steam_appid", "license", "readme", "credits", "dummy"])
        && !all.is_empty()
        && (all.iter().any(|e| e.graphic) || has(&["setting", "config", "option", "pref", "audio", "sound", "engine", "scalability", "game", "input", "control"]))
}

/// Cuánto parece ser el archivo de ajustes de gráficos del juego. `None`: no tiene nada que tocar.
pub fn score(file: &str, text: &str) -> Option<i32> {
    let all: Vec<Entry> = entries(text).into_iter().filter(|e| e.graphic).collect();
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
        assert_eq!(all("[Video]\r\nVSync = true\r\nSHADOW_QUALITY = SHADOW_HIGH ; nota\r\n; Bloom=1\r\nVolume=3\r\n"), [p("vsync", "on"), p("raw:SHADOW_QUALITY", "SHADOW_HIGH"), p("raw:Volume", "3")]);
        assert_eq!(all("vsync 1\nshadowQuality 2\nresolution 1920 1080 60\n"), [p("vsync", "on"), p("raw:shadowQuality", "2"), p("raw:resolution", "1920 1080 60")]);
        assert_eq!(all("\"wait_vsync\" \"0\"\n\"limit_fps\" \"60\"\nseta r_shadowquality \"2\"\n"), [p("vsync", "off"), p("limit", "60"), p("raw:r_shadowquality", "2")]);
        assert_eq!(all("  <Vsync value=\"0\" />\n<Property name=\"ShadowDetail\" value=\"High\" />\n"), [p("vsync", "off"), p("raw:ShadowDetail", "High")]);
        assert_eq!(all("{\n  \"VSync\": 0,\n  \"DisplayQuality\": 2\n}"), [p("vsync", "off"), p("raw:DisplayQuality", "2")]);
        assert_eq!(all("VIDEO      VSYNC=OFF\nFps\t2\nSSAO\t1"), [p("vsync", "off"), p("raw:Fps", "2"), p("raw:SSAO", "1")]);
    }

    #[test]
    fn values_inside_tags_and_json_in_one_line() {
        let xml = "<Options>\n  <VSync>true</VSync>\n  <ShadowQuality> 2 </ShadowQuality>\n  <a><b>1</b></a>\n</Options>\n";
        assert_eq!(all(xml), [p("vsync", "on"), p("raw:ShadowQuality", "2")]);
        let json = r#"{"vSync":true,"nombre\"raro":[3],"video":{"shadowQuality":2,"modes":[1,2]},"volume":-0.5,"text":"Alta","none":null}"#;
        let want = [p("vsync", "on"), p("raw:shadowQuality", "2"), p("raw:volume", "-0.5"), p("raw:text", "Alta"), p("raw:none", "null")];
        assert_eq!(all(json), want);
        let mut new = json.to_string();
        put(&mut new, &entries(json), "raw:shadowQuality", "3").unwrap();
        assert_eq!(new, json.replace("Quality\":2", "Quality\":3"));
    }

    #[test]
    fn odd_values_and_private_lines() {
        // Con más de dos valores se respeta el que había.
        assert_eq!(all("no_vsync 0\nVSync=2\nFrameRateLimit=2\n"), [p("raw:no_vsync", "off"), p("vsync", "2"), p("limit", "2")]);
        assert_eq!(all("TexturePath=abc\nShadowColor=(R=0,G=1)\nserver_token_quality=abc\nVersion=3\nDisplayMode13_Width=640\nKB01=2\nfire=KEY_NONE\nRender=Render.Render\nUseLock=-2147483648\nLB=6\n"), []);
        // «UseRay…» no es «user».
        assert_eq!(all("UseRayTracing=0\nbShadows=1\nMotionBlurMode=1\n"), [p("raw:UseRayTracing", "off"), p("raw:bShadows", "on"), p("raw:MotionBlurMode", "1")]);
    }

    #[test]
    fn repeated_names_say_where_they_are() {
        assert_eq!(all("Bloom=1\n[b]\nBloom=0\n"), [p("raw: › Bloom", "on"), p("raw:b › Bloom", "off")]);
        assert_eq!(all("[a]\nBloom=1\nBloom=0\n"), []);
        assert_eq!(all("[SystemSettings]\nBloom=True\n[SystemSettingsEditor]\nBloom=False\n"), [p("bloom", "on")]);
        let nms = "<Data>\n  <Property name=\"ShadowQuality\" value=\"TkTypes\">\n    <Property name=\"GraphicDetail\" value=\"Ultra\" />\n  </Property>\n  <Property name=\"WaterQuality\" value=\"TkTypes\">\n    <Property name=\"GraphicDetail\" value=\"High\" />\n  </Property>\n</Data>\n";
        assert_eq!(all(nms), [p("raw:ShadowQuality › GraphicDetail", "Ultra"), p("raw:WaterQuality › GraphicDetail", "High")]);
    }

    #[test]
    fn usual_values_to_choose_from() {
        let list = |text: &str| entries(text)[0].suggest.join(" ");
        assert_eq!(list("ShadowQuality=2"), "0 1 2 3 4");
        assert_eq!(list("ShadowQuality=6"), "0 1 2 3 4 5 6 7");
        assert_eq!(list("ssao=1"), "0 1");
        assert_eq!(list("MaxAnisotropy=16"), "1 2 4 8 16");
        assert_eq!(list("ShadowQuality=HIGH"), "LOW MEDIUM HIGH");
        assert_eq!(list("ShadowQuality=High\nWaterQuality=Ultra"), "Low Medium High Ultra");
        assert_eq!(list("ShadowQuality=HIGHEST\nLightingQuality=STANDARD"), "LOWEST LOW STANDARD HIGH HIGHEST");
        assert_eq!(list("SHADOW_QUALITY=SHADOW_QUALITY_HIGH"), "SHADOW_QUALITY_LOW SHADOW_QUALITY_MEDIUM SHADOW_QUALITY_HIGH");
        for none in ["ShadowDistance=1", "AA=TAA", "VSync=1", "sharpness=5", "MasterVolume=1", "scale=0.5", "ImageQualityRate=1"] {
            assert_eq!(list(none), "", "{none}");
        }
    }

    #[test]
    fn keeps_the_rest_of_the_file_and_its_style() {
        let old = "[a]\r\nVSYNC=ON\r\nMotionBlur=False ; gusto\r\nMaxFPS=240\r\nShadowQuality=3\r\n";
        let mut t = old.to_string();
        for (k, v) in [("vsync", "off"), ("blur", "on"), ("limit", "60"), ("raw:ShadowQuality", "1")] {
            let all = entries(&t);
            put(&mut t, &all, k, v).unwrap();
        }
        assert_eq!(t, "[a]\r\nVSYNC=OFF\r\nMotionBlur=True ; gusto\r\nMaxFPS=60\r\nShadowQuality=1\r\n");
    }

    #[test]
    fn a_value_is_only_swapped_for_one_of_its_kind() {
        assert!(same_kind("2", "3") && same_kind("1.5", "2.0") && same_kind("HIGH", "VERY_LOW"));
        assert!(!same_kind("2", "alto") && !same_kind("2", "1.5") && !same_kind("1.5", "2") && !same_kind("HIGH", "3") && !same_kind("HIGH", "a\nb") && !same_kind("HIGH", "x\"y") && !same_kind("2", ""));
    }

    #[test]
    fn prefers_the_settings_file() {
        let t = "VSync=1\nShadowQuality=2\n";
        assert!(score("graphics.ini", t) > score("KidEditor.ini", t) && score("a.ini", "Volume=1").is_none());
    }
}
