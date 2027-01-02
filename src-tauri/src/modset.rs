//! Los ajustes propios de cada mod de Reloaded-II. Los nombres y las opciones los dice el mod; los valores
//! están en su archivo de ajustes, que es lo único que se cambia.

use crate::dotnet::{Assembly, Attribute, Kind, Token, Val, TYPE_DEF};
use crate::mods::{why, Res};
use crate::reloaded::read;
use crate::store::write_json_atomic;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Choice {
    pub(crate) value: String,
    pub(crate) name: String,
}

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Item {
    /// Su sitio en el archivo: `Grupo.Ajuste`.
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) help: String,
    pub(crate) group: String,
    /// `bool`, `int`, `float`, `text` o `choice`.
    pub(crate) kind: &'static str,
    pub(crate) value: String,
    /// Lo que trae el mod, si se sabe.
    pub(crate) normal: Option<String>,
    /// Qué hace «auto», donde existe.
    pub(crate) auto: String,
    pub(crate) options: Vec<Choice>,
    pub(crate) min: Option<f64>,
    pub(crate) max: Option<f64>,
    #[serde(skip)]
    pub(crate) order: i64,
    /// Número de cada opción: algunos mods la guardan así.
    #[serde(skip)]
    pub(crate) numbers: Vec<i64>,
}

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Page {
    pub(crate) file: String,
    pub(crate) title: String,
    /// Su archivo no se entiende: no se toca.
    pub(crate) unreadable: bool,
    pub(crate) items: Vec<Item>,
}

const DEPTH: usize = 3;
const SAMPLES: [&str; 9] = ["This is a string.", "This is an int.", "This is a bool.", "This is a floating point number.", "This is an enumerable.", "This is a int that uses a slider control similar to a volume control slider.", "This is a double that uses a slider control without any frills.", "This is a sample file picker.", "Opens a file picker but locked to only allow folder selections."];

fn shown(v: &Val, kind: &Kind, options: &[(String, i64)]) -> Option<String> {
    Some(match (v, kind) {
        (Val::Bool(b), Kind::Bool) => b.to_string(),
        (Val::Int(n), Kind::Bool) => (*n != 0).to_string(),
        (Val::Int(n), Kind::Int(..) | Kind::F32 | Kind::F64) => n.to_string(),
        (Val::Num(n), Kind::F32 | Kind::F64) => n.to_string(),
        (Val::Text(s), Kind::Text) => s.clone(),
        (Val::Null, Kind::Text) => String::new(),
        (Val::Int(n), Kind::Type(_)) => options.iter().find(|o| o.1 == *n)?.0.clone(),
        _ => return None,
    })
}

struct Notes(Vec<Attribute>);

