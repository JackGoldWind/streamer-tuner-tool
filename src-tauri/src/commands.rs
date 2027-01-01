//! Comandos Tauri expuestos a la interfaz.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::connection::{self, Check, ModeAdvice};
use crate::elevated::{self, ElevError};
use crate::headset::{self, ConnectionMode, HeadsetProfile};
use crate::obscfg::{self, ObsSetup};
use crate::profiles::{Played, Profiles};
use crate::procs::{self, WindowedProcess};
use crate::rules::Mode;
use crate::sampler::{self, Environment, Sampler, Sources};
use crate::session::{
    check_baseline, build_game_session, run_recorder, session_id, test_duration, Progress, MIN_TEST_SAMPLES, RunOutcome,
    SessionKind, SessionRecorder, BASELINE_SECS,
};
use crate::sources::obs::{ObsSource, KEYRING_SERVICE, KEYRING_USER};
use crate::store::{Baseline, GameSession, ObsSettings, Store, VrSettings};
use crate::vertical::{self, VerticalConfig};
use crate::crash::{self, CrashFacts};
use crate::issues::{self, DiagInput, Diagnosis};
use crate::modstate::{self, ModState};
use crate::raipal::{self, Cache, ModDb};
use crate::steam::{self, SteamGame};
use crate::steamstore::{self, StoreHit};
use crate::vrdata::{self, ExtraMod, Symptom, UniversalTraits};
use crate::vrenv::{self, VrEnv};
use crate::vrsupport::{self, GameKeys, VrSupport};
pub use crate::vrsupport::GameVrReport;

pub type SharedSources = Arc<Mutex<Sources>>;

#[tauri::command]
pub fn detect_environment() -> Environment {
    sampler::detect_environment()
}

/// Juego a vigilar en la vista en vivo. No se puede cambiar durante una prueba.
#[tauri::command]
pub fn set_game(
    exe: Option<String>,
    pid: Option<u32>,
    sources: State<'_, SharedSources>,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    let testing = state
        .slot
        .lock()
        .map_err(|_| "sesión no disponible".to_string())?
        .as_ref()
        .is_some_and(|r| r.kind == SessionKind::Test);
    if testing {
        return Err("session_running".into());
    }
    let mut g = sources.lock().map_err(|_| "fuentes no disponibles".to_string())?;
    g.set_game(exe.as_deref(), pid);
    Ok(())
}

/// Guarda la contraseña en el almacén de credenciales, el equipo y el puerto en
/// `settings.json`, y reconecta OBS. La contraseña nunca se registra ni se devuelve
/// en los errores.
#[tauri::command]
pub fn obs_connect(
    host: String,
    port: u16,
    password: String,
    sources: State<'_, SharedSources>,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|e| format!("no se pudo abrir el almacén de credenciales: {e}"))?;
    apply_password(&password, |p| entry.set_password(p), || entry.delete_credential())
        .map_err(|e| format!("no se pudo actualizar la contraseña: {e}"))?;
    let mut g = sources.lock().map_err(|_| "fuentes no disponibles".to_string())?;
    g.set_obs(ObsSource::new(&host, port));
    drop(g);
    state
        .store
        .save_obs_settings(&ObsSettings { host, port })
        .map_err(|_| "save_failed".to_string())
}

/// Equipo y puerto de OBS guardados (para rellenar el formulario).
#[tauri::command]
pub fn obs_settings(state: State<'_, SessionState>) -> ObsSettings {
    state.store.load_obs_settings()
}

/// Exe del juego vigilado ahora mismo (lo pone la vista en vivo o la última prueba).
#[tauri::command]
pub fn get_game(sources: State<'_, SharedSources>) -> Result<Option<String>, String> {
    let g = sources.lock().map_err(|_| "fuentes no disponibles".to_string())?;
    Ok(g.game.exe().map(str::to_owned))
}

#[tauri::command]
pub fn obs_state(sources: State<'_, SharedSources>) -> Result<String, String> {
    let g = sources.lock().map_err(|_| "fuentes no disponibles".to_string())?;
    Ok(g.obs_state().to_string())
}

/// Sesión en curso (solo puede haber una: línea base o prueba).
struct Running {
    kind: SessionKind,
    progress: Progress,
    cancel: Arc<AtomicBool>,
    finish: Arc<AtomicBool>,
}

pub struct SessionState {
    slot: Mutex<Option<Running>>,
    pub(crate) store: Store,
}

impl SessionState {
    pub fn new(store: Store) -> Self {
        Self { slot: Mutex::new(None), store }
    }

