//! Tirones del juego y su causa, con Stuttometer (programa aparte, GPL-3.0, ver `vendor/stuttometer`).
//! Necesita permiso de administrador para leer los eventos de Windows. Como la app no lo tiene, no
//! puede cerrarlo: lo mantiene vivo tocando un archivo y lo para borrándolo.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::elevated::{launch_elevated, quote_arg, ElevError};

const KEEP_FILES: usize = 5;
const RECENT: usize = 40;
const EVIDENCE: usize = 4;
/// Programas que dejan de dibujar cuando están en reposo: en la vigilancia general sus avisos no
/// son tirones que se noten, y se cuentan aparte.
const BACKGROUND: [&str; 24] = [
    "armourycrate.exe", "brave.exe", "cephtmlengine.exe", "chrome.exe", "claude.exe", "code.exe", "discord.exe",
    "dwm.exe", "epicgameslauncher.exe", "explorer.exe", "firefox.exe", "icue.exe", "msedge.exe",
    "msedgewebview2.exe", "nvidia app.exe", "nvidia overlay.exe", "opera.exe", "searchhost.exe",
    "shellexperiencehost.exe", "spotify.exe", "startmenuexperiencehost.exe", "steamwebhelper.exe",
    "vesktop.exe", "whatsapp.exe",
];
/// Con menos seguridad que esta, la causa se da por desconocida.
const MIN_CONFIDENCE: f64 = 0.4;
const UNKNOWN: &str = "insufficient_evidence";
/// Causas con texto en `stut.c_<id>`.
const CAUSES: [&str; 15] = [
    "dpc_isr_spike",
    "disk_io_stall",
    "context_switch_interference",
    "gpu_pipeline_stall",
    "dwm_compositor_stall",
    "page_fault_stall",
    "thermal_throttle",
    "antimalware_interference",
    "d3d12_shader_pso_compilation_stall",
    "vram_exhaustion_paging_stall",
    "virtual_memory_allocation_stall",
    "low_memory_working_set_trim_stall",
    "physical_memory_allocation_latency",
    "frame_pacing_judder",
    "unprofiled_hardware_or_smi_stall",
];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Cause {
    pub id: String,
    pub count: u32,
    pub total_ms: f64,
    pub worst_ms: f64,
    /// Programa o controlador que más se repite, si se sabe.
    pub who: Option<String>,
    #[serde(skip)]
    names: HashMap<String, u32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Hitch {
    pub at: String,
    /// `stutter`, `judder`, `audio` o `desktop` (Windows no mostró la imagen a tiempo).
    pub kind: &'static str,
    pub ms: f64,
    /// Programa que dio el tirón.
    pub program: Option<String>,
    pub cause: String,
    pub who: Option<String>,
    /// De 0 a 100.
    pub sure_pct: f64,
    /// Otras causas posibles, con su seguridad.
    pub others: Vec<(String, f64)>,
    pub evidence: Vec<Evidence>,
}

/// Lo que hacía Windows alrededor del tirón. `at_ms`: respecto al tirón, negativo si fue antes.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Evidence {
    pub event: String,
    pub module: String,
    pub ms: f64,
    pub at_ms: f64,
}

/// Fluidez de toda la medición. Solo con un juego elegido.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Fluency {
    pub frames: u64,
    pub fps: f64,
    /// FPS del 1 % y del 0,1 % peor; `None` si aún hay pocos frames.
    pub low1: Option<f64>,
    pub low01: Option<f64>,
    pub worst_ms: f64,
    pub lost_ms: f64,
    pub minor: u64,
    /// Si los tirones se repiten con regularidad, cada cuántos segundos.
    pub every_s: Option<f64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub count: u32,
    pub total_ms: f64,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct StutterReport {
    /// Tirones que se recuerdan además de los últimos.
    #[serde(skip)]
    room: usize,
    pub started: String,
    /// Se vigiló todo el PC, no un juego.
    pub general: bool,
    pub game: Option<String>,
    pub stutters: u32,
    pub judder: u32,
    pub audio: u32,
    /// Pantallas de carga y cambios de escena, que no cuentan como tirones.
    pub loading: u32,
    pub worst_ms: f64,
    pub fluency: Option<Fluency>,
    /// Programas que dieron tirones, de más a menos tiempo perdido.
    pub programs: Vec<Program>,
    /// Avisos de programas de fondo; no cuentan como tirones.
    pub background: Vec<Program>,
    /// De más a menos tiempo perdido.
    pub causes: Vec<Cause>,
    /// Del más reciente al más antiguo.
    pub recent: Vec<Hitch>,
    /// Windows no dio parte de los datos: las causas pueden estar incompletas.
    pub partial: bool,
}

