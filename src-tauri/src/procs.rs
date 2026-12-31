//! Procesos en marcha: resolver el PID de un exe y listar los que tienen ventana.

use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct WindowedProcess {
    pub pid: u32,
    pub exe: String,
    pub title: String,
}

/// Primer PID cuyo nombre coincide con `exe` (sin distinguir mayúsculas).
pub fn find_pid(procs: &[(u32, String)], exe: &str) -> Option<u32> {
    procs.iter().find(|(_, n)| n.eq_ignore_ascii_case(exe)).map(|(pid, _)| *pid)
}

/// Une ventanas `(pid, título)` con el nombre del exe: sin títulos vacíos, sin el
/// propio proceso, un solo registro por PID (el primero).
pub fn pick_windowed(
    windows: Vec<(u32, String)>,
    exe_of: impl Fn(u32) -> Option<String>,
    own_pid: u32,
) -> Vec<WindowedProcess> {
    let mut out: Vec<WindowedProcess> = Vec::new();
    for (pid, title) in windows {
        if pid == own_pid || title.trim().is_empty() || out.iter().any(|w| w.pid == pid) {
            continue;
        }
        if let Some(exe) = exe_of(pid) {
            out.push(WindowedProcess { pid, exe, title });
        }
    }
    out
}

fn running_processes() -> Vec<(u32, String)> {
    let Ok(mut sys) = System::new() else { return Vec::new() };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys.processes()
        .iter()
        .map(|(pid, p)| (pid.as_u32(), p.name().to_string_lossy().into_owned()))
        .collect()
}

/// PID del proceso con ese nombre de exe, si está en marcha.
pub fn resolve_pid(exe: &str) -> Option<u32> {
    find_pid(&running_processes(), exe)
}

/// Tics del muestreador entre búsquedas por nombre mientras el juego no está (1 por segundo).
pub const RESOLVE_EVERY_TICKS: u32 = 5;

/// Consulta de procesos en marcha (inyectable para las pruebas).
pub trait ProcLookup: Send {
    /// Nombre del exe de ese PID, si sigue en marcha.
    fn name_of(&mut self, pid: u32) -> Option<String>;
    /// PID de un proceso con ese nombre de exe (sin distinguir mayúsculas).
    fn find(&mut self, exe: &str) -> Option<u32>;
}

/// Consulta real con sysinfo.
pub struct SysLookup {
    sys: System,
}

impl SysLookup {
    pub fn new() -> Option<Self> {
        Some(Self { sys: System::new().ok()? })
    }
}

impl ProcLookup for SysLookup {
    fn name_of(&mut self, pid: u32) -> Option<String> {
        let pid = Pid::from_u32(pid);
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        Some(self.sys.process(pid)?.name().to_string_lossy().into_owned())
    }

    fn find(&mut self, exe: &str) -> Option<u32> {
        find_pid(&running_processes(), exe)
    }
}

/// Juego vigilado: si su PID desaparece (o lo reutiliza otro programa), lo vuelve
/// a buscar por nombre de exe cada `RESOLVE_EVERY_TICKS` tics.
#[derive(Default)]
pub struct GameTracker {
    exe: Option<String>,
    pid: Option<u32>,
    idle: u32,
}

