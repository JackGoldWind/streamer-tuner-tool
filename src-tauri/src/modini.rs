//! Todos los ajustes del archivo de un mod de imagen. OptiScaler explica cada uno en un comentario encima,
//! con sus opciones y lo que trae: de ahí sale qué se puede poner.

use crate::modset::{Choice, Item};
use crate::mods::Res;
use std::collections::BTreeMap;

const AUTO: &str = "auto";
const MAX_TEXT: usize = 260;

/// Lo que dice el comentario de un ajuste.
#[derive(Clone, Default)]
struct Told {
    help: String,
    kind: &'static str,
    options: Vec<Choice>,
    range: (Option<f64>, Option<f64>),
    /// Lo que hace «auto», con sus palabras.
    normal: String,
}

fn whole(s: &str) -> bool {
    !s.is_empty() && s.strip_prefix('-').unwrap_or(s).bytes().all(|b| b.is_ascii_digit())
}

fn number(s: &str) -> Option<f64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-')).then(|| s.parse().ok()).flatten().filter(|n: &f64| n.is_finite())
}

/// Sin lo que va entre paréntesis, que suele llevar comas.
fn bare(s: &str) -> String {
    let mut depth = 0;
    s.chars().filter(|c| {
        depth += i32::from(*c == '(');
        let keep = depth == 0;
        depth -= i32::from(*c == ')' && depth > 0);
        keep
    }).collect()
}

/// «0 = Trace», «1: Bilinear»… y «3 Bottom Right» si otra de la línea sí lleva el signo.
fn numbered(line: &str) -> Vec<Choice> {
    let parts: Vec<&str> = line.split(if line.contains('|') { '|' } else { ',' }).map(str::trim).filter(|p| !p.is_empty()).collect();
    let one = |p: &str| {
        let end = p.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(p.len());
        let (n, rest) = p.split_at(end);
        let name = rest.trim_start().trim_start_matches(['=', ':']).trim();
        (whole(n) && !name.is_empty() && rest.starts_with([' ', '=', ':'])).then(|| (Choice { value: n.into(), name: name.into() }, rest.trim_start().starts_with(['=', ':'])))
    };
    let all: Option<Vec<_>> = parts.iter().map(|p| one(p)).collect();
    all.filter(|a| a.iter().any(|x| x.1)).map(|a| a.into_iter().map(|x| x.0).collect()).unwrap_or_default()
}

/// «0.0 to 1.0», «1 - 8» o «between -1.3 and 1.3».
fn range(text: &str) -> Option<(f64, f64, bool)> {
    let w: Vec<&str> = text.split_whitespace().collect();
    let at = (1..w.len().saturating_sub(1)).find(|&i| ["to", "-", "and"].contains(&w[i]) && number(w[i - 1]).is_some() && number(w[i + 1]).is_some())?;
    let (a, b) = (number(w[at - 1])?, number(w[at + 1])?);
    (a < b).then(|| (a, b, w[at - 1].contains('.') || w[at + 1].contains('.')))
}

