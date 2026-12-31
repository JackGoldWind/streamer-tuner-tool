//! Sesiones de medición: grabador puro de muestras y resumen de una sesión.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use crate::model::{HeadsetStats, ProcUsage, Role, Snapshot, VerticalStatus};
use crate::rules::{recommend, Detail, LagDetail, Mode, SessionSummary};
use crate::model::ObsStats;
use crate::sources::obs::{dropped_counts, interval_delta, render_counts, skipped_counts};
use crate::stats::series_stats;
use crate::store::{Baseline, GameSession};

pub const BASELINE_SECS: u32 = 60;
pub const TEST_SECS: u32 = 150;
/// Duración máxima de una prueba con tiempo fijo.
pub const MAX_TEST_SECS: u32 = 3600;
/// Duración "hasta que el usuario la pare".
pub const NO_LIMIT: u32 = 0;
/// Mínimo de muestras para guardar una prueba parada a mano.
pub const MIN_TEST_SAMPLES: usize = 10;
/// Muestras seguidas sin proceso de juego tras las que la prueba se da por terminada.
pub const GAME_MISSING_LIMIT: u32 = 5;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Baseline,
    Test,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecorderState {
    Running { elapsed_s: u32, total_s: u32 },
    Done { incomplete: bool },
}

/// Acumula muestras (1 por segundo) y decide cuándo termina la sesión.
pub struct SessionRecorder {
    kind: SessionKind,
    /// `NO_LIMIT` (0) = hasta que el usuario la pare o cierre el juego.
    total_s: u32,
    game_exe: Option<String>,
    snaps: Vec<Snapshot>,
    missing: u32,
}

impl SessionRecorder {
    pub fn new(kind: SessionKind, duration_s: u32, game_exe: Option<String>) -> Self {
        Self { kind, total_s: duration_s, game_exe, snaps: Vec::new(), missing: 0 }
    }

    pub fn push(&mut self, s: &Snapshot) -> RecorderState {
        // Los demás procesos no entran en ningún resumen: en una prueba de horas solo ocuparían memoria.
        let mut kept = s.clone();
        kept.procs.retain(|p| p.role != Role::Other);
        self.snaps.push(kept);
        if self.kind == SessionKind::Test {
            if s.procs.iter().any(|p| p.role == Role::Game) {
                self.missing = 0;
            } else {
                self.missing += 1;
                if self.missing >= GAME_MISSING_LIMIT {
                    // Sin límite, cerrar el juego es una forma normal de terminar.
                    return RecorderState::Done { incomplete: self.total_s != NO_LIMIT };
                }
            }
        }
        let elapsed_s = self.snaps.len() as u32;
        if self.total_s != NO_LIMIT && elapsed_s >= self.total_s {
            RecorderState::Done { incomplete: false }
        } else {
            RecorderState::Running { elapsed_s, total_s: self.total_s }
        }
    }

    pub fn elapsed_s(&self) -> u32 {
        self.snaps.len() as u32
    }

    pub fn total_s(&self) -> u32 {
        self.total_s
    }

    pub fn game_exe(&self) -> Option<&str> {
        self.game_exe.as_deref()
    }

    pub fn into_snapshots(self) -> Vec<Snapshot> {
        self.snaps
    }
}

/// Resultado de alimentar un grabador desde un canal.
pub enum RunOutcome {
    Finished { incomplete: bool, snaps: Vec<Snapshot> },
    Cancelled,
}

/// Alimenta el grabador con todo lo que haya en el canal en cada espera (sin
/// acumular retraso) hasta que termine, se pare (`finish`: se queda lo medido) o se cancele.
/// `on_progress(elapsed, total)`.
pub fn run_recorder(
    rx: &Receiver<Snapshot>,
    mut rec: SessionRecorder,
    cancel: &AtomicBool,
    finish: &AtomicBool,
    wait: Duration,
    on_progress: impl Fn(u32, u32),
) -> RunOutcome {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return RunOutcome::Cancelled;
        }
        if finish.load(Ordering::Relaxed) {
            return RunOutcome::Finished { incomplete: false, snaps: rec.into_snapshots() };
        }
        let first = match rx.recv_timeout(wait) {
            Ok(s) => s,
            Err(RecvTimeoutError::Timeout) => continue,
            // El muestreador se detuvo: se cierra con lo que haya.
            Err(RecvTimeoutError::Disconnected) => {
                return RunOutcome::Finished { incomplete: true, snaps: rec.into_snapshots() };
            }
        };
        let mut pending = vec![first];
        pending.extend(rx.try_iter());
        for s in &pending {
            if let RecorderState::Done { incomplete } = rec.push(s) {
                return RunOutcome::Finished { incomplete, snaps: rec.into_snapshots() };
            }
        }
        on_progress(rec.elapsed_s(), rec.total_s());
    }
}

fn mean(it: impl Iterator<Item = f32>) -> Option<f32> {
    let (sum, n) = it.fold((0.0f64, 0usize), |(s, n), v| (s + v as f64, n + 1));
    (n > 0).then(|| (sum / n as f64) as f32)
}

