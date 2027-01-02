//! Informe por directo: mientras se emite, resume cada 10 s lo medido y lo guarda en
//! `%APPDATA%/VRStreamTuner/streams`. Empieza y termina solo.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::model::{ObsStats, Role, Snapshot};
use crate::obscfg::{self, ObsSetup};
use crate::sources::obs::{dropped_counts, interval_delta, render_counts, skipped_counts};
use crate::sources::rtss::Foreground;
use crate::store::write_json_atomic;
use crate::stutter::{during, Watched};

const POINT_MS: u64 = 10_000;
/// Sin emitir este tiempo, el directo ha terminado. Cubre cortes y reconexiones.
const END_MS: u64 = 60_000;
/// Cada cuántos puntos se guarda: si algo se cierra de golpe se pierde como mucho un minuto.
const SAVE_EVERY: usize = 6;
/// Menos de un minuto no dice nada.
const MIN_POINTS: usize = 6;
const MAX_REPORTS: usize = 30;
const MAX_LOADS: usize = 4;
const MIN_LOAD_PCT: f32 = 3.0;

/// Programa ajeno al juego y a OBS que estaba usando la gráfica.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Load {
    pub exe: String,
    pub gpu: f32,
}

/// Media de unos 10 s. Un dato sin fuente es `None`, nunca 0.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Point {
    /// Segundos desde el comienzo.
    pub t: u32,
    pub fps: Option<f32>,
    /// El segundo con menos FPS.
    pub fps_min: Option<f32>,
    pub vr_fps: Option<f32>,
    pub gpu: Option<f32>,
    pub vram: Option<f32>,
    pub core: Option<f32>,
    pub temp: Option<f32>,
    pub encoder: Option<f32>,
    pub lag: Option<f32>,
    pub skipped: Option<f32>,
    pub dropped: Option<f32>,
    pub scene: Option<String>,
    pub loads: Vec<Load>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LiveReport {
    pub id: String,
    pub started: String,
    pub duration_s: u32,
    /// El juego que más tiempo estuvo.
    pub game: Option<String>,
    /// Ajustes de OBS al empezar, para saber qué cambió entre dos directos.
    pub setup: Option<ObsSetup>,
    pub points: Vec<Point>,
    /// Tirones de ese rato, si Stuttometer estaba vigilando.
    #[serde(default)]
    pub hitches: Option<Watched>,
}

impl LiveReport {
    /// Busca los tirones del directo. `true` si los encontró ahora.
    fn attach(&mut self, find: impl Fn(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) -> Option<Watched>) -> bool {
        if self.hitches.is_some() {
            return false;
        }
        let start = chrono::NaiveDateTime::parse_from_str(&self.started, "%Y-%m-%dT%H:%M:%S").ok().and_then(|t| t.and_local_timezone(chrono::Local).earliest());
        self.hitches = start.and_then(|s| find(s.into(), (s + chrono::Duration::seconds(self.duration_s.into())).into()));
        self.hitches.is_some()
    }
}

/// Lo justo para la lista.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Head {
    pub id: String,
    pub started: String,
    pub duration_s: u32,
    pub game: Option<String>,
}

fn live(o: &ObsStats) -> bool {
    o.streaming || !o.multi.is_empty() || !o.vertical_streams.is_empty() || o.vertical.as_ref().is_some_and(|v| v.streaming)
}

fn mean(it: impl Iterator<Item = f32>) -> Option<f32> {
    let (sum, n) = it.fold((0.0, 0), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / n as f32)
}

/// Una muestra con los FPS y el juego ya decididos.
struct Row {
    s: Snapshot,
    fps: Option<f32>,
    game: Option<String>,
}

struct Current {
    report: LiveReport,
    start_ms: u64,
    last_live_ms: u64,
    rows: Vec<Row>,
    /// Última lectura de OBS del punto anterior, para no perder un intervalo.
    prev: Option<ObsStats>,
    games: HashMap<String, u32>,
}