impl StutterReport {
    fn feed(&mut self, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        match v["type"].as_str() {
            Some("header") => {
                self.started = v["started_utc"].as_str().unwrap_or_default().to_string();
                self.game = text(&v["config_snapshot"]["target_process"]);
                self.general = self.game.is_none();
            }
            Some("summary") => self.fluency = fluency(&v["summary"]).or(self.fluency.take()),
            Some("report") => self.add(&v["report"]),
            _ => {}
        }
    }

    fn add(&mut self, r: &Value) {
        let trigger = &r["trigger"];
        if r["configuration"]["active_providers"]["kernel_dpc"] == Value::Bool(false) {
            self.partial = true;
        }
        let context = &r["event_context"];
        if context["policy_applied"] == true
            && matches!(context["classification"].as_str(), Some("LOADING_SCREEN" | "STATE_TRANSITION"))
        {
            self.loading += 1;
            return;
        }
        let program = text(&trigger["target_process"]);
        let kind = match trigger["source"].as_str() {
            Some("AUDIO_GLITCH") => "audio",
            Some("FRAME_PACING_JUDDER") => "judder",
            Some("DWM_GLITCH") => "desktop",
            _ => "stutter",
        };
        let ms = trigger["duration_ms"].as_f64().unwrap_or(0.0);
        if let Some(name) = program.as_ref().filter(|n| self.general && kind != "audio" && is_background(n)) {
            add_program(&mut self.background, name.clone(), ms);
            return;
        }
        let mut ideas = r["diagnoses"].as_array().into_iter().flatten().filter_map(|d| {
            let id = d["hypothesis"].as_str().filter(|h| CAUSES.contains(h))?;
            Some((id, d["confidence"].as_f64().filter(|c| *c >= MIN_CONFIDENCE)? * 100.0))
        });
        let first = r["diagnoses"][0]["hypothesis"].as_str();
        let (id, sure_pct) = ideas.next().filter(|(id, _)| Some(*id) == first).unwrap_or((UNKNOWN, 0.0));
        let who = who(r, id, program.as_deref());
        let hitch = Hitch {
            at: r["timestamp_utc"].as_str().unwrap_or_default().to_string(),
            kind,
            ms,
            program: program.clone(),
            cause: id.into(),
            who: who.clone(),
            sure_pct,
            others: if id == UNKNOWN { vec![] } else { ideas.map(|(id, c)| (id.to_string(), c)).collect() },
            evidence: if id == UNKNOWN { vec![] } else { evidence(&r["diagnoses"][0]) },
        };
        self.recent.insert(0, hitch);
        self.recent.truncate(RECENT.max(self.room));
        match kind {
            "audio" => {
                self.audio += 1;
                return;
            }
            "judder" => {
                self.judder += 1;
                return;
            }
            _ => self.stutters += 1,
        }
        self.worst_ms = self.worst_ms.max(ms);
        if let Some(name) = program {
            add_program(&mut self.programs, name, ms);
        }
        let pos = self.causes.iter().position(|c| c.id == id).unwrap_or_else(|| {
            self.causes.push(Cause {
                id: id.into(),
                count: 0,
                total_ms: 0.0,
                worst_ms: 0.0,
                who: None,
                names: HashMap::new(),
            });
            self.causes.len() - 1
        });
        let c = &mut self.causes[pos];
        c.count += 1;
        c.total_ms += ms;
        c.worst_ms = c.worst_ms.max(ms);
        if let Some(w) = &who {
            *c.names.entry(w.clone()).or_default() += 1;
            c.who = c
                .names
                .iter()
                .max_by_key(|(name, n)| (**n, std::cmp::Reverse(*name)))
                .map(|(name, _)| name.clone());
        }
        self.causes.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    }
}

