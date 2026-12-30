//! Idioma elegido en el instalador, para que la app arranque en el mismo.

use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

/// El instalador guarda el número de idioma de Windows; el idioma va en los 10 bits bajos.
fn code(id: &str) -> Option<&'static str> {
    match id.trim().parse::<u32>().ok()? & 0x3FF {
        0x0A => Some("es"),
        0x09 => Some("en"),
        _ => None,
    }
}

/// `None` si no se instaló con el instalador.
#[tauri::command]
pub fn installer_lang() -> Option<&'static str> {
    let mut buf = [0u16; 16];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Jack Gold Wind\\Streamer Tuner Tool"),
            w!("Installer Language"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if read.is_err() {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    code(&String::from_utf16_lossy(&buf[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_language_numbers() {
        assert_eq!((code("1034"), code("2058"), code("1033")), (Some("es"), Some("es"), Some("en")));
        assert_eq!((code("1036"), code("")), (None, None));
    }

    #[test]
    #[ignore]
    fn live_installer_lang() {
        println!("idioma del instalador: {:?}", installer_lang());
    }
}
