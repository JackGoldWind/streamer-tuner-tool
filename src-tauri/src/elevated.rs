//! Ayudante con permiso de administrador. Solo se eleva escribir
//! `HKLM\SOFTWARE\Khronos\OpenXR\1\ActiveRuntime`, abrir Stuttometer (`stutter.rs`) y los
//! ajustes de NVIDIA de un juego (`nvidia.rs`).
use serde::Serialize;

pub const ARG_SET_OPENXR: &str = "--set-openxr-runtime";

#[derive(Debug, PartialEq, Serialize)]
pub enum ElevError {
    NotAvailable,
    Missing,
    Cancelled,
    Failed(i32),
}

/// Comprueba que `path` sea un manifiesto listado en `available` (sin distinguir
/// mayúsculas) y que exista. Sin comillas, NUL ni cadena vacía: nunca llegan a la
/// línea de órdenes del proceso elevado. El disco solo se mira si está en la lista.
pub fn validate_target(path: &str, available: &[String], exists: impl Fn(&str) -> bool) -> Result<(), ElevError> {
    match_target(path, available, exists).map(|_| ())
}

/// Busca `path` en la lista una sola vez y devuelve la entrada tal como está escrita
/// en el registro; la existencia se comprueba sobre esa entrada, que es la que se escribe.
fn match_target<'a>(
    path: &str,
    available: &'a [String],
    exists: impl Fn(&str) -> bool,
) -> Result<&'a String, ElevError> {
    if path.is_empty() || path.contains(['"', '\0']) {
        return Err(ElevError::NotAvailable);
    }
    let wanted = path.to_lowercase();
    let entry = available
        .iter()
        .find(|a| !a.contains(['"', '\0']) && a.to_lowercase() == wanted)
        .ok_or(ElevError::NotAvailable)?;
    if exists(entry) { Ok(entry) } else { Err(ElevError::Missing) }
}

/// Un único argumento entre comillas para la línea de órdenes de Windows. La ruta ya
/// no lleva comillas; las barras finales se duplican para no escapar la de cierre.
pub fn quote_arg(path: &str) -> String {
    let trailing = path.len() - path.trim_end_matches('\\').len();
    format!("\"{path}{}\"", "\\".repeat(trailing))
}

fn file_exists(p: &str) -> bool {
    std::path::Path::new(p).is_file()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lado elevado. `Some(código)` solo si `args[1]` es la bandera; entonces exige
/// exactamente `[exe, bandera, ruta]`, vuelve a leer `AvailableRuntimes` y escribe
/// `ActiveRuntime`. 0 = bien, 2 = no válido, 3 = fallo al escribir.
pub fn run_elevated(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(ARG_SET_OPENXR) {
        return None;
    }
    let [_, _, path] = args else { return Some(2) };
    let available = crate::vrenv::read_available_runtimes();
    // Se escribe la entrada tal como figura en el registro, no el texto recibido.
    let Ok(entry) = match_target(path, &available, file_exists) else { return Some(2) };
    Some(if write_active_runtime(entry) { 0 } else { 3 })
}

/// Igual que `run_elevated` pero con el argv crudo del sistema: si es una invocación
/// elevada y algún argumento no es UTF-8 válido, sale con 2 sin convertir nada.
pub fn run_elevated_os(args: &[std::ffi::OsString]) -> Option<i32> {
    if args.get(1).map(|a| a.as_os_str()) != Some(std::ffi::OsStr::new(ARG_SET_OPENXR)) {
        return None;
    }
    let Some(strings) = args.iter().map(|a| a.to_str().map(str::to_owned)).collect::<Option<Vec<_>>>()
    else {
        return Some(2);
    };
    run_elevated(&strings)
}

/// Escribe `ActiveRuntime` (REG_SZ) abriendo la clave solo con `KEY_SET_VALUE`.
fn write_active_runtime(value: &str) -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ,
    };
    let key = wide(crate::vrenv::OPENXR_KEY);
    let mut hkey = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), None, KEY_SET_VALUE, &mut hkey)
    };
    if rc.0 != 0 {
        return false;
    }
    // REG_SZ en bytes, con el NUL final incluido.
    let data: Vec<u8> = wide(value).iter().flat_map(|c| c.to_le_bytes()).collect();
    let rc = unsafe { RegSetValueExW(hkey, w!("ActiveRuntime"), None, REG_SZ, Some(&data)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    rc.0 == 0
}

/// Programa abierto con permiso de administrador.
pub struct Elevated(isize);

impl Elevated {
    /// Espera a que termine; `None` si no se pudo saber su código de salida.
    pub fn wait(&self) -> Option<i32> {
        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
        let h = HANDLE(self.0 as *mut _);
        let mut code = u32::MAX;
        let waited = unsafe { WaitForSingleObject(h, INFINITE) };
        (waited == WAIT_OBJECT_0 && unsafe { GetExitCodeProcess(h, &mut code) }.is_ok()).then_some(code as i32)
    }
}

impl Drop for Elevated {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as *mut _));
        }
    }
}

