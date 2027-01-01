//! FPS del juego plano leído de la memoria compartida de RTSS (`RTSSSharedMemoryV2`).
//! Diseño propio a partir del diseño público de `RTSSSharedMemory.h`.
use super::Source;
use windows::core::w;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    MEMORY_BASIC_INFORMATION,
};

const SIGNATURE: u32 = 0x5254_5353; // 'RTSS'
const MIN_VERSION: u32 = 0x0002_0000;
const NAME_LEN: usize = 260;
// Desplazamientos dentro de la entrada de app (versión 2.x).
const OFF_PID: usize = 0;
const OFF_NAME: usize = 4;
const OFF_TIME0: usize = 268;
const OFF_TIME1: usize = 272;
const OFF_FRAMES: usize = 276;
const OFF_FRAME_TIME: usize = 280;
const MIN_ENTRY_SIZE: usize = OFF_FRAME_TIME + 4;

/// Entrada de una aplicación que RTSS está siguiendo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub pid: u32,
    pub name: String,
    pub time0: u32,
    pub time1: u32,
    pub frames: u32,
    /// Duración del último fotograma en microsegundos.
    pub frame_time: u32,
}

/// FPS = 1000 * frames / (t1 - t0), con los tiempos en ms de `GetTickCount` (aritmética
/// envolvente, igual que `is_stale`). `None` si la ventana es nula o negativa.
pub fn fps_from_counters(frames: u32, t0: u32, t1: u32) -> Option<f32> {
    let dt = t1.wrapping_sub(t0) as i32;
    if dt <= 0 {
        return None;
    }
    Some(1000.0 * frames as f32 / dt as f32)
}

/// Una entrada cuyo `dwTime1` no se actualiza desde hace más de esto (ms) está caducada
/// (el juego se colgó, perdió el foco o RTSS dejó de seguirlo).
const STALE_MS: i32 = 2000;

/// ¿La entrada está caducada? `now` es `GetTickCount()`. Se compara con aritmética
/// envolvente: el contador da la vuelta cada ~49,7 días. Un `time1` ligeramente por
/// delante de `now` (escrito justo tras leer el reloj) no está caducado.
pub fn is_stale(time1: u32, now: u32) -> bool {
    (now.wrapping_sub(time1) as i32) > STALE_MS
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

/// Interpreta el bloque de memoria compartida y devuelve las entradas con PID.
pub fn parse_entries(buf: &[u8]) -> Option<Vec<AppEntry>> {
    if u32_at(buf, 0)? != SIGNATURE || u32_at(buf, 4)? < MIN_VERSION {
        return None;
    }
    let entry_size = u32_at(buf, 8)? as usize;
    let arr_offset = u32_at(buf, 12)? as usize;
    let arr_size = u32_at(buf, 16)? as usize;
    if entry_size < MIN_ENTRY_SIZE {
        return None;
    }
    let mut out = Vec::new();
    for i in 0..arr_size {
        let base = arr_offset.checked_add(i.checked_mul(entry_size)?)?;
        if base.checked_add(entry_size)? > buf.len() {
            break;
        }
        let pid = u32_at(buf, base + OFF_PID)?;
        if pid == 0 {
            continue;
        }
        let raw = &buf[base + OFF_NAME..base + OFF_NAME + NAME_LEN];
        let end = raw.iter().position(|&c| c == 0).unwrap_or(NAME_LEN);
        out.push(AppEntry {
            pid,
            name: String::from_utf8_lossy(&raw[..end]).into_owned(),
            time0: u32_at(buf, base + OFF_TIME0)?,
            time1: u32_at(buf, base + OFF_TIME1)?,
            frames: u32_at(buf, base + OFF_FRAMES)?,
            frame_time: u32_at(buf, base + OFF_FRAME_TIME)?,
        });
    }
    Some(out)
}

/// Copia la memoria compartida de RTSS (solo lectura). `None` si RTSS no corre.
fn snapshot() -> Option<Vec<u8>> {
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ.0, false, w!("RTSSSharedMemoryV2")).ok()?;
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        let result = if view.Value.is_null() {
            None
        } else {
            let mut info = MEMORY_BASIC_INFORMATION::default();
            let n = VirtualQuery(
                Some(view.Value),
                &mut info,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            );
            let data = if n == 0 {
                None
            } else {
                let slice = std::slice::from_raw_parts(view.Value as *const u8, info.RegionSize);
                Some(slice.to_vec())
            };
            let _ = UnmapViewOfFile(view);
            data
        };
        let _ = CloseHandle(handle);
        result
    }
}

