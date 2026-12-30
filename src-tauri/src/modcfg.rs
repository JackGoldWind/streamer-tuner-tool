//! Lee y edita archivos `.cfg` de BepInEx. Todo lo que hace falta saber de un
//! ajuste (descripcion, tipo, valor por defecto, valores aceptados) viene escrito
//! en el propio archivo. Editar cambia exactamente una linea y deja el resto igual.

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub enum CfgKind {
    Bool,
    Int { min: Option<i64>, max: Option<i64> },
    Float { min: Option<f64>, max: Option<f64> },
    Choice(Vec<String>),
    Text,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CfgEntry {
    pub section: String,
    pub key: String,
    pub value: String,
    pub default: Option<String>,
    /// Texto del autor del mod, tal como esta en el archivo.
    pub description: String,
    pub kind: CfgKind,
    /// Numero de linea (empezando en 1) de la clave en el archivo.
    pub line: usize,
}

/// Un archivo `.cfg` leido, con la fecha de modificacion del archivo.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CfgFile {
    pub name: String,
    pub entries: Vec<CfgEntry>,
    pub modified: Option<String>,
}

/// Metadatos que BepInEx escribe en los comentarios `#` justo antes de cada clave.
#[derive(Default)]
struct Pending {
    description: Vec<String>,
    type_name: Option<String>,
    default: Option<String>,
    choices: Option<Vec<String>>,
    range: Option<(String, String)>,
}

fn kind_of(p: &Pending) -> CfgKind {
    let parse_range = |f: fn(&str) -> bool| p.range.as_ref().filter(|(a, b)| f(a) && f(b));
    match p.type_name.as_deref() {
        Some("Boolean") => CfgKind::Bool,
        Some("Int32") => {
            let r = parse_range(|v| v.parse::<i64>().is_ok());
            CfgKind::Int {
                min: r.and_then(|(a, _)| a.parse().ok()),
                max: r.and_then(|(_, b)| b.parse().ok()),
            }
        }
        Some("Single") => {
            let r = parse_range(|v| v.parse::<f64>().is_ok());
            CfgKind::Float {
                min: r.and_then(|(a, _)| a.parse().ok()),
                max: r.and_then(|(_, b)| b.parse().ok()),
            }
        }
        _ => match &p.choices {
            Some(c) if !c.is_empty() => CfgKind::Choice(c.clone()),
            _ => CfgKind::Text,
        },
    }
}

/// Entradas del archivo con el rango de bytes de su valor (para editar solo eso).
fn scan(text: &str) -> Vec<(CfgEntry, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    let mut section = String::new();
    let mut pending = Pending::default();
    let mut offset = 0usize;
    for (idx, raw) in text.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += raw.len();
        let content = raw.strip_suffix('\n').unwrap_or(raw);
        let content = content.strip_suffix('\r').unwrap_or(content);
        let bom = if idx == 0 && content.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
        let line = &content[bom..];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            pending = Pending::default();
        } else if let Some(rest) = trimmed.strip_prefix("##") {
            pending.description.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        } else if let Some(rest) = trimmed.strip_prefix('#') {
            let rest = rest.trim();
            if let Some(v) = rest.strip_prefix("Setting type:") {
                pending.type_name = Some(v.trim().to_string());
            } else if let Some(v) = rest.strip_prefix("Default value:") {
                pending.default = Some(v.trim().to_string());
            } else if let Some(v) = rest.strip_prefix("Acceptable values:") {
                pending.choices = Some(v.split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect());
            } else if let Some(v) = rest.strip_prefix("Acceptable value range:") {
                let v = v.trim().strip_prefix("From").unwrap_or(v.trim());
                if let Some((a, b)) = v.split_once(" to ") {
                    pending.range = Some((a.trim().to_string(), b.trim().to_string()));
                }
            }
        } else if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].to_string();
            pending = Pending::default();
        } else if let Some(sep) = line.find(" = ") {
            let value_start = start + bom + sep + 3;
            let value_end = start + bom + line.len();
            out.push((
                CfgEntry {
                    section: section.clone(),
                    key: line[..sep].trim().to_string(),
                    value: line[sep + 3..].to_string(),
                    default: pending.default.take(),
                    description: pending.description.join("\n"),
                    kind: kind_of(&pending),
                    line: idx + 1,
                },
                value_start..value_end,
            ));
            pending = Pending::default();
        } else {
            pending = Pending::default();
        }
    }
    out
}

pub fn parse_cfg(text: &str) -> Vec<CfgEntry> {
    scan(text).into_iter().map(|(e, _)| e).collect()
}

/// Valor normalizado si es valido para ese ajuste, o `invalid_value`.
pub fn validate(entry: &CfgEntry, value: &str) -> Result<String, &'static str> {
    let v = value.trim();
    if v.contains('\n') || v.contains('\r') {
        return Err("invalid_value");
    }
    match &entry.kind {
        CfgKind::Bool => match v.to_ascii_lowercase().as_str() {
            "true" => Ok("true".into()),
            "false" => Ok("false".into()),
            _ => Err("invalid_value"),
        },
        CfgKind::Int { min, max } => {
            let n: i64 = v.parse().map_err(|_| "invalid_value")?;
            if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
                return Err("invalid_value");
            }
            Ok(n.to_string())
        }
        CfgKind::Float { min, max } => {
            let n: f64 = v.parse().map_err(|_| "invalid_value")?;
            if !n.is_finite() || min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
                return Err("invalid_value");
            }
            // Se conserva la grafia escrita (sin reformatear el numero).
            Ok(v.to_string())
        }
        CfgKind::Choice(options) => options
            .iter()
            .find(|o| o.eq_ignore_ascii_case(v))
            .cloned()
            .ok_or("invalid_value"),
        CfgKind::Text => Ok(v.to_string()),
    }
}