    /// ¿Hay una prueba o una línea base en marcha?
    pub(crate) fn busy(&self) -> bool {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
}

#[derive(Serialize)]
pub struct SessionProgress {
    /// "baseline", "test" o "idle".
    pub kind: &'static str,
    pub elapsed_s: u32,
    pub total_s: u32,
}

/// Qué guardar al terminar.
enum Job {
    Baseline { taken_at: String },
    Test { id: String, game_exe: String, mode: Mode, started_at: String, obs_setup: Option<ObsSetup>, played: Played, pid: u32 },
}

fn local_now_iso() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Ocupa el hueco y llama a `spawn`; si falla, lo libera. "session_running" si ya estaba ocupado.
fn register_then<T>(
    slot: &Mutex<Option<T>>,
    value: T,
    spawn: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut g = slot.lock().map_err(|_| "sesión no disponible".to_string())?;
    if g.is_some() {
        return Err("session_running".into());
    }
    *g = Some(value);
    drop(g);
    spawn().inspect_err(|_| {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    })
}

/// Registra la sesión, ejecuta `before` (ya con el hueco ocupado) y lanza el hilo que la graba.
fn launch(
    app: &AppHandle,
    state: &SessionState,
    sampler: &Sampler,
    rec: SessionRecorder,
    job: Job,
    before: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let kind = match job {
        Job::Baseline { .. } => SessionKind::Baseline,
        Job::Test { .. } => SessionKind::Test,
    };
    let progress: Progress = Arc::new(Mutex::new((0, rec.total_s())));
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let running = Running { kind, progress: progress.clone(), cancel: cancel.clone(), finish: stop.clone() };
    let rx = sampler.subscribe();
    let app = app.clone();
    register_then(&state.slot, running, || {
        before()?;
        spawn_session(app, rx, rec, progress, (cancel, stop), job)
    })
}

fn spawn_session(
    app: AppHandle,
    rx: std::sync::mpsc::Receiver<crate::model::Snapshot>,
    rec: SessionRecorder,
    progress: Progress,
    (cancel, stop): (Arc<AtomicBool>, Arc<AtomicBool>),
    job: Job,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("session".into())
        .spawn(move || {
            let prog = progress.clone();
            let game = match &job {
                Job::Test { pid, .. } => Some(*pid),
                Job::Baseline { .. } => None,
            };
            // El juego puede estar minimizado al empezar y al terminar: se mira cada pocos segundos.
            let screen = Arc::new(Mutex::new(None));
            let seen = screen.clone();
            let outcome = run_recorder(&rx, rec, &cancel, &stop, Duration::from_millis(500), move |e, t| {
                if let Ok(mut g) = prog.lock() {
                    *g = (e, t);
                }
                if let Some(size) = game.filter(|_| e % 5 == 1).and_then(procs::window_size) {
                    *seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(size);
                }
            });
            let RunOutcome::Finished { incomplete, snaps } = outcome else { return };
            let state = app.state::<SessionState>();
            {
                let mut slot = state.slot.lock().unwrap_or_else(|e| e.into_inner());
                if cancel.load(Ordering::Relaxed) {
                    return; // cancelada justo al terminar: no se guarda nada
                }
                *slot = None;
            }
            match job {
                Job::Baseline { taken_at } => match check_baseline(taken_at, &snaps) {
                    Ok(b) => finish(&app, state.store.save_baseline(&b), &b),
                    Err(e) => {
                        let _ = app.emit("session_error", e);
                    }
                },
                Job::Test { .. } if stop.load(Ordering::Relaxed) && snaps.len() < MIN_TEST_SAMPLES => {
                    let _ = app.emit("session_error", "test_too_short");
                }
                Job::Test { id, game_exe, mode, started_at, obs_setup, mut played, .. } => {
                    let mut gs = build_game_session(id, game_exe, mode, started_at, incomplete, &snaps);
                    gs.obs_setup = obs_setup;
                    played.screen = *screen.lock().unwrap_or_else(|e| e.into_inner());
                    // Con el juego ya probado: es lo que usó, aunque lo cambiara durante la prueba.
                    played.settings = crate::gamefiles::snapshot(state.store.root().to_path_buf(), &gs.game_exe, None);
                    gs.played = Some(played);
                    finish(&app, state.store.save_session(&gs), &gs);
                }
            }
        })
        .map_err(|e| format!("no se pudo iniciar la sesión: {e}"))?;
    Ok(())
}

fn finish<T: Serialize + Clone>(app: &AppHandle, saved: std::io::Result<()>, record: &T) {
    match saved {
        Ok(()) => {
            let _ = app.emit("session_done", record.clone());
        }
        Err(e) => {
            let _ = app.emit("session_error", format!("save_failed: {e}"));
        }
    }
}

/// Línea base de OBS (60 s). Requiere OBS conectado.
#[tauri::command]
pub fn start_baseline(
    app: AppHandle,
    sources: State<'_, SharedSources>,
    sampler: State<'_, Sampler>,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    if state.slot.lock().map_err(|_| "sesión no disponible".to_string())?.is_some() {
        return Err("session_running".into());
    }
    let connected = sources
        .lock()
        .map_err(|_| "fuentes no disponibles".to_string())?
        .obs_state()
        == "connected";
    if !connected {
        return Err("obs_not_connected".into());
    }
    let rec = SessionRecorder::new(SessionKind::Baseline, BASELINE_SECS, None);
    launch(&app, &state, &sampler, rec, Job::Baseline { taken_at: local_now_iso() }, || Ok(()))
}

