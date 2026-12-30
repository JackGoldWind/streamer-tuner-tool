//! Registro de arranque y cierre (`%APPDATA%/VRStreamTuner/registro.txt`). Sirve para saber por qué
//! se cerró la app: sin ventana de consola, un fallo interno no dejaría ningún rastro.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Al pasar de este tamaño se empieza un registro nuevo.
const MAX_BYTES: u64 = 64 * 1024;

pub fn path() -> PathBuf {
    crate::store::Store::default_root().join("registro.txt")
}

/// Añade una línea con fecha y número de proceso. Si no se puede escribir, se ignora.
pub fn note(text: &str) {
    note_at(&path(), text);
}

fn note_at(file: &Path, text: &str) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(file).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(file);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "{now} [{}] {text}", std::process::id());
    }
}

/// Impide que otros programas (RivaTuner y similares) metan sus ganchos en esta app: el de RTSS
/// entra en cualquier ventana y estorba a la creación de la nuestra. Solo afecta a este proceso.
pub fn block_hooks() {
    use windows::Win32::System::Threading::{SetProcessMitigationPolicy, PROCESS_MITIGATION_POLICY};
    const EXTENSION_POINT_DISABLE: PROCESS_MITIGATION_POLICY = PROCESS_MITIGATION_POLICY(6);
    let flags: u32 = 1; // DisableExtensionPoints
    let done = unsafe {
        SetProcessMitigationPolicy(EXTENSION_POINT_DISABLE, std::ptr::from_ref(&flags).cast(), size_of::<u32>())
    };
    if let Err(e) = done {
        note(&format!("no se pudieron bloquear los ganchos: {e}"));
    }
}

/// Aviso visible cuando la app no puede seguir.
pub fn alert(text: &str) {
    use windows::core::HSTRING;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Streamer Tuner Tool"), MB_ICONERROR);
    }
}

/// Apunta todo fallo interno; si es del hilo principal (la app se va a cerrar), además avisa.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("?").to_string();
        note(&format!("FALLO en «{name}»: {info}"));
        if name == "main" {
            alert(&format!("La app ha fallado y se va a cerrar. El motivo está en:\nThe app has failed and will close. The reason is in:\n\n{}", path().display()));
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_and_restarts_when_big() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("sub").join("registro.txt");
        note_at(&f, "uno");
        note_at(&f, "dos");
        let text = std::fs::read_to_string(&f).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().next().unwrap().ends_with("uno"));
        std::fs::write(&f, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        note_at(&f, "tres");
        assert_eq!(std::fs::read_to_string(&f).unwrap().lines().count(), 1);
    }
}