fn add_program(list: &mut Vec<Program>, name: String, ms: f64) {
    match list.iter_mut().find(|p| p.name == name) {
        Some(p) => {
            p.count += 1;
            p.total_ms += ms;
        }
        None => list.push(Program { name, count: 1, total_ms: ms }),
    }
    list.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
}

fn is_background(name: &str) -> bool {
    BACKGROUND.contains(&name.to_lowercase().as_str())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Sin rutas ni direcciones: solo tipo de suceso, controlador y tiempos.
fn evidence(diagnosis: &Value) -> Vec<Evidence> {
    let list = diagnosis["evidence"].as_array();
    list.into_iter()
        .flatten()
        .take(EVIDENCE)
        .map(|e| Evidence {
            event: e["event_type"].as_str().unwrap_or_default().to_string(),
            module: e["driver_module"].as_str().unwrap_or_default().to_string(),
            ms: e["duration_us"].as_f64().unwrap_or(0.0) / 1000.0,
            at_ms: e["offset_from_trigger_ms"].as_f64().unwrap_or(0.0),
        })
        .collect()
}

fn fluency(s: &Value) -> Option<Fluency> {
    let (times, trend) = (&s["frametimes"], &s["periodic_trend"]);
    let frames = s["total_frames"].as_u64().filter(|n| *n > 0)?;
    let num = |v: &Value| v.as_f64().unwrap_or(0.0);
    let low = |v: &Value, min: u64| v.as_f64().filter(|f| frames >= min && *f > 0.0);
    Some(Fluency {
        frames,
        fps: num(&times["avg_fps"]),
        low1: low(&times["low_1pct_fps"], 100),
        low01: low(&times["low_01pct_fps"], 1000),
        worst_ms: num(&times["max_frametime_ms"]),
        lost_ms: num(&s["net_stall_ms"]) + num(&s["minor_stall_ms"]),
        minor: s["minor_stutters"].as_u64().unwrap_or(0),
        every_s: trend["interval_sec"].as_f64().filter(|_| trend["detected"] == true),
    })
}

/// Controlador culpable, o programa ajeno al juego.
fn who(r: &Value, cause: &str, game: Option<&str>) -> Option<String> {
    if cause == UNKNOWN {
        return None;
    }
    if cause == "dpc_isr_spike" {
        let driver = r["diagnoses"][0]["evidence"][0]["driver_module"].as_str()?;
        return driver.to_lowercase().ends_with(".sys").then(|| driver.to_string());
    }
    let a = &r["attribution"];
    let name = a["process"].as_str().filter(|p| p.to_lowercase().ends_with(".exe") && Some(*p) != game)?;
    (a["tag"] == "EXTERNAL_CONTENTION").then(|| name.to_string())
}

/// Lee solo lo añadido desde la última vez: en un directo largo el archivo crece mucho.
struct Reader {
    path: PathBuf,
    offset: u64,
    report: StutterReport,
}

impl Reader {
    fn new(path: PathBuf) -> Self {
        Self { path, offset: 0, report: StutterReport::default() }
    }

    fn update(&mut self) {
        let mut data = Vec::new();
        let read = std::fs::File::open(&self.path).and_then(|mut f| {
            f.seek(SeekFrom::Start(self.offset))?;
            f.read_to_end(&mut data)
        });
        let Some(end) = read.ok().and_then(|_| data.iter().rposition(|b| *b == b'\n')) else { return };
        for line in String::from_utf8_lossy(&data[..end]).lines() {
            self.report.feed(line);
        }
        self.offset += end as u64 + 1;
    }
}

/// Medición en marcha de un juego: su programa y el archivo donde van los FPS.
static LIVE: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// Lo que basta para encontrar la última línea de FPS aunque haya informes de tirones entre medias.
const TAIL: u64 = 64 * 1024;
const FRESH: Duration = Duration::from_secs(3);

fn last_fps(path: &Path) -> Option<f32> {
    let mut f = std::fs::File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    f.seek(SeekFrom::Start(meta.len().saturating_sub(TAIL))).ok()?;
    let mut data = Vec::new();
    f.read_to_end(&mut data).ok()?;
    let end = data.iter().rposition(|b| *b == b'\n')?;
    // Otras líneas más nuevas también tocan el archivo: se mira que la de FPS no haya quedado atrás.
    let text = String::from_utf8_lossy(&data[..end]);
    let v: Value = text.lines().rev().take(3).filter(|l| l.len() < 200).find_map(|l| serde_json::from_str::<Value>(l).ok().filter(|v| v["type"] == "fps"))?;
    v["fps"].as_f64().filter(|n| n.is_finite() && *n > 0.0 && *n < 5000.0).map(|n| n as f32)
}

/// FPS de ahora mismo del juego que se está midiendo, si es ese. Sin datos recientes, `None`.
pub fn live_fps(exe: &str) -> Option<f32> {
    let (game, path) = LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let recent = std::fs::metadata(&path).ok()?.modified().ok()?.elapsed().is_ok_and(|t| t < FRESH);
    if recent && game.eq_ignore_ascii_case(exe) { last_fps(&path) } else { None }
}

struct Run {
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

#[derive(Default)]
struct Inner {
    run: Option<Run>,
    reader: Option<Reader>,
}

#[derive(Default)]
pub struct StutterState(Mutex<Inner>);

#[derive(Serialize)]
pub struct StutterStatus {
    running: bool,
    /// Se cerró solo, sin que nadie lo pidiera.
    failed: bool,
    report: Option<StutterReport>,
}

fn dir() -> PathBuf {
    crate::store::Store::default_root().join("tirones")
}

fn sessions(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    v.sort();
    v
}

/// Un tirón dentro de un directo.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LiveHitch {
    /// Segundos desde el comienzo del directo.
    pub t: u32,
    pub kind: String,
    pub ms: f64,
    pub cause: String,
    pub who: Option<String>,
    pub program: Option<String>,
}

/// Lo que vio Stuttometer durante un directo.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Watched {
    /// Segundos del directo que estuvo vigilando.
    pub seconds: u32,
    pub total: u32,
    /// Los más largos, en orden de tiempo.
    pub list: Vec<LiveHitch>,
}