/// % ponderado por frames sobre los intervalos válidos: `(delta_parte, delta_total)` por intervalo.
fn weighted_pct(deltas: impl Iterator<Item = (u64, u64)>) -> Option<f32> {
    let (part, total) = deltas.fold((0u64, 0u64), |(p, t), (dp, dt)| (p + dp, t + dt));
    (total > 0).then(|| (part as f64 * 100.0 / total as f64) as f32)
}

/// Papeles cuyo consumo se resume, en el orden en que se muestran.
const SUMMARY_ROLES: [Role; 4] = [Role::Game, Role::Obs, Role::VrStreamer, Role::VrRuntime];

/// Media campo a campo de un papel en las muestras donde aparece (sus filas de
/// cada muestra se suman). El exe es el más frecuente. `None` si nunca aparece.
fn role_mean(role: Role, snaps: &[Snapshot]) -> Option<ProcUsage> {
    let mut exes: Vec<(&str, u32)> = Vec::new();
    let per_snap: Vec<[f32; 5]> = snaps
        .iter()
        .filter_map(|s| {
            let mut rows = s.procs.iter().filter(|p| p.role == role).peekable();
            rows.peek()?;
            Some(rows.fold([0.0f32; 5], |acc, p| {
                match exes.iter_mut().find(|(e, _)| *e == p.exe) {
                    Some((_, n)) => *n += 1,
                    None => exes.push((&p.exe, 1)),
                }
                [
                    acc[0] + p.gpu_3d_pct,
                    acc[1] + p.gpu_encode_pct,
                    acc[2] + p.vram_mb,
                    acc[3] + p.cpu_pct,
                    acc[4] + p.ram_mb,
                ]
            }))
        })
        .collect();
    let exe = exes.iter().fold(None, |best: Option<(&str, u32)>, &(e, n)| match best {
        Some((_, bn)) if bn >= n => best,
        _ => Some((e, n)),
    })?;
    let m = |i: usize| mean(per_snap.iter().map(|v| v[i])).unwrap_or(0.0);
    Some(ProcUsage {
        role,
        exe: exe.0.to_string(),
        gpu_3d_pct: m(0),
        gpu_encode_pct: m(1),
        vram_mb: m(2),
        cpu_pct: m(3),
        ram_mb: m(4),
    })
}

/// ¿Estuvo activo el vertical? `Some(true)` si alguna muestra lo tiene activo;
/// `Some(false)` si todas las muestras con OBS informan del vertical y ninguna lo
/// usa; `None` si falta el dato en alguna (o no hay muestras con OBS).
pub fn vertical_active(snaps: &[Snapshot]) -> Option<bool> {
    let obs: Vec<&ObsStats> = snaps.iter().filter_map(|s| s.obs.as_ref()).collect();
    if obs.iter().any(|o| o.vertical.as_ref().is_some_and(VerticalStatus::active)) {
        return Some(true);
    }
    (!obs.is_empty() && obs.iter().all(|o| o.vertical.is_some())).then_some(false)
}

/// Salidas de OBS que estuvieron codificando en algún momento de la sesión, en orden fijo.
/// `None` si no llegó ninguna lectura de OBS; vacío si OBS estuvo siempre parado.
pub fn obs_outputs(snaps: &[Snapshot]) -> Option<Vec<String>> {
    let seen: Vec<Vec<&str>> = snaps.iter().filter_map(|s| s.obs.as_ref()).map(ObsStats::outputs).collect();
    if seen.is_empty() {
        return None;
    }
    Some(
        ["stream", "record", "replay", "multi", "v_stream", "v_record", "v_replay"]
            .into_iter()
            .filter(|id| seen.iter().any(|o| o.contains(id)))
            .map(str::to_string)
            .collect(),
    )
}

/// Duración pedida para una prueba, dentro de los límites; `NO_LIMIT` = hasta que se pare.
pub fn test_duration(asked: Option<u32>) -> u32 {
    match asked.unwrap_or(TEST_SECS) {
        NO_LIMIT => NO_LIMIT,
        s => s.min(MAX_TEST_SECS),
    }
}

fn vram_pct(s: &Snapshot) -> Option<f32> {
    s.gpu.as_ref().filter(|g| g.vram_total_mb > 0.0).map(|g| g.vram_used_mb / g.vram_total_mb * 100.0)
}

/// Segundos en que OBS dibujó con retraso más del 1 % de sus frames. `None` si no hubo ninguno.
fn lag_detail(snaps: &[Snapshot]) -> Option<LagDetail> {
    let lagging: Vec<(usize, f32, &Snapshot)> = snaps
        .windows(2)
        .enumerate()
        .filter_map(|(i, w)| {
            let (a, b) = (w[0].obs.as_ref()?, w[1].obs.as_ref()?);
            let pct = weighted_pct(std::iter::once(interval_delta(render_counts(a)?, render_counts(b)?)?))?;
            (pct > 1.0).then_some((i + 1, pct, &w[1]))
        })
        .collect();
    let worst = lagging.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let avg = |f: &dyn Fn(&Snapshot) -> Option<f32>| mean(lagging.iter().filter_map(|(_, _, s)| f(s)));
    Some(LagDetail {
        seconds: lagging.len() as u32,
        worst_at_s: worst.0 as u32,
        worst_pct: worst.1,
        gpu_pct: avg(&|s| s.gpu.as_ref().map(|g| g.gpu_pct)),
        vram_pct: avg(&vram_pct),
        cpu_core_pct: avg(&|s| s.system.as_ref().map(|x| x.cpu_core_pct)),
    })
}