impl Current {
    fn close_point(&mut self) {
        let rows = std::mem::take(&mut self.rows);
        let Some(first) = rows.first() else { return };
        let t = ((first.s.t_ms - self.start_ms) / 1000) as u32;
        let avg = |f: &dyn Fn(&Row) -> Option<f32>| mean(rows.iter().filter_map(f));
        let pct = |counts: fn(&ObsStats) -> Option<(u64, u64)>| {
            let mut last = self.prev.as_ref();
            let (mut part, mut total) = (0, 0);
            for r in &rows {
                let cur = r.s.obs.as_ref();
                if let (Some(a), Some(b)) = (last.and_then(counts), cur.and_then(counts)) {
                    if let Some((p, n)) = interval_delta(a, b) {
                        part += p;
                        total += n;
                    }
                }
                last = cur;
            }
            (total > 0).then(|| (part as f64 * 100.0 / total as f64) as f32)
        };
        let game = rows.iter().rev().find_map(|r| r.game.clone());
        let mut loads: HashMap<String, f32> = HashMap::new();
        for p in rows.iter().flat_map(|r| &r.s.procs) {
            let is_game = game.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(&p.exe));
            if p.role == Role::Other && !is_game {
                *loads.entry(p.exe.clone()).or_default() += p.gpu_3d_pct / rows.len() as f32;
            }
        }
        let mut loads: Vec<Load> =
            loads.into_iter().filter(|(_, gpu)| *gpu >= MIN_LOAD_PCT).map(|(exe, gpu)| Load { exe, gpu }).collect();
        loads.sort_by(|a, b| b.gpu.total_cmp(&a.gpu));
        loads.truncate(MAX_LOADS);
        let point = Point {
            t,
            fps: avg(&|r| r.fps),
            fps_min: rows.iter().filter_map(|r| r.fps).min_by(f32::total_cmp),
            vr_fps: avg(&|r| r.s.headset.as_ref().map(|h| h.fps)),
            gpu: avg(&|r| r.s.gpu.as_ref().map(|g| g.gpu_pct)),
            vram: avg(&|r| r.s.gpu.as_ref().filter(|g| g.vram_total_mb > 0.0).map(|g| g.vram_used_mb * 100.0 / g.vram_total_mb)),
            core: avg(&|r| r.s.system.as_ref().map(|s| s.cpu_core_pct)),
            temp: avg(&|r| r.s.gpu.as_ref().and_then(|g| g.temp_c)),
            encoder: avg(&|r| r.s.gpu.as_ref().and_then(|g| g.encoder_pct)),
            lag: pct(render_counts),
            skipped: pct(skipped_counts),
            dropped: pct(dropped_counts),
            scene: rows.iter().rev().find_map(|r| r.s.obs.as_ref()?.scene.clone()),
            loads,
        };
        for g in rows.iter().filter_map(|r| r.game.as_ref()) {
            *self.games.entry(g.clone()).or_default() += 1;
        }
        self.prev = rows.last().and_then(|r| r.s.obs.clone());
        self.report.duration_s = ((rows.last().map_or(first.s.t_ms, |r| r.s.t_ms) - self.start_ms) / 1000) as u32 + 1;
        self.report.game = self.games.iter().max_by_key(|(_, n)| **n).map(|(g, _)| g.clone());
        self.report.points.push(point);
    }

    /// Quita lo medido después de dejar de emitir.
    fn trim(&mut self) {
        let end = ((self.last_live_ms - self.start_ms) / 1000) as u32;
        self.rows.retain(|r| r.s.t_ms <= self.last_live_ms);
        self.close_point();
        self.report.points.retain(|p| p.t <= end);
        self.report.duration_s = self.report.duration_s.min(end + 1);
    }
}

#[derive(Default)]
pub struct Recorder {
    cur: Option<Current>,
}