const MAX_LIVE: usize = 300;
/// Con menos no se puede decir que no hubiera tirones.
const MIN_WATCHED_S: i64 = 60;
type Time = chrono::DateTime<chrono::Utc>;

/// Los tirones de un rato, de las sesiones guardadas. `None` si entonces no se vigilaba.
pub fn during(from: Time, to: Time) -> Option<Watched> {
    during_in(&dir(), from, to)
}

fn during_in(dir: &Path, from: Time, to: Time) -> Option<Watched> {
    let time = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.with_timezone(&chrono::Utc));
    let (mut seconds, mut list) = (0, Vec::new());
    for path in sessions(dir) {
        let Some(end) = std::fs::metadata(&path).and_then(|m| m.modified()).ok().map(Time::from).filter(|e| *e > from) else { continue };
        let mut r = Reader::new(path);
        r.report.room = usize::MAX;
        r.update();
        let Some(start) = time(&r.report.started).filter(|s| *s < to) else { continue };
        seconds += (end.min(to) - start.max(from)).num_seconds().max(0);
        list.extend(r.report.recent.into_iter().filter_map(|h| {
            let at = time(&h.at).filter(|t| *t >= from && *t <= to)?;
            Some(LiveHitch { t: (at - from).num_seconds() as u32, kind: h.kind.into(), ms: h.ms, cause: h.cause, who: h.who, program: h.program })
        }));
    }
    if seconds < MIN_WATCHED_S {
        return None;
    }
    let total = list.len() as u32;
    list.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    list.truncate(MAX_LIVE);
    list.sort_by_key(|h| h.t);
    Some(Watched { seconds: seconds as u32, total, list })
}

/// Cuánto hace falta para que cuente como tirón (ajustes propios de Stuttometer).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Conservative,
    Balanced,
    Competitive,
    Forensic,
}

