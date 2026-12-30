//! Comandos de "Probar conexiones". La interfaz manda el juego, el modo y el id de una
//! comprobación; nunca rutas: qué programa se abre o se cierra se decide siempre aquí.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use crate::commands::{
    apply_openxr_impl, blocking, close_blocking, probe_async, report_located, saved_profile, shell_open, SessionState,
};
use crate::connection::{self, Fix};
use crate::conntest::{self, ConnOption, GameConnection};
use crate::headset::ConnectionMode;
use crate::issues;
use crate::setup_commands::game_running;
use crate::vrconn::DetectedConnection;
use crate::vrdata;

#[derive(Serialize)]
pub struct ConnOptions {
    pub game: GameConnection,
    pub options: Vec<ConnOption>,
    pub connection: Option<DetectedConnection>,
}

/// Lo guardado para un juego (rápido: no mira el equipo).
#[tauri::command]
pub fn game_connection(exe: String, state: State<'_, SessionState>) -> GameConnection {
    state.store.load_connections().game(&exe)
}

#[tauri::command]
pub async fn connection_options(exe: String, state: State<'_, SessionState>) -> Result<ConnOptions, String> {
    let (profile, _) = saved_profile(&state)?;
    let env = probe_async().await?;
    let (refs, env) = {
        let exe = exe.clone();
        blocking(move || {
            let (report, _) = report_located(&exe, &env);
            let refs =
                issues::reference_connections(&report.support, &report.state, &vrdata::extra_mods(), &vrdata::universal());
            (refs, env)
        })
        .await?
    };
    // Se lee al final: lo que el usuario marque durante la comprobación ya cuenta.
    let game = state.store.load_connections().game(&exe);
    let options = conntest::options(&profile, &env, &refs, &game);
    Ok(ConnOptions { game, options, connection: env.connection })
}

fn edit(state: &SessionState, exe: &str, f: impl FnOnce(&mut GameConnection)) -> Result<(), String> {
    if exe.trim().is_empty() {
        return Err("not_found".into());
    }
    let mut book = state.store.load_connections();
    f(book.game_mut(exe));
    state.store.save_connections(&book).map_err(|_| "save_failed".to_string())
}

/// Elige la conexión que se va a probar en este juego (solo lo guarda).
#[tauri::command]
pub fn choose_connection(exe: String, mode: ConnectionMode, state: State<'_, SessionState>) -> Result<(), String> {
    edit(&state, &exe, |g| g.chosen = Some(mode))
}

/// Anota si la conexión funcionó en este juego; `works` nulo borra lo anotado.
#[tauri::command]
pub fn mark_connection(
    exe: String,
    mode: ConnectionMode,
    works: Option<bool>,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    edit(&state, &exe, |g| g.mark(mode, works, chrono::Local::now().to_rfc3339()))
}

/// Aplica el arreglo de una comprobación (cerrar un programa o fijar OpenXR). La comprobación se
/// vuelve a calcular aquí; con el juego abierto no se toca nada.
#[tauri::command]
pub async fn apply_connection_fix(
    exe: String,
    mode: ConnectionMode,
    check_id: String,
    state: State<'_, SessionState>,
) -> Result<(), String> {
    let (profile, _) = saved_profile(&state)?;
    let env = probe_async().await?;
    let fix = connection::checks(&profile, mode, &env)
        .into_iter()
        .find(|c| c.id == check_id)
        .map(|c| c.fix)
        .ok_or_else(|| "not_running".to_string())?;
    if blocking(move || game_running(&exe)).await? {
        return Err("game_running".into());
    }
    match fix {
        Fix::CloseProgram(program) => blocking(move || close_blocking(&profile, Some(mode), &program)).await?,
        Fix::SetOpenXr(manifest) => apply_openxr_impl(manifest, &state).await,
        _ => Err("not_allowed".into()),
    }
}

/// Programa del PC que necesita cada conexión: candidatos fijos, el primero que exista.
fn program_candidates(mode: ConnectionMode) -> &'static [&'static str] {
    match mode {
        ConnectionMode::VirtualDesktop => &["C:/Program Files/Virtual Desktop Streamer/VirtualDesktop.Streamer.exe"],
        ConnectionMode::LinkCable | ConnectionMode::AirLink => &[
            "C:/Program Files/Meta Horizon/Support/oculus-client/Client.exe",
            "C:/Program Files/Meta Horizon/Support/oculus-client/OculusClient.exe",
            "C:/Program Files/Oculus/Support/oculus-client/OculusClient.exe",
            "C:/Program Files/Oculus/Support/oculus-client/Client.exe",
        ],
        ConnectionMode::SteamLink => &[],
    }
}

/// Lo que hay que abrir para esa conexión; `None` si el programa no está.
fn program_target(mode: ConnectionMode, exists: &dyn Fn(&Path) -> bool) -> Option<String> {
    if mode == ConnectionMode::SteamLink {
        return Some("steam://rungameid/250820".into()); // SteamVR
    }
    program_candidates(mode)
        .iter()
        .map(PathBuf::from)
        .find(|p| exists(p))
        .map(|p| p.to_string_lossy().replace('/', "\\"))
}

#[tauri::command]
pub async fn open_connection_program(mode: ConnectionMode) -> Result<(), String> {
    blocking(move || {
        let target = program_target(mode, &|p| p.is_file()).ok_or_else(|| "missing_program".to_string())?;
        if shell_open(&target) { Ok(()) } else { Err("failed".to_string()) }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_target_only_uses_known_programs() {
        let none = |_: &Path| false;
        let all = |_: &Path| true;
        assert_eq!(program_target(ConnectionMode::AirLink, &none), None);
        assert_eq!(program_target(ConnectionMode::VirtualDesktop, &none), None);
        assert_eq!(
            program_target(ConnectionMode::VirtualDesktop, &all).unwrap(),
            r"C:\Program Files\Virtual Desktop Streamer\VirtualDesktop.Streamer.exe"
        );
        assert_eq!(
            program_target(ConnectionMode::LinkCable, &all),
            program_target(ConnectionMode::AirLink, &all)
        );
        assert!(program_target(ConnectionMode::SteamLink, &none).unwrap().starts_with("steam://"));
    }

    #[test]
    fn edit_rejects_empty_exe_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let st = SessionState::new(crate::store::Store::new(dir.path().to_path_buf()));
        assert!(edit(&st, " ", |_| ()).is_err());
        edit(&st, "A.exe", |g| g.chosen = Some(ConnectionMode::AirLink)).unwrap();
        edit(&st, "b.exe", |g| g.mark(ConnectionMode::SteamLink, Some(true), "x".into())).unwrap();
        let book = st.store.load_connections();
        assert_eq!(book.game("a.exe").chosen, Some(ConnectionMode::AirLink));
        assert_eq!(book.game("B.EXE").effective(), Some(ConnectionMode::SteamLink));
    }
}