/// Cambia solo el valor de esa clave; BOM, finales de linea y el resto quedan igual.
pub fn set_value(text: &str, section: &str, key: &str, value: &str) -> Result<String, &'static str> {
    let range = scan(text)
        .into_iter()
        .find(|(e, _)| e.section == section && e.key == key)
        .map(|(_, r)| r)
        .ok_or("not_found")?;
    if value.contains('\n') || value.contains('\r') {
        return Err("invalid_value");
    }
    let mut out = String::with_capacity(text.len() + value.len());
    out.push_str(&text[..range.start]);
    out.push_str(value);
    out.push_str(&text[range.end..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LF: &str = include_str!("fixtures/uuvr-legacy.cfg");
    const CRLF_BOM: &str = include_str!("fixtures/uuvr-legacy-crlf-bom.cfg");

    fn find<'a>(entries: &'a [CfgEntry], key: &str) -> &'a CfgEntry {
        entries.iter().find(|e| e.key == key).unwrap()
    }

    #[test]
    fn parses_real_uuvr_cfg() {
        let entries = parse_cfg(LF);
        assert_eq!(entries.len(), 13);

        let mode = find(&entries, "Camera Tracking Mode");
        assert_eq!(mode.section, "Camera");
        assert_eq!(mode.value, "RelativeMatrix");
        assert_eq!(mode.default.as_deref(), Some("RelativeMatrix"));
        assert_eq!(
            mode.kind,
            CfgKind::Choice(vec!["Absolute".into(), "RelativeMatrix".into(), "Child".into()])
        );
        assert!(mode.description.starts_with("Defines how camera tracking"));
        assert!(!mode.description.contains("##"));

        assert_eq!(
            find(&entries, "Depth Value").kind,
            CfgKind::Int { min: Some(-100), max: Some(100) }
        );
        assert_eq!(find(&entries, "Depth Value").section, "Camera Depth");
        assert_eq!(find(&entries, "Align To Horizon").kind, CfgKind::Bool);
        assert_eq!(
            find(&entries, "Camera Position Offset X").kind,
            CfgKind::Float { min: None, max: None }
        );
        assert_eq!(
            find(&entries, "VR UI Layer Override").kind,
            CfgKind::Int { min: Some(-1), max: Some(31) }
        );
        // Las mismas entradas con BOM y CRLF.
        assert_eq!(parse_cfg(CRLF_BOM), entries);
    }

    #[test]
    fn parse_handles_equals_in_value_and_unknown_type() {
        let text = "[A]\n\n## d\n# Setting type: String\n# Default value: x\nSome Key = a = b\n";
        let e = parse_cfg(text);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].key, "Some Key");
        assert_eq!(e[0].value, "a = b");
        assert_eq!(e[0].kind, CfgKind::Text);
        assert_eq!(e[0].line, 6);
    }

    #[test]
    fn validate_rules() {
        let entries = parse_cfg(LF);
        let b = find(&entries, "Align To Horizon");
        assert_eq!(validate(b, "TRUE"), Ok("true".to_string()));
        assert_eq!(validate(b, "si"), Err("invalid_value"));

        let d = find(&entries, "Depth Value");
        assert_eq!(validate(d, "101"), Err("invalid_value"));
        assert_eq!(validate(d, "-100"), Ok("-100".to_string()));
        assert_eq!(validate(d, "1.5"), Err("invalid_value"));

        let c = find(&entries, "Camera Tracking Mode");
        assert_eq!(validate(c, "absolute"), Ok("Absolute".to_string()));
        assert_eq!(validate(c, "Nope"), Err("invalid_value"));

        let f = find(&entries, "Camera Position Offset X");
        assert_eq!(validate(f, "0.25"), Ok("0.25".to_string()));
        assert_eq!(validate(f, "abc"), Err("invalid_value"));
        assert_eq!(validate(f, "NaN"), Err("invalid_value"));
    }

    #[test]
    fn set_value_preserves_bytes() {
        let out = set_value(CRLF_BOM, "Camera", "Align To Horizon", "true").unwrap();
        assert!(out.starts_with('\u{feff}'));
        assert!(out.contains("\r\n"));
        assert!(!out.replace("\r\n", "").contains('\n'));
        let a: Vec<&str> = CRLF_BOM.split("\r\n").collect();
        let b: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(a.len(), b.len());
        let diffs: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
        assert_eq!(diffs.len(), 1);
        assert_eq!(a[diffs[0]], "Align To Horizon = false");
        assert_eq!(b[diffs[0]], "Align To Horizon = true");
    }

    #[test]
    fn set_value_uses_section_and_lf() {
        let text = "[A]\nK = 1\n[B]\nK = 2";
        assert_eq!(set_value(text, "B", "K", "9").unwrap(), "[A]\nK = 1\n[B]\nK = 9");
        assert_eq!(set_value(text, "A", "K", "7").unwrap(), "[A]\nK = 7\n[B]\nK = 2");
    }

    #[test]
    fn set_value_missing_key() {
        assert_eq!(set_value(LF, "Camera", "Nope", "1"), Err("not_found"));
        assert_eq!(set_value(LF, "UI", "Align To Horizon", "true"), Err("not_found"));
    }

    #[test]
    fn set_value_rejects_line_breaks() {
        assert_eq!(set_value(LF, "Camera", "Align To Horizon", "a\nb = c"), Err("invalid_value"));
    }
}