/// Prueba de juego (por defecto 150 s). Sin `pid` se busca por nombre de exe.
#[tauri::command]
pub fn start_test(
    game_exe: String,
    pid: Option<u32>,
    mode: Mode,
    duration_s: Option<u32>,
    profile: Option<String>,
    app: AppHandle,
    sources: State<'_, SharedSources>,
    sampler: State<'_, Sampler>,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    // Una medición de OBS en marcha cambia la carga a mitad de la prueba.
    if state.busy() || app.state::<crate::obsmeasure::MeasureState>().running() {
        return Err("session_running".into());
    }
    let pid = match pid.or_else(|| procs::resolve_pid(&game_exe)) {
        Some(p) => p,
        None => return Err("game_not_running".into()),
    };
    let profile = profile.and_then(|id| Profiles::new(state.store.root()).get(&id)).filter(|p| p.game.eq_ignore_ascii_case(&game_exe));
    let played = profile.map(|p| Played { profile: Some(p.id), setup: p.setup, ..Default::default() }).unwrap_or_default();
    let played = Played { nvidia: crate::nvidia::Nvidia::new(state.store.root()).setup(&game_exe), ..played };
    let now = chrono::Local::now();
    let job = Job::Test {
        id: session_id(&now, &game_exe),
        game_exe: game_exe.clone(),
        mode,
        started_at: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        obs_setup: obscfg::obs_root().and_then(|r| obscfg::setup(&r)),
        played,
        pid,
    };
    let rec = SessionRecorder::new(
        SessionKind::Test,
        test_duration(duration_s),
        Some(game_exe.clone()),
    );
    let exe = game_exe.clone();
    launch(&app, &state, &sampler, rec, job, || {
        sources
            .lock()
            .map_err(|_| "fuentes no disponibles".to_string())?
            .set_game(Some(&exe), Some(pid));
        Ok(())
    })
}

#[tauri::command]
pub fn session_progress(state: State<'_, SessionState>) -> SessionProgress {
    let slot = state.slot.lock().unwrap_or_else(|e| e.into_inner());
    match slot.as_ref() {
        None => SessionProgress { kind: "idle", elapsed_s: 0, total_s: 0 },
        Some(r) => {
            let (elapsed_s, total_s) = r.progress.lock().map(|g| *g).unwrap_or((0, 0));
            let kind = match r.kind {
                SessionKind::Baseline => "baseline",
                SessionKind::Test => "test",
            };
            SessionProgress { kind, elapsed_s, total_s }
        }
    }
}

/// Detiene la sesión en curso sin guardar nada.
#[tauri::command]
pub fn cancel_session(state: State<'_, SessionState>) {
    let mut slot = state.slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = slot.take() {
        r.cancel.store(true, Ordering::Relaxed);
    }
}

