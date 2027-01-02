//! Ajustes que los juegos de Unity guardan en el Registro, en `HKCU\Software\Empresa\Juego`.
//! Se leen como si fueran un archivo, con una línea `"Nombre"="valor"` por ajuste, y solo se
//! escriben los que ya están, con su mismo tipo y tamaño. Unity añade `_h` y un número a cada nombre:
//! lo que no lo lleva no es suyo y ni se enseña.

use std::path::Path;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_VALUE_TYPE};

/// Delante de la clave, donde en los demás juegos va la ruta del archivo.
pub const ROOT: &str = r"HKCU\Software\";
const MAX_VALUES: u32 = 4000;
const MAX_DATA: usize = 512;

#[derive(Debug, Clone, PartialEq)]
struct Value {
    full: String,
    kind: u32,
    data: Vec<u8>,
}

/// La clave de un juego según su `app.info`: primera línea, la empresa; segunda, el juego.
pub fn key_of(app_info: &str) -> Option<String> {
    let mut lines = app_info.trim_start_matches('\u{feff}').lines().map(str::trim);
    let (company, game) = (lines.next()?, lines.next()?);
    let fine = |s: &str| !s.is_empty() && s.len() <= 120 && !s.contains(['\\', '/']) && !s.chars().any(char::is_control);
    let system = ["microsoft", "classes", "policies", "wow6432node"].contains(&company.to_lowercase().as_str());
    (fine(company) && fine(game) && !system).then(|| format!("{ROOT}{company}\\{game}"))
}

/// La clave del juego de Unity instalado en esa carpeta.
pub fn of_game(dir: &Path) -> Option<String> {
    let inside = |p: &Path| std::fs::read_dir(p).map(|d| d.flatten().take(300).map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>()).unwrap_or_default();
    let info = |p: &Path| inside(p).into_iter().filter(|d| d.to_string_lossy().ends_with("_Data")).find_map(|d| std::fs::read_to_string(d.join("app.info")).ok());
    key_of(&info(dir).or_else(|| inside(dir).iter().find_map(|d| info(d)))?)
}

/// Nombre sin lo que añade Unity. Los suyos propios (`unity.…`) identifican al usuario.
fn name(full: &str) -> Option<&str> {
    let (name, n) = full.rsplit_once("_h")?;
    let fine = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !name.is_empty() && !name.contains(['"', '\n', '\r']);
    let low = name.to_lowercase();
    // Medidas que apunta la propia ventana, marcas del juego y cosas del jugador.
    let own = low.starts_with("screenmanager") && ["default", "refreshrate", "window", "stereo"].iter().any(|w| low.contains(w));
    let other = ["unity.", "achievement", "ach_", "stat_", "ranking", "highscore", "progress", "firstrun", "first_run", "onboarding", "migration", "initialized", "save"].iter().any(|w| low.contains(w));
    let long_number = low.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() > 9);
    (fine && !own && !other && !long_number).then_some(name)
}

/// Unity guarda los enteros en 4 bytes, los decimales en 8 y los textos acabados en cero.
fn shown(v: &Value) -> Option<String> {
    if v.kind == REG_DWORD.0 {
        return match v.data.len() {
            4 => Some(i32::from_le_bytes(v.data[..].try_into().ok()?).to_string()),
            8 => Some(f64::from_le_bytes(v.data[..].try_into().ok()?)).filter(|n| n.is_finite()).map(|n| format!("{n:?}")),
            _ => None,
        };
    }
    let text = std::str::from_utf8(v.data.strip_suffix(&[0])?).ok()?;
    (v.kind == REG_BINARY.0 && !text.contains(['"', '\n', '\r', '\0'])).then(|| text.to_string())
}

fn bytes(v: &Value, new: &str) -> Option<Vec<u8>> {
    Some(match (v.kind == REG_DWORD.0, v.data.len()) {
        (true, 4) => new.parse::<i32>().ok()?.to_le_bytes().to_vec(),
        (true, 8) => new.parse::<f64>().ok()?.to_le_bytes().to_vec(),
        (true, _) => return None,
        (false, _) => new.bytes().chain([0]).collect(),
    })
}

fn text_of(all: &[Value]) -> String {
    all.iter().filter_map(|v| Some(format!("\"{}\"=\"{}\"\n", name(&v.full)?, shown(v)?))).collect()
}

