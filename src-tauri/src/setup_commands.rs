//! Comandos Tauri de 2b-2: Configurar, ajustes del mod y Deshacer.

use std::path::{Path, PathBuf};

use tauri::State;

use crate::changes::{Change, Journal};
use crate::commands::{
    apply_openxr_impl, blocking, close_blocking, locate_all, locate_game, report_located, Located, SessionState,
};
use crate::connection;
use crate::headset::{self, ConnectionMode, HeadsetProfile};
use crate::modcfg::{self, CfgFile};
use crate::modstate::{self, ModState};
use crate::setup::{self, SetupInput, SetupStep, StepAction, StepKind};
use crate::steam::SteamGame;
use crate::vrdata::{self, Guide};
use crate::vrenv;
use crate::vrsupport::GameVrReport;

// ---- Fase 2b-2: Configurar, ajustes del mod y Deshacer ----
//
// La interfaz solo manda `exe` e ids (o archivo/sección/clave/valor del editor); toda ruta se
// calcula aquí y toda escritura pasa por `changes::Journal`.

/// Tope de lectura de un `.cfg`: uno mayor no es un archivo de ajustes (se salta; con `io` al escribir).
const MAX_CFG_BYTES: u64 = 1024 * 1024;

/// Compara el nombre de un proceso con el exe elegido, sin distinguir mayúsculas.
pub fn name_matches(process: &str, exe: &str) -> bool {
    process.eq_ignore_ascii_case(exe)
}

/// ¿Hay un proceso con el nombre del exe elegido? Si no se puede saber, se asume que sí (no se escribe).
pub(crate) fn game_running(exe: &str) -> bool {
    let Ok(mut sys) = sysinfo::System::new() else { return true };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| name_matches(&p.name().to_string_lossy(), exe))
}

/// Nombre de archivo `.cfg` simple: sin rutas ni unidades, y nunca el `BepInEx.cfg` general.
pub fn cfg_file_name_ok(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty()
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
        && lower.ends_with(".cfg")
        && lower != ".cfg"
        && lower != "bepinex.cfg"
}

fn named(p: &Path, name: &str) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
}

/// Ruta de red (`\\servidor\…`, `//…`, `\\?\UNC\…`); las `\\?\C:\…` no lo son.
fn is_unc(p: &Path) -> bool {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return rest.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(r"UNC\"));
    }
    s.starts_with(r"\\") || s.starts_with("//")
}

/// De `…/BepInEx/core/BepInEx.Preloader.dll` a `…/BepInEx/config`. La carpeta `core` debe colgar
/// de una carpeta llamada `BepInEx`; sin `..` ni rutas de red.
pub fn bepinex_config_dir(target: &Path) -> Option<PathBuf> {
    if is_unc(target) || target.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return None;
    }
    let core = target.parent()?;
    let bepinex = core.parent()?;
    if !named(core, "core") || !named(bepinex, "BepInEx") {
        return None;
    }
    Some(bepinex.join("config"))
}

/// La carpeta `config` ya resuelta (enlaces y `..` incluidos) debe seguir siendo `…/BepInEx/config`
/// y no ser de red. Existir es requisito: se escribe solo en una carpeta de mod real.
fn verified_config_dir(dir: PathBuf) -> Option<PathBuf> {
    let canon = std::fs::canonicalize(&dir).ok()?;
    let plain = match canon.to_string_lossy().strip_prefix(r"\\?\") {
        Some(rest) if !is_unc(&canon) => PathBuf::from(rest),
        _ => canon.clone(),
    };
    (!is_unc(&canon) && named(&plain, "config") && named(plain.parent()?, "BepInEx")).then_some(plain)
}

/// Carpeta `config` del BepInEx cargado. Para escribir (`healthy_only`) el cargador debe estar sano
/// y activo: con el objetivo borrado, en una carpeta temporal o desactivado no se toca nada.
/// El destino sale del `doorstop_config.ini` del juego y puede estar fuera de la instalación y de
/// Rai Pal a propósito (RaiManager carga mods desde donde el usuario los extrajo, p. ej.
/// `D:\Mods\StanleyVR`); por eso solo se acota por forma (`BepInEx/config`), no por ubicación.
fn mod_config_dir(state: &ModState, game_dir: &Path, healthy_only: bool) -> Option<PathBuf> {
    let loader = state.loader.as_ref()?;
    if healthy_only && (!loader.active() || loader.in_temp) {
        return None;
    }
    verified_config_dir(bepinex_config_dir(&modstate::resolve_target(&loader.target, game_dir))?)
}

/// Candidato único para escribir: ninguno => `not_found`; varios juegos distintos con ese nombre
/// de exe => `ambiguous_game` (no se adivina cuál).
fn select_unique(mut candidates: Vec<Located>) -> Result<Located, &'static str> {
    candidates.dedup_by(|a, b| a.exe_path == b.exe_path);
    match candidates.len() {
        0 => Err("not_found"),
        1 => Ok(candidates.remove(0)),
        _ => Err("ambiguous_game"),
    }
}