impl GameTracker {
    pub fn set(&mut self, exe: Option<&str>, pid: Option<u32>) {
        self.exe = exe.map(str::to_owned);
        self.pid = pid;
        // Sin PID conocido se busca ya en el primer tic.
        self.idle = RESOLVE_EVERY_TICKS - 1;
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn exe(&self) -> Option<&str> {
        self.exe.as_deref()
    }

    /// `Some(nuevo_pid)` cuando cambia el PID que hay que vigilar; `None` si sigue igual.
    pub fn tick(&mut self, lookup: &mut dyn ProcLookup) -> Option<Option<u32>> {
        let exe = self.exe.as_deref()?;
        if let Some(pid) = self.pid {
            if lookup.name_of(pid).is_some_and(|n| n.eq_ignore_ascii_case(exe)) {
                return None;
            }
            self.pid = None;
            self.idle = 0;
            return Some(None);
        }
        self.idle += 1;
        if self.idle < RESOLVE_EVERY_TICKS {
            return None;
        }
        self.idle = 0;
        let found = lookup.find(exe)?;
        self.pid = Some(found);
        Some(Some(found))
    }
}

/// Ventanas visibles de primer nivel con título, una por proceso.
pub fn list_windowed_processes() -> Vec<WindowedProcess> {
    let procs = running_processes();
    let exe_of = |pid: u32| procs.iter().find(|(p, _)| *p == pid).map(|(_, n)| n.clone());
    pick_windowed(enum_windows(), exe_of, std::process::id())
}

fn enum_windows() -> Vec<(u32, String)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<(u32, String)>) };
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let mut buf = [0u16; 256];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
            if n > 0 {
                let mut pid = 0u32;
                unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
                out.push((pid, String::from_utf16_lossy(&buf[..n as usize])));
            }
        }
        BOOL(1)
    }

    let mut found: Vec<(u32, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Tamaño de dibujo de la ventana más grande de ese proceso. `None` si no tiene o está minimizada.
pub fn window_size(pid: u32) -> Option<(u32, u32)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClientRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible};

    struct Search {
        pid: u32,
        best: (u32, u32),
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let s = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == s.pid && unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } {
            let mut r = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut r) }.is_ok() {
                let size = (r.right.max(0) as u32, r.bottom.max(0) as u32);
                if size.0 * size.1 > s.best.0 * s.best.1 {
                    s.best = size;
                }
            }
        }
        BOOL(1)
    }
    let mut s = Search { pid, best: (0, 0) };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut s as *mut _ as isize));
    }
    (s.best.0 >= 320 && s.best.1 >= 240).then_some(s.best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_pid_is_case_insensitive_and_first() {
        let p = vec![(1, "a.exe".to_string()), (7, "Game.exe".into()), (9, "game.exe".into())];
        assert_eq!(find_pid(&p, "GAME.EXE"), Some(7));
        assert_eq!(find_pid(&p, "none.exe"), None);
    }

    /// Mira las ventanas de este PC: solo imprime tamaños.
    #[test]
    #[ignore]
    fn live_window_sizes() {
        let sizes: Vec<_> = list_windowed_processes().iter().map(|p| (p.exe.clone(), window_size(p.pid))).collect();
        println!("{sizes:?}");
        assert!(sizes.iter().any(|(_, s)| s.is_some()));
        assert_eq!(window_size(0), None);
    }

    /// Procesos simulados: (pid, nombre); cuenta las búsquedas por nombre.
    struct FakeLookup {
        procs: Vec<(u32, String)>,
        finds: u32,
    }
    impl ProcLookup for FakeLookup {
        fn name_of(&mut self, pid: u32) -> Option<String> {
            self.procs.iter().find(|(p, _)| *p == pid).map(|(_, n)| n.clone())
        }
        fn find(&mut self, exe: &str) -> Option<u32> {
            self.finds += 1;
            find_pid(&self.procs, exe)
        }
    }

    #[test]
    fn tracker_keeps_live_pid_without_searching() {
        let mut l = FakeLookup { procs: vec![(10, "Game.exe".into())], finds: 0 };
        let mut t = GameTracker::default();
        t.set(Some("game.exe"), Some(10));
        assert_eq!(t.tick(&mut l), None);
        assert_eq!(l.finds, 0);
        assert_eq!(t.pid(), Some(10));
    }

    #[test]
    fn tracker_reresolves_restarted_game() {
        let mut l = FakeLookup { procs: vec![(10, "game.exe".into())], finds: 0 };
        let mut t = GameTracker::default();
        t.set(Some("game.exe"), Some(10));
        // El juego se cierra: el PID desaparece y se informa una vez.
        l.procs.clear();
        assert_eq!(t.tick(&mut l), Some(None));
        assert_eq!(t.pid(), None);
        // Mientras no vuelve, no se informa de nada nuevo.
        for _ in 0..RESOLVE_EVERY_TICKS * 2 {
            assert_eq!(t.tick(&mut l), None);
        }
        // El juego vuelve con otro PID: se encuentra en la siguiente búsqueda.
        l.procs.push((77, "game.exe".into()));
        let mut got = None;
        for _ in 0..RESOLVE_EVERY_TICKS {
            if let Some(p) = t.tick(&mut l) {
                got = Some(p);
                break;
            }
        }
        assert_eq!(got, Some(Some(77)));
        assert_eq!(t.pid(), Some(77));
    }

    #[test]
    fn tracker_detects_reused_pid_and_throttles_search() {
        // El PID lo reutiliza otro programa: el juego ya no está.
        let mut l = FakeLookup { procs: vec![(10, "notepad.exe".into())], finds: 0 };
        let mut t = GameTracker::default();
        t.set(Some("game.exe"), Some(10));
        assert_eq!(t.tick(&mut l), Some(None));
        for _ in 0..RESOLVE_EVERY_TICKS * 3 {
            t.tick(&mut l);
        }
        assert!(l.finds <= 4, "búsquedas={}", l.finds);
    }

    #[test]
    fn tracker_without_game_does_nothing() {
        let mut l = FakeLookup { procs: vec![(10, "game.exe".into())], finds: 0 };
        let mut t = GameTracker::default();
        assert_eq!(t.tick(&mut l), None);
        t.set(None, None);
        assert_eq!(t.tick(&mut l), None);
        assert_eq!(l.finds, 0);
    }

    #[test]
    fn pick_windowed_filters_and_dedupes() {
        let wins = vec![
            (10, "Juego".to_string()),
            (10, "Otra ventana".into()),
            (20, "   ".into()),
            (30, "Propia".into()),
            (40, "Sin exe".into()),
            (50, "Editor".into()),
        ];
        let exe_of = |pid: u32| match pid {
            10 => Some("game.exe".to_string()),
            20 => Some("empty.exe".into()),
            30 => Some("me.exe".into()),
            50 => Some("edit.exe".into()),
            _ => None,
        };
        let r = pick_windowed(wins, exe_of, 30);
        let got: Vec<_> = r.iter().map(|w| (w.pid, w.exe.as_str(), w.title.as_str())).collect();
        assert_eq!(got, [(10, "game.exe", "Juego"), (50, "edit.exe", "Editor")]);
    }
}
