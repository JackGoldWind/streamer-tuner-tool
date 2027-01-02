pub mod changes;
pub mod commands;
pub mod connection;
pub mod conntest;
pub mod conntest_commands;
pub mod crash;
pub mod elevated;
pub mod gamedvr;
pub mod library;
mod loaders;
pub mod nvidia;
pub mod gamefiles;
mod gamematch;
pub mod plaincfg;
pub mod headset;
pub mod issues;
pub mod modcfg;
pub mod model;
pub mod mods;
mod dotnet;
pub mod modsearch;
pub mod added;
pub mod prefs;
mod modini;
mod modset;
pub mod scaling;
pub mod needs;
pub mod banana;
pub mod kit;
pub mod launch;
pub mod minecraft;
pub mod modrinth;
pub mod reloaded;
pub mod shaders;
mod disks;
mod downloads;
mod packs;
pub mod modstate;
pub mod net;
pub mod obs_commands;
pub mod obsapply;
pub mod obscfg;
pub mod obslog;
pub mod obsmeasure;
pub mod obsprofiler;
pub mod obssaved;
pub mod obstune;
pub mod pcinfo;
pub mod precheck;
pub mod procs;
pub mod raipal;
pub mod roles;
pub mod rules;
pub mod sampler;
pub mod session;
pub mod setup;
pub mod setup_commands;
pub mod sources;
pub mod startlog;
pub mod stats;
pub mod steam;
pub mod steamstore;
pub mod vrdata;
pub mod vrconn;
pub mod vrenv;
pub mod vrsupport;
mod language;
mod profiles;
mod share;
pub mod store;
pub mod stutter;
pub mod timeline;
mod updates;
pub mod tools;
pub mod vertical;
pub mod winlog;
mod tune_commands;
mod vrtune;
mod wintune;

use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};

/// Si la ventana no ha cargado pasado este tiempo, se muestra igualmente y se apunta.
const LOAD_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

