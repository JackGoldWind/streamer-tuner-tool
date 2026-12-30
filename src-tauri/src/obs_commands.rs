//! Órdenes de la pestaña de OBS.

use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{blocking, SessionState, SharedSources};
use crate::gamedvr::{DvrState, GameDvr};
use crate::obsapply::{Backup, CodecChange, ObsFiles, StreamPlan};
use crate::obscfg::{self, obs_running, ObsReport};
use crate::obslog::{self, StreamReport};
use crate::obsmeasure::{self, MeasureState};
use crate::obssaved::SavedInfo;
use crate::obstune::{self, Rung};
use crate::obsprofiler::{self, Profile};
use crate::pcinfo::{self, PcReport};
use crate::precheck::{self, Precheck};
use crate::sampler::Sampler;
use crate::stutter::{StutterOptions, StutterState, StutterStatus};
use crate::timeline::{Head, LiveReport, Timeline};
use crate::tools::{Tool, ToolsState};
use crate::winlog;

fn files() -> Result<ObsFiles, &'static str> {
    ObsFiles::real().ok_or("not_found")
}

/// Para guardar o cambiar ajustes: con unos de prueba puestos, se guardarían esos.
fn settled() -> Result<ObsFiles, &'static str> {
    if obstune::pending() {
        return Err("tune_pending");
    }
    files()
}

/// `scene`: escena que se emite ahora (solo elige qué escena se analiza).
#[tauri::command]
pub async fn obs_report(scene: Option<String>) -> Result<ObsReport, String> {
    blocking(move || obscfg::obs_root().and_then(|r| obscfg::report(&r, scene.as_deref())))
        .await?
        .ok_or_else(|| "not_found".to_string())
}

/// Resultado de los últimos directos, según los registros de OBS y de Windows.
#[tauri::command]
pub async fn obs_history() -> Result<Vec<StreamReport>, String> {
    blocking(|| Some(obslog::history(&obscfg::obs_root()?, obs_running(), &winlog::obs_failures(60))))
        .await?
        .ok_or_else(|| "not_found".to_string())
}

#[tauri::command]
pub async fn pc_report() -> Result<PcReport, String> {
    blocking(|| pcinfo::read(obscfg::obs_root().and_then(|r| obscfg::last_hags(&r)))).await
}

/// Micrófonos y disco de grabación, para la revisión previa. Tarda unos segundos: escucha el micrófono.
#[tauri::command]
pub async fn precheck(app: AppHandle) -> Result<Precheck, String> {
    let cfg = app.state::<SessionState>().store.load_obs_settings();
    blocking(move || precheck::run(&cfg)).await?.map_err(String::from)
}

/// Llama la atención sin robar el foco: parpadea en la barra de tareas y, si se pide, notificación.
#[tauri::command]
pub fn live_alert(title: String, body: String, toast: bool, app: AppHandle) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    if toast {
        let cut = |s: String| s.chars().take(200).collect::<String>();
        app.notification().builder().title(cut(title)).body(cut(body)).show().map_err(|_| "failed".to_string())?;
    }
    Ok(())
}

#[derive(serde::Serialize)]
pub struct StreamReports {
    /// Segundos que lleva el directo que se está grabando.
    recording_s: Option<u32>,
    list: Vec<Head>,
}

/// Directos medidos por la app, del más reciente al más antiguo.
#[tauri::command]
pub async fn stream_reports(app: AppHandle) -> Result<StreamReports, String> {
    blocking(move || {
        let t = app.state::<Timeline>();
        StreamReports { recording_s: t.elapsed(), list: t.reports().list() }
    })
    .await
}

#[tauri::command]
pub async fn stream_report(id: String, app: AppHandle) -> Result<LiveReport, String> {
    blocking(move || app.state::<Timeline>().reports().load(&id)).await?.ok_or_else(|| "not_found".to_string())
}

#[tauri::command]
pub async fn stream_report_remove(id: String, app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let t = app.state::<Timeline>();
        !t.is_current(&id) && t.reports().remove(&id)
    })
    .await?
    .then_some(())
    .ok_or_else(|| "failed".to_string())
}

/// Programas abiertos que gastan algo; `None` la primera vez, que solo toma la referencia.
#[tauri::command]
pub async fn tools_report(app: AppHandle) -> Result<Option<Vec<Tool>>, String> {
    blocking(move || app.state::<ToolsState>().read()).await
}