impl Notes {
    fn get(&self, name: &str) -> Option<&Attribute> {
        self.0.iter().find(|a| a.name == name)
    }
    fn text(&self, name: &str) -> Option<String> {
        match self.get(name)?.args.first()? {
            Val::Text(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
            _ => None,
        }
    }
    fn named(&self, name: &str, key: &str) -> Option<&Val> {
        self.get(name)?.named.iter().find(|n| n.0 == key).map(|n| &n.1)
    }
    fn display(&self, key: &str) -> Option<String> {
        match self.named("DisplayAttribute", key)? {
            Val::Text(s) => Some(s.clone()).filter(|s| !s.is_empty()),
            _ => None,
        }
    }
    fn hidden(&self) -> bool {
        self.get("JsonIgnoreAttribute").is_some_and(|a| a.named.is_empty()) || self.get("BrowsableAttribute").is_some_and(|a| a.args.first() == Some(&Val::Bool(false)))
    }
}

/// Las propiedades de una clase, con las que hereda.
fn items(a: &Assembly, class: Token, prefix: &str, group: &str, depth: usize) -> Vec<Item> {
    let mut out = vec![];
    if let Some(base) = a.base(class).filter(|b| b.0 == TYPE_DEF && depth < DEPTH) {
        out = items(a, base, prefix, group, depth + 1);
    }
    let starts = a.starts(class);
    for p in a.properties(class) {
        let (Some(own), Some(kind), notes) = (a.name(p), a.kind(p), Notes(a.attributes(p))) else { continue };
        if notes.hidden() || !a.settable(p) {
            continue;
        }
        let key = format!("{prefix}{}", notes.text("JsonPropertyNameAttribute").unwrap_or_else(|| own.clone()));
        if key[prefix.len()..].contains('.') {
            continue;
        }
        // Ejemplos de la plantilla que el autor no borró: no hacen nada.
        if notes.text("DescriptionAttribute").is_some_and(|d| SAMPLES.contains(&d.as_str())) {
            continue;
        }
        let name = notes.text("DisplayNameAttribute").or_else(|| notes.display("Name")).unwrap_or_else(|| own.clone());
        let members = match kind {
            Kind::Type(t) => a.members(t),
            _ => None,
        };
        let options: Vec<(String, i64)> = members.iter().flatten().map(|m| (m.1.clone(), m.2)).collect();
        let what = match &kind {
            Kind::Bool => "bool",
            Kind::Int(..) => "int",
            Kind::F32 | Kind::F64 => "float",
            Kind::Text => "text",
            Kind::Type(_) if !options.is_empty() => "choice",
            // Un grupo de ajustes dentro de otro.
            Kind::Type(t) if t.0 == TYPE_DEF && depth < DEPTH => {
                out.extend(items(a, *t, &format!("{key}."), &name, depth + 1));
                continue;
            }
            _ => continue,
        };
        // Lo que pone el constructor manda: el atributo solo es una nota del autor.
        let start = starts.iter().rev().find(|s| s.0 == own).map(|s| s.1.clone());
        let noted = || notes.get("DefaultValueAttribute").and_then(|d| d.args.first()).and_then(|v| shown(v, &kind, &options));
        let normal = match &start {
            Some(Some(v)) => shown(v, &kind, &options).or_else(noted),
            Some(None) => noted(),
            None => shown(&if kind == Kind::Bool { Val::Bool(false) } else if kind == Kind::Text { Val::Null } else { Val::Int(0) }, &kind, &options),
        };
        let number = |v: Option<&Val>| match v {
            Some(Val::Num(n)) => Some(*n),
            Some(Val::Int(n)) => Some(*n as f64),
            _ => None,
        };
        let slider = notes.get("SliderControlParamsAttribute").map(|s| (number(s.args.first()), number(s.args.get(1))));
        let (min, max) = match (slider, &kind) {
            (Some(l), _) => l,
            (None, Kind::Int(lo, hi)) => (Some(*lo as f64), Some(*hi as f64)),
            _ => (None, None),
        };
        out.push(Item {
            name,
            help: notes.text("DescriptionAttribute").or_else(|| notes.display("Description")).unwrap_or_default(),
            group: notes.text("CategoryAttribute").or_else(|| notes.display("GroupName")).unwrap_or_else(|| group.to_string()),
            kind: what,
            auto: String::new(),
            value: normal.clone().unwrap_or_default(),
            normal,
            numbers: options.iter().map(|o| o.1).collect(),
            options: members.into_iter().flatten().map(|(f, value, _)| {
                let notes = Notes(a.attributes(f));
                Choice { name: notes.display("Name").or_else(|| notes.text("DescriptionAttribute")).unwrap_or_else(|| value.clone()), value }
            }).collect(),
            min,
            max,
            order: match notes.named("DisplayAttribute", "Order") {
                Some(Val::Int(n)) => *n,
                _ => i64::MAX,
            },
            key,
        });
    }
    out
}

/// Un nombre de archivo, sin carpetas.
fn plain(file: &str) -> bool {
    let l = file.to_lowercase();
    l.ends_with(".json") && l != "moduserconfig.json" && l != "modconfig.json" && file.len() < 80 && crate::mods::inner(file).is_some() && !file.contains(['/', '\\', ':'])
}

fn from_program(a: &Assembly) -> Vec<Page> {
    let classes: Vec<Token> = a.types().filter(|t| a.base(*t).and_then(|b| a.generic(b)).is_some_and(|(n, of)| n.starts_with("Configurable`") && of == *t)).collect();
    let calls = a.calls("FromFile");
    classes.iter().filter_map(|c| {
        let said = calls.iter().find(|(of, texts)| of == c && texts.iter().any(|t| plain(t))).map(|(_, texts)| {
            let at = texts.iter().rposition(|t| plain(t)).unwrap_or(0);
            (texts[at].clone(), texts.get(at + 1).cloned().unwrap_or_default())
        });
        let (file, title) = said.or_else(|| (classes.len() == 1).then(|| ("Config.json".into(), String::new())))?;
        let mut items = items(a, *c, "", "", 0);
        items.sort_by_key(|i| i.order);
        (!items.is_empty()).then_some(Page { file, title, unreadable: false, items })
    }).collect()
}

/// La ficha de ajustes que traen los mods que no son .NET.
fn from_schema(v: &Value) -> Vec<Page> {
    let get = |v: &Value, k: &str| v.as_object().and_then(|o| o.iter().find(|(n, _)| n.eq_ignore_ascii_case(k))).map_or(Value::Null, |(_, v)| v.clone());
    let text = |v: &Value, k: &str| get(v, k).as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let list = |v: &Value, k: &str| get(v, k).as_array().cloned().unwrap_or_default();
    list(v, "Configurations").iter().filter_map(|c| {
        let file = text(c, "FileName").unwrap_or_else(|| "Config.json".into());
        let choice = |m: &Value| m.as_str().map(String::from).or_else(|| text(m, "Name")).map(|value| Choice { name: text(m, "DisplayName").unwrap_or_else(|| value.clone()), value });
        let mut items: Vec<Item> = list(c, "Properties").iter().filter_map(|p| {
            let (key, kind) = (text(p, "Name")?, text(p, "Type").unwrap_or_else(|| "string".into()));
            let mut options: Vec<Choice> = list(p, "Values").iter().filter_map(choice).collect();
            if options.is_empty() {
                options = list(c, "Enums").iter().find(|e| text(e, "Name").is_some_and(|n| n == kind)).map_or(vec![], |e| list(e, "Members").iter().filter_map(choice).collect());
            }
            let what = match kind.to_lowercase().as_str() {
                _ if !options.is_empty() => "choice",
                "bool" => "bool",
                "int" => "int",
                "float" | "double" => "float",
                "string" => "text",
                _ => return None,
            };
            let normal = match get(p, "DefaultValue") {
                Value::String(s) => s,
                Value::Null => match what {
                    "bool" => "false".into(),
                    "text" => String::new(),
                    "choice" => options[0].value.clone(),
                    _ => "0".into(),
                },
                v => v.to_string(),
            };
            let slider = get(p, "Slider");
            let edge = |k: &str, or: f64| slider.is_object().then(|| get(&slider, k).as_f64().unwrap_or(or));
            Some(Item {
                name: text(p, "DisplayName").unwrap_or_else(|| key.clone()),
                help: text(p, "Description").unwrap_or_default(),
                group: text(p, "Category").unwrap_or_default(),
                kind: what,
                auto: String::new(),
                value: normal.clone(),
                normal: Some(normal),
                numbers: (0..options.len() as i64).collect(),
                options,
                min: edge("Minimum", 0.0).or((what == "int").then_some(i32::MIN as f64)),
                max: edge("Maximum", 1.0).or((what == "int").then_some(i32::MAX as f64)),
                order: get(p, "Order").as_i64().unwrap_or(i64::MAX),
                key,
            })
        }).collect();
        items.sort_by_key(|i| i.order);
        (plain(&file) && !items.is_empty()).then(|| Page { title: text(c, "DisplayName").unwrap_or_default(), file, unreadable: false, items })
    }).collect()
}

/// Los ajustes que ofrece un mod, y la carpeta donde los guarda.
pub(crate) fn offers(mod_dir: &Path, sheet: &Value, user: &Path) -> (Vec<Page>, PathBuf) {
    if let Some(v) = read(&mod_dir.join("ConfigSchema.json")) {
        return (from_schema(&v), user.into());
    }
    let program = ["ModDll", "ModR2RManagedDll64", "ModR2RManagedDll32"].iter().filter_map(|k| sheet[*k].as_str()).filter_map(crate::mods::inner).map(|p| mod_dir.join(p)).find(|p| p.is_file());
    let Some(a) = program.and_then(|p| Assembly::open(&p)) else { return (vec![], user.into()) };
    // Los mods antiguos guardan sus ajustes en su propia carpeta.
    let old = !["IConfiguratorV2", "IConfiguratorV3"].iter().any(|i| a.implements(i));
    (from_program(&a), if old { mod_dir.into() } else { user.into() })
}

fn at<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.').try_fold(v, |v, k| v.get(k))
}