/// Lo que hay que escribir para que el Registro diga ese texto.
fn changes(all: &[Value], text: &str) -> Option<Vec<Value>> {
    let listed: Vec<(&Value, &str, String)> = all.iter().filter_map(|v| Some((v, name(&v.full)?, shown(v)?))).collect();
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() != listed.len() {
        return None;
    }
    let mut out = Vec::new();
    for ((v, name, old), line) in listed.into_iter().zip(lines) {
        let new = line.strip_prefix(&format!("\"{name}\"=\""))?.strip_suffix('"')?;
        if new != old {
            out.push(Value { data: bytes(v, new)?, ..v.clone() });
        }
    }
    Some(out)
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: la clave la abrió `open` y solo se cierra aquí.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn open(path: &str, write: bool) -> Option<Key> {
    let sub = path.strip_prefix(r"HKCU\").filter(|_| path.starts_with(ROOT))?;
    let mut key = HKEY::default();
    // SAFETY: las cadenas viven durante la llamada y Windows rellena `key`.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(sub), None, if write { KEY_READ | KEY_SET_VALUE } else { KEY_READ }, &mut key) };
    (rc == ERROR_SUCCESS).then_some(Key(key))
}

fn values(key: &Key) -> Vec<Value> {
    let mut out = Vec::new();
    for i in 0..MAX_VALUES {
        let (mut name, mut data) = ([0u16; 512], [0u8; MAX_DATA]);
        let (mut n, mut size, mut kind) = (name.len() as u32, data.len() as u32, 0u32);
        // SAFETY: cada puntero señala a un espacio propio y se dice su tamaño.
        let rc = unsafe { RegEnumValueW(key.0, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut size)) };
        if rc == ERROR_MORE_DATA {
            continue;
        }
        if rc != ERROR_SUCCESS {
            break;
        }
        out.push(Value { full: String::from_utf16_lossy(&name[..n as usize]), kind, data: data[..size as usize].to_vec() });
    }
    // Windows no promete un orden.
    out.sort_by(|a, b| a.full.cmp(&b.full));
    out
}

/// Los ajustes de esa clave, como texto. `None` si el juego aún no ha guardado nada.
pub fn read(path: &str) -> Option<String> {
    Some(text_of(&values(&open(path, false)?))).filter(|t| !t.is_empty())
}

pub fn write(path: &str, text: &str) -> Option<()> {
    let key = open(path, true)?;
    for v in changes(&values(&key), text)? {
        // SAFETY: la clave está abierta para escribir y los datos viven durante la llamada.
        let rc = unsafe { RegSetValueExW(key.0, &HSTRING::from(v.full.as_str()), None, REG_VALUE_TYPE(v.kind), Some(&v.data)) };
        if rc != ERROR_SUCCESS {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(full: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Value {
        Value { full: full.into(), kind: kind.0, data: data.to_vec() }
    }

    #[test]
    fn says_what_unity_keeps_and_changes_only_that() {
        let all = [
            v("Calidad alta_h1", REG_DWORD, &3i32.to_le_bytes()),
            v("Volumen_h22", REG_DWORD, &0.5f64.to_le_bytes()),
            v("Idioma_h3", REG_BINARY, b"es\0"),
            v("unity.cloud_userid_h4", REG_BINARY, b"abc\0"),
            v("Screenmanager Stereo 3D_h5", REG_DWORD, &1i32.to_le_bytes()),
            v("Marca.76561190000000000.total_h6", REG_DWORD, &1i32.to_le_bytes()),
            v("DeOtro", REG_DWORD, &1i32.to_le_bytes()),
        ];
        let text = text_of(&all);
        assert_eq!(text, "\"Calidad alta\"=\"3\"\n\"Volumen\"=\"0.5\"\n\"Idioma\"=\"es\"\n");
        assert_eq!(changes(&all, &text), Some(vec![]));
        let new = changes(&all, &text.replace("\"3\"", "\"-1\"").replace("0.5", "1.0").replace("\"es\"", "\"en\"")).unwrap();
        assert_eq!(new, [v("Calidad alta_h1", REG_DWORD, &(-1i32).to_le_bytes()), v("Volumen_h22", REG_DWORD, &1f64.to_le_bytes()), v("Idioma_h3", REG_BINARY, b"en\0")]);
        for bad in [text.replace("\"3\"", "\"3.5\""), text.replace("Idioma", "Otro"), text.replace("\"Volumen\"=\"0.5\"\n", "")] {
            assert_eq!(changes(&all, &bad), None);
        }
    }

    #[test]
    fn finds_the_key_of_a_game() {
        assert_eq!(key_of("\u{feff}Una Empresa\r\nEl Juego\r\n").as_deref(), Some(r"HKCU\Software\Una Empresa\El Juego"));
        for bad in ["Microsoft\nWindows", "a", "a\\b\nc", "\nx"] {
            assert_eq!(key_of(bad), None, "{bad}");
        }
        assert!(open(r"HKLM\Software\x", false).is_none());
    }
}