pub fn run() {
    startlog::install_panic_hook();
    startlog::block_hooks();
    startlog::note(&format!("inicio, versión {}", env!("CARGO_PKG_VERSION")));
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        // La ventana nace oculta y sale cuando ya tiene contenido: nunca se ve en blanco.
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                startlog::note("ventana lista");
                let _ = webview.window().show();
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(d) = event {
                if let Some(d) = packs::dragged(d) {
                    let _ = window.emit("mod_drag", d);
                }
            }
        })
        .setup(|app| {
            watch_close(app.handle());
            let shown = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(LOAD_LIMIT);
                if let Some(w) = shown.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(true) {
                        startlog::note("la ventana no cargó a tiempo");
                        let _ = w.show();
                    }
                }
            });
            let store = store::Store::new(store::Store::default_root());
            added::start(store.root().to_path_buf());
            let sources = Arc::new(Mutex::new(sampler::Sources::real(&store.load_obs_settings())));
            app.manage(sources.clone());
            let handle = app.handle().clone();
            let sampler = sampler::Sampler::start(
                sources,
                move |snap| {
                    let _ = handle.emit("snapshot", snap);
                },
                sampler::TICK,
            );
            app.manage(timeline::Timeline::start(store::Store::default_root(), sampler.subscribe()));
            app.manage(sampler);
            app.manage(commands::SessionState::new(store));
            app.manage(obsmeasure::MeasureState::default());
            app.manage(stutter::StutterState::default());
            app.manage(tools::ToolsState::default());
            obsprofiler::refresh_script();
            let h = app.handle().clone();
            obsmeasure::recover_on_start(
                || store::Store::new(store::Store::default_root()).load_obs_settings(),
                move || h.state::<obsmeasure::MeasureState>().running(),
            );
            let h = app.handle().clone();
            obstune::recover_later(
                || store::Store::new(store::Store::default_root()).load_obs_settings(),
                move || h.state::<obsmeasure::MeasureState>().running(),
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::detect_environment,
            commands::set_game,
            commands::get_game,
            commands::obs_connect,
            commands::obs_state,
            commands::obs_settings,
            commands::start_baseline,
            commands::start_test,
            commands::session_progress,
            commands::cancel_session,
            commands::finish_session,
            commands::get_baseline,
            commands::list_sessions,
            commands::recent_sessions,
            commands::list_windowed_processes,
            commands::list_headsets,
            commands::vr_settings,
            commands::set_headset,
            commands::set_mode,
            commands::connection_report,
            commands::apply_openxr,
            commands::undo_openxr,
            commands::close_program,
            commands::vertical_info,
            commands::live_connection,
            commands::vr_db_status,
            commands::refresh_vr_db,
            commands::search_games,
            commands::game_vr_report,
            commands::diagnose_game,
            commands::open_mod_page,
            conntest_commands::game_connection,
            conntest_commands::connection_options,
            conntest_commands::choose_connection,
            conntest_commands::mark_connection,
            conntest_commands::apply_connection_fix,
            conntest_commands::open_connection_program,
            setup_commands::setup_report,
            setup_commands::apply_setup_step,
            setup_commands::setup_remove,
            setup_commands::list_changes,
            setup_commands::undo_change,
            setup_commands::mod_config,
            setup_commands::set_mod_config,
            setup_commands::reset_mod_config,
            obs_commands::obs_report,
            obs_commands::obs_history,
            obs_commands::pc_report,
            obs_commands::obs_profiler_setup,
            obs_commands::obs_profiler_read,
            obs_commands::precheck,
            obs_commands::live_alert,
            updates::new_version,
            language::installer_lang,
            profiles::profiles_list,
            profiles::profile_save,
            profiles::profile_remove,
            added::game_add,
            added::games_add_folder,
            added::game_added_set,
            library::games_installed,
            library::game_programs,
            library::game_cover,
            nvidia::nvidia_state,
            nvidia::nvidia_set,
            nvidia::nvidia_restore,
            mods::mods_state,
            mods::mods_install,
            mods::mods_versions,
            mods::mods_config,
            mods::mods_config_set,
            scaling::scaling_state,
            scaling::scaling_config,
            scaling::scaling_config_set,
            scaling::scaling_forget,
            scaling::scaling_open,
            scaling::scaling_page,
            scaling::magpie_versions,
            scaling::magpie_put,
            scaling::magpie_remove,
            mods::mods_set,
            mods::mods_remove,
            mods::mods_progress,
            mods::mods_cancel,
            mods::mods_page,
            mods::mods_folder,
            kit::kit_put,
            kit::kit_open,
            reloaded::reloaded_switch,
            reloaded::reloaded_image,
            reloaded::reloaded_config,
            reloaded::reloaded_config_set,
            shaders::shaders_state,
            shaders::shaders_warm,
            shaders::shaders_record,
            shaders::shaders_by_hand,
            launch::launch,
            launch::launch_ways,
            packs::packs_list,
            packs::packs_pick,
            packs::packs_preview,
            packs::packs_drop,
            packs::packs_add,
            packs::packs_do,
            needs::mod_needs,
            packs::packs_vanilla,
            packs::packs_config,
            packs::packs_tool,
            packs::packs_take,
            packs::packs_dropped,
            packs::packs_banana,
            packs::packs_modrinth,
            packs::packs_modrinth_plan,
            banana::banana_files,
            modsearch::modsearch_clear,
            downloads::downloads_watch,
            downloads::downloads_look,
            packs::packs_image,
            packs::packs_image_pick,
            modsearch::modsearch_image,
            packs::packs_wear,
            packs::packs_profile_new,
            packs::packs_profile_drop,
            packs::packs_place_pick,
            packs::packs_place_set,
            packs::packs_developers,
            modsearch::modsearch,
            modsearch::modsites,
            modsearch::modsites_add,
            modsearch::modsites_remove,
            modsearch::modsearch_open,
            gamefiles::gamefiles_list,
            gamefiles::gamefiles_pick,
            gamefiles::gamefiles_forget,
            gamefiles::gamefiles_folder,
            gamefiles::gamefiles_guide,
            gamefiles::gamefiles_state,
            gamefiles::gamefiles_set,
            gamefiles::gamefiles_restore,
            share::share_status,
            share::share_preview,
            share::share_set,
            share::share_details,
            share::share_run,
            share::share_look,
            share::share_publish,
            share::share_forget,
            share::share_vote,
            share::community,
            tune_commands::windows_state,
            tune_commands::windows_set,
            tune_commands::windows_back,
            tune_commands::startup_set,
            tune_commands::windows_page,
            tune_commands::vr_tune,
            tune_commands::vr_tune_set,
            tune_commands::vr_tune_back,
            tune_commands::vr_debug_tool,
            obs_commands::stream_reports,
            obs_commands::stream_report,
            obs_commands::stream_report_remove,
            obs_commands::tools_report,
            obs_commands::open_link,
            obs_commands::stutter_start,
            obs_commands::stutter_stop,
            obs_commands::stutter_window,
            obs_commands::stutter_status,
            obs_commands::obs_backups,
            obs_commands::obs_backup,
            obs_commands::obs_apply,
            obs_commands::obs_restore,
            obs_commands::obs_apply_plan,
            obs_commands::obs_saved,
            obs_commands::obs_saved_set,
            obs_commands::obs_saved_remove,
            obs_commands::obs_saved_apply,
            obs_commands::obs_tune_start,
            obs_commands::obs_tune_apply,
            obs_commands::obs_replay,
            obs_commands::obs_measure_start,
            obs_commands::obs_measure_stop,
            obs_commands::obs_source_visible,
            obs_commands::game_dvr_state,
            obs_commands::game_dvr_set,
        ])
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|app, event| match event {
            tauri::RunEvent::ExitRequested { code, .. } => {
                startlog::note(&format!("se pide cerrar ({code:?})"));
                finish_closing(app.clone());
                // Si se estaba midiendo, la fuente oculta vuelve a verse antes de salir.
                app.state::<obsmeasure::MeasureState>().stop_and_wait(std::time::Duration::from_secs(12));
            }
            tauri::RunEvent::Exit => {
                app.state::<timeline::Timeline>().flush();
                startlog::note("cierre normal");
            }
            _ => {}
        }),
        Err(e) => {
            startlog::note(&format!("no se pudo abrir: {e}"));
            startlog::alert(&format!("No se pudo abrir la app.\n\n{e}"));
        }
    }
}