/// Abre `exe` con UAC (`runas`), con su ventana a la vista o sin ella. `params` ya debe ir entre comillas donde haga falta.
pub fn launch_elevated(exe: &std::path::Path, params: &str, visible: bool) -> Result<Elevated, ElevError> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

    let exe_w = wide_os(exe.as_os_str());
    let params = wide(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: if visible { SW_SHOWNORMAL.0 } else { SW_HIDE.0 },
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return Err(ElevError::Cancelled);
        }
        return Err(ElevError::Failed(e.code().0));
    }
    if info.hProcess.is_invalid() {
        return Err(ElevError::Failed(-1));
    }
    Ok(Elevated(info.hProcess.0 as isize))
}

/// Lado normal: valida sin elevar y, si vale, relanza el exe actual con UAC (`runas`)
/// solo para `--set-openxr-runtime "<ruta>"`; espera y traduce su código de salida.
pub fn request_set_openxr(path: &str) -> Result<(), ElevError> {
    let available = crate::vrenv::read_available_runtimes();
    validate_target(path, &available, file_exists)?;
    let exe = std::env::current_exe().map_err(|_| ElevError::Failed(-1))?;
    let process = launch_elevated(&exe, &format!("{ARG_SET_OPENXR} {}", quote_arg(path)), false)?;
    match process.wait().ok_or(ElevError::Failed(-1))? {
        0 => Ok(()),
        2 => Err(ElevError::NotAvailable),
        other => Err(ElevError::Failed(other)),
    }
}

fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VD: &str = r"C:\Program Files\Virtual Desktop Streamer\OpenXR\virtualdesktop-openxr.json";

    fn list() -> Vec<String> {
        vec![VD.to_string(), r"C:\Steam\steamxr_win64.json".to_string()]
    }

    #[test]
    fn validate_accepts_listed_existing_case_insensitive() {
        assert_eq!(validate_target(VD, &list(), |_| true), Ok(()));
        let upper = VD.to_uppercase();
        assert_eq!(validate_target(&upper, &list(), |_| true), Ok(()));
    }

    #[test]
    fn validate_rejects_unlisted() {
        assert_eq!(validate_target(r"C:\evil\x.json", &list(), |_| true), Err(ElevError::NotAvailable));
    }

    #[test]
    fn validate_rejects_listed_but_missing() {
        assert_eq!(validate_target(VD, &list(), |_| false), Err(ElevError::Missing));
    }

    #[test]
    fn validate_rejects_empty_and_quotes() {
        assert_eq!(validate_target("", &list(), |_| true), Err(ElevError::NotAvailable));
        let quoted = format!("{VD}\" --otra");
        let with_quote = vec![quoted.clone()];
        assert_eq!(validate_target(&quoted, &with_quote, |_| true), Err(ElevError::NotAvailable));
        let nul = format!("{VD}\0");
        assert_eq!(validate_target(&nul, &[nul.clone()], |_| true), Err(ElevError::NotAvailable));
    }

    #[test]
    fn validate_does_not_check_disk_for_unlisted() {
        let checked = std::cell::Cell::new(false);
        let _ = validate_target(r"C:\evil\x.json", &list(), |_| {
            checked.set(true);
            true
        });
        assert!(!checked.get());
    }

    #[test]
    fn quote_arg_wraps_and_escapes_trailing_backslashes() {
        assert_eq!(quote_arg(VD), format!("\"{VD}\""));
        assert_eq!(quote_arg(r"C:\a b\"), r#""C:\a b\\""#);
    }

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn run_elevated_none_without_flag() {
        assert_eq!(run_elevated(&args(&["app.exe"])), None);
        assert_eq!(run_elevated(&args(&["app.exe", "--otra", VD])), None);
        assert_eq!(run_elevated(&args(&[])), None);
    }

    #[test]
    fn run_elevated_invalid_shape_is_2() {
        // Con la bandera pero sin ruta, o con argumentos de más: no válido, sin tocar nada.
        assert_eq!(run_elevated(&args(&["app.exe", ARG_SET_OPENXR])), Some(2));
        assert_eq!(run_elevated(&args(&["app.exe", ARG_SET_OPENXR, VD, "x"])), Some(2));
        assert_eq!(run_elevated(&args(&["app.exe", ARG_SET_OPENXR, ""])), Some(2));
    }

    #[test]
    fn match_target_checks_existence_on_listed_spelling() {
        // Se recibe en mayúsculas; el disco se mira con la ruta tal como está en la lista.
        let seen = std::cell::RefCell::new(Vec::new());
        let upper = VD.to_uppercase();
        let available = list();
        let got = match_target(&upper, &available, |p| {
            seen.borrow_mut().push(p.to_string());
            true
        });
        assert_eq!(got, Ok(&available[0]));
        assert_eq!(*seen.borrow(), vec![VD.to_string()]);
    }

    #[test]
    fn run_elevated_os_rejects_non_utf8() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let bad = OsString::from_wide(&[b'C' as u16, 0xD800]);
        let argv = vec![OsString::from("app.exe"), OsString::from(ARG_SET_OPENXR), bad.clone()];
        assert_eq!(run_elevated_os(&argv), Some(2));
        // Sin la bandera no es una invocación elevada, aunque haya argumentos raros.
        assert_eq!(run_elevated_os(&[OsString::from("app.exe"), bad]), None);
        assert_eq!(run_elevated_os(&[OsString::from("app.exe")]), None);
    }
}