/// Termina ya la prueba en curso y guarda lo medido (llega por `session_done`). La línea base
/// no se puede acortar.
#[tauri::command]
pub fn finish_session(state: State<'_, SessionState>) {
    let slot = state.slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = slot.as_ref().filter(|r| r.kind == SessionKind::Test) {
        r.finish.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn get_baseline(state: State<'_, SessionState>) -> Option<Baseline> {
    state.store.load_baseline()
}

#[tauri::command]
pub fn list_sessions(game_exe: String, state: State<'_, SessionState>) -> Vec<GameSession> {
    state.store.list_sessions(&game_exe)
}

/// Últimas pruebas de cualquier juego, la más reciente primero.
#[tauri::command]
pub fn recent_sessions(state: State<'_, SessionState>) -> Vec<GameSession> {
    let mut all = state.store.all_sessions();
    all.truncate(50);
    all
}

#[tauri::command]
pub fn list_windowed_processes() -> Vec<WindowedProcess> {
    procs::list_windowed_processes()
}

// ---- Fase 2a: visor, conexión, OpenXR, cierre de programas y vertical ----

#[tauri::command]
pub fn list_headsets() -> Vec<HeadsetProfile> {
    headset::builtin()
}

#[tauri::command]
pub fn vr_settings(state: State<'_, SessionState>) -> VrSettings {
    state.store.load_vr_settings()
}

/// Elige el visor. Al cambiarlo se olvida el modo guardado (era de otro visor).
#[tauri::command]
pub fn set_headset(id: String, state: State<'_, SessionState>) -> Result<VrSettings, String> {
    if headset::find(&id).is_none() {
        return Err("unknown_headset".into());
    }
    let mut s = state.store.load_vr_settings();
    if s.headset.as_deref() != Some(id.as_str()) {
        s.mode = None;
    }
    s.headset = Some(id);
    state.store.save_vr_settings(&s).map_err(|_| "save_failed".to_string())?;
    Ok(s)
}

#[tauri::command]
pub fn set_mode(mode: ConnectionMode, state: State<'_, SessionState>) -> Result<VrSettings, String> {
    let mut s = state.store.load_vr_settings();
    s.mode = Some(mode);
    state.store.save_vr_settings(&s).map_err(|_| "save_failed".to_string())?;
    Ok(s)
}

#[derive(Serialize)]
pub struct ConnectionReport {
    pub env: VrEnv,
    pub advice: ModeAdvice,
    /// El modo guardado o, si no hay, el recomendado.
    pub mode: Option<ConnectionMode>,
    pub checks: Vec<Check>,
}

/// Perfil del visor guardado; "no_headset" si no hay o ya no existe.
pub(crate) fn saved_profile(state: &SessionState) -> Result<(HeadsetProfile, VrSettings), String> {
    let s = state.store.load_vr_settings();
    let profile = s.headset.as_deref().and_then(headset::find).ok_or_else(|| "no_headset".to_string())?;
    Ok((profile, s))
}

pub(crate) async fn probe_async() -> Result<VrEnv, String> {
    tauri::async_runtime::spawn_blocking(vrenv::probe)
        .await
        .map_err(|_| "failed".to_string())
}

/// Modo con el que se comprueba: el de ese juego ("Probar conexiones") o el guardado en Gafas.
fn mode_for(state: &SessionState, game: Option<&str>, s: &VrSettings) -> Option<ConnectionMode> {
    game.and_then(|g| state.store.load_connections().game(g).effective()).or(s.mode)
}

#[tauri::command]
pub async fn connection_report(
    game: Option<String>,
    state: State<'_, SessionState>,
) -> Result<ConnectionReport, String> {
    let (profile, s) = saved_profile(&state)?;
    let env = probe_async().await?;
    let advice = connection::recommend_mode(&profile, &env);
    let mode = mode_for(&state, game.as_deref(), &s).or(advice.mode);
    let checks = mode.map(|m| connection::checks(&profile, m, &env)).unwrap_or_default();
    Ok(ConnectionReport { env, advice, mode, checks })
}

fn elev_code(e: ElevError) -> &'static str {
    match e {
        ElevError::NotAvailable => "not_available",
        ElevError::Missing => "missing",
        ElevError::Cancelled => "cancelled",
        ElevError::Failed(_) => "failed",
    }
}

/// Cambia el runtime OpenXR activo (UAC). Guarda el runtime anterior en `openxr_undo`
/// solo si la elevación termina bien y todavía no había uno guardado.
#[tauri::command]
pub async fn apply_openxr(path: String, state: State<'_, SessionState>) -> Result<(), String> {
    apply_openxr_impl(path, &state).await
}

pub(crate) async fn apply_openxr_impl(path: String, state: &SessionState) -> Result<(), String> {
    let previous = tauri::async_runtime::spawn_blocking(move || {
        let previous = vrenv::probe().openxr_active.map(|r| r.path);
        elevated::request_set_openxr(&path).map(|_| previous)
    })
    .await
    .map_err(|_| "failed".to_string())?
    .map_err(|e| elev_code(e).to_string())?;
    let mut s = state.store.load_vr_settings();
    if s.openxr_undo.is_none() && previous.is_some() {
        s.openxr_undo = previous;
        state.store.save_vr_settings(&s).map_err(|_| "save_failed".to_string())?;
    }
    Ok(())
}

/// Vuelve al runtime OpenXR que había antes de la app; solo lo borra si tiene éxito.
#[tauri::command]
pub async fn undo_openxr(state: State<'_, SessionState>) -> Result<(), String> {
    let target = state
        .store
        .load_vr_settings()
        .openxr_undo
        .ok_or_else(|| "nothing_to_undo".to_string())?;
    tauri::async_runtime::spawn_blocking(move || elevated::request_set_openxr(&target))
        .await
        .map_err(|_| "failed".to_string())?
        .map_err(|e| elev_code(e).to_string())?;
    // Se vuelve a leer tras la espera de UAC: no pisar cambios hechos mientras tanto.
    let mut s = state.store.load_vr_settings();
    s.openxr_undo = None;
    state.store.save_vr_settings(&s).map_err(|_| "save_failed".to_string())
}

/// ¿Puede la app cerrar `exe` en este modo? Solo si está en sus conflictos.
pub fn close_allowed(profile: &HeadsetProfile, mode: ConnectionMode, exe: &str) -> bool {
    let exe = exe.to_lowercase();
    profile
        .modes
        .iter()
        .find(|m| m.mode == mode)
        .is_some_and(|m| m.conflicts.iter().any(|c| c.to_lowercase() == exe))
}

/// Decide el resultado: ninguna instancia -> "not_running"; había y no se cerró
/// ninguna -> "close_failed"; con que se cierre una, cuenta como cerrado.
pub fn close_outcome(found: usize, killed: usize) -> Result<(), &'static str> {
    match (found, killed) {
        (0, _) => Err("not_running"),
        (_, 0) => Err("close_failed"),
        _ => Ok(()),
    }
}

/// Cierra todas las instancias de `exe`; devuelve (encontradas, cerradas).
fn kill_by_name(exe: &str) -> (usize, usize) {
    let Ok(mut sys) = sysinfo::System::new() else { return (0, 0) };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let (mut found, mut killed) = (0, 0);
    for p in sys.processes().values() {
        if p.name().to_string_lossy().to_lowercase() == exe {
            found += 1;
            if p.kill() {
                killed += 1;
            }
        }
    }
    (found, killed)
}

/// Cierra un programa que estorba (la interfaz pide confirmación antes de llamar).
#[tauri::command]
pub async fn close_program(
    exe: String,
    game: Option<String>,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    let (profile, s) = saved_profile(&state)?;
    let mode = match mode_for(&state, game.as_deref(), &s) {
        Some(m) => Some(m),
        None => {
            let env = probe_async().await?;
            connection::recommend_mode(&profile, &env).mode
        }
    };
    blocking(move || close_blocking(&profile, mode, &exe)).await?
}

/// Cierra `exe` si el modo lo permite entre sus conflictos (la confirmación la pide la interfaz).
pub(crate) fn close_blocking(profile: &HeadsetProfile, mode: Option<ConnectionMode>, exe: &str) -> Result<(), String> {
    let exe = exe.to_lowercase();
    if !mode.is_some_and(|m| close_allowed(profile, m, &exe)) {
        return Err("not_allowed".into());
    }
    let (found, killed) = kill_by_name(&exe);
    close_outcome(found, killed).map_err(str::to_string)
}