fn told(comment: &[&str]) -> Told {
    let mut t = Told { kind: "text", ..Told::default() };
    let (mut help, mut body) = (Vec::new(), Vec::new());
    for l in comment {
        let (before, after) = match l.find("Default (auto)").or_else(|| l.find("Default is")) {
            Some(i) => (l[..i].trim_end().trim_end_matches('-').trim_end(), Some(&l[i..])),
            None => (*l, None),
        };
        if let Some(a) = after {
            let a = a.trim_start_matches("Default").trim_start().trim_start_matches("(auto)").trim_start();
            t.normal = a.strip_prefix("is ").unwrap_or(a).trim().trim_matches('"').into();
            if t.normal == "is" || t.normal.ends_with(':') {
                t.normal.clear();
            }
        }
        if !before.is_empty() {
            body.push(before);
        }
    }
    for l in body {
        let options = numbered(l);
        let words: Vec<String> = bare(l).split(',').map(|w| w.trim().to_string()).collect();
        let list = words.len() > 1 && words.iter().all(|w| w.starts_with(|c: char| c.is_ascii_lowercase()) && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        let counts = words.len() > 2 && words.iter().all(|w| whole(w));
        if !options.is_empty() {
            t.options.extend(options);
        } else if l == "true or false" {
            if t.options.is_empty() {
                t.kind = "bool";
            }
        } else if list || counts {
            t.options.extend(words.into_iter().map(|w| Choice { name: w.clone(), value: w }));
        } else if let Some((a, b, float)) = range(l) {
            t.kind = if float { "float" } else { "int" };
            t.range = (Some(a), Some(b));
            if l.split_whitespace().count() > 4 {
                help.push(l);
            }
        } else if l.to_lowercase().starts_with("float") {
            t.kind = "float";
        } else if !l.starts_with("http") && !l.to_lowercase().starts_with("integer") {
            help.push(l);
        }
    }
    if t.options.len() > 1 {
        t.kind = "choice";
    } else if t.kind == "text" && number(t.normal.split(' ').next().unwrap_or_default()).is_some() {
        t.kind = "float";
    }
    if t.kind != "choice" {
        t.options.clear();
    }
    t.help = help.join(" ");
    t
}

fn lines(text: &str) -> Vec<(String, String, String, Told)> {
    let (mut out, mut section, mut comment, mut last): (Vec<_>, _, Vec<&str>, _) = (vec![], String::new(), vec![], None::<Told>);
    for l in text.lines().map(str::trim) {
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            (section, last) = (s.to_string(), None);
            comment.clear();
        } else if let Some(c) = l.strip_prefix(';') {
            if !c.contains("-----") && !c.trim().is_empty() {
                comment.push(c.trim());
            }
        } else if l.is_empty() {
            // Una explicación suelta no es del siguiente ajuste.
            comment.clear();
            last = None;
        } else if let Some((k, v)) = l.split_once('=') {
            let t = match &last {
                // Varios seguidos con el mismo comentario: solo el primero lo repite en pantalla.
                Some(t) if comment.is_empty() => Told { help: String::new(), ..t.clone() },
                _ => told(&comment),
            };
            comment.clear();
            last = Some(t.clone());
            out.push((section.clone(), k.trim().to_string(), v.trim().to_string(), t));
        }
    }
    out
}

/// Todo lo que se puede cambiar de ese archivo.
pub(crate) fn items(text: &str) -> Vec<Item> {
    lines(text).into_iter().map(|(section, key, value, t)| {
        let value = if value.is_empty() || value.eq_ignore_ascii_case(AUTO) { AUTO.to_string() } else if t.kind == "bool" { value.to_lowercase() } else { value };
        let options = match t.kind {
            "bool" => [AUTO, "true", "false"].map(|v| Choice { value: v.into(), name: v.into() }).into(),
            "choice" => std::iter::once(Choice { value: AUTO.into(), name: AUTO.into() }).chain(t.options).collect(),
            _ => vec![],
        };
        let kind = if t.kind == "bool" { "choice" } else { t.kind };
        Item { key: format!("{section}|{key}"), name: key, help: t.help, group: section, kind, value, normal: Some(AUTO.into()), auto: t.normal, options, min: t.range.0, max: t.range.1, order: 0, numbers: vec![] }
    }).collect()
}

/// RenoDX escribe sus ajustes al usarse, sin explicarlos: solo los que son un número.
pub(crate) fn reno(text: &str) -> Vec<Item> {
    lines(text).into_iter().filter(|(s, _, v, _)| s.starts_with("renodx") && number(v).is_some()).map(|(section, key, value, _)| {
        Item { key: format!("{section}|{key}"), name: key, help: String::new(), group: section, kind: "float", value, normal: None, auto: String::new(), options: vec![], min: None, max: None, order: 0, numbers: vec![] }
    }).collect()
}

