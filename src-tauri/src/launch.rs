//! «Jugar»: abre el juego elegido como lo haría su tienda.

use crate::library::Start;
use serde::Serialize;
use std::path::{Path, PathBuf};

fn open(s: &Start, exe: Option<PathBuf>) -> Result<(), &'static str> {
    let ok = match s {
        Start::Address(url) => crate::commands::shell_open(url),
        Start::Program(p) => crate::commands::shell_start(p, "", p.parent()),
        Start::Launcher => return Err("launch_own"),
        Start::Exe => {
            let p = exe.ok_or("mod_no_program")?;
            crate::commands::shell_start(&p, "", p.parent())
        }
    };
    if ok { Ok(()) } else { Err("launch_failed") }
}

/// Un texto que no puede cerrar las comillas de la orden: Windows no deja usarlas en un archivo.
fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.to_string_lossy().replace('"', ""))
}

fn running(id: &str) -> bool {
    crate::library::chosen(id).is_some_and(|g| {
        let all = crate::gamefiles::processes();
        if crate::minecraft::is_craft(&g.dir) {
            return crate::minecraft::running(&g.dir, &all);
        }
        let root = crate::mods::key_of(&g.dir) + "\\";
        // El lanzador de la tienda o un servicio no son el juego: basta con no abrirlo dos veces.
        all.iter().any(|(_, p)| p.as_ref().is_some_and(|p| crate::mods::key_of(p).starts_with(&root)))
    })
}

#[derive(Serialize)]
pub struct Ways {
    /// Se puede abrir con los mods de Reloaded-II.
    mods: bool,
}

#[tauri::command]
pub async fn launch_ways(game: String, exe: Option<String>) -> Result<Ways, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = || crate::library::program_path(&game, exe.as_deref()?);
        Ways { mods: crate::reloaded::home().is_some() && path().is_some_and(|p| crate::reloaded::can_launch(&p).is_some()) }
    })
    .await
    .map_err(|_| "launch_failed".into())
}

#[tauri::command]
pub async fn launch(game: String, exe: Option<String>, mods: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = crate::library::start(&game).ok_or("game_gone")?;
        if running(&game) {
            return Err("launch_running");
        }
        let path = exe.and_then(|e| crate::library::program_path(&game, &e));
        if !mods {
            return open(&start, path);
        }
        let p = path.ok_or("mod_no_program")?;
        let launcher = crate::reloaded::can_launch(&p).ok_or("rl_missing")?;
        if crate::commands::shell_start(&launcher, &format!("--launch {}", quoted(&p)), launcher.parent()) { Ok(()) } else { Err("launch_failed") }
    })
    .await
    .map_err(|_| "launch_failed")?
    .map_err(String::from)
}
