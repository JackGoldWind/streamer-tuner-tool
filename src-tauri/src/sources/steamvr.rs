//! Métricas de las gafas vía SteamVR (IVRCompositor::GetFrameTimings).
use super::Source;
use crate::model::HeadsetStats;
use std::collections::HashSet;
use std::ffi::{c_char, CString};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTimingSample {
    pub frame_index: u32,
    pub num_frame_presents: u32,
    pub num_mis_presented: u32,
    pub num_dropped: u32,
    pub reprojection_flags: u32,
}

// Bits de `m_nReprojectionFlags` (openvr.h): solo los motivos CPU/GPU indican que el
// frame se reproyectó. `VRCompositor_ReprojectionAsync` (0x04), `..._ReprojectionMotion`
// (0x08) y las máscaras de predicción (0xF0) y throttle (0xF00) solo describen el modo
// y salen en casi todos los frames.
const REPROJECTION_REASON_CPU: u32 = 0x01;
const REPROJECTION_REASON_GPU: u32 = 0x02;

/// Reproyectado: hubo motivo CPU/GPU o la textura se presentó más de una vez.
fn is_reprojected(s: &FrameTimingSample) -> bool {
    s.reprojection_flags & (REPROJECTION_REASON_CPU | REPROJECTION_REASON_GPU) != 0
        || s.num_frame_presents > 1
}

/// Convierte las muestras del compositor en las métricas de las gafas.
/// Cuenta cada `frame_index` una sola vez; `window_s` es la ventana que cubren.
pub fn headset_from_timings(samples: &[FrameTimingSample], window_s: f32) -> Option<HeadsetStats> {
    let mut seen = HashSet::new();
    let frames: Vec<&FrameTimingSample> = samples.iter().filter(|s| seen.insert(s.frame_index)).collect();
    if frames.is_empty() || window_s <= 0.0 {
        return None;
    }
    let n = frames.len() as f32;
    let dropped: u32 = frames.iter().map(|s| s.num_dropped).sum();
    let reprojected = frames.iter().filter(|s| is_reprojected(s)).count() as f32;
    Some(HeadsetStats {
        fps: n / window_s,
        dropped_pct: dropped as f32 / n * 100.0,
        reprojected_pct: reprojected / n * 100.0,
    })
}

/// Más de esto por segundo no es un visor real: el contador se reinició.
const MAX_PLAUSIBLE_FPS: f32 = 240.0;

/// Métricas a partir del avance real del contador de frames entre dos lecturas.
/// El compositor guarda los últimos frames aunque las gafas estén apagadas o
/// desconectadas; contar el búfer daba su tamaño (128) como FPS. Aquí los FPS son
/// los frames nuevos desde la lectura anterior divididos por el tiempo pasado, y
/// sin frames nuevos no hay dato. `prev_index` es el frame más reciente de la
/// lectura anterior; sin lectura anterior todavía no se puede medir.
pub fn headset_from_progress(
    samples: &[FrameTimingSample],
    prev_index: Option<u32>,
    elapsed_s: f32,
) -> Option<HeadsetStats> {
    let prev = prev_index?;
    // Avance del frame más nuevo respecto al anterior (soporta la vuelta del contador).
    let advanced = samples
        .iter()
        .map(|s| s.frame_index.wrapping_sub(prev))
        .filter(|&d| d <= u32::MAX / 2)
        .max()?;
    if advanced == 0 || elapsed_s <= 0.0 {
        return None;
    }
    let fps = advanced as f32 / elapsed_s;
    if fps > MAX_PLAUSIBLE_FPS {
        return None;
    }
    let fresh: Vec<FrameTimingSample> = samples
        .iter()
        .filter(|s| {
            let d = s.frame_index.wrapping_sub(prev);
            d != 0 && d <= advanced
        })
        .copied()
        .collect();
    let mut stats = headset_from_timings(&fresh, 1.0)?;
    stats.fps = fps;
    Some(stats)
}

// ---- Enlace dinámico con openvr_api.dll (sin toolchain C ni DLL empaquetada) ----