/// Ejecuta trabajo bloqueante fuera del hilo asíncrono.
pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "failed".to_string())
}

/// Conexión que SteamVR tiene ahora mismo (lee el registro; la interfaz lo pide a ritmo bajo).
#[tauri::command]
pub async fn live_connection() -> Option<crate::vrconn::DetectedConnection> {
    tauri::async_runtime::spawn_blocking(vrenv::current_connection).await.ok().flatten()
}

#[tauri::command]
pub fn vertical_info() -> Option<VerticalConfig> {
    vertical::read_config()
}

/// Contraseña vacía (OBS sin autenticación): borra la entrada en vez de guardar
/// un secreto vacío; "sin entrada" no es un error.
pub fn apply_password(
    password: &str,
    set: impl FnOnce(&str) -> keyring::Result<()>,
    delete: impl FnOnce() -> keyring::Result<()>,
) -> keyring::Result<()> {
    if password.is_empty() {
        match delete() {
            Err(keyring::Error::NoEntry) => Ok(()),
            r => r,
        }
    } else {
        set(password)
    }
}

// ---- Fase 2b-1: buscador de juegos, informe de VR y "Algo falla" ----

/// Mínimo de letras del texto de búsqueda.
const MIN_TERM_CHARS: usize = 2;

pub fn term_ok(term: &str) -> bool {
    term.trim().chars().count() >= MIN_TERM_CHARS
}

/// Resultados de tienda con los instalados primero y sin repetir `app_id`.
pub fn merge_hits(store: Vec<StoreHit>, installed: &[SteamGame]) -> Vec<(Option<String>, String, bool)> {
    let mut seen = std::collections::HashSet::new();
    let (mut first, mut rest) = (Vec::new(), Vec::new());
    for hit in store {
        if !seen.insert(hit.app_id.clone()) {
            continue;
        }
        let is_installed = installed.iter().any(|g| g.app_id == hit.app_id);
        let row = (Some(hit.app_id), hit.name, is_installed);
        if is_installed { first.push(row) } else { rest.push(row) }
    }
    first.extend(rest);
    first
}

/// Juegos instalados cuyo nombre contiene el texto, sin distinguir mayúsculas.
pub fn local_search<'a>(installed: &'a [SteamGame], term: &str) -> Vec<&'a SteamGame> {
    let needle = term.trim().to_lowercase();
    installed.iter().filter(|g| g.name.to_lowercase().contains(&needle)).collect()
}

/// ¿Se puede abrir esta URL? `https://` y es el `website` de un mod de la caché o de los datos propios.
pub fn page_allowed(url: &str, db: &ModDb, extra: &[ExtraMod]) -> bool {
    url.starts_with("https://")
        && (db.mods.iter().any(|m| m.website == url) || extra.iter().any(|m| m.website == url))
}

/// Hay un mod universal cargado y existe uno específico para el juego.
pub fn loaded_is_worse(state: &ModState, universal: &[UniversalTraits], support: &VrSupport) -> bool {
    !issues::universal_loaded(state, universal).is_empty() && !support.specific.is_empty()
}