#[derive(Deserialize, Clone, Copy, Debug)]
pub struct StutterOptions {
    /// Vigila todos los programas en lugar del juego elegido.
    pub general: bool,
    pub preset: Preset,
    pub audio: bool,
    pub judder: bool,
    /// Cuenta también las pantallas de carga.
    pub loading: bool,
}

/// `game` vacío: todo el PC.
fn params(game: Option<&str>, o: &StutterOptions, session: &Path, beat: &Path) -> Option<String> {
    let mut out = String::new();
    if let Some(g) = game {
        if g.is_empty() || g.contains(['"', '\0']) {
            return None;
        }
        out += &format!("--target-process {} ", quote_arg(g));
    }
    let preset = match o.preset {
        Preset::Conservative => "conservative",
        Preset::Balanced => "balanced",
        Preset::Competitive => "competitive",
        Preset::Forensic => "forensic",
    };
    out += &format!(
        "--session-file {} --run-while {} --tier full --quiet --preset {preset}",
        quote_arg(&session.to_string_lossy()),
        quote_arg(&beat.to_string_lossy()),
    );
    for (on, flag) in [(!o.audio, " --no-audio"), (!o.judder, " --no-judder"), (!o.loading, " --transition-salience")] {
        if on {
            out += flag;
        }
    }
    Some(out)
}