/// Páginas propias que la app puede abrir. La interfaz manda el nombre, nunca la dirección.
#[tauri::command]
pub async fn open_link(name: String) -> Result<(), String> {
    let url = match name.as_str() {
        "kofi" => "https://ko-fi.com/jackgoldwind",
        "repo" => concat!(env!("CARGO_PKG_REPOSITORY")),
        "releases" => concat!(env!("CARGO_PKG_REPOSITORY"), "/releases"),
        "issues" => concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
        _ => return Err("not_allowed".into()),
    };
    match blocking(move || crate::commands::shell_open(url)).await? {
        true => Ok(()),
        false => Err("failed".into()),
    }
}

/// Prepara el script de OBS que mide las fuentes y devuelve dónde está.
#[tauri::command]
pub async fn obs_profiler_setup() -> Result<String, String> {
    blocking(obsprofiler::setup).await?.map_err(str::to_string)
}

/// Tiempo de dibujo de cada fuente ahora. Hay que llamarla cada pocos segundos: si no, OBS deja de medir.
#[tauri::command]
pub async fn obs_profiler_read() -> Result<Option<Profile>, String> {
    blocking(obsprofiler::read).await?.map_err(str::to_string)
}

fn stuttometer(app: &AppHandle, name: &str) -> Result<std::path::PathBuf, String> {
    Ok(app.path().resource_dir().map_err(|_| "not_found")?.join("stuttometer").join(name))
}

/// Vigila los tirones del juego elegido o de todo el PC. Windows pide permiso de administrador.
#[tauri::command]
pub async fn stutter_start(app: AppHandle, options: StutterOptions) -> Result<(), String> {
    let game = match options.general {
        true => None,
        false => {
            let sources = app.state::<SharedSources>();
            let exe = sources.lock().unwrap_or_else(|e| e.into_inner()).game.exe().map(str::to_owned);
            Some(exe.ok_or("no_game")?)
        }
    };
    let exe = stuttometer(&app, "stuttometer.exe")?;
    blocking(move || app.state::<StutterState>().start(&exe, game.as_deref(), &options))
        .await?
        .map_err(str::to_string)
}

/// Abre la ventana original de Stuttometer, con todas sus opciones.
#[tauri::command]
pub async fn stutter_window(app: AppHandle) -> Result<(), String> {
    let exe = stuttometer(&app, "stuttometer_gui.exe")?;
    blocking(move || app.state::<StutterState>().open_window(&exe)).await?.map_err(str::to_string)
}

#[tauri::command]
pub fn stutter_stop(state: State<'_, StutterState>) {
    state.stop();
}

#[tauri::command]
pub async fn stutter_status(app: AppHandle) -> Result<StutterStatus, String> {
    blocking(move || app.state::<StutterState>().status()).await
}