fn current(i: &Item, v: &Value) -> Option<String> {
    Some(match (i.kind, v) {
        ("bool", Value::Bool(b)) => b.to_string(),
        ("int" | "float", Value::Number(n)) => n.to_string(),
        ("text", Value::String(s)) => s.clone(),
        ("text", Value::Null) => String::new(),
        ("choice", Value::String(s)) => i.options.iter().find(|o| o.value.eq_ignore_ascii_case(s))?.value.clone(),
        ("choice", Value::Number(n)) => i.options[i.numbers.iter().position(|x| Some(*x) == n.as_i64())?].value.clone(),
        _ => return None,
    })
}

/// Los ajustes con lo que hay puesto ahora.
pub(crate) fn pages((mut all, dir): (Vec<Page>, PathBuf)) -> Vec<Page> {
    for p in &mut all {
        let path = dir.join(&p.file);
        if !path.exists() {
            continue;
        }
        match read(&path).filter(Value::is_object) {
            // Lo que no se entienda se enseña tal cual.
            Some(v) => p.items.iter_mut().for_each(|i| {
                if let Some(now) = at(&v, &i.key) {
                    i.value = current(i, now).unwrap_or_else(|| now.as_str().map_or_else(|| now.to_string(), String::from));
                }
            }),
            None => p.unreadable = true,
        }
    }
    all
}