fn detail(snaps: &[Snapshot]) -> Detail {
    let series = |f: &dyn Fn(&Snapshot) -> Option<f32>| series_stats(&snaps.iter().filter_map(f).collect::<Vec<_>>());
    let fps: Vec<f32> = snaps.iter().filter_map(|s| s.obs.as_ref()).map(|o| o.active_fps).collect();
    Detail {
        cpu_pct: series(&|s| s.system.as_ref().map(|x| x.cpu_pct)),
        cpu_core_pct: series(&|s| s.system.as_ref().map(|x| x.cpu_core_pct)),
        ram_pct: series(&|s| s.system.as_ref().map(|x| x.ram_used_mb / x.ram_total_mb * 100.0)),
        gpu_pct: series(&|s| s.gpu.as_ref().map(|g| g.gpu_pct)),
        game_frametime_ms: series(&|s| s.game_frametime_ms),
        obs_fps_avg: mean(fps.iter().copied()),
        obs_fps_min: fps.iter().copied().reduce(f32::min),
        obs_render_ms: series(&|s| s.obs.as_ref()?.render_ms),
        lag: lag_detail(snaps),
    }
}

/// Resumen de una sesión (puro). Un dato sin fuente queda en `None`.
pub fn summarize(mode: Mode, snaps: &[Snapshot]) -> SessionSummary {
    // VRAM solo de NVML (decisión del controlador): la cifra por proceso no suma.
    let vram: Vec<f32> = snaps
        .iter()
        .filter_map(|s| s.gpu.as_ref())
        .filter(|g| g.vram_total_mb > 0.0)
        .map(|g| g.vram_used_mb / g.vram_total_mb * 100.0)
        .collect();
    let enc: Vec<f32> = snaps.iter().filter_map(|s| s.gpu.as_ref()).filter_map(|g| g.encoder_pct).collect();

    let pairs = || {
        snaps.windows(2).filter_map(|w| match (&w[0].obs, &w[1].obs) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        })
    };
    // % ponderado por frames de un par de contadores de OBS, solo en intervalos válidos.
    let obs_pct = |counts: fn(&ObsStats) -> Option<(u64, u64)>| {
        weighted_pct(pairs().filter_map(|(a, b)| interval_delta(counts(a)?, counts(b)?)))
    };
    let obs_dropped_pct = obs_pct(dropped_counts);
    let obs_skipped_pct = obs_pct(skipped_counts);
    let obs_render_lag_pct = obs_pct(render_counts);
    let last_obs = snaps.iter().rev().find_map(|s| s.obs.as_ref());

    let streamer_rows = |s: &Snapshot| -> Option<f32> {
        let mut rows = s.procs.iter().filter(|p| p.role == Role::VrStreamer).peekable();
        rows.peek()?;
        Some(rows.map(|p| p.gpu_encode_pct).sum())
    };
    let vr_streamer_encode_pct = if snaps.iter().any(|s| streamer_rows(s).is_some()) {
        mean(snaps.iter().map(|s| streamer_rows(s).unwrap_or(0.0)))
    } else {
        None
    };

    let game_fps: Vec<f32> = snaps.iter().filter_map(|s| s.game_fps).collect();

    let hs: Vec<&HeadsetStats> = snaps.iter().filter_map(|s| s.headset.as_ref()).collect();
    let headset = (!hs.is_empty()).then(|| HeadsetStats {
        fps: mean(hs.iter().map(|h| h.fps)).unwrap_or(0.0),
        dropped_pct: mean(hs.iter().map(|h| h.dropped_pct)).unwrap_or(0.0),
        reprojected_pct: mean(hs.iter().map(|h| h.reprojected_pct)).unwrap_or(0.0),
    });

    SessionSummary {
        mode,
        vram_pct: series_stats(&vram),
        encoder_pct: series_stats(&enc),
        obs_dropped_pct,
        obs_skipped_pct,
        obs_render_lag_pct,
        obs_output_fps: last_obs.map(|o| o.output_fps),
        obs_encoder: last_obs.and_then(|o| o.encoder.clone()),
        vr_streamer_encode_pct,
        game_fps: series_stats(&game_fps),
        headset,
        role_usage: SUMMARY_ROLES.iter().filter_map(|&r| role_mean(r, snaps)).collect(),
        vertical_active: vertical_active(snaps),
        obs_outputs: obs_outputs(snaps),
        detail: detail(snaps),
    }
}

/// `YYYYMMDD-HHMMSS-<nombre del exe sin extensión>`.
pub fn session_id(now: &chrono::DateTime<chrono::Local>, game_exe: &str) -> String {
    let stem = game_exe.rsplit(['\\', '/']).next().unwrap_or(game_exe);
    let stem = stem.strip_suffix(".exe").or_else(|| stem.strip_suffix(".EXE")).unwrap_or(stem);
    let safe: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect();
    format!("{}-{}", now.format("%Y%m%d-%H%M%S"), safe)
}