impl StutterState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn running(&self) -> bool {
        self.lock().run.as_ref().is_some_and(|r| r.alive.load(Ordering::Relaxed))
    }

    /// Abre la ventana original de Stuttometer. Las dos a la vez se quitarían los datos de Windows.
    pub fn open_window(&self, exe: &Path) -> Result<(), &'static str> {
        if self.running() {
            return Err("session_running");
        }
        if !exe.is_file() {
            return Err("not_found");
        }
        match launch_elevated(exe, "", true) {
            Ok(_) => Ok(()),
            Err(ElevError::Cancelled) => Err("cancelled"),
            Err(_) => Err("failed"),
        }
    }

    /// Windows pide permiso de administrador; vuelve cuando el usuario responde.
    pub fn start(&self, exe: &Path, game: Option<&str>, options: &StutterOptions) -> Result<(), &'static str> {
        if self.running() {
            return Err("session_running");
        }
        if !exe.is_file() {
            return Err("not_found");
        }
        let dir = dir();
        std::fs::create_dir_all(&dir).map_err(|_| "io")?;
        let old = sessions(&dir);
        for p in &old[..old.len().saturating_sub(KEEP_FILES - 1)] {
            let _ = std::fs::remove_file(p);
        }
        let stamp = chrono::Utc::now().timestamp_millis();
        // Un aviso por medición: así una nueva nunca mantiene viva la anterior.
        let (session, beat) = (dir.join(format!("{stamp}.jsonl")), dir.join(format!("{stamp}.vivo")));
        let args = params(game, options, &session, &beat).ok_or("invalid_value")?;
        let (stop, alive) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(true)));
        std::fs::write(&beat, "1").map_err(|_| "io")?;
        // Se toca también mientras el usuario decide si da permiso.
        let s = stop.clone();
        std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let _ = std::fs::write(&beat, "1");
                std::thread::sleep(Duration::from_secs(1));
            }
            let _ = std::fs::remove_file(&beat);
        });
        let process = match launch_elevated(exe, &args, false) {
            Ok(p) => p,
            Err(e) => {
                stop.store(true, Ordering::Relaxed);
                return Err(if e == ElevError::Cancelled { "cancelled" } else { "failed" });
            }
        };
        let (s, a) = (stop.clone(), alive.clone());
        *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = game.map(|g| (g.to_string(), session.clone()));
        let watched = session.clone();
        std::thread::spawn(move || {
            process.wait();
            let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
            if live.as_ref().is_some_and(|(_, p)| *p == watched) {
                *live = None;
            }
            drop(live);
            a.store(false, Ordering::Relaxed);
            s.store(true, Ordering::Relaxed);
        });
        let mut g = self.lock();
        g.run = Some(Run { stop, alive });
        g.reader = Some(Reader::new(session));
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(r) = self.lock().run.take() {
            r.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn status(&self) -> StutterStatus {
        let mut g = self.lock();
        let alive = g.run.as_ref().map(|r| r.alive.load(Ordering::Relaxed));
        if g.reader.is_none() {
            g.reader = sessions(&dir()).pop().map(Reader::new);
        }
        let report = g.reader.as_mut().and_then(|r| {
            r.update();
            (!r.report.started.is_empty()).then(|| r.report.clone())
        });
        StutterStatus { running: alive == Some(true), failed: alive == Some(false), report }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escrito por la propia biblioteca de Stuttometer, con datos inventados.
    const SAMPLE: &str = include_str!("fixtures/stutter/s.jsonl");

    #[test]
    fn reads_the_last_fps_line() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.jsonl");
        std::fs::write(&p, "{\"type\":\"header\"}\n{\"type\":\"fps\",\"fps\":59.5}\n{\"type\":\"fps\",\"fps\":61.0}\n{\"type\":\"summary\"}\n{\"type\":\"fps\",\"fps\":9").unwrap();
        assert_eq!(last_fps(&p), Some(61.0));
        std::fs::write(&p, "{\"type\":\"fps\",\"fps\":0}\n").unwrap();
        assert_eq!(last_fps(&p), None);
        *LIVE.lock().unwrap() = Some(("Juego.exe".into(), p.clone()));
        std::fs::write(&p, "{\"type\":\"fps\",\"fps\":75.0}\n").unwrap();
        assert_eq!((live_fps("juego.exe"), live_fps("otro.exe")), (Some(75.0), None));
        *LIVE.lock().unwrap() = None;
    }

    #[test]
    fn sums_up_a_session_file_while_it_grows() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("s.jsonl");
        // A medio escribir: la línea incompleta se deja para la siguiente lectura.
        let cut = SAMPLE.match_indices('\n').nth(2).unwrap().0 + 40;
        std::fs::write(&path, &SAMPLE[..cut]).unwrap();
        let mut r = Reader::new(path.clone());
        r.update();
        assert_eq!(r.report.stutters, 2);
        std::fs::write(&path, SAMPLE).unwrap();
        r.update();
        r.update();
        let rep = r.report;
        assert_eq!((rep.stutters, rep.judder, rep.audio, rep.worst_ms), (3, 1, 1, 120.0));
        assert_eq!(rep.game.as_deref(), Some("juego.exe"));
        let causes: Vec<_> =
            rep.causes.iter().map(|c| (c.id.as_str(), c.count, c.total_ms, c.who.as_deref())).collect();
        assert_eq!(
            causes,
            [
                ("context_switch_interference", 2, 150.0, Some("obs64.exe")),
                ("dpc_isr_spike", 1, 48.5, Some("nvlddmkm.sys")),
            ]
        );
        // La pantalla de carga de 900 ms no cuenta.
        assert_eq!((rep.loading, rep.general, rep.recent.len()), (1, false, 5));
        let kinds: Vec<_> = rep.recent.iter().map(|h| h.kind).collect();
        assert_eq!(kinds, ["judder", "audio", "stutter", "stutter", "stutter"]);
        let last = &rep.recent[4];
        assert_eq!((last.sure_pct, last.evidence[0].module.as_str(), last.evidence[0].ms), (90.0, "nvlddmkm.sys", 2.0));
        assert_eq!((rep.programs[0].name.as_str(), rep.programs[0].count), ("juego.exe", 3));
        let f = rep.fluency.unwrap();
        assert_eq!((f.frames, f.low1, f.low01, f.every_s), (2000, Some(25.0), Some(25.0), None));
        assert!((f.fps - 61.6).abs() < 0.1 && f.lost_ms == 198.5);
        assert!(!rep.partial && rep.started.starts_with("20"));
    }

    #[test]
    fn places_the_hitches_inside_a_stream() {
        let d = tempfile::tempdir().unwrap();
        let line = |at: &str, ms: u32| format!(r#"{{"type":"report","report":{{"timestamp_utc":"{at}","trigger":{{"target_process":"j.exe","source":"DXGI_PRESENT_STUTTER","duration_ms":{ms}}}}}}}"#);
        let now = chrono::Utc::now();
        let at = |s: i64| (now - chrono::Duration::seconds(s)).to_rfc3339();
        let head = format!(r#"{{"type":"header","started_utc":"{}","config_snapshot":{{"target_process":"j.exe"}}}}"#, at(600));
        // Uno antes del directo y dos dentro.
        std::fs::write(d.path().join("1.jsonl"), [head, line(&at(500), 40), line(&at(290), 90), line(&at(100), 30)].join("\n") + "\n").unwrap();
        let w = during_in(d.path(), now - chrono::Duration::seconds(300), now + chrono::Duration::seconds(5)).unwrap();
        assert_eq!((w.total, w.list.iter().map(|h| (h.t, h.ms)).collect::<Vec<_>>()), (2, vec![(10, 90.0), (200, 30.0)]));
        assert!((299..=301).contains(&w.seconds), "{}", w.seconds);
        assert!(during_in(d.path(), now - chrono::Duration::days(2), now - chrono::Duration::days(1)).is_none());
    }

    #[test]
    fn a_weak_or_unknown_cause_is_not_blamed_on_anyone() {
        let mut r = StutterReport::default();
        for (h, c) in [("disk_io_stall", 0.1), ("algo_nuevo", 0.9)] {
            r.add(&serde_json::json!({
                "trigger": {"source": "DXGI_PRESENT_STUTTER", "duration_ms": 20.0, "target_process": "j.exe"},
                "attribution": {"tag": "EXTERNAL_CONTENTION", "process": "otro.exe"},
                "diagnoses": [{"hypothesis": h, "confidence": c}],
            }));
        }
        assert_eq!(r.causes.len(), 1);
        assert_eq!((r.causes[0].id.as_str(), r.causes[0].count, &r.causes[0].who), (UNKNOWN, 2, &None));
    }

    #[test]
    fn idle_programs_are_not_stutters_when_watching_the_whole_pc() {
        let line = |exe: &str| {
            format!(r#"{{"type":"report","report":{{"trigger":{{"target_process":"{exe}","source":"DXGI_PRESENT_STUTTER","duration_ms":50}}}}}}"#)
        };
        let run = |game: &str| {
            let mut r = StutterReport::default();
            r.feed(&format!(r#"{{"type":"header","config_snapshot":{{"target_process":"{game}"}}}}"#));
            for exe in ["Discord.exe", "Discord.exe", "re4.exe"] {
                r.feed(&line(exe));
            }
            r
        };
        let r = run("");
        assert_eq!((r.stutters, r.recent.len(), r.programs[0].name.as_str()), (1, 1, "re4.exe"));
        assert_eq!((r.background[0].name.as_str(), r.background[0].count), ("Discord.exe", 2));
        // Si el usuario eligió vigilar justo ese programa, sí cuenta.
        assert_eq!(run("Discord.exe").stutters, 3);
    }

    /// Manual, solo lee: `cargo test live_sessions -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_sessions() {
        for f in std::fs::read_dir(dir()).unwrap().flatten() {
            let mut r = Reader::new(f.path());
            r.update();
            println!("{:?} tirones={} programas={:?} fondo={:?}", f.file_name(), r.report.stutters, r.report.programs, r.report.background);
        }
    }

    #[test]
    fn whole_pc_or_one_game_with_the_chosen_options() {
        let p = Path::new(r"C:\a b\x");
        let o = StutterOptions { general: false, preset: Preset::Balanced, audio: true, judder: true, loading: false };
        let args = params(Some("mi juego.exe"), &o, p, p).unwrap();
        assert!(args.starts_with(r#"--target-process "mi juego.exe" --session-file "C:\a b\x" "#));
        assert!(args.ends_with("--preset balanced --transition-salience"));
        // El nombre del juego no puede colar otras opciones.
        assert_eq!(params(Some("a\" --tier minimal"), &o, p, p), None);
        assert_eq!(params(Some(""), &o, p, p), None);
        let o = StutterOptions { preset: Preset::Forensic, audio: false, judder: false, loading: true, ..o };
        let all = params(None, &o, p, p).unwrap();
        assert!(all.starts_with("--session-file") && all.ends_with("--preset forensic --no-audio --no-judder"));
    }
}