/// Comprueba los cambios antes de escribir ninguno.
pub(crate) fn checked(all: &[Item], values: &BTreeMap<String, String>) -> Res<Vec<(String, String, String)>> {
    values.iter().map(|(k, v)| {
        let i = all.iter().find(|i| i.key == *k).ok_or("ms_value")?;
        let inside = |n: f64| i.min.is_none_or(|m| n >= m) && i.max.is_none_or(|m| n <= m);
        let good = (v == AUTO && i.normal.is_some()) || match i.kind {
            "choice" => i.options.iter().any(|o| o.value == *v),
            "float" => number(v).is_some_and(inside),
            "int" => whole(v) && number(v).is_some_and(inside),
            _ => !v.is_empty() && v.chars().count() <= MAX_TEXT && !v.chars().any(char::is_control) && v.trim() == v,
        };
        let (section, key) = k.split_once('|').ok_or("ms_value")?;
        if good { Ok((section.into(), key.into(), v.clone())) } else { Err("ms_value") }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "; -----\r\n[FrameGen]\r\n; -----\r\n; Enables it\r\n; true or false - Default (auto) is false\r\nEnabled=auto\r\n\r\n; Source\r\n; dlssg  - any, of them\r\n; nofg, dlssg, nukems - Default (auto) is nofg\r\nFGInput=dlssg\r\n\r\n; Select\r\n; fsr22 (native DX11), fsr31_12 (dx11on12, FSR4), dlss - Default (auto) is fsr22\r\nDx11=auto\r\n\r\n; How many\r\n; 1 = 2X | 2 = 3X | 3 4X\r\n; true or false - Default (auto) is 1\r\nCount=2\r\n\r\n; 1 to 3 - Default (auto) is 1\r\nAhead=auto\r\n\r\n; Strength,\r\n; value range between -1.3 and 1.3 - Default (auto) is 0.4\r\nMotion=0.500000\r\n\r\n; Presets\r\n; 0 = Default | 1 = A\r\n; 2 = B\r\n; Default (auto) is 0\r\nAll=auto\r\nOne=auto\r\n\r\n; Key\r\n; https://x\r\n; Integer value - Default (auto) is 0x2D\r\nKey=auto\r\n";

    fn of(k: &str) -> Item {
        items(INI).into_iter().find(|i| i.key == format!("FrameGen|{k}")).unwrap()
    }

    #[test]
    fn the_comments_say_what_each_setting_takes() {
        let values = |k: &str| of(k).options.into_iter().map(|o| o.value).collect::<Vec<_>>();
        assert_eq!((of("Enabled").help.as_str(), of("Enabled").auto.as_str(), values("Enabled")), ("Enables it", "false", vec!["auto".into(), "true".into(), "false".into()]));
        assert_eq!((values("FGInput"), of("FGInput").value), (["auto", "nofg", "dlssg", "nukems"].map(String::from).to_vec(), "dlssg".into()));
        assert_eq!(values("Dx11"), ["auto", "fsr22", "fsr31_12", "dlss"]);
        assert_eq!((values("Count"), of("Count").options[3].name.as_str()), (["auto", "1", "2", "3"].map(String::from).to_vec(), "4X"));
        assert_eq!((of("Ahead").kind, of("Ahead").min, of("Ahead").max), ("int", Some(1.0), Some(3.0)));
        assert_eq!((of("Motion").kind, of("Motion").min), ("float", Some(-1.3)));
        assert_eq!((values("One").len(), of("One").help.as_str(), of("All").help.as_str()), (4, "", "Presets"));
        assert_eq!((of("Key").kind, of("Key").auto.as_str()), ("text", "0x2D"));
    }

    #[test]
    fn only_what_fits_is_written() {
        let all = items(INI);
        let ok = |k: &str, v: &str| checked(&all, &BTreeMap::from([(format!("FrameGen|{k}"), v.to_string())])).is_ok();
        assert!(ok("Enabled", "true") && ok("Enabled", "auto") && ok("Count", "3") && ok("Motion", "-0.5") && ok("Key", "0x24"));
        for (k, v) in [("Enabled", "yes"), ("Count", "9"), ("Ahead", "2.5"), ("Motion", "4"), ("Motion", "1e0"), ("Key", "a\n[x]"), ("Key", ""), ("Nada", "1")] {
            assert!(!ok(k, v), "{k}={v}");
        }
    }

    #[test]
    fn renodx_shows_only_its_numbers() {
        let l = reno("[GENERAL]\na=1\n[renodx-preset1]\ntoneMapPeakNits=1000\nname=x\n");
        assert_eq!(l.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), ["renodx-preset1|toneMapPeakNits"]);
        assert!(checked(&l, &BTreeMap::from([(l[0].key.clone(), "auto".to_string())])).is_err());
    }

    /// `STT_INI=… cargo test --lib modini::tests::live_ini -- --exact --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_ini() {
        if let Ok(to) = std::env::var("STT_OUT") {
            let all = items(&std::fs::read_to_string(std::env::var("STT_INI").unwrap()).unwrap());
            return std::fs::write(to, serde_json::to_string(&all).unwrap()).unwrap();
        }
        for i in items(&std::fs::read_to_string(std::env::var("STT_INI").unwrap()).unwrap()) {
            println!("{} | {} | {:?} {:?} | {} | {} | {}", i.key, i.kind, i.min, i.max, i.options.iter().map(|o| format!("{}:{}", o.value, o.name)).collect::<Vec<_>>().join(","), i.auto, i.help);
        }
    }
}