/// Candidato al que pertenece un cambio del registro: el que tiene la ruta anotada dentro de sus
/// raíces permitidas. Ninguno => `not_found`.
fn select_for_path(
    candidates: Vec<Located>,
    path: &Path,
    roots_of: impl Fn(&Located) -> Vec<PathBuf>,
) -> Result<Located, &'static str> {
    candidates
        .into_iter()
        .find(|c| crate::changes::allowed(path, &roots_of(c)))
        .ok_or("not_found")
}

/// Carpetas donde se puede escribir para este juego: su instalación de Steam y la config del mod.
fn write_roots(steam: &Option<SteamGame>, config_dir: Option<&PathBuf>) -> Vec<PathBuf> {
    steam
        .iter()
        .map(|g| g.install_dir.clone())
        .chain(config_dir.cloned())
        .collect()
}

/// ¿Es `step_id` un paso automático de la lista recalculada?
pub fn step_allowed(steps: &[SetupStep], step_id: &str) -> bool {
    steps.iter().any(|s| s.id == step_id && matches!(s.kind, StepKind::Auto(_)))
}

pub struct ModCfgEnv {
    pub config_dir: PathBuf,
    pub roots: Vec<PathBuf>,
}

/// Archivos `.cfg` (nombre válido, archivo normal) de la carpeta, por nombre.
fn cfg_paths(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file())) // enlaces y carpetas no
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(n, _)| cfg_file_name_ok(n))
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// Texto de un `.cfg`: `io` si pasa del tope, `not_found` si no es UTF-8 (no se reescribe con pérdidas).
fn read_cfg_text(path: &Path) -> Result<String, &'static str> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "io")?;
    if file.metadata().map_err(|_| "io")?.len() > MAX_CFG_BYTES {
        return Err("io");
    }
    let mut bytes = Vec::new();
    file.take(MAX_CFG_BYTES + 1).read_to_end(&mut bytes).map_err(|_| "io")?;
    if bytes.len() as u64 > MAX_CFG_BYTES {
        return Err("io");
    }
    String::from_utf8(bytes).map_err(|_| "not_found")
}

/// Todos los `.cfg` leíbles de la carpeta salvo `BepInEx.cfg`, con la fecha de modificación de cada uno.
fn list_cfg_files(dir: &Path) -> Vec<CfgFile> {
    cfg_paths(dir)
        .into_iter()
        .filter_map(|(name, path)| {
            let text = read_cfg_text(&path).ok()?;
            let modified = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339());
            Some(CfgFile { name, entries: modcfg::parse_cfg(&text), modified })
        })
        .collect()
}

/// Archivo del juego que lleva el ajuste de un preajuste: el primero cuyo nombre contiene
/// `file_contains` y que tiene esa clave (la misma búsqueda que hace `setup_steps`).
fn preset_target<'a>(files: &'a [CfgFile], file_contains: &str, section: &str, key: &str) -> Option<&'a str> {
    let needle = file_contains.to_lowercase();
    files
        .iter()
        .filter(|f| f.name.to_lowercase().contains(&needle))
        .find(|f| f.entries.iter().any(|e| e.section == section && e.key == key))
        .map(|f| f.name.as_str())
}

/// Cambia un ajuste (`value`) o lo devuelve a su valor por defecto (`None`) por el registro.
/// Valida antes de escribir; un valor que el archivo ya tiene no escribe ni anota nada.
#[allow(clippy::too_many_arguments)]
fn edit_cfg_value(
    env: &ModCfgEnv,
    journal: &Journal,
    game_exe: &str,
    step_id: &str,
    file: &str,
    section: &str,
    key: &str,
    value: Option<&str>,
    running: &dyn Fn() -> bool,
) -> Result<Vec<CfgFile>, &'static str> {
    if !cfg_file_name_ok(file) {
        return Err("not_allowed");
    }
    // Solo un archivo que la propia carpeta lista (nunca una ruta armada con lo que manda la interfaz).
    let path = cfg_paths(&env.config_dir)
        .into_iter()
        .find(|(n, _)| n == file)
        .map(|(_, p)| p)
        .ok_or("not_found")?;
    let text = read_cfg_text(&path)?;
    let entry = modcfg::parse_cfg(&text)
        .into_iter()
        .find(|e| e.section == section && e.key == key)
        .ok_or("not_found")?;
    let wanted = match value {
        Some(v) => v.to_string(),
        None => entry.default.clone().ok_or("not_found")?,
    };
    let wanted = modcfg::validate(&entry, &wanted)?; // `set_value` no valida
    let current = modcfg::validate(&entry, &entry.value).unwrap_or_else(|_| entry.value.clone());
    if current == wanted || entry.value == wanted {
        return Ok(list_cfg_files(&env.config_dir));
    }
    let new_text = modcfg::set_value(&text, section, key, &wanted)?;
    if new_text.len() as u64 > MAX_CFG_BYTES {
        return Err("invalid_value");
    }
    // Último control antes de escribir: juego cerrado y archivo igual que el leído.
    if running() {
        return Err("game_running");
    }
    if std::fs::read(&path).map_err(|_| "io")? != text.as_bytes() {
        return Err("changed_since");
    }
    journal.write_cfg(game_exe, step_id, &path, &new_text, &env.roots)?;
    Ok(list_cfg_files(&env.config_dir))
}