/// `Compositor_FrameTiming` de openvr.h (ValveSoftware/openvr master, IVRCompositor_029). Tamaño 192 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawFrameTiming {
    size: u32,
    frame_index: u32,
    num_frame_presents: u32,
    num_mis_presented: u32,
    num_dropped_frames: u32,
    reprojection_flags: u32,
    system_time_in_seconds: f64,
    floats_a: [f32; 16], // tiempos GPU/CPU y offsets, no usados
    hmd_pose: [u8; 80],  // TrackedDevicePose_t (78 bytes + relleno)
    num_vsyncs_ready_for_use: u32,
    num_vsyncs_to_first_view: u32,
    transfer_latency_ms: f32,
}

const RAW_SIZE: usize = 192;
const _: () = assert!(std::mem::size_of::<RawFrameTiming>() == RAW_SIZE);

const APP_BACKGROUND: i32 = 3; // EVRApplicationType_VRApplication_Background
/// Posición de GetFrameTimings en VR_IVRCompositor_FnTable de IVRCompositor_029
/// (tras SetTrackingSpace, GetTrackingSpace, WaitGetPoses, GetLastPoses,
/// GetLastPoseForTrackedDeviceIndex, GetSubmitTexture, Submit, SubmitWithArrayIndex,
/// ClearLastSubmittedFrame, PostPresentHandoff y GetFrameTiming).
const GET_FRAME_TIMINGS_SLOT: usize = 11;
const WINDOW_S: f32 = 1.0;
const MAX_FRAMES: usize = 128;
const RECONNECT_EVERY: Duration = Duration::from_secs(5);
/// Única versión admitida: el orden de la tabla cambia entre versiones.
const COMPOSITOR_INTERFACE: &str = "FnTable:IVRCompositor_029";

type InitFn = unsafe extern "C" fn(*mut i32, i32, *const c_char) -> isize;
type ShutdownFn = unsafe extern "C" fn();
type GenericFn = unsafe extern "C" fn(*const c_char, *mut i32) -> isize;
type TimingsFn = unsafe extern "C" fn(*mut RawFrameTiming, u32) -> u32;

struct Connection {
    shutdown: ShutdownFn,
    get_frame_timings: TimingsFn,
    _lib: libloading::Library, // declarada la última: se descarga después del Drop
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: la conexión se abrió con VR_InitInternal2 y se cierra una sola vez.
        unsafe { (self.shutdown)() };
    }
}

/// Ruta de openvr_api.dll según `openvrpaths.vrpath` de SteamVR.
fn dll_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let file = PathBuf::from(base).join("openvr").join("openvrpaths.vrpath");
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    json.get("runtime")?
        .as_array()?
        .iter()
        .filter_map(|r| r.as_str())
        .map(|r| PathBuf::from(r).join("bin").join("win64").join("openvr_api.dll"))
        .find(|p| p.is_file())
}

fn connect() -> Option<Connection> {
    let path = dll_path()?;
    // SAFETY: se carga la DLL oficial de SteamVR y se usan sus exportaciones C documentadas.
    unsafe {
        let lib = libloading::Library::new(path).ok()?;
        let init: InitFn = *lib.get::<InitFn>(b"VR_InitInternal2\0").ok()?;
        let shutdown: ShutdownFn = *lib.get::<ShutdownFn>(b"VR_ShutdownInternal\0").ok()?;
        let generic: GenericFn = *lib.get::<GenericFn>(b"VR_GetGenericInterface\0").ok()?;

        let mut err = 0i32;
        init(&mut err, APP_BACKGROUND, std::ptr::null());
        if err != 0 {
            return None;
        }
        let name = CString::new(COMPOSITOR_INTERFACE).ok()?;
        let mut err = 0i32;
        let table = generic(name.as_ptr(), &mut err) as *const usize;
        if err == 0 && !table.is_null() {
            let f = *table.add(GET_FRAME_TIMINGS_SLOT);
            if f != 0 {
                let get_frame_timings: TimingsFn = std::mem::transmute(f);
                return Some(Connection { shutdown, get_frame_timings, _lib: lib });
            }
        }
        shutdown();
        None
    }
}

fn vrserver_running(sys: &mut System) -> bool {
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys.processes_by_exact_name("vrserver.exe".as_ref()).next().is_some()
}

