//! Espera a que el navegador termine de bajar un mod. Solo mira nombres y tamaños en la carpeta
//! Descargas, y solo mientras el usuario espera uno. No borra ni mueve nada.

use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KINDS: &[&str] = &["zip", "jar", "mcpack", "mcaddon", "7z", "rar", "pak", "archive", "asi", "dll", "esp"];

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Arrived {
    name: String,
    bytes: u64,
    /// Lleva el número del mod que se pidió.
    sure: bool,
    /// Ya estaba antes de empezar a esperar.
    old: bool,
}

struct Watch {
    dir: PathBuf,
    /// Número del mod en Nexus.
    id: u64,
    before: BTreeMap<String, u64>,
    last: BTreeMap<String, u64>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

pub(crate) fn folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    // SAFETY: Windows reserva el texto y se libera después de copiarlo.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

/// Mods de la carpeta con su tamaño. Sin los que el navegador aún está escribiendo.
fn ready(dir: &Path) -> BTreeMap<String, u64> {
    let all: Vec<(String, u64)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let m = e.metadata().ok().filter(|m| m.is_file())?;
        Some((e.file_name().into_string().ok()?, m.len()))
    }).collect();
    // Firefox reserva el nombre vacío y escribe en «nombre.algo.part».
    let writing = |name: &str| {
        let stem = name.rsplit_once('.').map_or(name, |x| x.0);
        all.iter().any(|(n, _)| (n.ends_with(".part") || n.ends_with(".crdownload")) && n.starts_with(stem))
    };
    let kind = |name: &str| name.rsplit_once('.').is_some_and(|(_, e)| KINDS.contains(&e.to_lowercase().as_str()));
    all.iter().filter(|(n, size)| *size > 0 && kind(n) && !writing(n)).cloned().collect()
}

fn has_id(name: &str, id: u64) -> bool {
    id > 0 && name.rsplit_once('.').map_or(name, |x| x.0).split('-').skip(1).any(|w| w.parse() == Ok(id))
}

impl Watch {
    fn new(dir: PathBuf, id: u64) -> Self {
        let before = ready(&dir);
        Self { dir, id, last: before.clone(), before }
    }

    /// El mejor candidato: recién bajado y con su número, recién bajado, o uno de antes con su número.
    fn look(&mut self) -> Option<Arrived> {
        let now = ready(&self.dir);
        let found = now
            .iter()
            .filter_map(|(name, size)| {
                let (old, sure) = (self.before.get(name) == Some(size), has_id(name, self.id));
                // Mismo tamaño dos veces seguidas: ya terminó.
                let done = self.last.get(name) == Some(size);
                (done && (!old || sure)).then(|| Arrived { name: name.clone(), bytes: *size, sure, old })
            })
            .min_by_key(|a| (a.old, !a.sure));
        self.last = now;
        found
    }
}

/// Empieza a esperar. `id` es el número del mod en Nexus, o 0.
#[tauri::command]
pub async fn downloads_watch(id: u64) -> Result<(), String> {
    let w = tauri::async_runtime::spawn_blocking(move || folder().map(|d| Watch::new(d, id))).await.ok().flatten().ok_or("mod_no_downloads")?;
    *WATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
    Ok(())
}

#[tauri::command]
pub async fn downloads_look() -> Option<Arrived> {
    tauri::async_runtime::spawn_blocking(|| WATCH.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.look()).await.ok().flatten()
}

/// Nadie olvida la espera: solo mira la carpeta cuando la pantalla pregunta, y el archivo se pide después.
/// Ruta de uno de los que se ofrecieron, y el número del mod si lo lleva.
pub(crate) fn path_of(name: &str) -> Option<(PathBuf, Option<u64>)> {
    let w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let w = w.as_ref()?;
    w.last.contains_key(name).then(|| (w.dir.join(name), has_id(name, w.id).then_some(w.id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_until_the_browser_finishes() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let put = |n: &str, t: &str| std::fs::write(d.join(n), t).unwrap();
        put("viejo.zip", "x");
        put("foto.png", "x");
        let mut w = Watch::new(d.into(), 107);
        assert_eq!(w.look(), None);
        // Chrome y Firefox a medias.
        put("CET-107-1-37-1712345678.zip.crdownload", "xx");
        assert_eq!(w.look(), None);
        put("otro.7z", "");
        put("otro.aB3.7z.part", "xx");
        assert_eq!((w.look(), w.look()), (None, None));
        std::fs::remove_file(d.join("otro.aB3.7z.part")).unwrap();
        put("otro.7z", "xxx");
        assert_eq!(w.look(), None);
        assert_eq!(w.look().map(|a| (a.name, a.sure)), Some(("otro.7z".into(), false)));
        std::fs::rename(d.join("CET-107-1-37-1712345678.zip.crdownload"), d.join("CET-107-1-37-1712345678.zip")).unwrap();
        w.look();
        assert_eq!(w.look(), Some(Arrived { name: "CET-107-1-37-1712345678.zip".into(), bytes: 2, sure: true, old: false }));
        // Uno que ya estaba se ofrece, pero se sabe que es de antes.
        assert!(Watch::new(d.into(), 107).look().is_some_and(|a| a.old && a.sure));
        assert!(Watch::new(d.into(), 10).look().is_none());
        assert!(has_id("Spider-Man-88-2-1712345678.7z", 88) && !has_id("88.zip", 88) && !has_id("a-0.zip", 0));
    }
}