/// Entradas que RTSS sigue ahora mismo (para diagnóstico).
pub fn current_entries() -> Option<Vec<AppEntry>> {
    parse_entries(&snapshot()?)
}

#[derive(Default)]
pub struct RtssSource {
    exe: Option<String>,
    pid: Option<u32>,
}

impl RtssSource {
    pub fn new() -> Self {
        Self::default()
    }
}

fn read_from(entries: &[AppEntry], pid: u32, now: u32) -> Option<(f32, f32)> {
    let e = entries.iter().find(|e| e.pid == pid)?;
    if is_stale(e.time1, now) {
        return None;
    }
    let fps = fps_from_counters(e.frames, e.time0, e.time1)?;
    Some((fps, e.frame_time as f32 / 1000.0))
}

/// Programas que RTSS puede seguir y no son juegos. En minúsculas.
const NOT_GAMES: [&str; 8] =
    ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "discord.exe", "vesktop.exe", "streamer-tuner-tool.exe"];

fn exe_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn is_game(e: &AppEntry) -> bool {
    let exe = exe_of(&e.name).to_lowercase();
    crate::roles::classify(&exe, None) == crate::model::Role::Other && !NOT_GAMES.contains(&exe.as_str())
}

/// Juego en primer plano, para medir aunque no se haya elegido ninguno. Al cambiar de ventana
/// sigue con el mismo juego mientras dé datos.
#[derive(Default)]
pub struct Foreground {
    pid: Option<u32>,
}

impl Foreground {
    fn pick(&mut self, entries: &[AppEntry], front: u32, now: u32) -> Option<(String, f32)> {
        if entries.iter().any(|e| e.pid == front && is_game(e)) {
            self.pid = Some(front);
        }
        let pid = self.pid?;
        let (fps, _) = read_from(entries, pid, now)?;
        let e = entries.iter().find(|e| e.pid == pid)?;
        Some((exe_of(&e.name).to_string(), fps))
    }

    /// (exe, fps); `None` sin RTSS o sin juego.
    pub fn read(&mut self) -> Option<(String, f32)> {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        let entries = current_entries()?;
        let mut front = 0u32;
        // SAFETY: solo consultan la ventana activa y el reloj; `front` vive durante la llamada.
        let now = unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front));
            GetTickCount()
        };
        self.pick(&entries, front, now)
    }
}

impl Source<(f32, f32)> for RtssSource {
    /// (fps, frametime en ms) del juego. Si RTSS no lo da, sirve Stuttometer mientras esté midiendo.
    fn read(&mut self) -> Option<(f32, f32)> {
        let from_rtss = self.pid.and_then(|pid| {
            let entries = current_entries()?;
            // SAFETY: GetTickCount no tiene requisitos.
            let now = unsafe { GetTickCount() };
            read_from(&entries, pid, now)
        });
        from_rtss.or_else(|| crate::stutter::live_fps(self.exe.as_deref()?).map(|fps| (fps, 1000.0 / fps)))
    }