impl Recorder {
    /// Añade una muestra. Devuelve el informe cuando toca guardarlo. `begin` da la hora de comienzo y
    /// los ajustes de OBS; `front`, el juego en primer plano, que se usa si no hay uno elegido.
    pub fn push(
        &mut self,
        s: Snapshot,
        front: Option<(String, f32)>,
        begin: impl FnOnce() -> (String, String, Option<ObsSetup>),
    ) -> Option<LiveReport> {
        let on = s.obs.as_ref().is_some_and(live);
        if self.cur.is_none() {
            if !on {
                return None;
            }
            let (id, started, setup) = begin();
            self.cur = Some(Current {
                report: LiveReport { id, started, duration_s: 0, game: None, setup, points: vec![], hitches: None },
                start_ms: s.t_ms,
                last_live_ms: s.t_ms,
                rows: vec![],
                prev: None,
                games: HashMap::new(),
            });
        }
        let c = self.cur.as_mut()?;
        if on {
            c.last_live_ms = s.t_ms;
        } else if s.t_ms.saturating_sub(c.last_live_ms) >= END_MS {
            return self.finish();
        }
        let mut saved = None;
        if c.rows.first().is_some_and(|r| s.t_ms - r.s.t_ms >= POINT_MS) {
            c.close_point();
            let n = c.report.points.len();
            if n >= MIN_POINTS && n % SAVE_EVERY == 0 {
                saved = Some(c.report.clone());
            }
        }
        let chosen = s.procs.iter().find(|p| p.role == Role::Game).map(|p| p.exe.clone());
        let (game, fps) = match (s.game_fps, front) {
            (Some(v), _) => (chosen, Some(v)),
            (None, Some((exe, v))) => (Some(exe), Some(v)),
            (None, None) => (chosen, None),
        };
        c.rows.push(Row { s, fps, game });
        saved
    }

    /// Cierra el directo en curso. `None` si no había o fue demasiado corto.
    pub fn finish(&mut self) -> Option<LiveReport> {
        let mut c = self.cur.take()?;
        c.trim();
        (c.report.points.len() >= MIN_POINTS).then_some(c.report)
    }

    /// Segundos que lleva grabando.
    pub fn elapsed(&self) -> Option<u32> {
        self.cur.as_ref().map(|c| ((c.last_live_ms - c.start_ms) / 1000) as u32)
    }

    fn current_id(&self) -> Option<&str> {
        self.cur.as_ref().map(|c| c.report.id.as_str())
    }
}

/// Informes guardados, uno por archivo.
pub struct Reports(PathBuf);

/// El identificador llega de la interfaz y forma el nombre del archivo.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit() || c == '-')
}

impl Reports {
    pub fn new(root: PathBuf) -> Self {
        Self(root.join("streams"))
    }

    pub fn load(&self, id: &str) -> Option<LiveReport> {
        if !valid_id(id) {
            return None;
        }
        serde_json::from_str(&std::fs::read_to_string(self.0.join(format!("{id}.json"))).ok()?).ok()
    }

    /// Del más reciente al más antiguo: el nombre es la fecha.
    fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(&self.0)
            .map(|d| {
                d.filter_map(|e| Some(e.ok()?.path()))
                    .filter(|p| p.extension().is_some_and(|x| x == "json"))
                    .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
                    .filter(|id| valid_id(id))
                    .collect()
            })
            .unwrap_or_default();
        ids.sort_by(|a, b| b.cmp(a));
        ids
    }

    pub fn list(&self) -> Vec<Head> {
        self.ids()
            .iter()
            .filter_map(|id| self.load(id))
            .map(|r| Head { id: r.id, started: r.started, duration_s: r.duration_s, game: r.game })
            .collect()
    }

    pub fn save(&self, r: &LiveReport) -> std::io::Result<()> {
        write_json_atomic(&self.0.join(format!("{}.json", r.id)), r)?;
        for id in self.ids().iter().skip(MAX_REPORTS) {
            let _ = std::fs::remove_file(self.0.join(format!("{id}.json")));
        }
        Ok(())
    }

    pub fn remove(&self, id: &str) -> bool {
        valid_id(id) && std::fs::remove_file(self.0.join(format!("{id}.json"))).is_ok()
    }
}

/// Grabadora compartida entre su hilo, la interfaz y el cierre de la app.
#[derive(Clone)]
pub struct Timeline {
    rec: Arc<Mutex<Recorder>>,
    root: PathBuf,
}

