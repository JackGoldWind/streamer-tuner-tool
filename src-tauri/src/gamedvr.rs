//! Capturas de Windows (Game DVR). Son valores del usuario en HKCU; antes de apagarlas se guarda
//! lo que había para poder volver atrás.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};

const STORE: &str = r"System\GameConfigStore";
const DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";

/// Valores anteriores; `None` = no existía.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Values {
    enabled: Option<u32>,
    capture: Option<u32>,
    background: Option<u32>,
}

const OFF: Values = Values { enabled: Some(0), capture: Some(0), background: Some(0) };

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DvrState {
    /// Capturas disponibles (Win+G, Win+Alt+R).
    pub on: bool,
    /// Grabando siempre en segundo plano: lo que de verdad gasta.
    pub background: bool,
    pub can_restore: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn get(key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let (mut v, mut size) = (0u32, 4u32);
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (rc.0 == 0).then_some(v)
}

fn put(key: &str, name: &str, value: Option<u32>) -> Result<(), &'static str> {
    let (key, name) = (wide(key), wide(name));
    let rc = unsafe {
        match &value {
            Some(v) => RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_DWORD.0,
                Some(v as *const u32 as *const _),
                4,
            ),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr())),
        }
    };
    if rc.0 == 0 || (value.is_none() && rc == ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err("io") }
}

pub struct GameDvr {
    /// Prefijo de las claves: vacío en la app, una clave propia en las pruebas.
    prefix: String,
    saved: PathBuf,
}

impl GameDvr {
    pub fn real() -> Self {
        Self { prefix: String::new(), saved: crate::store::Store::default_root().join("gamedvr.json") }
    }

    fn keys(&self) -> [(String, &'static str); 3] {
        let k = |s: &str| format!("{}{s}", self.prefix);
        [(k(STORE), "GameDVR_Enabled"), (k(DVR), "AppCaptureEnabled"), (k(DVR), "HistoricalCaptureEnabled")]
    }

    fn read(&self) -> Values {
        let [a, b, c] = self.keys().map(|(k, n)| get(&k, n));
        Values { enabled: a, capture: b, background: c }
    }

    fn write(&self, v: Values) -> Result<(), &'static str> {
        for ((k, n), v) in self.keys().into_iter().zip([v.enabled, v.capture, v.background]) {
            put(&k, n, v)?;
        }
        Ok(())
    }

    fn previous(path: &Path) -> Option<Values> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    pub fn state(&self) -> DvrState {
        let v = self.read();
        // Sin valor, Windows las trata como encendidas; el segundo plano, como apagado.
        let on = v.enabled != Some(0) && v.capture != Some(0);
        DvrState { on, background: on && v.background == Some(1), can_restore: Self::previous(&self.saved).is_some() }
    }

    pub fn turn_off(&self) -> Result<(), &'static str> {
        let before = self.read();
        if before == OFF {
            return Ok(());
        }
        std::fs::create_dir_all(self.saved.parent().ok_or("io")?).map_err(|_| "io")?;
        let data = serde_json::to_vec(&before).map_err(|_| "io")?;
        crate::changes::write_atomic(&self.saved, &data).map_err(|_| "io")?;
        self.write(OFF).inspect_err(|_| {
            let _ = self.write(before);
        })
    }

    pub fn restore(&self) -> Result<(), &'static str> {
        self.write(Self::previous(&self.saved).ok_or("not_found")?)?;
        std::fs::remove_file(&self.saved).map_err(|_| "io")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    /// Usa una clave propia de prueba, nunca los ajustes reales de Windows.
    #[test]
    fn off_and_back() {
        let root = format!(r"Software\VRStreamTunerTest{}", std::process::id());
        let t = tempfile::tempdir().unwrap();
        let d = GameDvr { prefix: format!("{root}\\"), saved: t.path().join("g.json") };
        assert_eq!(d.state(), DvrState { on: true, background: false, can_restore: false });
        put(&d.keys()[0].0, "GameDVR_Enabled", Some(1)).unwrap();
        put(&d.keys()[2].0, "HistoricalCaptureEnabled", Some(1)).unwrap();
        let before = d.read();
        assert!(d.state().background);
        d.turn_off().unwrap();
        d.turn_off().unwrap(); // repetir no pisa los valores guardados
        assert_eq!(d.state(), DvrState { on: false, background: false, can_restore: true });
        d.restore().unwrap();
        assert_eq!((d.read(), d.state().can_restore), (before, false));
        assert_eq!(d.restore(), Err("not_found"));
        let key = wide(&root);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())).ok().unwrap() };
    }
}