    fn set_game(&mut self, exe: Option<&str>, pid: Option<u32>) {
        self.exe = exe.map(str::to_owned);
        self.pid = pid;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_front_game_and_ignores_other_programs() {
        let e = |pid, name: &str| AppEntry { pid, name: name.into(), time0: 0, time1: 1000, frames: 90, frame_time: 11_000 };
        let list = [e(1, r"C:\\Juegos\\Dmc5.exe"), e(2, "obs64.exe"), e(3, "C:/x/Chrome.exe")];
        let mut f = Foreground::default();
        assert_eq!(f.pick(&list, 2, 1000), None);
        assert_eq!(f.pick(&list, 3, 1000), None);
        assert_eq!(f.pick(&list, 1, 1000), Some(("Dmc5.exe".into(), 90.0)));
        // Al mirar OBS un momento, el juego sigue siendo el mismo.
        assert_eq!(f.pick(&list, 2, 1000), Some(("Dmc5.exe".into(), 90.0)));
        assert_eq!(f.pick(&list[1..], 2, 1000), None);
    }

    fn build(entries: &[(u32, &str, u32, u32, u32, u32)]) -> Vec<u8> {
        let entry_size = 288usize;
        let arr_offset = 256usize;
        let mut b = vec![0u8; arr_offset + entry_size * entries.len().max(1)];
        let put = |b: &mut Vec<u8>, off: usize, v: u32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut b, 0, SIGNATURE);
        put(&mut b, 4, 0x0002_0005);
        put(&mut b, 8, entry_size as u32);
        put(&mut b, 12, arr_offset as u32);
        put(&mut b, 16, entries.len() as u32);
        for (i, (pid, name, t0, t1, frames, ft)) in entries.iter().enumerate() {
            let base = arr_offset + i * entry_size;
            put(&mut b, base, *pid);
            b[base + 4..base + 4 + name.len()].copy_from_slice(name.as_bytes());
            put(&mut b, base + OFF_TIME0, *t0);
            put(&mut b, base + OFF_TIME1, *t1);
            put(&mut b, base + OFF_FRAMES, *frames);
            put(&mut b, base + OFF_FRAME_TIME, *ft);
        }
        b
    }

    #[test]
    fn fps_basic() {
        assert_eq!(fps_from_counters(120, 1000, 2000), Some(120.0));
    }

    #[test]
    fn fps_bad_window() {
        assert_eq!(fps_from_counters(120, 2000, 2000), None);
        assert_eq!(fps_from_counters(120, 2000, 1000), None);
    }

    #[test]
    fn fps_survives_tick_wraparound() {
        // GetTickCount da la vuelta cada ~49,7 días.
        assert_eq!(fps_from_counters(60, u32::MAX - 499, 500), Some(60.0));
    }

    #[test]
    fn stale_entry_detection() {
        assert!(!is_stale(10_000, 10_000));
        assert!(!is_stale(10_000, 12_000));
        assert!(is_stale(10_000, 12_001));
        // Con vuelta del contador.
        assert!(!is_stale(u32::MAX - 500, 1_000));
        assert!(is_stale(u32::MAX - 500, 2_000));
        // Entrada escrita justo después de leer el reloj: no es vieja.
        assert!(!is_stale(10_005, 10_000));
    }

    #[test]
    fn read_ignores_stale_entry() {
        let entries = parse_entries(&build(&[(42, "g.exe", 1000, 2000, 90, 11_111)])).unwrap();
        assert!(read_from(&entries, 42, 2_500).is_some());
        assert!(read_from(&entries, 42, 9_000).is_none());
    }

    #[test]
    fn parses_entries_and_picks_pid() {
        let buf = build(&[(0, "", 0, 0, 0, 0), (42, "game.exe", 1000, 2000, 90, 11_111)]);
        let entries = parse_entries(&buf).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "game.exe");
        let (fps, ft) = read_from(&entries, 42, 2000).unwrap();
        assert_eq!(fps, 90.0);
        assert!((ft - 11.111).abs() < 1e-3);
        assert!(read_from(&entries, 7, 2000).is_none());
    }

    #[test]
    fn rejects_bad_signature_and_old_version() {
        let mut buf = build(&[(42, "g.exe", 0, 1000, 1, 1)]);
        buf[4..8].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        assert!(parse_entries(&buf).is_none());
        buf[0] = 0;
        assert!(parse_entries(&buf).is_none());
        assert!(parse_entries(&[1, 2, 3]).is_none());
    }

    #[test]
    fn truncated_buffer_does_not_panic() {
        let buf = build(&[(42, "g.exe", 0, 1000, 1, 1)]);
        let entries = parse_entries(&buf[..300]).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    #[ignore]
    fn live_rtss() {
        match current_entries() {
            None => println!("RTSS no disponible (sin mapeo RTSSSharedMemoryV2)"),
            Some(entries) => {
                println!("RTSS sigue {} entradas", entries.len());
                for e in &entries {
                    println!("pid {} {} fps={:?} ft={}us", e.pid, e.name, fps_from_counters(e.frames, e.time0, e.time1), e.frame_time);
                }
                for e in &entries {
                    let mut s = RtssSource::new();
                    s.set_game(Some(&e.name), Some(e.pid));
                    println!("read pid {} -> {:?}", e.pid, s.read());
                }
            }
        }
    }
}