/// Un cálculo completo de Configurar para un juego (todo lo que hace falta para aplicar un paso).
struct SetupRun {
    report: GameVrReport,
    located: Located,
    profile: Option<HeadsetProfile>,
    mode: Option<ConnectionMode>,
    config_dir: Option<PathBuf>,
    cfg: Vec<CfgFile>,
    guide: Option<&'static Guide>,
    steps: Vec<SetupStep>,
    /// Varios juegos instalados comparten el nombre del exe: no se escribe nada.
    ambiguous: bool,
}

fn compute_setup(exe: &str, profile: Option<HeadsetProfile>, saved: SavedMode) -> SetupRun {
    let env = vrenv::probe();
    let (report, located) = report_located(exe, &env);
    let chosen = saved.chosen;
    let mode = chosen.or(saved.mode).or_else(|| profile.as_ref().and_then(|p| connection::recommend_mode(p, &env).mode));
    let game_dir = located.exe_path.as_deref().and_then(Path::parent);
    let config_dir = game_dir.and_then(|d| mod_config_dir(&report.state, d, true));
    let cfg = config_dir.as_deref().map(list_cfg_files).unwrap_or_default();
    let guide = setup::pick_guide(&report.support, &report.state, &vrdata::universal());
    let steps = setup::setup_steps(&SetupInput {
        report: &report,
        env: &env,
        profile: profile.as_ref(),
        mode,
        chosen,
        guide,
        cfg: &cfg,
    });
    // Cerrar programas se valida contra el mismo modo con el que se calcularon los pasos.
    let mode = setup::checks_mode(&steps, mode);
    let ambiguous = select_unique(locate_all(exe)).err() == Some("ambiguous_game");
    SetupRun { report, located, profile, mode, config_dir, cfg, guide, steps, ambiguous }
}

impl SetupRun {
    fn env(&self) -> Option<ModCfgEnv> {
        Some(ModCfgEnv {
            config_dir: self.config_dir.clone()?,
            roots: write_roots(&self.located.steam, self.config_dir.as_ref()),
        })
    }
}

/// Modo de conexión guardado: el de Gafas y, si lo hay, el de este juego (manda).
#[derive(Clone, Copy, Default)]
struct SavedMode {
    mode: Option<ConnectionMode>,
    chosen: Option<ConnectionMode>,
}

/// Visor y modo guardados (sin visor, el informe sale sin comprobaciones de conexión).
fn saved_setup_inputs(state: &SessionState, exe: &str) -> (Option<HeadsetProfile>, SavedMode) {
    let s = state.store.load_vr_settings();
    let chosen = state.store.load_connections().game(exe).effective();
    (s.headset.as_deref().and_then(headset::find), SavedMode { mode: s.mode, chosen })
}

/// Pasos de Configurar para el juego: la interfaz los muestra y manda solo el id del que se aplica.
#[tauri::command]
pub async fn setup_report(exe: String, state: State<'_, SessionState>) -> Result<Vec<SetupStep>, String> {
    let (profile, mode) = saved_setup_inputs(&state, &exe);
    Ok(blocking(move || compute_setup(&exe, profile, mode).steps).await?)
}

/// Desactiva el cargador de Rai Pal renombrando su DLL en la carpeta del juego.
fn disable_loader(
    run: &SetupRun,
    journal: &Journal,
    exe: &str,
    step_id: &str,
    dll: &str,
    running: &dyn Fn() -> bool,
) -> Result<(), String> {
    let loader = run.report.state.loader.as_ref().ok_or("not_allowed")?;
    if !loader.rai_pal || loader.proxy_dll.as_deref() != Some(dll) {
        return Err("not_allowed".into());
    }
    let dir = run.located.exe_path.as_deref().and_then(Path::parent).ok_or("not_allowed")?;
    let roots = write_roots(&run.located.steam, None);
    if running() {
        return Err("game_running".into());
    }
    journal
        .rename(exe, step_id, &dir.join(dll), &dir.join(format!("{dll}.disabled")), &roots)
        .map(|_| ())
        // Rai Pal reinstalado tras desactivarlo: el error nombra el `.disabled` que sobra.
        .map_err(|e| if e == "exists" { format!("exists:{dll}.disabled") } else { e.to_string() })
}

/// Escribe el valor de un preajuste de la guía en el `.cfg` del mod cargado.
fn apply_preset(
    run: &SetupRun,
    journal: &Journal,
    exe: &str,
    step_id: &str,
    preset_id: &str,
    running: &dyn Fn() -> bool,
) -> Result<(), &'static str> {
    let preset = run
        .guide
        .and_then(|g| g.presets.iter().find(|p| p.id == preset_id))
        .ok_or("not_allowed")?;
    let env = run.env().ok_or("not_found")?;
    let file = preset_target(&run.cfg, &preset.file_contains, &preset.section, &preset.key).ok_or("not_found")?;
    edit_cfg_value(&env, journal, exe, step_id, file, &preset.section, &preset.key, Some(&preset.value), running)
        .map(|_| ())
}