pub struct SteamVrSource {
    sys: System,
    conn: Option<Connection>,
    last_attempt: Option<Instant>,
    /// Frame más reciente de la lectura anterior y cuándo se leyó.
    last_frame: Option<(u32, Instant)>,
}

impl SteamVrSource {
    pub fn new() -> Option<Self> {
        Some(Self { sys: System::new().ok()?, conn: None, last_attempt: None, last_frame: None })
    }

    /// `None` si la llamada devuelve datos incoherentes; `Some(vacío)` si no hay frames.
    fn timings(conn: &Connection) -> Option<Vec<FrameTimingSample>> {
        let mut raw = vec![
            // SAFETY: estructura de solo números; el cero es válido.
            unsafe { std::mem::zeroed::<RawFrameTiming>() };
            MAX_FRAMES
        ];
        for r in raw.iter_mut() {
            r.size = RAW_SIZE as u32;
        }
        // SAFETY: el búfer tiene MAX_FRAMES elementos con `size` rellenado.
        let n = unsafe { (conn.get_frame_timings)(raw.as_mut_ptr(), MAX_FRAMES as u32) } as usize;
        if n > MAX_FRAMES || raw[..n].iter().any(|r| r.size as usize != RAW_SIZE) {
            return None;
        }
        raw.truncate(n);
        // El primero es el más reciente: se quedan los del último segundo.
        let newest = raw.first().map(|r| r.system_time_in_seconds).unwrap_or(0.0);
        Some(raw.iter()
            .filter(|r| newest - r.system_time_in_seconds < WINDOW_S as f64)
            .map(|r| FrameTimingSample {
                frame_index: r.frame_index,
                num_frame_presents: r.num_frame_presents,
                num_mis_presented: r.num_mis_presented,
                num_dropped: r.num_dropped_frames,
                reprojection_flags: r.reprojection_flags,
            })
            .collect())
    }
}

