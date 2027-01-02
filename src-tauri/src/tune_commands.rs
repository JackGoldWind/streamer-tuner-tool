//! Órdenes de las pestañas «Optimizar Windows» y «Ajustes de VR».

use crate::commands::{blocking, shell_open, shell_start};
use crate::commands::SessionState;
use crate::vrtune::{self, Files, VrTune};
use crate::wintune::{self, Tune, Windows};
use std::collections::BTreeMap;
use tauri::State;

fn cpu() -> Option<String> {
    let mut sys = sysinfo::System::new().ok()?;
    sys.refresh_cpu_all();
    sys.cpus().first().map(|c| c.brand().trim().to_string())
}

fn windows() -> Windows {
    Tune::real().state(cpu().as_deref())
}

#[tauri::command]
pub async fn windows_state() -> Result<Windows, String> {
    blocking(windows).await
}

/// Cambia esos ajustes de Windows. Si uno falla, los anteriores quedan hechos y se pueden deshacer.
#[tauri::command]
pub async fn windows_set(values: BTreeMap<String, String>) -> Result<Windows, String> {
    blocking(move || {
        for (id, v) in &values {
            Tune::real().set(id, v)?;
        }
        Ok(windows())
    })
    .await?
    .map_err(|e: &str| e.to_string())
}

#[tauri::command]
pub async fn windows_back(id: String) -> Result<Windows, String> {
    blocking(move || Tune::real().back(&id).map(|_| windows())).await?.map_err(String::from)
}

#[tauri::command]
pub async fn startup_set(id: String, on: bool) -> Result<Windows, String> {
    blocking(move || Tune::real().startup_set(&id, on).map(|_| windows())).await?.map_err(String::from)
}

#[tauri::command]
pub async fn windows_page(id: String) -> Result<(), String> {
    let page = wintune::page(&id).ok_or("not_found")?;
    blocking(move || shell_open(page)).await?.then_some(()).ok_or_else(|| "sh_open".into())
}

/// Juegos de VR que SteamVR conoce: su número y su nombre.
fn vr_games() -> Vec<(String, String)> {
    let read = || -> Option<Vec<(String, String)>> {
        let text = std::fs::read_to_string(crate::steam::steam_root()?.join("config").join("steamapps.vrmanifest")).ok()?;
        let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let list = v.get("applications")?.as_array()?.iter();
        Some(
            list.filter_map(|a| {
                let app = a.get("app_key")?.as_str()?.strip_prefix("steam.app.")?.to_string();
                Some((app, a.get("strings")?.as_object()?.values().next()?.get("name")?.as_str()?.to_string()))
            })
            .collect(),
        )
    };
    read().unwrap_or_default()
}

fn vr_state(refresh: Vec<u32>) -> Result<VrTune, &'static str> {
    let s = Files::real().ok_or("vrt_none")?.state(vrtune::running(), &vr_games())?;
    Ok(VrTune { refresh, debug_tool: vrtune::debug_tool().is_some(), ..s })
}

/// Hercios de las gafas elegidas.
fn refresh(state: &SessionState) -> Vec<u32> {
    state.store.load_vr_settings().headset.and_then(|h| crate::headset::find(&h)).map(|h| h.refresh_hz).unwrap_or_default()
}

#[tauri::command]
pub async fn vr_tune(state: State<'_, SessionState>) -> Result<VrTune, String> {
    let hz = refresh(&state);
    blocking(move || vr_state(hz)).await?.map_err(String::from)
}

#[tauri::command]
pub async fn vr_tune_set(values: BTreeMap<String, f64>, state: State<'_, SessionState>) -> Result<VrTune, String> {
    let hz = refresh(&state);
    blocking(move || {
        Files::real().ok_or("vrt_none")?.set(&values, vrtune::running())?;
        vr_state(hz)
    })
    .await?
    .map_err(String::from)
}

#[tauri::command]
pub async fn vr_tune_back(state: State<'_, SessionState>) -> Result<VrTune, String> {
    let hz = refresh(&state);
    blocking(move || {
        Files::real().ok_or("vrt_none")?.back(vrtune::running())?;
        vr_state(hz)
    })
    .await?
    .map_err(String::from)
}

#[tauri::command]
pub async fn vr_debug_tool() -> Result<(), String> {
    blocking(|| vrtune::debug_tool().is_some_and(|p| shell_start(&p, "", p.parent()))).await?.then_some(()).ok_or_else(|| "sh_open".into())
}