impl Timeline {
    pub fn start(root: PathBuf, rx: Receiver<Snapshot>) -> Self {
        let me = Self { rec: Arc::default(), root };
        let worker = me.clone();
        std::thread::spawn(move || {
            let mut front = Foreground::default();
            for s in rx {
                // Con un juego elegido y midiendo no hace falta buscar otro.
                let found = if s.game_fps.is_none() && s.obs.as_ref().is_some_and(live) { front.read() } else { None };
                let saved = worker.lock().push(s, found, || {
                    let now = chrono::Local::now();
                    let setup = obscfg::obs_root().and_then(|r| obscfg::setup(&r));
                    (now.format("%Y%m%d-%H%M%S").to_string(), now.format("%Y-%m-%dT%H:%M:%S").to_string(), setup)
                });
                // Al terminar se añaden los tirones: hacerlo a cada minuto leería el archivo entero cada vez.
                let done = worker.elapsed().is_none();
                worker.save(saved.map(|mut r| {
                    if done {
                        r.attach(during);
                    }
                    r
                }));
            }
        });
        me
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Recorder> {
        self.rec.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, r: Option<LiveReport>) {
        if let Some(Err(e)) = r.map(|r| self.reports().save(&r)) {
            crate::startlog::note(&format!("no se pudo guardar el informe del directo: {}", e.kind()));
        }
    }

    pub fn reports(&self) -> Reports {
        Reports::new(self.root.clone())
    }

    pub fn elapsed(&self) -> Option<u32> {
        self.lock().elapsed()
    }

    /// Un informe con sus tirones. Si la app se cerró de golpe, se buscan al abrirlo.
    pub fn report(&self, id: &str) -> Option<LiveReport> {
        let mut r = self.reports().load(id)?;
        if r.attach(during) && !self.is_current(id) {
            let _ = self.reports().save(&r);
        }
        Some(r)
    }

    /// ¿Es el que se está grabando? Ese no se puede borrar.
    pub fn is_current(&self, id: &str) -> bool {
        self.lock().current_id() == Some(id)
    }

    /// Al cerrar la app se guarda lo que haya.
    pub fn flush(&self) {
        let r = self.lock().finish();
        self.save(r.map(|mut r| {
            r.attach(during);
            r
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GpuGlobal, ProcUsage};

    fn obs(streaming: bool, i: u64) -> ObsStats {
        ObsStats {
            output_skipped_frames: 0,
            output_total_frames: i * 60,
            render_skipped_frames: i * 6,
            render_total_frames: i * 60,
            stream_dropped_frames: None,
            stream_total_frames: None,
            active_fps: 60.0,
            output_fps: 60.0,
            render_ms: None,
            streaming,
            recording: false,
            replay_buffer: None,
            encoder: None,
            scene: Some("Juego".into()),
            vertical: None,
            multi: vec![],
            vertical_streams: vec![],
        }
    }

    fn proc(role: Role, exe: &str, gpu: f32) -> ProcUsage {
        ProcUsage { role, exe: exe.into(), gpu_3d_pct: gpu, gpu_encode_pct: 0.0, vram_mb: 0.0, cpu_pct: 0.0, ram_mb: 0.0 }
    }

    fn snap(i: u64, streaming: bool) -> Snapshot {
        Snapshot {
            t_ms: 5_000 + i * 1000,
            procs: vec![proc(Role::Game, "re4.exe", 80.0), proc(Role::Other, "fondo.exe", 9.0), proc(Role::Other, "quieto.exe", 1.0)],
            gpu: Some(GpuGlobal { vram_used_mb: 6000.0, vram_total_mb: 8000.0, temp_c: Some(70.0), encoder_pct: Some(20.0), gpu_pct: 90.0 }),
            obs: Some(obs(streaming, i)),
            game_fps: Some(if i == 3 { 20.0 } else { 80.0 }),
            game_frametime_ms: None,
            headset: None,
            system: None,
        }
    }

    fn begin() -> (String, String, Option<ObsSetup>) {
        ("20261230-200000".into(), "2026-12-30T20:00:00".into(), None)
    }

    #[test]
    fn an_old_report_gets_its_hitches_once() {
        let mut r: LiveReport = serde_json::from_str(r#"{"id":"1","started":"2026-12-30T20:00:00","duration_s":90,"game":null,"setup":null,"points":[]}"#).unwrap();
        assert!(!r.attach(|_, _| None));
        let w = Watched { seconds: 90, total: 0, list: vec![] };
        assert!(r.attach(|a, b| ((b - a).num_seconds() == 90).then(|| w.clone())));
        assert!(!r.attach(|_, _| panic!("ya los tiene")));
    }

    #[test]
    fn records_from_start_to_end_of_stream() {
        let mut r = Recorder::default();
        assert!(r.push(snap(0, false), None, begin).is_none());
        assert_eq!(r.elapsed(), None);
        let mut saves = 0;
        for i in 1..=125 {
            saves += r.push(snap(i, true), None, begin).is_some() as u32;
        }
        assert_eq!((saves, r.elapsed()), (2, Some(124)));
        let mut done = None;
        for i in 126..=190 {
            // El último guardado es el bueno: sustituye a los parciales.
            done = r.push(snap(i, false), None, begin).or(done);
        }
        let d = done.unwrap();
        assert!(r.elapsed().is_none());
        assert_eq!((d.duration_s, d.points.len(), d.game.as_deref()), (125, 13, Some("re4.exe")));
        let p = &d.points[0];
        assert_eq!((p.t, p.fps, p.fps_min, p.vram), (0, Some(74.0), Some(20.0), Some(75.0)));
        // 6 de cada 60 frames; el programa quieto y el juego no cuentan como carga ajena.
        assert!((d.points[1].lag.unwrap() - 10.0).abs() < 0.01);
        assert_eq!(p.loads.iter().map(|l| l.exe.as_str()).collect::<Vec<_>>(), ["fondo.exe"]);
        assert_eq!((p.dropped, p.core), (None, None));
    }

    #[test]
    fn a_short_cut_does_not_split_the_stream() {
        let mut r = Recorder::default();
        for i in 1..=200 {
            let on = !(80..120).contains(&i);
            if let Some(rep) = r.push(snap(i, on), None, begin) {
                assert_eq!(rep.points[0].t, 0);
            }
        }
        assert_eq!(r.finish().unwrap().duration_s, 200);
    }

    #[test]
    fn short_streams_are_dropped_and_other_outputs_count() {
        let mut r = Recorder::default();
        for i in 1..=30 {
            r.push(snap(i, true), None, begin);
        }
        assert!(r.finish().is_none());
        let mut o = obs(false, 1);
        assert!(!live(&o));
        o.multi = vec!["YT".into()];
        assert!(live(&o));
    }

    #[test]
    fn uses_the_front_game_when_none_was_chosen() {
        let mut r = Recorder::default();
        for i in 1..=70 {
            let mut s = snap(i, true);
            s.game_fps = None;
            s.procs = vec![proc(Role::Other, "Dmc5.exe", 70.0)];
            r.push(s, Some(("dmc5.exe".into(), 100.0)), begin);
        }
        let d = r.finish().unwrap();
        assert_eq!((d.game.as_deref(), d.points[0].fps), (Some("dmc5.exe"), Some(100.0)));
        assert!(d.points[0].loads.is_empty());
    }

    #[test]
    fn stores_lists_prunes_and_checks_ids() {
        let dir = tempfile::tempdir().unwrap();
        let reps = Reports::new(dir.path().to_path_buf());
        assert!(reps.list().is_empty());
        for i in 0..MAX_REPORTS + 2 {
            let id = format!("20261230-2000{i:02}");
            reps.save(&LiveReport { id, started: "x".into(), duration_s: 60, game: None, setup: None, points: vec![], hitches: None }).unwrap();
        }
        let l = reps.list();
        assert_eq!((l.len(), l[0].id.as_str()), (MAX_REPORTS, "20261230-200031"));
        assert!(reps.load("20261230-200031").is_some());
        for bad in ["", "../settings", "a", "1/2", "111111111111111111111"] {
            assert!(reps.load(bad).is_none() && !reps.remove(bad), "{bad}");
        }
        assert!(reps.remove("20261230-200031") && reps.load("20261230-200031").is_none());
    }
}