impl Source<HeadsetStats> for SteamVrSource {
    fn read(&mut self) -> Option<HeadsetStats> {
        if self.conn.is_some() {
            if !vrserver_running(&mut self.sys) {
                self.conn = None; // SteamVR se cerró: Drop llama a VR_ShutdownInternal
                self.last_frame = None;
                return None;
            }
        } else {
            if self.last_attempt.is_some_and(|t| t.elapsed() < RECONNECT_EVERY) {
                return None;
            }
            self.last_attempt = Some(Instant::now());
            // Nunca se inicia SteamVR: sin vrserver.exe ni se carga la DLL.
            if !vrserver_running(&mut self.sys) {
                return None;
            }
            self.conn = connect();
        }
        let Some(samples) = Self::timings(self.conn.as_ref()?) else {
            self.conn = None; // respuesta incoherente: se cierra y se reintenta en 5 s
            self.last_frame = None;
            return None;
        };
        // Sin frames nuevos (gafas apagadas o ningún juego VR): no hay dato, pero se
        // mantiene la conexión.
        let now = Instant::now();
        let prev = self.last_frame;
        // El primero es el más reciente (orden del compositor).
        if let Some(newest) = samples.first() {
            self.last_frame = Some((newest.frame_index, now));
        }
        let (prev_index, prev_at) = prev?;
        headset_from_progress(&samples, Some(prev_index), now.duration_since(prev_at).as_secs_f32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(i: u32, flags: u32) -> FrameTimingSample {
        FrameTimingSample { frame_index: i, num_frame_presents: 1, num_mis_presented: 0, num_dropped: 0, reprojection_flags: flags }
    }

    #[test]
    fn headset_basic() {
        let samples: Vec<_> = (0..90).map(|i| sample(i, if i < 9 { 1 } else { 0 })).collect();
        let h = headset_from_timings(&samples, 1.0).unwrap();
        assert!((h.fps - 90.0).abs() < 1e-3);
        assert!((h.reprojected_pct - 10.0).abs() < 1e-3);
        assert_eq!(h.dropped_pct, 0.0);
    }

    #[test]
    fn headset_ignores_async_mode_and_counts_bits() {
        // 0x04 = modo asíncrono activo, 0x10/0x100 = contadores de predicción/throttle:
        // no son reproyección por sí mismos.
        let samples: Vec<_> = [0x04, 0x10, 0x100, 0x04 | 0x10, 0x08].iter().enumerate()
            .map(|(i, &f)| sample(i as u32, f)).collect();
        assert_eq!(headset_from_timings(&samples, 1.0).unwrap().reprojected_pct, 0.0);

        // Motivo CPU (0x01) o GPU (0x02), aunque vaya con el bit de asíncrono, sí cuenta.
        let mut samples: Vec<_> = (0..10).map(|i| sample(i, 0x04)).collect();
        samples[0].reprojection_flags = 0x01 | 0x04;
        samples[1].reprojection_flags = 0x02;
        // Textura reutilizada (presentada más de una vez) también es reproyección.
        samples[2].num_frame_presents = 2;
        let h = headset_from_timings(&samples, 1.0).unwrap();
        assert!((h.reprojected_pct - 30.0).abs() < 1e-3, "{}", h.reprojected_pct);
    }

    #[test]
    #[ignore]
    fn live_steamvr() {
        let mut src = SteamVrSource::new().unwrap();
        let r = src.read();
        println!("SteamVR: {r:?}");
    }

    #[test]
    fn progress_frozen_buffer_is_no_data() {
        // Gafas desconectadas: SteamVR devuelve los mismos 128 frames viejos.
        let samples: Vec<_> = (1000..1128).map(|i| sample(i, 0)).collect();
        assert!(headset_from_progress(&samples, Some(1127), 1.0).is_none());
    }

    #[test]
    fn progress_counts_new_frames_per_second() {
        // Límite de 72 Hz: 72 frames nuevos en 1 s, aunque el búfer tenga 128.
        let samples: Vec<_> = (1000..1128).map(|i| sample(i, if i >= 1120 { 1 } else { 0 })).collect();
        let h = headset_from_progress(&samples, Some(1127 - 72), 1.0).unwrap();
        assert!((h.fps - 72.0).abs() < 1e-3, "{}", h.fps);
        // Solo los 72 frames nuevos cuentan para los porcentajes: 8 reproyectados.
        assert!((h.reprojected_pct - 8.0 / 72.0 * 100.0).abs() < 1e-3, "{}", h.reprojected_pct);
    }

    #[test]
    fn progress_needs_previous_reading_and_sane_values() {
        let samples: Vec<_> = (0..10).map(|i| sample(i, 0)).collect();
        assert!(headset_from_progress(&samples, None, 1.0).is_none());
        assert!(headset_from_progress(&samples, Some(0), 0.0).is_none());
        // Contador reiniciado (el nuevo es menor que el anterior): no es un dato.
        assert!(headset_from_progress(&samples, Some(50_000), 1.0).is_none());
        // Avance imposible para un visor: no es un dato.
        assert!(headset_from_progress(&[sample(5_000, 0)], Some(0), 1.0).is_none());
    }

    #[test]
    fn progress_handles_wraparound() {
        let samples = vec![sample(u32::MAX, 0), sample(0, 0), sample(1, 0)];
        let h = headset_from_progress(&samples, Some(u32::MAX - 1), 1.0).unwrap();
        assert!((h.fps - 3.0).abs() < 1e-3, "{}", h.fps);
    }

    #[test]
    fn headset_dedupes_frame_index() {
        let samples = vec![sample(1, 0), sample(1, 1), sample(2, 0), sample(2, 0)];
        let h = headset_from_timings(&samples, 1.0).unwrap();
        assert!((h.fps - 2.0).abs() < 1e-3);
        assert_eq!(h.reprojected_pct, 0.0);
    }

    #[test]
    fn headset_counts_dropped() {
        let mut samples: Vec<_> = (0..10).map(|i| sample(i, 0)).collect();
        samples[3].num_dropped = 1;
        samples[7].num_dropped = 1;
        let h = headset_from_timings(&samples, 1.0).unwrap();
        assert!((h.dropped_pct - 20.0).abs() < 1e-3);
    }

    #[test]
    fn headset_bad_window() {
        assert!(headset_from_timings(&[sample(1, 0)], 0.0).is_none());
        assert!(headset_from_timings(&[sample(1, 0)], -1.0).is_none());
    }

    #[test]
    fn headset_empty() {
        assert!(headset_from_timings(&[], 1.0).is_none());
    }
}