/// Escucha el cierre directamente de Windows, sin pasar por el bucle de ventanas.
fn watch_close(app: &tauri::AppHandle) {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_CLOSE;
    static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();
    unsafe extern "system" fn on_message(h: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        if msg == WM_CLOSE {
            if let Some(app) = APP.get() {
                finish_closing(app.clone());
            }
        }
        unsafe { DefSubclassProc(h, msg, w, l) }
    }
    let _ = APP.set(app.clone());
    let Some(hwnd) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) else { return };
    if !unsafe { SetWindowSubclass(HWND(hwnd.0), Some(on_message), 1, 0) }.as_bool() {
        startlog::note("no se pudo vigilar el cierre");
    }
}

/// A veces el bucle de ventanas se queda dormido con el cierre a medias y la app no termina:
/// se le despierta y, si ni así sale, se guarda lo que haya y se sale desde aquí.
fn finish_closing(app: tauri::AppHandle) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(move || {
            for _ in 0..6 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let _ = app.run_on_main_thread(|| {});
            }
            app.state::<obsmeasure::MeasureState>().stop_and_wait(std::time::Duration::from_secs(12));
            app.state::<timeline::Timeline>().flush();
            startlog::note("cierre forzado: la ventana no respondía");
            std::process::exit(0);
        });
    });
}