/// Aplica un paso automático: la lista se recalcula aquí y solo cuenta el id. Con el juego
/// abierto no se hace nada. Devuelve los pasos recalculados.
#[tauri::command]
pub async fn apply_setup_step(
    exe: String,
    step_id: String,
    state: State<'_, SessionState>,
) -> Result<Vec<SetupStep>, String> {
    let (profile, mode) = saved_setup_inputs(&state, &exe);
    let run = {
        let (exe, profile) = (exe.clone(), profile.clone());
        blocking(move || compute_setup(&exe, profile, mode)).await?
    };
    if !step_allowed(&run.steps, &step_id) {
        return Err("not_allowed".into());
    }
    let step = run.steps.iter().find(|s| s.id == step_id).cloned().ok_or_else(|| "not_allowed".to_string())?;
    let game = exe.clone();
    if blocking(move || game_running(&game)).await? {
        return Err("game_running".into());
    }
    if step.done == Some(true) {
        return Ok(run.steps); // ya está hecho: nada que escribir
    }
    let StepKind::Auto(action) = step.kind else { return Err("not_allowed".into()) };
    match action {
        StepAction::CloseProgram { exe: program } => {
            let (profile, mode) = (run.profile.clone().ok_or("not_allowed")?, run.mode);
            blocking(move || close_blocking(&profile, mode, &program)).await??;
        }
        StepAction::SetOpenXr { manifest } => apply_openxr_impl(manifest, &state).await?,
        action => {
            if run.ambiguous {
                return Err("ambiguous_game".into());
            }
            let id = step.id.clone();
            let game = exe.clone();
            blocking(move || {
                let journal = Journal::default_dir();
                let running = || game_running(&game);
                match &action {
                    StepAction::DisableRaiPalLoader { dll } => disable_loader(&run, &journal, &game, &id, dll, &running),
                    StepAction::ApplyPreset { preset_id } => apply_preset(&run, &journal, &game, &id, preset_id, &running).map_err(str::to_string),
                    _ => Err("not_allowed".to_string()),
                }
            })
            .await??;
        }
    }
    blocking(move || compute_setup(&exe, profile, mode).steps).await
}

/// Claves de texto de "cómo quitarlo" de la guía del juego (vacío sin guía).
pub fn remove_keys(guide: Option<&Guide>) -> Vec<String> {
    guide.map(|g| g.remove.clone()).unwrap_or_default()
}

/// Pasos para quitar el mod, según la guía del juego (solo lectura).
#[tauri::command]
pub async fn setup_remove(exe: String) -> Result<Vec<String>, String> {
    blocking(move || remove_keys(compute_setup(&exe, None, SavedMode::default()).guide)).await
}

/// Cambios hechos por la app en este juego, el más reciente primero.
#[tauri::command]
pub async fn list_changes(exe: String) -> Result<Vec<Change>, String> {
    blocking(move || Journal::default_dir().list(&exe)).await
}

/// Deshace un cambio del registro. Las raíces permitidas se recalculan desde el juego del cambio.
fn undo_blocking(journal: &Journal, id: &str) -> Result<(), String> {
    let change = journal.load(id).map_err(str::to_string)?;
    if game_running(&change.game_exe) {
        return Err("game_running".into());
    }
    let path = match &change.op {
        crate::changes::ChangeOp::WriteCfg { path } => path,
        crate::changes::ChangeOp::Rename { from, .. } => from,
    };
    let roots_of = |l: &Located| {
        let config_dir = l
            .exe_path
            .as_deref()
            .and_then(|p| Some(mod_config_dir(&modstate::probe(p), p.parent()?, false)))
            .flatten();
        write_roots(&l.steam, config_dir.as_ref())
    };
    let located = select_for_path(locate_all(&change.game_exe), path, roots_of)?;
    let roots = roots_of(&located);
    if game_running(&change.game_exe) {
        return Err("game_running".into());
    }
    journal.undo_within(id, &roots).map_err(str::to_string)
}

#[tauri::command]
pub async fn undo_change(id: String) -> Result<(), String> {
    blocking(move || undo_blocking(&Journal::default_dir(), &id)).await?
}

/// Contexto de edición de un juego: carpeta `config` del mod cargado y sano, y raíces permitidas.
fn mod_cfg_env(exe: &str) -> Option<ModCfgEnv> {
    cfg_env_of(&locate_game(exe))
}

fn cfg_env_of(located: &Located) -> Option<ModCfgEnv> {
    let exe_path = located.exe_path.as_deref()?;
    let state = modstate::probe(exe_path);
    let config_dir = mod_config_dir(&state, exe_path.parent()?, true)?;
    let roots = write_roots(&located.steam, Some(&config_dir));
    Some(ModCfgEnv { config_dir, roots })
}

/// Contexto para escribir: juego único, con cargador sano y activo.
fn mod_cfg_env_for_write(exe: &str) -> Result<ModCfgEnv, &'static str> {
    let located = select_unique(locate_all(exe))?;
    if let Some(path) = located.exe_path.as_deref() {
        if modstate::probe(path).loader.is_some_and(|l| !l.enabled) {
            return Err("not_allowed");
        }
    }
    cfg_env_of(&located).ok_or("not_found")
}

/// Ajustes `.cfg` del mod cargado (solo nombres de archivo, nunca rutas); sin cargador sano, lista vacía.
#[tauri::command]
pub async fn mod_config(exe: String) -> Result<Vec<CfgFile>, String> {
    blocking(move || mod_cfg_env(&exe).map(|e| list_cfg_files(&e.config_dir)).unwrap_or_default()).await
}