fn checked(i: &Item, s: &str) -> Option<Value> {
    let inside = |n: f64| n.is_finite() && i.min.is_none_or(|m| n >= m) && i.max.is_none_or(|m| n <= m);
    match i.kind {
        "bool" => s.parse::<bool>().ok().map(Value::Bool),
        "int" => s.parse::<i64>().ok().filter(|n| inside(*n as f64)).map(|n| json!(n)),
        "float" => s.parse::<f64>().ok().filter(|n| inside(*n)).map(|n| json!(n)),
        "choice" => i.options.iter().find(|o| o.value == s).map(|o| json!(o.value)),
        _ => (s.chars().count() <= 2000 && !s.contains('\0')).then(|| json!(s)),
    }
}

/// Cambia solo esos ajustes y deja el resto del archivo igual.
pub(crate) fn set((all, dir): (Vec<Page>, PathBuf), file: &str, values: &BTreeMap<String, String>, copy: &Path) -> Res<()> {
    let page = all.iter().find(|p| p.file == file).ok_or("mod_missing")?;
    let path = dir.join(&page.file);
    let mut v = if path.exists() { read(&path).filter(Value::is_object).ok_or("ms_unreadable")? } else { Value::Object(Map::new()) };
    for (key, s) in values {
        let item = page.items.iter().find(|i| i.key == *key).ok_or("ms_value")?;
        let new = checked(item, s).ok_or("ms_value")?;
        // Si lo guarda como número, sigue como número.
        let new = match (at(&v, key), item.options.iter().position(|o| o.value == *s)) {
            (Some(Value::Number(_)), Some(n)) if item.kind == "choice" => json!(item.numbers[n]),
            _ => new,
        };
        let mut spot = &mut v;
        for k in key.split('.') {
            if !spot.is_object() {
                *spot = Value::Object(Map::new());
            }
            spot = spot.as_object_mut().ok_or("ms_value")?.entry(k).or_insert(Value::Null);
        }
        *spot = new;
    }
    if path.is_file() && !copy.exists() {
        copy.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(&path, copy)).map_err(why)?;
    }
    std::fs::create_dir_all(&dir).map_err(why)?;
    write_json_atomic(&path, &v).map_err(why)
}

#[cfg(test)]
#[path = "modset_tests.rs"]
mod tests;