#[derive(Serialize, Clone, Debug)]
pub struct VrDbStatus {
    pub age_hours: Option<u64>,
    pub mods: usize,
    pub skipped: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct GameHit {
    pub app_id: Option<String>,
    pub name: String,
    pub installed: bool,
    pub support: VrSupport,
    pub universal_traits: Option<UniversalTraits>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SearchResult {
    pub offline: bool,
    pub hits: Vec<GameHit>,
}

/// Lee `mods.json` de la caché; sin archivo o ilegible, base vacía (no hay que fiarse del resto).
fn load_mod_db(cache: &Cache) -> ModDb {
    let empty = || ModDb { mods: vec![], skipped: 0 };
    if !cache.mods_path().exists() {
        return empty();
    }
    std::fs::read_to_string(cache.mods_path())
        .ok()
        .and_then(|t| raipal::parse_mods(&t).ok())
        .unwrap_or_else(empty)
}

fn universal_traits_for(support: &VrSupport, universal: &[UniversalTraits]) -> Option<UniversalTraits> {
    let kind = support.universal.as_ref()?.kind;
    universal.iter().find(|u| u.kind == kind).cloned()
}

fn db_status() -> VrDbStatus {
    let cache = Cache::default_dir();
    let db = load_mod_db(&cache);
    VrDbStatus { age_hours: cache.age_hours(SystemTime::now()), mods: db.mods.len(), skipped: db.skipped }
}

fn installed_library() -> Vec<SteamGame> {
    steam::steam_root().map(|r| steam::installed_games(&r)).unwrap_or_default()
}

/// Ruta completa de un exe en marcha, para juegos fuera de las bibliotecas de Steam.
fn running_exe_path(exe: &str) -> Option<PathBuf> {
    let mut sys = sysinfo::System::new().ok()?;
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    sys.processes()
        .values()
        .find(|p| p.name().to_string_lossy().eq_ignore_ascii_case(exe))
        .and_then(|p| p.exe().map(PathBuf::from))
}

fn search_blocking(term: String) -> Result<SearchResult, String> {
    if !term_ok(&term) {
        return Err("term_short".into());
    }
    let term = term.trim().to_string();
    let cache = Cache::default_dir();
    let refresh_failed = cache.refresh_if_stale(SystemTime::now()).is_err();
    let db = load_mod_db(&cache);
    let extra = vrdata::extra_mods();
    let universal = vrdata::universal();
    let library = installed_library();

    let (store, store_failed) = match steamstore::search(&term) {
        Ok(hits) => (hits, false),
        Err(_) => {
            let local = local_search(&library, &term)
                .into_iter()
                .map(|g| StoreHit { app_id: g.app_id.clone(), name: g.name.clone() })
                .collect();
            (local, true)
        }
    };

    let mut native_cache = steamstore::VrCategoryCache::load_default();
    let games_db = cache.games_db_path();
    let now = chrono::Utc::now();
    // Tras el primer fallo de red no se vuelve a intentar: solo valores guardados.
    let mut network_down = store_failed;
    let hits = merge_hits(store, &library)
        .into_iter()
        .map(|(app_id, name, installed)| {
            let id = app_id.clone().unwrap_or_default();
            let engine = raipal::engine_for(&games_db, "Steam", &id);
            let native = if network_down {
                native_cache.cached(&id)
            } else {
                let (native, failed) = native_cache.native_vr_tracked(&id, now);
                network_down = failed;
                native.or_else(|| native_cache.cached(&id))
            };
            let keys = GameKeys { steam: app_id.clone(), exe: None, title: Some(name.clone()) };
            let support = vrsupport::classify(&keys, native, engine, &db, &extra, &universal);
            let universal_traits = universal_traits_for(&support, &universal);
            GameHit { app_id, name, installed, support, universal_traits }
        })
        .collect();
    Ok(SearchResult { offline: refresh_failed || store_failed, hits })
}

/// Dónde está un juego: la ruta real del proceso en marcha manda (los nombres como Game.exe
/// se repiten); si no está en marcha se busca por nombre en las bibliotecas de Steam.
pub(crate) struct Located {
    pub(crate) steam: Option<SteamGame>,
    pub(crate) exe_path: Option<PathBuf>,
}

pub(crate) fn locate_game(exe: &str) -> Located {
    locate_all(exe).into_iter().next().unwrap_or(Located { steam: None, exe_path: None })
}

/// Todos los candidatos: el proceso en marcha si lo hay (uno solo); si no, cada juego de las
/// bibliotecas con un exe de ese nombre. Las escrituras exigen que haya uno solo.
pub(crate) fn locate_all(exe: &str) -> Vec<Located> {
    let library = installed_library();
    match running_exe_path(exe) {
        Some(path) => vec![Located { steam: steam::find_by_path(&library, &path).cloned(), exe_path: Some(path) }],
        None => steam::find_all_by_exe(&library, exe)
            .into_iter()
            .map(|(g, path)| Located { steam: Some(g.clone()), exe_path: Some(path) })
            .collect(),
    }
}

/// Último cierre del juego: informes de Unity y `Player.log` (mismo lector acotado que el estado del mod).
fn crash_for(exe_path: &Path) -> Option<CrashFacts> {
    let log = modstate::player_log_path(exe_path).and_then(|p| modstate::read_log_text(&p));
    crash::latest(
        exe_path.parent()?,
        &std::env::temp_dir(),
        log.as_ref().map(|(text, modified)| (text.as_str(), *modified)),
    )
}

fn report_blocking(exe: String, env: &VrEnv) -> GameVrReport {
    report_located(&exe, env).0
}

pub(crate) fn report_located(exe: &str, env: &VrEnv) -> (GameVrReport, Located) {
    let exe = exe.to_string();
    let cache = Cache::default_dir();
    // Con respaldo de 15 min tras un fallo; sin red se sigue con la caché.
    let _ = cache.refresh_if_stale(SystemTime::now());
    let db = load_mod_db(&cache);
    let extra = vrdata::extra_mods();
    let universal = vrdata::universal();
    let located = locate_game(&exe);
    let state = located
        .exe_path
        .as_deref()
        .map(modstate::probe)
        .unwrap_or(ModState { loader: None, plugins: vec![], log: None });
    let crash = located.exe_path.as_deref().and_then(crash_for);

    let games_db = cache.games_db_path();
    let exe_key = vrsupport::normalize(&exe);
    let steam_game = located.steam.clone();
    let keys = GameKeys {
        steam: steam_game.as_ref().map(|g| g.app_id.clone()),
        exe: Some(exe.clone()),
        title: steam_game.as_ref().map(|g| g.name.clone()),
    };
    let engine = steam_game
        .as_ref()
        .and_then(|g| raipal::engine_for(&games_db, "Steam", &g.app_id))
        .or_else(|| raipal::engine_for(&games_db, "NormalizedExecutable", &exe_key));
    let native = steam_game.as_ref().and_then(|g| {
        let mut native_cache = steamstore::VrCategoryCache::load_default();
        native_cache
            .native_vr(&g.app_id, chrono::Utc::now())
            .or_else(|| native_cache.cached(&g.app_id))
    });

    let support = vrsupport::classify(&keys, native, engine, &db, &extra, &universal);
    let report = GameVrReport {
        loaded_is_worse: loaded_is_worse(&state, &universal, &support),
        loaded_detect_names: issues::universal_loaded(&state, &universal)
            .iter()
            .flat_map(|u| u.detect_names.iter().cloned())
            .collect(),
        universal_traits: universal_traits_for(&support, &universal),
        steam: steam_game,
        support,
        state,
        crash,
        connection: env.connection.clone(),
    };
    (report, located)
}

#[tauri::command]
pub async fn vr_db_status() -> Result<VrDbStatus, String> {
    tauri::async_runtime::spawn_blocking(db_status).await.map_err(|_| "failed".to_string())
}

#[tauri::command]
pub async fn refresh_vr_db() -> Result<VrDbStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        Cache::default_dir().refresh().map_err(|_| "network".to_string())?;
        Ok(db_status())
    })
    .await
    .map_err(|_| "failed".to_string())?
}