fn set_mod_config_blocking(
    exe: String,
    file: String,
    section: String,
    key: String,
    value: Option<String>,
) -> Result<Vec<CfgFile>, String> {
    if !cfg_file_name_ok(&file) {
        return Err("not_allowed".into());
    }
    if game_running(&exe) {
        return Err("game_running".into());
    }
    let env = mod_cfg_env_for_write(&exe)?;
    edit_cfg_value(
        &env,
        &Journal::default_dir(),
        &exe,
        "editor",
        &file,
        &section,
        &key,
        value.as_deref(),
        &|| game_running(&exe),
    )
    .map_err(str::to_string)
}

/// Cambia un ajuste del mod (valida, copia el original y lo anota para Deshacer).
#[tauri::command]
pub async fn set_mod_config(
    exe: String,
    file: String,
    section: String,
    key: String,
    value: String,
) -> Result<Vec<CfgFile>, String> {
    blocking(move || set_mod_config_blocking(exe, file, section, key, Some(value))).await?
}

/// Vuelve un ajuste a su valor por defecto (el que el propio archivo declara).
#[tauri::command]
pub async fn reset_mod_config(
    exe: String,
    file: String,
    section: String,
    key: String,
) -> Result<Vec<CfgFile>, String> {
    blocking(move || set_mod_config_blocking(exe, file, section, key, None)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_keys_from_guide() {
        assert!(remove_keys(None).is_empty());
        let g = Guide {
            mod_id: "x".into(),
            before: vec![],
            presets: vec![],
            verify: vec![],
            remove: vec!["a.remove".into(), "b.remove".into()],
        };
        assert_eq!(remove_keys(Some(&g)), vec!["a.remove".to_string(), "b.remove".to_string()]);
    }
    use crate::raipal::parse_mods;
    use crate::vrdata::extra_mods;
    use crate::vrsupport::VrSupport;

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

    // ---- Fase 2b-2: Configurar, ajustes del mod y Deshacer ----

    const UUVR_CFG: &str = include_str!("fixtures/uuvr-legacy.cfg");
    const UUVR_CFG_CRLF_BOM: &str = include_str!("fixtures/uuvr-legacy-crlf-bom.cfg");

    struct CfgEnv2 {
        _tmp: tempfile::TempDir,
        dir: PathBuf,
        env: ModCfgEnv,
        journal: crate::changes::Journal,
    }

    fn cfg_env() -> CfgEnv2 {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        let dir = tmp.path().join("bepinex").join("BepInEx").join("config");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        let env = ModCfgEnv { config_dir: dir.clone(), roots: vec![game, dir.clone()] };
        let journal = crate::changes::Journal::at(tmp.path().join("changes"));
        CfgEnv2 { dir, env, journal, _tmp: tmp }
    }

    fn put(e: &CfgEnv2, name: &str, bytes: &[u8]) {
        std::fs::write(e.dir.join(name), bytes).unwrap();
    }

    fn edit(e: &CfgEnv2, file: &str, key: &str, value: Option<&str>, running: bool) -> Result<Vec<CfgFile>, &'static str> {
        let section = crate::modcfg::parse_cfg(UUVR_CFG)
            .into_iter()
            .find(|x| x.key == key)
            .map_or("General".to_string(), |x| x.section);
        edit_cfg_value(&e.env, &e.journal, "g.exe", "editor", file, &section, key, value, &|| running)
    }

    #[test]
    fn cfg_file_name_rules() {
        assert!(cfg_file_name_ok("raicuparta.uuvr-legacy.cfg"));
        assert!(cfg_file_name_ok("Mod.CFG"));
        for bad in [
            "", "..\\x.cfg", "../x.cfg", "a/b.cfg", "a\\b.cfg", "C:x.cfg", "x.txt", "x.cfg.disabled",
            "BepInEx.cfg", "bepinex.CFG", "..", ".cfg",
        ] {
            assert!(!cfg_file_name_ok(bad), "{bad}");
        }
    }

    #[test]
    fn bepinex_config_dir_from_real_raipal_target() {
        let target = r"C:\Users\Test\AppData\Roaming\raicuparta\rai-pal\data\installed-mods\2328986569355897752/bepinex/BepInEx/core/BepInEx.Preloader.dll";
        let dir = bepinex_config_dir(Path::new(target)).unwrap();
        assert_eq!(
            dir,
            PathBuf::from(r"C:\Users\Test\AppData\Roaming\raicuparta\rai-pal\data\installed-mods\2328986569355897752/bepinex/BepInEx/config")
        );
        // Una ruta que no es de la carpeta `core` no da carpeta de configuración.
        assert!(bepinex_config_dir(Path::new(r"C:\x\Otra\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new("a.dll")).is_none());
    }

    #[test]
    fn config_dir_is_bounded_to_a_bepinex_config_folder() {
        // `core` debe colgar de `BepInEx`.
        assert!(bepinex_config_dir(Path::new(r"C:\X\core\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new(r"C:\Mods\Otra\core\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new(r"D:\Mods\StanleyVR\bepinex\CORE\a.dll")).is_some());
        // Escapes con `..` y rutas de red.
        assert!(bepinex_config_dir(Path::new(r"..\BepInEx\core\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new(r"C:\g\BepInEx\core\..\..\BepInEx\core\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new(r"\\srv\share\BepInEx\core\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new(r"\\?\UNC\srv\share\BepInEx\core\a.dll")).is_none());
        assert!(bepinex_config_dir(Path::new("//srv/share/BepInEx/core/a.dll")).is_none());
        assert!(is_unc(Path::new(r"\\?\unc\srv\x")));
        assert!(!is_unc(Path::new(r"\\?\C:\x")));
        // Una `config` que existe pero no cuelga de `BepInEx` no se acepta tras resolverla.
        let tmp = tempfile::tempdir().unwrap();
        let bad = tmp.path().join("Otra").join("config");
        std::fs::create_dir_all(&bad).unwrap();
        assert!(verified_config_dir(bad).is_none());
        let good = tmp.path().join("BepInEx").join("config");
        std::fs::create_dir_all(&good).unwrap();
        assert!(verified_config_dir(good).is_some());
        assert!(verified_config_dir(tmp.path().join("BepInEx").join("nada")).is_none());
    }

    fn located(exe: &str, install: &Path) -> Located {
        Located {
            steam: Some(SteamGame { played: None, app_id: "1".into(), name: "G".into(), install_dir: install.to_path_buf() }),
            exe_path: Some(install.join(exe)),
        }
    }

    #[test]
    fn select_unique_refuses_ambiguous_names() {
        assert_eq!(select_unique(vec![]).err(), Some("not_found"));
        let one = select_unique(vec![located("Game.exe", Path::new(r"C:\a"))]).unwrap();
        assert_eq!(one.exe_path, Some(PathBuf::from(r"C:\a\Game.exe")));
        let two = vec![located("Game.exe", Path::new(r"C:\a")), located("Game.exe", Path::new(r"C:\b"))];
        assert_eq!(select_unique(two).err(), Some("ambiguous_game"));
    }

    #[test]
    fn select_for_path_picks_the_game_whose_roots_hold_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let file = b.join("winhttp.dll");
        std::fs::write(&file, b"x").unwrap();
        let roots_of = |l: &Located| write_roots(&l.steam, None);
        let got = select_for_path(vec![located("g.exe", &a), located("g.exe", &b)], &file, roots_of).unwrap();
        assert_eq!(got.exe_path, Some(b.join("g.exe")));
        let none = select_for_path(vec![located("g.exe", &a)], &file, roots_of);
        assert_eq!(none.err(), Some("not_found"));
    }

    #[test]
    fn edit_refuses_text_that_grows_past_the_cap() {
        let e = cfg_env();
        let pad = "#".repeat(MAX_CFG_BYTES as usize - 40);
        put(&e, "m.cfg", format!("{pad}\n[S]\n# Setting type: String\nk = a\n").as_bytes());
        let long = "b".repeat(200);
        let r = edit_cfg_value(&e.env, &e.journal, "g.exe", "editor", "m.cfg", "S", "k", Some(&long), &|| false);
        assert_eq!(r.err(), Some("invalid_value"));
    }

    #[test]
    fn step_allowed_only_for_automatic_steps() {
        use crate::setup::{SetupStep, StepAction, StepKind};
        let mk = |id: &str, kind| SetupStep {
            id: id.into(), kind, text_key: "k".into(), evidence: None, done: None, substeps: vec![], suggested: None,
        };
        let steps = vec![
            mk("openxr", StepKind::Auto(StepAction::SetOpenXr { manifest: "m".into() })),
            mk("connection", StepKind::Manual),
        ];
        assert!(step_allowed(&steps, "openxr"));
        assert!(!step_allowed(&steps, "connection"));
        assert!(!step_allowed(&steps, "nope"));
    }

    #[test]
    fn config_dir_needs_a_healthy_loader() {
        use crate::modstate::{Loader, LoaderHealth};
        let loader = |health| Loader {
            target: "BepInEx/core/BepInEx.Preloader.dll".into(),
            rai_pal: true,
            enabled: true,
            proxy_dll: None,
            health,
            in_temp: false,
            changed: None,
        };
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        std::fs::create_dir_all(game.join("BepInEx").join("config")).unwrap();
        let st = |l| ModState { loader: l, plugins: vec![], log: None };
        assert!(mod_config_dir(&st(Some(loader(LoaderHealth::Ok))), game, true).is_some());
        let mut off = loader(LoaderHealth::Ok);
        off.enabled = false;
        assert!(mod_config_dir(&st(Some(off.clone())), game, true).is_none());
        assert!(mod_config_dir(&st(Some(off)), game, false).is_some());
        assert!(mod_config_dir(&st(Some(loader(LoaderHealth::TargetInTemp))), game, true).is_none());
        assert!(mod_config_dir(&st(Some(loader(LoaderHealth::TargetMissing))), game, true).is_none());
        // Existe pero en una carpeta temporal: los ajustes no se escriben ahí.
        let mut temp = loader(LoaderHealth::Ok);
        temp.in_temp = true;
        assert!(mod_config_dir(&st(Some(temp)), game, true).is_none());
        assert!(mod_config_dir(&st(None), game, true).is_none());
        // Para Deshacer no hace falta que el cargador esté sano.
        assert!(mod_config_dir(&st(Some(loader(LoaderHealth::TargetMissing))), game, false).is_some());
    }

    #[test]
    fn list_skips_bepinex_cfg_big_non_utf8_and_other_extensions() {
        let e = cfg_env();
        put(&e, "BepInEx.cfg", UUVR_CFG.as_bytes());
        put(&e, "b.uuvr.cfg", UUVR_CFG.as_bytes());
        put(&e, "a.other.cfg", b"[General]\nx = 1\n");
        put(&e, "notes.txt", b"x = 1\n");
        put(&e, "bad.cfg", b"\xFF\xFEx = 1\n");
        put(&e, "big.cfg", &vec![b'#'; (MAX_CFG_BYTES + 1) as usize]);
        let list = list_cfg_files(&e.dir);
        let names: Vec<&str> = list.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["a.other.cfg", "b.uuvr.cfg"]);
        assert!(list[1].modified.is_some());
        assert!(!list[1].entries.is_empty());
        assert!(list_cfg_files(&e.dir.join("no-existe")).is_empty());
    }

    #[test]
    fn edit_changes_only_that_line_and_keeps_bom_and_crlf() {
        let e = cfg_env();
        put(&e, "m.cfg", UUVR_CFG_CRLF_BOM.as_bytes());
        let key = "Align To Horizon";
        let list = edit(&e, "m.cfg", key, Some("TRUE"), false).unwrap();
        let entry = list[0].entries.iter().find(|x| x.key == key).unwrap();
        assert_eq!(entry.value, "true");
        let now = std::fs::read(e.dir.join("m.cfg")).unwrap();
        assert!(now.starts_with(&[0xEF, 0xBB, 0xBF]), "el BOM sobrevive");
        let expected = crate::modcfg::set_value(UUVR_CFG_CRLF_BOM, &entry.section, key, "true").unwrap();
        assert_eq!(now, expected.as_bytes());
        assert_eq!(e.journal.list("g.exe").len(), 1);
        assert_eq!(e.journal.list("g.exe")[0].step_id, "editor");
    }

    #[test]
    fn edit_rejects_invalid_and_unknown_and_does_not_touch_files() {
        let e = cfg_env();
        put(&e, "m.cfg", UUVR_CFG.as_bytes());
        assert_eq!(edit(&e, "m.cfg", "Align To Horizon", Some("quizás"), false).unwrap_err(), "invalid_value");
        assert_eq!(edit(&e, "m.cfg", "No existe", Some("1"), false).unwrap_err(), "not_found");
        assert_eq!(edit(&e, "falta.cfg", "Align To Horizon", Some("true"), false).unwrap_err(), "not_found");
        assert_eq!(edit(&e, "..\\m.cfg", "Align To Horizon", Some("true"), false).unwrap_err(), "not_allowed");
        assert_eq!(edit(&e, "BepInEx.cfg", "x", Some("1"), false).unwrap_err(), "not_allowed");
        assert_eq!(std::fs::read(e.dir.join("m.cfg")).unwrap(), UUVR_CFG.as_bytes());
        assert!(e.journal.list("g.exe").is_empty());
    }

    #[test]
    fn edit_with_game_running_writes_nothing() {
        let e = cfg_env();
        put(&e, "m.cfg", UUVR_CFG.as_bytes());
        assert_eq!(edit(&e, "m.cfg", "Align To Horizon", Some("true"), true).unwrap_err(), "game_running");
        assert_eq!(std::fs::read(e.dir.join("m.cfg")).unwrap(), UUVR_CFG.as_bytes());
        assert!(e.journal.list("g.exe").is_empty());
    }

    #[test]
    fn edit_with_unchanged_value_returns_ok_without_journal() {
        let e = cfg_env();
        put(&e, "m.cfg", UUVR_CFG.as_bytes());
        // Ya vale `false`; "False" se normaliza al mismo valor.
        let list = edit(&e, "m.cfg", "Align To Horizon", Some("False"), false).unwrap();
        assert_eq!(list.len(), 1);
        assert!(e.journal.list("g.exe").is_empty());
        assert_eq!(std::fs::read(e.dir.join("m.cfg")).unwrap(), UUVR_CFG.as_bytes());
    }

    #[test]
    fn reset_uses_the_default_and_fails_without_one() {
        let e = cfg_env();
        let sec = crate::modcfg::parse_cfg(UUVR_CFG).into_iter().find(|x| x.key == "Align To Horizon").unwrap().section;
        let changed = crate::modcfg::set_value(UUVR_CFG, &sec, "Align To Horizon", "true").unwrap();
        put(&e, "m.cfg", changed.as_bytes());
        let list = edit(&e, "m.cfg", "Align To Horizon", None, false).unwrap();
        assert_eq!(list[0].entries.iter().find(|x| x.key == "Align To Horizon").unwrap().value, "false");
        // Sin `Default value:` no hay a qué volver.
        put(&e, "n.cfg", b"[General]\n## sin metadatos\nvalor = 3\n");
        assert_eq!(edit(&e, "n.cfg", "valor", None, false).unwrap_err(), "not_found");
    }

    #[test]
    fn edit_never_rewrites_non_utf8_or_huge_files() {
        let e = cfg_env();
        put(&e, "bad.cfg", b"[General]\nx = 1\n\xFF\n");
        assert_eq!(edit(&e, "bad.cfg", "x", Some("2"), false).unwrap_err(), "not_found");
        assert_eq!(std::fs::read(e.dir.join("bad.cfg")).unwrap(), b"[General]\nx = 1\n\xFF\n");
        put(&e, "big.cfg", &vec![b'#'; (MAX_CFG_BYTES + 1) as usize]);
        assert_eq!(edit(&e, "big.cfg", "x", Some("2"), false).unwrap_err(), "io");
        assert!(e.journal.list("g.exe").is_empty());
    }

    #[test]
    fn edit_undo_restores_and_respects_user_changes() {
        let e = cfg_env();
        put(&e, "m.cfg", UUVR_CFG_CRLF_BOM.as_bytes());
        edit(&e, "m.cfg", "Align To Horizon", Some("true"), false).unwrap();
        let id = e.journal.list("g.exe")[0].id.clone();
        e.journal.undo_within(&id, &e.env.roots).unwrap();
        assert_eq!(std::fs::read(e.dir.join("m.cfg")).unwrap(), UUVR_CFG_CRLF_BOM.as_bytes());
    }

    #[test]
    fn preset_target_picks_first_matching_file_with_the_key() {
        let files = vec![
            CfgFile { name: "otro.cfg".into(), entries: vec![], modified: None },
            CfgFile {
                name: "Raicuparta.UUVR-legacy.cfg".into(),
                entries: crate::modcfg::parse_cfg(UUVR_CFG),
                modified: None,
            },
        ];
        let e = &files[1].entries[0];
        assert_eq!(preset_target(&files, "uuvr-legacy", &e.section, &e.key), Some("Raicuparta.UUVR-legacy.cfg"));
        assert_eq!(preset_target(&files, "uuvr-legacy", "x", "y"), None);
        assert_eq!(preset_target(&files, "nada", &e.section, &e.key), None);
    }

    #[test]
    fn game_running_compares_name_ignoring_case() {
        assert!(name_matches("StanleyVR.EXE", "stanleyvr.exe"));
        assert!(!name_matches("stanleyvr.exe", "otro.exe"));
    }

    #[test]
    fn disable_loader_renames_only_for_rai_pal_loader_when_closed() {
        use crate::modstate::{Loader, LoaderHealth};
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("winhttp.dll"), b"dll").unwrap();
        let journal = crate::changes::Journal::at(tmp.path().join("changes"));
        let run = |rai_pal: bool| SetupRun {
            report: GameVrReport {
                steam: None,
                support: support(1),
                state: ModState {
                    loader: Some(Loader {
                        target: "BepInEx/core/BepInEx.Preloader.dll".into(),
                        rai_pal,
                        enabled: true,
                        proxy_dll: Some("winhttp.dll".into()),
                        health: LoaderHealth::Ok,
                        in_temp: false,
                        changed: None,
                    }),
                    plugins: vec![],
                    log: None,
                },
                loaded_is_worse: true,
                universal_traits: None,
                loaded_detect_names: vec![],
                crash: None,
                connection: None,
            },
            located: Located {
                steam: Some(SteamGame { played: None, app_id: "1".into(), name: "G".into(), install_dir: game.clone() }),
                exe_path: Some(game.join("g.exe")),
            },
            profile: None,
            mode: None,
            config_dir: None,
            cfg: vec![],
            guide: None,
            steps: vec![],
            ambiguous: false,
        };
        // Cargador que no es de Rai Pal, DLL que no es la del cargador, o juego abierto: nada.
        assert_eq!(disable_loader(&run(false), &journal, "g.exe", "s", "winhttp.dll", &|| false), Err("not_allowed".into()));
        assert_eq!(disable_loader(&run(true), &journal, "g.exe", "s", "version.dll", &|| false), Err("not_allowed".into()));
        assert_eq!(disable_loader(&run(true), &journal, "g.exe", "s", "winhttp.dll", &|| true), Err("game_running".into()));
        assert!(game.join("winhttp.dll").exists());
        disable_loader(&run(true), &journal, "g.exe", "s", "winhttp.dll", &|| false).unwrap();
        assert!(!game.join("winhttp.dll").exists() && game.join("winhttp.dll.disabled").exists());
        let id = journal.list("g.exe")[0].id.clone();
        journal.undo_within(&id, &[game.clone()]).unwrap();
        assert!(game.join("winhttp.dll").exists());
        // Rai Pal reinstalado: queda un `.disabled` viejo y el error dice cuál borrar.
        std::fs::write(game.join("winhttp.dll.disabled"), b"viejo").unwrap();
        assert_eq!(
            disable_loader(&run(true), &journal, "g.exe", "s", "winhttp.dll", &|| false).unwrap_err(),
            "exists:winhttp.dll.disabled"
        );
        assert_eq!(std::fs::read(game.join("winhttp.dll.disabled")).unwrap(), b"viejo");
    }
}