#[tauri::command]
pub async fn obs_backups() -> Result<Vec<Backup>, String> {
    blocking(|| files().map(|f| f.list())).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_backup(name: String) -> Result<Backup, String> {
    blocking(move || settled()?.backup(&name)).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_apply(change: CodecChange) -> Result<(), String> {
    blocking(move || settled()?.apply(&change, obs_running)).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_restore(id: String) -> Result<(), String> {
    blocking(move || settled()?.restore(&id, obs_running)).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_apply_plan(plan: StreamPlan) -> Result<(), String> {
    blocking(move || settled()?.apply_stream(&plan, obs_running)).await?.map_err(str::to_string)
}

/// Ajustes guardados: los predeterminados (`game` vacío) y los de cada juego.
#[tauri::command]
pub async fn obs_saved() -> Result<Vec<SavedInfo>, String> {
    blocking(|| files()?.saved_list()).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_saved_set(game: String) -> Result<(), String> {
    blocking(move || settled()?.save_current(&game)).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_saved_remove(game: String) -> Result<(), String> {
    blocking(move || files()?.remove_saved(&game)).await?.map_err(str::to_string)
}

#[tauri::command]
pub async fn obs_saved_apply(game: String) -> Result<(), String> {
    blocking(move || settled()?.apply_saved(&game, obs_running)).await?.map_err(str::to_string)
}

/// Busca el mejor ajuste. El avance llega por `obs_tune`; se para con `obs_measure_stop`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn obs_tune_start(
    rungs: Vec<Rung>,
    start: usize,
    game_exe: String,
    pid: u32,
    app: AppHandle,
    state: State<'_, MeasureState>,
    session: State<'_, SessionState>,
    sources: State<'_, SharedSources>,
    sampler: State<'_, Sampler>,
) -> Result<(), String> {
    if session.busy() {
        return Err("session_running".into());
    }
    let cancel = state.begin()?;
    sources.lock().unwrap_or_else(|e| e.into_inner()).set_game(Some(&game_exe), Some(pid));
    let (cfg, rx) = (session.store.load_obs_settings(), sampler.subscribe());
    let handle = app.clone();
    let spawned = std::thread::Builder::new().name("obs-tune".into()).spawn(move || {
        obstune::search(&cfg, (&rungs, start), &rx, &cancel, &obstune::pending_path(), |p| {
            if !matches!(p.state, "running" | "restoring") {
                handle.state::<MeasureState>().end();
            }
            let _ = handle.emit("obs_tune", p);
        });
        // Solo hace algo si no se pudieron devolver los ajustes.
        let h = handle.clone();
        obstune::recover_later(
            move || handle.state::<SessionState>().store.load_obs_settings(),
            move || h.state::<MeasureState>().running(),
        );
    });
    spawned.map(|_| ()).map_err(|_| {
        state.end();
        "io".to_string()
    })
}

#[tauri::command]
pub async fn obs_replay(app: AppHandle, vertical: bool, on: bool) -> Result<(), String> {
    if app.state::<MeasureState>().running() {
        return Err("session_running".into());
    }
    let cfg = app.state::<SessionState>().store.load_obs_settings();
    blocking(move || obstune::replay(&cfg, vertical, on)).await?.map_err(str::to_string)
}

/// Deja puesto el ajuste encontrado, con OBS abierto y copia previa.
#[tauri::command]
pub async fn obs_tune_apply(app: AppHandle, rung: Rung) -> Result<(), String> {
    let session = app.state::<SessionState>();
    if session.busy() {
        return Err("session_running".into());
    }
    app.state::<MeasureState>().begin()?;
    let cfg = session.store.load_obs_settings();
    let r = blocking(move || obstune::apply(&cfg, &rung, &obstune::pending_path())).await;
    app.state::<MeasureState>().end();
    r?.map_err(str::to_string)
}

/// Mide las fuentes de la escena actual. El avance llega por el evento `obs_measure`.
#[tauri::command]
pub fn obs_measure_start(
    app: AppHandle,
    state: State<'_, MeasureState>,
    session: State<'_, SessionState>,
    sampler: State<'_, Sampler>,
) -> Result<(), String> {
    let cancel = state.begin()?;
    let (cfg, rx) = (session.store.load_obs_settings(), sampler.subscribe());
    let handle = app.clone();
    let spawned = std::thread::Builder::new().name("obs-measure".into()).spawn(move || {
        obsmeasure::measure(&cfg, &rx, &cancel, &obsmeasure::pending_path(), |p| {
            // Se libera antes del último aviso, para que la interfaz pueda empezar otra.
            if p.state != "running" {
                handle.state::<MeasureState>().end();
            }
            let _ = handle.emit("obs_measure", p);
        });
    });
    spawned.map(|_| ()).map_err(|_| {
        state.end();
        "io".to_string()
    })
}

#[tauri::command]
pub fn obs_measure_stop(state: State<'_, MeasureState>) {
    state.stop();
}

/// Oculta o muestra una fuente que el usuario elige en la lista.
#[tauri::command]
pub async fn obs_source_visible(
    app: AppHandle,
    scene: String,
    item_id: i64,
    visible: bool,
) -> Result<(), String> {
    if app.state::<MeasureState>().running() {
        return Err("session_running".into());
    }
    let cfg = app.state::<SessionState>().store.load_obs_settings();
    blocking(move || obsmeasure::toggle(&cfg, &scene, item_id, visible)).await?.map_err(str::to_string)
}

#[tauri::command]
pub fn game_dvr_state() -> DvrState {
    GameDvr::real().state()
}

#[tauri::command]
pub fn game_dvr_set(off: bool) -> Result<DvrState, String> {
    let d = GameDvr::real();
    if off { d.turn_off() } else { d.restore() }?;
    Ok(d.state())
}