#[tauri::command]
pub async fn search_games(term: String) -> Result<SearchResult, String> {
    tauri::async_runtime::spawn_blocking(move || search_blocking(term))
        .await
        .map_err(|_| "failed".to_string())?
}

#[tauri::command]
pub async fn game_vr_report(exe: String) -> Result<GameVrReport, String> {
    blocking(move || report_blocking(exe, &vrenv::probe())).await
}

#[tauri::command]
pub async fn diagnose_game(
    exe: String,
    symptom: Symptom,
    state: State<'_, SessionState>,
) -> Result<Diagnosis, String> {
    let game_mode = state.store.load_connections().game(&exe).effective();
    let env = probe_async().await?;
    let (report, env) = blocking(move || (report_blocking(exe, &env), env)).await?;
    // Sin visor guardado no hay comprobación OpenXR, pero el diagnóstico sigue.
    let openxr_check = saved_profile(&state).ok().and_then(|(profile, s)| {
        let mode = game_mode.or(s.mode).or(connection::recommend_mode(&profile, &env).mode)?;
        connection::checks(&profile, mode, &env).into_iter().find(|c| c.id == "openxr")
    });
    let universal = vrdata::universal();
    let extra = vrdata::extra_mods();
    let input = DiagInput {
        support: &report.support,
        state: &report.state,
        env: &env,
        openxr_check: openxr_check.as_ref(),
        universal: &universal,
        crash: report.crash.as_ref(),
        extra: &extra,
    };
    Ok(issues::diagnose(symptom, &input, &vrdata::known_issues()))
}

pub(crate) fn shell_open(url: &str) -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(file.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    // ShellExecuteW devuelve un valor mayor que 32 si tuvo éxito.
    result.0 as isize > 32
}

/// Abre un programa en su carpeta. Si pide permiso de administrador, lo pregunta Windows.
pub(crate) fn shell_start(program: &std::path::Path, args: &str, dir: Option<&std::path::Path>) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (file, args) = (wide(program.as_os_str()), wide(args.as_ref()));
    let dir = dir.map(|d| wide(d.as_os_str()));
    let result = unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(file.as_ptr()), PCWSTR(args.as_ptr()), dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())), SW_SHOWNORMAL)
    };
    result.0 as isize > 32
}