pub fn build_game_session(
    id: String,
    game_exe: String,
    mode: Mode,
    started_at: String,
    incomplete: bool,
    snaps: &[Snapshot],
) -> GameSession {
    let summary = summarize(mode, snaps);
    let recommendations = recommend(&summary);
    GameSession {
        id,
        game_exe,
        mode,
        started_at,
        duration_s: snaps.len() as u32,
        incomplete,
        summary,
        recommendations,
        obs_setup: None,
        played: None,
    }
}

/// Línea base de OBS: media campo a campo de su fila de proceso. `None` si OBS
/// no apareció en ninguna muestra.
pub fn build_baseline(taken_at: String, snaps: &[Snapshot]) -> Option<Baseline> {
    let rows: Vec<&ProcUsage> =
        snaps.iter().filter_map(|s| s.procs.iter().find(|p| p.role == Role::Obs)).collect();
    if rows.is_empty() {
        return None;
    }
    let m = |f: fn(&ProcUsage) -> f32| mean(rows.iter().map(|r| f(r))).unwrap_or(0.0);
    let last_obs = snaps.iter().rev().find_map(|s| s.obs.as_ref());
    Some(Baseline {
        taken_at,
        scene: last_obs.and_then(|o| o.scene.clone()),
        encoder: last_obs.and_then(|o| o.encoder.clone()),
        obs_usage: ProcUsage {
            role: Role::Obs,
            exe: "obs64.exe".into(),
            gpu_3d_pct: m(|r| r.gpu_3d_pct),
            gpu_encode_pct: m(|r| r.gpu_encode_pct),
            vram_mb: m(|r| r.vram_mb),
            cpu_pct: m(|r| r.cpu_pct),
            ram_mb: m(|r| r.ram_mb),
        },
        samples: rows.len(),
        vertical_active: vertical_active(snaps),
    })
}

/// Mínimo de muestras para dar por buena una línea base de `BASELINE_SECS`.
pub const MIN_BASELINE_SAMPLES: usize = 50;

/// Muestra útil para la línea base: OBS conectado, codificando algo (transmisión, grabación, búfer
/// de repetición o vertical), y con fila de proceso.
fn obs_outputting(s: &Snapshot) -> bool {
    s.obs.as_ref().is_some_and(|o| !o.outputs().is_empty())
        && s.procs.iter().any(|p| p.role == Role::Obs)
}

/// Decide si una línea base se puede guardar; el error es el código de `session_error`.
/// Hacen falta `MIN_BASELINE_SAMPLES` muestras con OBS emitiendo, y solo esas se promedian.
pub fn check_baseline(taken_at: String, snaps: &[Snapshot]) -> Result<Baseline, &'static str> {
    if snaps.len() < MIN_BASELINE_SAMPLES {
        return Err("baseline_too_short");
    }
    if !snaps.iter().any(|s| s.procs.iter().any(|p| p.role == Role::Obs)) {
        return Err("no_obs_samples");
    }
    let valid: Vec<Snapshot> = snaps.iter().filter(|s| obs_outputting(s)).cloned().collect();
    if valid.len() < MIN_BASELINE_SAMPLES {
        return Err("obs_not_outputting");
    }
    build_baseline(taken_at, &valid).ok_or("no_obs_samples")
}