/// Abre en el navegador la página de un mod, solo si la URL sale de los datos.
#[tauri::command]
pub async fn open_mod_page(url: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = load_mod_db(&Cache::default_dir());
        if !page_allowed(&url, &db, &vrdata::extra_mods()) {
            return Err("not_allowed".to_string());
        }
        if shell_open(&url) { Ok(()) } else { Err("failed".to_string()) }
    })
    .await
    .map_err(|_| "failed".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raipal::parse_mods;
    use crate::vrdata::extra_mods;
    use std::cell::Cell;

    fn quest() -> HeadsetProfile {
        headset::find("quest2").expect("perfil quest2")
    }

    #[test]
    fn close_allowed_accepts_conflicts_of_the_mode_ignoring_case() {
        let p = quest();
        let spec = p.modes.iter().find(|m| m.mode == ConnectionMode::LinkCable).unwrap();
        let exe = spec.conflicts.first().expect("el modo tiene conflictos").clone();
        assert!(close_allowed(&p, ConnectionMode::LinkCable, &exe));
        assert!(close_allowed(&p, ConnectionMode::LinkCable, &exe.to_uppercase()));
    }

    #[test]
    fn close_allowed_rejects_exe_of_another_mode_only() {
        let p = quest();
        let own: Vec<String> = p.modes.iter().find(|m| m.mode == ConnectionMode::LinkCable).unwrap().conflicts.clone();
        let other = p
            .modes
            .iter()
            .filter(|m| m.mode != ConnectionMode::LinkCable)
            .flat_map(|m| m.conflicts.iter())
            .find(|e| !own.contains(e))
            .expect("algún conflicto exclusivo de otro modo")
            .clone();
        assert!(!close_allowed(&p, ConnectionMode::LinkCable, &other));
    }

    #[test]
    fn close_allowed_rejects_explorer_and_unknown_mode() {
        let p = quest();
        assert!(!close_allowed(&p, ConnectionMode::LinkCable, "explorer.exe"));
        assert!(!close_allowed(&p, ConnectionMode::LinkCable, ""));
    }

    #[test]
    fn close_outcome_distinguishes_none_found_from_kill_failed() {
        assert_eq!(close_outcome(0, 0), Err("not_running"));
        assert_eq!(close_outcome(2, 0), Err("close_failed"));
        assert_eq!(close_outcome(2, 1), Ok(()));
        assert_eq!(close_outcome(1, 1), Ok(()));
    }

    #[test]
    fn elev_errors_map_to_codes() {
        assert_eq!(elev_code(ElevError::NotAvailable), "not_available");
        assert_eq!(elev_code(ElevError::Missing), "missing");
        assert_eq!(elev_code(ElevError::Cancelled), "cancelled");
        assert_eq!(elev_code(ElevError::Failed(5)), "failed");
    }

    #[test]
    fn register_then_releases_slot_when_spawn_fails() {
        let slot: Mutex<Option<u8>> = Mutex::new(None);
        assert!(register_then(&slot, 1, || Err("spawn".into())).is_err());
        assert!(slot.lock().unwrap().is_none());
        assert!(register_then(&slot, 2, || Ok(())).is_ok());
        let mut ran = false;
        let r = register_then(&slot, 3, || { ran = true; Ok(()) });
        assert_eq!(r, Err("session_running".to_string()));
        assert!(!ran && *slot.lock().unwrap() == Some(2));
    }

    #[test]
    fn empty_password_deletes_and_ignores_no_entry() {
        let set_called = Cell::new(false);
        let r = apply_password(
            "",
            |_| { set_called.set(true); Ok(()) },
            || Err(keyring::Error::NoEntry),
        );
        assert!(r.is_ok() && !set_called.get());
    }

    #[test]
    fn non_empty_password_is_stored() {
        let stored = Cell::new(false);
        let r = apply_password("x", |_| { stored.set(true); Ok(()) }, || panic!("no debe borrar"));
        assert!(r.is_ok() && stored.get());
    }

    fn sg(id: &str, name: &str) -> SteamGame {
        SteamGame { played: None, app_id: id.into(), name: name.into(), install_dir: std::path::PathBuf::new() }
    }

    fn sh(id: &str, name: &str) -> StoreHit {
        StoreHit { app_id: id.into(), name: name.into() }
    }

    #[test]
    fn term_needs_two_letters() {
        assert!(!term_ok(""));
        assert!(!term_ok("  a "));
        assert!(term_ok("hl"));
        assert!(term_ok(" é1 "));
    }

    #[test]
    fn merge_puts_installed_first_without_repeats() {
        let store = vec![sh("1", "Uno"), sh("2", "Dos"), sh("1", "Uno"), sh("3", "Tres")];
        let installed = vec![sg("3", "Tres"), sg("9", "Otro")];
        let r = merge_hits(store, &installed);
        assert_eq!(
            r,
            vec![
                (Some("3".to_string()), "Tres".to_string(), true),
                (Some("1".to_string()), "Uno".to_string(), false),
                (Some("2".to_string()), "Dos".to_string(), false),
            ]
        );
    }

    #[test]
    fn local_search_is_case_insensitive_contains() {
        let lib = vec![sg("1", "Half-Life: Alyx"), sg("2", "Stanley")];
        let r = local_search(&lib, "  ALYX ");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].app_id, "1");
        assert!(local_search(&lib, "zzz").is_empty());
    }

    #[test]
    fn merge_empty_store_is_empty() {
        assert!(merge_hits(vec![], &[sg("3", "Tres")]).is_empty());
    }

    #[test]
    fn page_allowed_only_https_urls_from_the_data() {
        let db = parse_mods(include_str!("fixtures/raipal-mods.json")).unwrap();
        let extra = extra_mods();
        let heaven = db.mods.iter().find(|m| m.id == "HeavenVr").unwrap().website.clone();
        assert!(heaven.starts_with("https://"));
        assert!(page_allowed(&heaven, &db, &[]));
        assert!(!page_allowed(&heaven.replacen("https://", "http://", 1), &db, &[]));
        assert!(!page_allowed("https://example.com/malo", &db, &extra));
        assert!(!page_allowed("", &db, &extra));
        let own = &extra[0].website;
        assert_eq!(page_allowed(own, &db, &extra), own.starts_with("https://"));
        assert!(!page_allowed(own, &db, &[]) || db.mods.iter().any(|m| &m.website == own));
    }

    fn support(specific: usize) -> VrSupport {
        let r = crate::vrsupport::classify(
            &crate::vrsupport::GameKeys { steam: Some("1703340".into()), exe: None, title: None },
            None,
            Some(crate::raipal::EngineInfo { engine: crate::raipal::Engine::Unity, version: None }),
            &parse_mods(include_str!("fixtures/raipal-mods.json")).unwrap(),
            &extra_mods(),
            &vrdata::universal(),
        );
        assert!(!r.specific.is_empty());
        VrSupport { specific: r.specific.into_iter().take(specific).collect(), ..r }
    }

    fn state_with_plugins(plugins: &[&str]) -> ModState {
        ModState { loader: None, plugins: plugins.iter().map(|s| s.to_string()).collect(), log: None }
    }

    #[test]
    fn loaded_is_worse_needs_universal_loaded_and_specific_available() {
        let uni = vrdata::universal();
        assert!(loaded_is_worse(&state_with_plugins(&["UUVR.dll"]), &uni, &support(1)));
        assert!(!loaded_is_worse(&state_with_plugins(&["UUVR.dll"]), &uni, &support(0)));
        assert!(!loaded_is_worse(&state_with_plugins(&["OtroMod.dll"]), &uni, &support(1)));
        assert!(!loaded_is_worse(&state_with_plugins(&[]), &uni, &support(1)));
    }
}