/// Progreso compartido entre el hilo de la sesión y `session_progress`.
pub type Progress = Arc<Mutex<(u32, u32)>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GpuGlobal;
    use std::sync::mpsc;

    fn snap(t: u64) -> Snapshot {
        Snapshot {
            t_ms: t,
            procs: vec![],
            gpu: None,
            obs: None,
            game_fps: None,
            game_frametime_ms: None,
            headset: None,
            system: None,
        }
    }

    fn gpu(used: f32, total: f32, enc: f32) -> GpuGlobal {
        GpuGlobal { vram_used_mb: used, vram_total_mb: total, temp_c: Some(60.0), encoder_pct: Some(enc), gpu_pct: 50.0 }
    }

    fn proc(role: Role, enc: f32) -> ProcUsage {
        ProcUsage {
            role,
            exe: "x.exe".into(),
            gpu_3d_pct: 10.0,
            gpu_encode_pct: enc,
            vram_mb: 100.0,
            cpu_pct: 2.0,
            ram_mb: 200.0,
        }
    }

    fn obs(drop: u64, tot: u64, skip: u64, out_tot: u64) -> ObsStats {
        ObsStats {
            output_skipped_frames: skip,
            output_total_frames: out_tot,
            render_skipped_frames: 0,
            render_total_frames: 0,
            stream_dropped_frames: Some(drop),
            stream_total_frames: Some(tot),
            render_ms: None,
            active_fps: 60.0,
            output_fps: 60.0,
            streaming: true,
            recording: false,
            replay_buffer: None,
            encoder: Some("nvenc".into()),
            scene: Some("Escena".into()),
            vertical: None,
            multi: vec![],
            vertical_streams: vec![],
        }
    }

    #[test]
    fn summarize_basic() {
        let mut a = snap(0);
        a.gpu = Some(gpu(7000.0, 8000.0, 40.0));
        let mut b = snap(1000);
        b.gpu = Some(gpu(7000.0, 8000.0, 50.0));
        let mut c = snap(2000);
        c.gpu = Some(gpu(7000.0, 8000.0, 60.0));
        let s = summarize(Mode::VrStream, &[a, b, c]);
        let v = s.vram_pct.unwrap();
        assert!((v.p95 - 87.5).abs() < 1e-3, "p95={}", v.p95);
        assert_eq!(s.encoder_pct.unwrap().max, 60.0);
        assert!(s.obs_dropped_pct.is_none() && s.headset.is_none() && s.game_fps.is_none());
        assert!(s.vr_streamer_encode_pct.is_none());
    }

    #[test]
    fn summarize_obs_reset() {
        let seq = [
            obs(0, 100, 0, 100),
            obs(2, 200, 0, 200),  // 2 de 100
            obs(0, 10, 0, 10),    // reinicio: intervalo inválido
            obs(1, 110, 0, 110),  // 1 de 100
        ];
        let snaps: Vec<Snapshot> = seq
            .into_iter()
            .enumerate()
            .map(|(i, o)| {
                let mut s = snap(i as u64 * 1000);
                s.obs = Some(o);
                s
            })
            .collect();
        let s = summarize(Mode::VrStream, &snaps);
        let d = s.obs_dropped_pct.unwrap();
        assert!((d - 1.5).abs() < 1e-4, "dropped={d}");
        assert_eq!(s.obs_skipped_pct, Some(0.0));
        assert_eq!(s.obs_output_fps, Some(60.0));
        assert_eq!(s.obs_encoder.as_deref(), Some("nvenc"));

        // solo un reinicio: ningún intervalo válido
        let only_reset = [snaps[1].clone(), snaps[2].clone()];
        assert_eq!(summarize(Mode::VrStream, &only_reset).obs_dropped_pct, None);
    }

    #[test]
    fn summarize_render_lag_weighted_with_resets() {
        let seq = [(0u64, 100u64), (3, 200), (0, 10), (1, 110), (1, 110)];
        let snaps: Vec<Snapshot> = seq
            .into_iter()
            .enumerate()
            .map(|(i, (sk, tot))| {
                let mut s = snap(i as u64 * 1000);
                let mut o = obs(0, 1, 0, 1);
                o.render_skipped_frames = sk;
                o.render_total_frames = tot;
                s.obs = Some(o);
                s
            })
            .collect();
        // (3 + 1) de (100 + 100); el reinicio y el intervalo sin avance no cuentan.
        let lag = summarize(Mode::VrStream, &snaps).obs_render_lag_pct.unwrap();
        assert!((lag - 2.0).abs() < 1e-4, "lag={lag}");
        assert_eq!(summarize(Mode::VrStream, &snaps[..1]).obs_render_lag_pct, None);
    }

    #[test]
    fn summarize_streamer_and_headset() {
        let mut a = snap(0);
        a.procs = vec![proc(Role::VrStreamer, 10.0), proc(Role::VrStreamer, 5.0)];
        a.headset = Some(HeadsetStats { fps: 72.0, dropped_pct: 1.0, reprojected_pct: 4.0 });
        let mut b = snap(1000);
        b.procs = vec![proc(Role::Game, 0.0)];
        b.headset = Some(HeadsetStats { fps: 90.0, dropped_pct: 3.0, reprojected_pct: 8.0 });
        let s = summarize(Mode::VrStream, &[a, b]);
        assert_eq!(s.vr_streamer_encode_pct, Some(7.5));
        let h = s.headset.unwrap();
        assert_eq!((h.fps, h.dropped_pct, h.reprojected_pct), (81.0, 2.0, 6.0));
    }

    #[test]
    fn summarize_role_usage_means_per_role() {
        let row = |role, exe: &str, gpu3d: f32, enc: f32| ProcUsage {
            role,
            exe: exe.into(),
            gpu_3d_pct: gpu3d,
            gpu_encode_pct: enc,
            vram_mb: 100.0,
            cpu_pct: 2.0,
            ram_mb: 200.0,
        };
        let mut a = snap(0);
        a.procs = vec![row(Role::Obs, "obs64.exe", 4.0, 2.0), row(Role::Game, "Game.exe", 10.0, 0.0)];
        let mut b = snap(1000);
        b.procs = vec![
            row(Role::Game, "Game.exe", 20.0, 0.0),
            // dos exes del mismo papel en una muestra: se suman
            row(Role::VrStreamer, "ovrserver_x64.exe", 1.0, 10.0),
            row(Role::VrStreamer, "OVRRedir.exe", 1.0, 5.0),
            row(Role::Other, "chrome.exe", 50.0, 0.0),
        ];
        let mut c = snap(2000);
        c.procs = vec![
            row(Role::Game, "Game.exe", 30.0, 0.0),
            row(Role::VrStreamer, "ovrserver_x64.exe", 1.0, 5.0),
        ];
        let s = summarize(Mode::VrStream, &[a, b, c, snap(3000)]);
        let roles: Vec<Role> = s.role_usage.iter().map(|u| u.role).collect();
        assert_eq!(roles, [Role::Game, Role::Obs, Role::VrStreamer]);
        let game = &s.role_usage[0];
        assert_eq!((game.exe.as_str(), game.gpu_3d_pct), ("Game.exe", 20.0));
        let obs = &s.role_usage[1];
        assert_eq!((obs.gpu_3d_pct, obs.gpu_encode_pct), (4.0, 2.0));
        let vr = &s.role_usage[2];
        assert_eq!(vr.exe, "ovrserver_x64.exe");
        assert_eq!(vr.gpu_encode_pct, 10.0); // (15 + 5) / 2
        assert_eq!(vr.vram_mb, 150.0); // (200 + 100) / 2
        assert!(summarize(Mode::VrStream, &[snap(0)]).role_usage.is_empty());
    }

    #[test]
    fn old_session_without_role_usage_loads() {
        let mut v = serde_json::to_value(summarize(Mode::VrOff, &[snap(0)])).unwrap();
        v.as_object_mut().unwrap().remove("role_usage");
        v.as_object_mut().unwrap().remove("obs_render_lag_pct");
        let back: SessionSummary = serde_json::from_value(v).unwrap();
        assert!(back.role_usage.is_empty() && back.obs_render_lag_pct.is_none());
    }

    #[test]
    fn old_session_without_vertical_loads() {
        let mut v = serde_json::to_value(summarize(Mode::VrOff, &[snap(0)])).unwrap();
        v.as_object_mut().unwrap().remove("vertical_active");
        v.as_object_mut().unwrap().remove("obs_outputs");
        let back: SessionSummary = serde_json::from_value(v).unwrap();
        assert_eq!(back.vertical_active, None);
        assert_eq!(back.obs_outputs, None);
    }

    fn snap_vertical(v: Option<VerticalStatus>) -> Snapshot {
        let mut s = snap(0);
        let mut o = obs(0, 1, 0, 1);
        o.vertical = v;
        s.obs = Some(o);
        s
    }

    fn vs(streaming: bool, camera: bool) -> Option<VerticalStatus> {
        Some(VerticalStatus { streaming, recording: false, backtrack: false, virtual_camera: camera })
    }

    #[test]
    fn vertical_active_cases() {
        // Activo en una muestra.
        assert_eq!(vertical_active(&[snap_vertical(vs(false, false)), snap_vertical(vs(true, false))]), Some(true));
        // Todas inactivas (la cámara virtual no codifica).
        assert_eq!(vertical_active(&[snap_vertical(vs(false, false)), snap_vertical(vs(false, true))]), Some(false));
        // Alguna sin dato y ninguna activa.
        assert_eq!(vertical_active(&[snap_vertical(vs(false, false)), snap_vertical(None)]), None);
        // Muestras sin OBS no cuentan; sin muestras con OBS no hay dato.
        assert_eq!(vertical_active(&[snap(0)]), None);
        assert_eq!(vertical_active(&[]), None);
    }

    #[test]
    fn summary_and_baseline_carry_vertical() {
        let mut s = snap_vertical(vs(true, false));
        s.procs = vec![proc(Role::Obs, 1.0)];
        assert_eq!(summarize(Mode::FlatStream, &[s.clone()]).vertical_active, Some(true));
        assert_eq!(build_baseline("t".into(), &[s]).unwrap().vertical_active, Some(true));
    }

    #[test]
    fn detail_finds_the_worst_lag_and_what_was_loaded() {
        let mk = |t: u64, skipped: u64, total: u64, gpu_pct: f32, fps: f32| {
            let mut s = snap(t);
            let mut o = obs(0, 1, 0, 1);
            o.render_skipped_frames = skipped;
            o.render_total_frames = total;
            o.active_fps = fps;
            s.obs = Some(o);
            s.gpu = Some(GpuGlobal { gpu_pct, ..gpu(4.0, 8.0, 0.0) });
            s.system = Some(crate::model::SystemStats {
                cpu_pct: 30.0, cpu_core_pct: 80.0, ram_used_mb: 8.0, ram_total_mb: 16.0,
            });
            s
        };
        let d = detail(&[
            mk(0, 0, 60, 50.0, 60.0),
            mk(1, 0, 120, 50.0, 60.0),
            mk(2, 30, 180, 99.0, 40.0),
            mk(3, 36, 240, 97.0, 54.0),
        ]);
        let lag = d.lag.unwrap();
        assert_eq!((lag.seconds, lag.worst_at_s, lag.worst_pct), (2, 2, 50.0));
        assert_eq!((lag.gpu_pct, lag.vram_pct, lag.cpu_core_pct), (Some(98.0), Some(50.0), Some(80.0)));
        assert_eq!((d.obs_fps_avg, d.obs_fps_min), (Some(53.5), Some(40.0)));
        assert_eq!(d.ram_pct.unwrap().avg, 50.0);
        assert_eq!(detail(&[snap(0), snap(1)]), Detail::default());
    }

    #[test]
    fn recorder_ends_on_duration() {
        let mut r = SessionRecorder::new(SessionKind::Baseline, 3, None);
        assert_eq!(r.push(&snap(0)), RecorderState::Running { elapsed_s: 1, total_s: 3 });
        r.push(&snap(1));
        assert_eq!(r.push(&snap(2)), RecorderState::Done { incomplete: false });
    }

    fn game_snap(t: u64, present: bool) -> Snapshot {
        let mut s = snap(t);
        if present {
            s.procs = vec![proc(Role::Game, 0.0)];
        }
        s
    }

    #[test]
    fn game_exits_marks_incomplete() {
        let mut r = SessionRecorder::new(SessionKind::Test, 150, Some("game.exe".into()));
        for t in 0..3 {
            assert!(matches!(r.push(&game_snap(t, true)), RecorderState::Running { .. }));
        }
        // 4 ausentes no bastan; una presencia reinicia la cuenta
        for t in 3..7 {
            assert!(matches!(r.push(&game_snap(t, false)), RecorderState::Running { .. }));
        }
        assert!(matches!(r.push(&game_snap(7, true)), RecorderState::Running { .. }));
        for t in 8..12 {
            assert!(matches!(r.push(&game_snap(t, false)), RecorderState::Running { .. }));
        }
        assert_eq!(r.push(&game_snap(12, false)), RecorderState::Done { incomplete: true });

        let snaps = r.into_snapshots();
        let gs = build_game_session("id".into(), "game.exe".into(), Mode::VrOff, "t".into(), true, &snaps);
        assert!(gs.incomplete);
        assert_eq!(gs.duration_s, 13);
        let dir = tempfile::tempdir().unwrap();
        let store = crate::store::Store::new(dir.path().to_path_buf());
        store.save_session(&gs).unwrap();
        assert!(store.list_sessions("game.exe")[0].incomplete);
    }

    #[test]
    fn no_limit_runs_until_game_closes_and_is_complete() {
        let mut r = SessionRecorder::new(SessionKind::Test, NO_LIMIT, Some("g.exe".into()));
        for t in 0..5000 {
            assert!(matches!(r.push(&game_snap(t, true)), RecorderState::Running { total_s: NO_LIMIT, .. }));
        }
        for t in 0..4 {
            assert!(matches!(r.push(&game_snap(t, false)), RecorderState::Running { .. }));
        }
        assert_eq!(r.push(&game_snap(9, false)), RecorderState::Done { incomplete: false });
    }

    #[test]
    fn recorder_drops_other_processes() {
        let mut s = game_snap(0, true);
        s.procs.push(proc(Role::Other, 0.0));
        let mut r = SessionRecorder::new(SessionKind::Test, NO_LIMIT, None);
        r.push(&s);
        let snaps = r.into_snapshots();
        assert!(snaps[0].procs.len() == 1 && snaps[0].procs[0].role == Role::Game);
    }

    #[test]
    fn finish_keeps_what_was_measured_and_cancel_wins() {
        let (tx, rx) = mpsc::channel();
        for t in 0..20 {
            tx.send(game_snap(t, true)).unwrap();
        }
        let (cancel, finish) = (AtomicBool::new(false), AtomicBool::new(false));
        let rec = SessionRecorder::new(SessionKind::Test, NO_LIMIT, None);
        // Se pide parar en cuanto llega el primer lote.
        let out = run_recorder(&rx, rec, &cancel, &finish, Duration::from_millis(10), |_, _| {
            finish.store(true, Ordering::Relaxed)
        });
        match out {
            RunOutcome::Finished { incomplete, snaps } => assert!(!incomplete && snaps.len() == 20),
            RunOutcome::Cancelled => panic!("no debía cancelarse"),
        }
        cancel.store(true, Ordering::Relaxed);
        let rec = SessionRecorder::new(SessionKind::Test, NO_LIMIT, None);
        assert!(matches!(
            run_recorder(&rx, rec, &cancel, &finish, Duration::from_millis(10), |_, _| {}),
            RunOutcome::Cancelled
        ));
    }

    #[test]
    fn run_recorder_drains_backlog_and_finishes() {
        let (tx, rx) = mpsc::channel();
        for t in 0..10 {
            tx.send(game_snap(t, true)).unwrap();
        }
        let rec = SessionRecorder::new(SessionKind::Test, 4, Some("g.exe".into()));
        let cancel = AtomicBool::new(false);
        match run_recorder(&rx, rec, &cancel, &AtomicBool::new(false), Duration::from_millis(10), |_, _| {}) {
            RunOutcome::Finished { incomplete, snaps } => {
                assert!(!incomplete);
                assert_eq!(snaps.len(), 4);
            }
            RunOutcome::Cancelled => panic!("no debía cancelarse"),
        }
        cancel.store(true, Ordering::Relaxed);
        let rec = SessionRecorder::new(SessionKind::Baseline, 4, None);
        assert!(matches!(
            run_recorder(&rx, rec, &cancel, &AtomicBool::new(false), Duration::from_millis(10), |_, _| {}),
            RunOutcome::Cancelled
        ));
    }

    #[test]
    fn baseline_means_obs_row() {
        let mk = |gpu3d: f32| {
            let mut s = snap(0);
            let mut p = proc(Role::Obs, 2.0);
            p.gpu_3d_pct = gpu3d;
            s.procs = vec![proc(Role::Game, 0.0), p];
            s.obs = Some(obs(0, 1, 0, 1));
            s
        };
        let b = build_baseline("t".into(), &[mk(10.0), mk(20.0), snap(3)]).unwrap();
        assert_eq!(b.samples, 2);
        assert_eq!(b.obs_usage.gpu_3d_pct, 15.0);
        assert_eq!(b.obs_usage.exe, "obs64.exe");
        assert_eq!(b.scene.as_deref(), Some("Escena"));
        assert_eq!(b.encoder.as_deref(), Some("nvenc"));
        assert!(build_baseline("t".into(), &[snap(0)]).is_none());
    }

    #[test]
    fn check_baseline_rejects_short_and_obsless() {
        // Fila de proceso de OBS y OBS transmitiendo.
        let with_obs = |t| {
            let mut s = snap(t);
            s.procs = vec![proc(Role::Obs, 1.0)];
            s.obs = Some(obs(0, 1, 0, 1));
            s
        };
        let short: Vec<_> = (0..49).map(with_obs).collect();
        assert_eq!(check_baseline("t".into(), &short).err(), Some("baseline_too_short"));
        let enough: Vec<_> = (0..50).map(with_obs).collect();
        assert!(check_baseline("t".into(), &enough).is_ok());
        let none: Vec<_> = (0..50).map(snap).collect();
        assert_eq!(check_baseline("t".into(), &none).err(), Some("no_obs_samples"));
    }

    #[test]
    fn check_baseline_requires_obs_outputting() {
        let mk = |t, streaming, recording, connected| {
            let mut s = snap(t);
            s.procs = vec![proc(Role::Obs, 1.0)];
            if connected {
                let mut o = obs(0, 1, 0, 1);
                o.streaming = streaming;
                o.recording = recording;
                s.obs = Some(o);
            }
            s
        };
        // OBS abierto pero sin conexión de websocket.
        let unconnected: Vec<_> = (0..60).map(|t| mk(t, false, false, false)).collect();
        assert_eq!(check_baseline("t".into(), &unconnected).err(), Some("obs_not_outputting"));
        // Conectado pero sin grabar ni transmitir.
        let idle: Vec<_> = (0..60).map(|t| mk(t, false, false, true)).collect();
        assert_eq!(check_baseline("t".into(), &idle).err(), Some("obs_not_outputting"));
        // Grabando (sin transmitir) vale.
        let recording: Vec<_> = (0..60).map(|t| mk(t, false, true, true)).collect();
        assert!(check_baseline("t".into(), &recording).is_ok());
        // Solo el búfer de repetición, o solo el vertical, también valen; apagados, no.
        let with = |replay: Option<bool>, vertical: Option<VerticalStatus>| -> Vec<Snapshot> {
            (0..60)
                .map(|t| {
                    let mut s = mk(t, false, false, true);
                    let o = s.obs.as_mut().unwrap();
                    o.replay_buffer = replay;
                    o.vertical = vertical.clone();
                    s
                })
                .collect()
        };
        assert!(check_baseline("t".into(), &with(Some(true), None)).is_ok());
        assert_eq!(check_baseline("t".into(), &with(Some(false), None)).err(), Some("obs_not_outputting"));
        let backtrack = VerticalStatus { backtrack: true, ..Default::default() };
        assert!(check_baseline("t".into(), &with(None, Some(backtrack))).is_ok());
        // 49 válidas no bastan aunque haya 60 muestras.
        let mixed: Vec<_> = (0..60).map(|t| mk(t, t < 49, false, true)).collect();
        assert_eq!(check_baseline("t".into(), &mixed).err(), Some("obs_not_outputting"));
        // Solo cuentan para la media las muestras en las que OBS emitía.
        let mut half: Vec<_> = (0..50).map(|t| mk(t, true, false, true)).collect();
        for t in 50..60 {
            let mut s = mk(t, false, false, true);
            s.procs[0].gpu_3d_pct = 90.0;
            half.push(s);
        }
        let b = check_baseline("t".into(), &half).unwrap();
        assert_eq!((b.samples, b.obs_usage.gpu_3d_pct), (50, 10.0));
    }

    #[test]
    fn obs_outputs_collects_what_was_encoding() {
        assert_eq!(obs_outputs(&[snap(0)]), None);
        let mk = |streaming, replay| {
            let mut s = snap(0);
            let mut o = obs(0, 1, 0, 1);
            o.streaming = streaming;
            o.replay_buffer = replay;
            s.obs = Some(o);
            s
        };
        assert_eq!(obs_outputs(&[mk(false, None), mk(false, Some(false))]), Some(vec![]));
        assert_eq!(
            obs_outputs(&[mk(false, Some(true)), snap(1), mk(true, None)]),
            Some(vec!["stream".to_string(), "replay".to_string()])
        );
        assert_eq!(summarize(Mode::VrStream, &[mk(false, Some(true))]).obs_outputs, Some(vec!["replay".to_string()]));
    }

    #[test]
    fn test_duration_stays_within_limits() {
        assert_eq!(test_duration(None), TEST_SECS);
        assert_eq!(test_duration(Some(0)), NO_LIMIT);
        assert_eq!(test_duration(Some(1800)), 1800);
        assert_eq!(test_duration(Some(u32::MAX)), MAX_TEST_SECS);
    }

    #[test]
    fn id_uses_exe_stem() {
        use chrono::TimeZone;
        let t = chrono::Local.with_ymd_and_hms(2026, 12, 9, 10, 5, 7).unwrap();
        assert_eq!(session_id(&t, "C:\\Games\\Beat Saber.exe"), "20261209-100507-Beat_Saber");
    }
}
