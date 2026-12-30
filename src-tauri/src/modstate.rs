//! Que mod VR esta realmente cargado en un juego. Solo lee: carpeta del juego,
//! doorstop_config.ini, carpeta de plugins de BepInEx y el Player.log de Unity.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Loader {
    pub target: String,
    pub rai_pal: bool,
    pub enabled: bool,
    /// `winhttp.dll` o `version.dll` si el juego lo tiene (o tiene su `.disabled`).
    pub proxy_dll: Option<String>,
    pub health: LoaderHealth,
    /// El destino existe pero está dentro de la carpeta temporal: funciona hoy, Windows puede borrarlo.
    pub in_temp: bool,
    /// Instalación o último cambio del cargador, hora local ISO 8601.
    pub changed: Option<String>,
}

/// Si el cargador puede encontrar lo que debe cargar.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderHealth {
    Ok,
    TargetMissing,
    TargetInTemp,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LoadedMod {
    pub name: String,
    pub version: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LogFacts {
    pub mods: Vec<LoadedMod>,
    pub openvr: bool,
    pub openxr: bool,
    pub unknown_controllers: bool,
    /// Alguna línea del registro es de BepInEx.
    pub bepinex: bool,
    /// Modificacion del log, hora local ISO 8601.
    pub modified: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModState {
    pub loader: Option<Loader>,
    pub plugins: Vec<String>,
    pub log: Option<LogFacts>,
}

impl ModState {
    /// El registro es de un arranque posterior a la instalación o al último cambio del cargador.
    /// Sin las dos fechas no se sabe, y no se afirma.
    pub fn log_is_current(&self) -> bool {
        let parse = |s: &Option<String>| chrono::DateTime::parse_from_rfc3339(s.as_deref()?).ok();
        let log = self.log.as_ref().and_then(|l| parse(&l.modified));
        let changed = self.loader.as_ref().and_then(|l| parse(&l.changed));
        matches!((log, changed), (Some(log), Some(changed)) if log > changed)
    }
}

impl Loader {
    /// Activado y con un destino que existe: lo que haya en su carpeta de plugins se carga.
    pub fn active(&self) -> bool {
        self.enabled && self.health == LoaderHealth::Ok
    }
}

/// La fecha más reciente (modificación o creación) de las rutas que existan.
fn latest_change(paths: &[PathBuf]) -> Option<String> {
    paths
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .flat_map(|m| [m.modified().ok(), m.created().ok()])
        .flatten()
        .max()
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339())
}

fn norm(p: &str) -> String {
    let mut s = p.replace('\\', "/").to_lowercase();
    if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    while s.contains("//") {
        s = s.replace("//", "/");
    }
    s
}

/// Lee `enabled` y `target_assembly` de la seccion `[General]`.
pub fn parse_doorstop(ini: &str, raipal_root: &Path) -> Option<Loader> {
    let ini = ini.trim_start_matches('\u{feff}');
    let mut in_general = false;
    let mut enabled = true;
    let mut target: Option<String> = None;
    for raw in ini.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            // Doorstop 3 usa [General]/target_assembly; Doorstop 4 usa [UnityDoorstop]/targetAssembly.
            in_general = line.eq_ignore_ascii_case("[General]")
                || line.eq_ignore_ascii_case("[UnityDoorstop]");
            continue;
        }
        if !in_general {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim().trim_matches('"').trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "enabled" => enabled = value.eq_ignore_ascii_case("true"),
            "target_assembly" | "targetassembly" => target = Some(value.to_string()),
            _ => {}
        }
    }
    let target = target.filter(|t| !t.is_empty())?;
    let root = norm(&raipal_root.to_string_lossy());
    let root = root.trim_end_matches('/');
    let rai_pal = !root.is_empty() && norm(&target).starts_with(&format!("{root}/"));
    Some(Loader { target, rai_pal, enabled, proxy_dll: None, health: LoaderHealth::Ok, in_temp: false, changed: None })
}

/// Si la ruta (normalizada, sin mayúsculas) está dentro de la carpeta temporal.
pub fn target_in_temp(target: &str, temp_dir: &Path) -> bool {
    target_in_any_temp(target, &[temp_dir])
}

/// Igual con varias formas de la misma carpeta (p. ej. nombre corto 8.3 y canónico).
pub fn target_in_any_temp(target: &str, temps: &[&Path]) -> bool {
    let t = norm(target);
    temps.iter().any(|d| {
        let d = norm(&d.to_string_lossy());
        let d = d.trim_end_matches('/');
        !d.is_empty() && t.starts_with(&format!("{d}/"))
    })
}

/// Un objetivo en Temp que ya no existe es el caso típico de un mod instalado
/// desde el descompresor: la carpeta se borró y el juego arranca sin mod.
pub fn loader_health(target: &str, exists: impl Fn(&Path) -> bool, temp_dir: &Path) -> LoaderHealth {
    loader_health_any(target, exists, &[temp_dir])
}

pub fn loader_health_any(target: &str, exists: impl Fn(&Path) -> bool, temps: &[&Path]) -> LoaderHealth {
    if exists(Path::new(target)) {
        LoaderHealth::Ok
    } else if target_in_any_temp(target, temps) {
        LoaderHealth::TargetInTemp
    } else {
        LoaderHealth::TargetMissing
    }
}

/// Un objetivo relativo se resuelve contra la carpeta del juego, no contra el cwd.
pub fn resolve_target(target: &str, game_dir: &Path) -> PathBuf {
    let p = Path::new(target);
    if p.is_relative() { game_dir.join(p) } else { p.to_path_buf() }
}

/// De `.../BepInEx/core/BepInEx.Preloader.dll` a `.../BepInEx/plugins`.
pub fn plugins_dir(target: &str) -> Option<PathBuf> {
    let core = Path::new(target).parent()?;
    if !core.file_name()?.to_string_lossy().eq_ignore_ascii_case("core") {
        return None;
    }
    Some(core.parent()?.join("plugins"))
}

fn sanitize_component(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect()
}

/// `app.info`: primera linea empresa, segunda producto (ya saneadas como carpetas).
pub fn unity_ids(app_info: &str) -> Option<(String, String)> {
    let mut lines = app_info.trim_start_matches('\u{feff}').lines();
    let company = sanitize_component(lines.next()?);
    let product = sanitize_component(lines.next()?);
    if company.is_empty() || product.is_empty() {
        return None;
    }
    Some((company, product))
}

pub fn unity_log_path(app_info: &str, local_low: &Path) -> Option<PathBuf> {
    let (company, product) = unity_ids(app_info)?;
    Some(local_low.join(company).join(product).join("Player.log"))
}

fn loaded_mod(line: &str) -> Option<LoadedMod> {
    // Formato real: "[Info   :   BepInEx] Loading [UUVR 0.3.1]".
    if !line.contains("BepInEx]") {
        return None;
    }
    let start = line.find("Loading [")? + "Loading [".len();
    let inner = &line[start..start + line[start..].find(']')?];
    let mut words: Vec<&str> = inner.split_whitespace().collect();
    let version = match words.last() {
        Some(w) if words.len() > 1 && w.starts_with(|c: char| c.is_ascii_digit()) => {
            Some(words.pop().unwrap().to_string())
        }
        _ => None,
    };
    if words.is_empty() || (words.len() == 1 && words[0].eq_ignore_ascii_case("BepInEx")) {
        return None;
    }
    Some(LoadedMod { name: words.join(" "), version })
}

pub fn parse_player_log(text: &str) -> LogFacts {
    let mut f = LogFacts {
        mods: vec![],
        openvr: false,
        openxr: false,
        unknown_controllers: false,
        bepinex: false,
        modified: None,
    };
    for line in text.lines() {
        let low = line.to_lowercase();
        if line.contains("BepInEx]") {
            f.bepinex = true;
        }
        if let Some(m) = loaded_mod(line) {
            f.mods.push(m);
        }
        if low.contains("openvr initialized") {
            f.openvr = true;
        }
        // Las lineas "[Subsystems] ... UnityOpenXR ... manifest" solo dicen que hay
        // un descriptor; hace falta una linea de inicializacion real.
        if low.contains("openxr") && low.contains("initialized") {
            f.openxr = true;
        }
        if low.contains("does not match any supported profiles") {
            f.unknown_controllers = true;
        }
    }
    f
}

/// Las lineas de mods y OpenVR se escriben al principio del log: se leen el
/// primer y el ultimo MiB (el archivo entero si cabe en 2 MiB, sin contar doble).
const LOG_PART: u64 = 1024 * 1024;

/// Texto del log (cabeza y cola si es grande) y su fecha de modificación.
pub fn read_log_text(path: &Path) -> Option<(String, Option<std::time::SystemTime>)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let len = meta.len();
    let mut bytes = Vec::new();
    if len <= 2 * LOG_PART {
        file.read_to_end(&mut bytes).ok()?;
    } else {
        (&mut file).take(LOG_PART).read_to_end(&mut bytes).ok()?;
        bytes.push(b'\n');
        file.seek(SeekFrom::Start(len - LOG_PART)).ok()?;
        file.take(LOG_PART).read_to_end(&mut bytes).ok()?;
    }
    Some((String::from_utf8_lossy(&bytes).into_owned(), meta.modified().ok()))
}

fn read_log(path: &Path) -> Option<LogFacts> {
    let (text, modified) = read_log_text(path)?;
    let mut facts = parse_player_log(&text);
    facts.modified = modified.map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339());
    Some(facts)
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// `Player.log` de Unity del juego, según su `app.info`.
pub fn player_log_path(exe_path: &Path) -> Option<PathBuf> {
    let game_dir = exe_path.parent()?;
    let (stem, profile) = (exe_path.file_stem()?, env_path("USERPROFILE")?);
    let info = game_dir.join(format!("{}_Data", stem.to_string_lossy())).join("app.info");
    let local_low = profile.join("AppData").join("LocalLow");
    unity_log_path(&std::fs::read_to_string(info).ok()?, &local_low)
}

/// Lo que falta queda vacio o `None`. Solo lee.
pub fn probe(exe_path: &Path) -> ModState {
    let mut state = ModState { loader: None, plugins: vec![], log: None };
    let Some(game_dir) = exe_path.parent() else { return state };
    let raipal_root = env_path("APPDATA")
        .map(|a| a.join("raicuparta").join("rai-pal"))
        .unwrap_or_default();

    if let Ok(ini) = std::fs::read_to_string(game_dir.join("doorstop_config.ini")) {
        state.loader = parse_doorstop(&ini, &raipal_root);
    }
    let plugins = match state.loader.as_ref().and_then(|l| plugins_dir(&l.target)) {
        Some(p) if p.is_relative() => game_dir.join(p),
        Some(p) => p,
        None => game_dir.join("BepInEx").join("plugins"),
    };
    if let Some(l) = state.loader.as_mut() {
        let temp = std::env::temp_dir();
        let canon = std::fs::canonicalize(&temp).ok();
        let mut temps: Vec<&Path> = vec![&temp];
        if let Some(c) = canon.as_deref() {
            temps.push(c);
        }
        let target = resolve_target(&l.target, game_dir);
        let text = target.to_string_lossy();
        l.health = loader_health_any(&text, |p| p.exists(), &temps);
        l.in_temp = l.health == LoaderHealth::Ok && target_in_any_temp(&text, &temps);
        // Primero los activos, luego los `.disabled`: un version.dll activo manda
        // sobre un winhttp.dll.disabled viejo.
        let names = ["winhttp.dll", "version.dll"];
        if let Some(n) = names.iter().find(|n| game_dir.join(n).exists()) {
            l.proxy_dll = Some(n.to_string());
        } else if let Some(n) = names.iter().find(|n| game_dir.join(format!("{n}.disabled")).exists()) {
            l.proxy_dll = Some(n.to_string());
            l.enabled = false;
        }
        // Renombrar un archivo no cambia su fecha, pero sí la de su carpeta: por eso cuentan
        // también la carpeta del juego y la de plugins.
        let mut sources = vec![game_dir.to_path_buf(), game_dir.join("doorstop_config.ini"), target.clone(), plugins.clone()];
        sources.extend(names.iter().flat_map(|n| [game_dir.join(n), game_dir.join(format!("{n}.disabled"))]));
        l.changed = latest_change(&sources);
    }

    if let Ok(entries) = std::fs::read_dir(plugins) {
        state.plugins = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        state.plugins.sort();
    }

    state.log = player_log_path(exe_path).and_then(|p| read_log(&p));
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = include_str!("fixtures/doorstop-raipal.ini");
    const LOG: &str = include_str!("fixtures/player-uuvr.log");
    const INI_TEMP: &str = include_str!("fixtures/doorstop-temp.ini");
    const LOG_NO_BEPINEX: &str = include_str!("fixtures/player-no-bepinex.log");
    const TEMP: &str = r"C:\Users\X\AppData\Local\Temp";
    const ROOT: &str = r"C:\Users\Test\AppData\Roaming\raicuparta\rai-pal";

    #[test]
    fn doorstop_raipal() {
        let l = parse_doorstop(INI, Path::new(ROOT)).unwrap();
        assert!(l.rai_pal);
        assert!(l.enabled);
        assert!(l.target.ends_with("BepInEx.Preloader.dll"));
    }

    #[test]
    fn doorstop_raipal_case_and_slashes() {
        let l = parse_doorstop(INI, Path::new("c:/users/test/appdata/roaming/raicuparta/rai-pal")).unwrap();
        assert!(l.rai_pal);
    }

    #[test]
    fn doorstop_local() {
        let ini = r"[General]
enabled=true
target_assembly=BepInEx\core\BepInEx.Preloader.dll
";
        let l = parse_doorstop(ini, Path::new(ROOT)).unwrap();
        assert!(!l.rai_pal);
        assert!(parse_doorstop("[General]\nenabled=true\n", Path::new(ROOT)).is_none());
    }

    #[test]
    fn doorstop_disabled_and_ignores_other_sections() {
        let ini = "[General]\nenabled=false\ntarget_assembly=a.dll\n[UnityMono]\ntarget_assembly=b.dll\n";
        let l = parse_doorstop(ini, Path::new(ROOT)).unwrap();
        assert!(!l.enabled);
        assert_eq!(l.target, "a.dll");
    }

    #[test]
    fn doorstop4_and_bom() {
        let ini = "\u{feff}[UnityDoorstop]\nenabled=true\ntargetAssembly=BepInEx/core/BepInEx.Preloader.dll\n";
        let l = parse_doorstop(ini, Path::new(ROOT)).unwrap();
        assert!(l.enabled);
        assert_eq!(l.target, "BepInEx/core/BepInEx.Preloader.dll");
        let p = unity_log_path("\u{feff}Co\nProd\n", Path::new("LL")).unwrap();
        assert_eq!(p, Path::new("LL").join("Co").join("Prod").join("Player.log"));
    }

    #[test]
    fn only_bepinex_loading_lines_count() {
        let f = parse_player_log(
            "Loading [x 1.0]\n[Info   :   BepInEx] Loading [BepInEx 5.4.22.0]\n[Info   :   BepInEx] Loading [Foo Bar 2.1]\n",
        );
        assert_eq!(f.mods, vec![LoadedMod { name: "Foo Bar".into(), version: Some("2.1".into()) }]);
    }

    #[test]
    fn plugins_dir_from_target() {
        let l = parse_doorstop(INI, Path::new(ROOT)).unwrap();
        let p = plugins_dir(&l.target).unwrap();
        assert!(p.ends_with("bepinex/BepInEx/plugins"), "{p:?}");
        assert!(plugins_dir("foo.dll").is_none());
    }

    #[test]
    fn log_path_replaces_colon() {
        let p = unity_log_path(
            "Crows Crows Crows\nThe Stanley Parable: Ultra Deluxe\n",
            Path::new("LL"),
        )
        .unwrap();
        assert_eq!(
            p,
            Path::new("LL")
                .join("Crows Crows Crows")
                .join("The Stanley Parable_ Ultra Deluxe")
                .join("Player.log")
        );
        assert!(unity_log_path("solo una linea", Path::new("LL")).is_none());
    }

    #[test]
    fn parse_uuvr_log() {
        let f = parse_player_log(LOG);
        assert_eq!(
            f.mods,
            vec![LoadedMod { name: "UUVR".into(), version: Some("0.3.1".into()) }]
        );
        assert!(f.openvr);
        assert!(f.unknown_controllers);
    }

    #[test]
    fn subsystem_descriptor_lines_do_not_mean_openxr() {
        let f = parse_player_log(LOG);
        assert!(!f.openxr);
        let f = parse_player_log("OpenXR runtime initialized\n");
        assert!(f.openxr);
    }

    #[test]
    fn parse_empty_log() {
        let f = parse_player_log("");
        assert!(f.mods.is_empty());
        assert!(!f.openvr && !f.openxr && !f.unknown_controllers);
        assert_eq!(f.modified, None);
    }

    #[test]
    fn probe_tempdir() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(game.join("X_Data")).unwrap();
        std::fs::write(game.join("X_Data/app.info"), "Co\nProd\n").unwrap();
        std::fs::write(
            game.join("doorstop_config.ini"),
            "[General]\nenabled=true\ntarget_assembly=BepInEx/core/BepInEx.Preloader.dll\n",
        )
        .unwrap();
        std::fs::create_dir_all(game.join("BepInEx/plugins/uuvr-mono-legacy")).unwrap();
        std::fs::write(game.join("BepInEx/plugins/loose.dll"), "").unwrap();
        let st = probe(&game.join("X.exe"));
        assert_eq!(st.plugins, vec!["uuvr-mono-legacy".to_string()]);
        assert!(st.loader.is_some());
    }

    #[test]
    fn read_log_keeps_head_of_big_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Player.log");
        let mut text = String::from("[Info   :   BepInEx] Loading [UUVR 0.3.1]\n");
        text.push_str(&"filler line of log output\n".repeat(120_000));
        std::fs::write(&p, &text).unwrap();
        assert!(text.len() as u64 > 2 * 1024 * 1024);
        let f = read_log(&p).unwrap();
        assert_eq!(f.mods, vec![LoadedMod { name: "UUVR".into(), version: Some("0.3.1".into()) }]);
        assert!(f.modified.is_some());
    }

    #[test]
    fn temp_target_missing() {
        let target = r"C:\Users\X\AppData\Local\Temp\Rar$EXa23560.21438.rartemp\Mod\BepInEx\core\BepInEx.Preloader.dll";
        assert_eq!(loader_health(target, |_| false, Path::new(TEMP)), LoaderHealth::TargetInTemp);
        assert_eq!(loader_health(target, |_| false, Path::new("c:/users/x/appdata/local/temp/")), LoaderHealth::TargetInTemp);
        // Existe aunque esté en Temp: funciona hoy.
        assert_eq!(loader_health(target, |_| true, Path::new(TEMP)), LoaderHealth::Ok);
        assert!(target_in_temp(target, Path::new(TEMP)));
        assert!(!target_in_temp(r"C:\Users\X\AppData\Local\Temporal\a.dll", Path::new(TEMP)));
    }

    #[test]
    fn missing_elsewhere() {
        let target = r"D:\Mods\BepInEx\core\BepInEx.Preloader.dll";
        assert_eq!(loader_health(target, |_| false, Path::new(TEMP)), LoaderHealth::TargetMissing);
        assert_eq!(loader_health(target, |_| true, Path::new(TEMP)), LoaderHealth::Ok);
    }

    #[test]
    fn doorstop4_temp_example_parses() {
        let l = parse_doorstop(INI_TEMP, Path::new(ROOT)).unwrap();
        assert!(l.target.contains("Rar$EXa23560.21438.rartemp"));
        assert!(l.target.ends_with("BepInEx.Preloader.dll"));
        assert!(l.enabled);
        assert!(!l.rai_pal);
    }

    #[test]
    fn log_without_bepinex() {
        let f = parse_player_log(LOG_NO_BEPINEX);
        assert!(!f.bepinex);
        assert!(f.openvr);
        assert!(f.unknown_controllers);
        assert!(parse_player_log(LOG).bepinex);
    }

    #[test]
    fn disabled_proxy_detected() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("doorstop_config.ini"), INI_TEMP).unwrap();
        std::fs::write(game.join("winhttp.dll.disabled"), "").unwrap();
        let l = probe(&game.join("X.exe")).loader.unwrap();
        assert_eq!(l.proxy_dll.as_deref(), Some("winhttp.dll"));
        assert!(!l.enabled);
        std::fs::rename(game.join("winhttp.dll.disabled"), game.join("winhttp.dll")).unwrap();
        let l = probe(&game.join("X.exe")).loader.unwrap();
        assert_eq!(l.proxy_dll.as_deref(), Some("winhttp.dll"));
        assert!(l.enabled);
    }

    #[test]
    fn relative_target_resolves_against_game_dir() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(game.join("BepInEx/core")).unwrap();
        std::fs::write(game.join("BepInEx/core/BepInEx.Preloader.dll"), "").unwrap();
        std::fs::write(
            game.join("doorstop_config.ini"),
            "[General]\nenabled=true\ntarget_assembly=BepInEx\\core\\BepInEx.Preloader.dll\n",
        )
        .unwrap();
        let l = probe(&game.join("X.exe")).loader.unwrap();
        assert_eq!(l.health, LoaderHealth::Ok);
        // La carpeta de prueba vive en Temp y el destino existe: funciona hoy, pero se avisa.
        assert!(l.in_temp);
        assert!(l.changed.is_some());
        std::fs::remove_file(game.join("BepInEx/core/BepInEx.Preloader.dll")).unwrap();
        // La carpeta de prueba vive en Temp, así que falta y está en Temp.
        let l = probe(&game.join("X.exe")).loader.unwrap();
        assert_eq!(l.health, LoaderHealth::TargetInTemp);
        assert!(!l.in_temp);
    }

    #[test]
    fn temp_forms_short_name_and_verbatim() {
        let target = r"C:\Users\USUARI~1\AppData\Local\Temp\Rar$EX\a.dll";
        let short = Path::new(r"C:\Users\USUARI~1\AppData\Local\Temp");
        let long = Path::new(r"\\?\C:\Users\Usuario\AppData\Local\Temp");
        assert!(target_in_any_temp(target, &[short, long]));
        let long_target = r"C:\\Users\Usuario\AppData\Local\\Temp\Rar$EX\a.dll";
        assert!(target_in_any_temp(long_target, &[short, long]));
        assert!(!target_in_any_temp(long_target, &[short]));
        assert_eq!(loader_health_any(target, |_| false, &[long, short]), LoaderHealth::TargetInTemp);
    }

    #[test]
    fn active_proxy_wins_over_stale_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("doorstop_config.ini"), INI_TEMP).unwrap();
        std::fs::write(game.join("version.dll"), "").unwrap();
        std::fs::write(game.join("winhttp.dll.disabled"), "").unwrap();
        let l = probe(&game.join("X.exe")).loader.unwrap();
        assert_eq!(l.proxy_dll.as_deref(), Some("version.dll"));
        assert!(l.enabled);
        // Mismo nombre activo y .disabled: gana el activo.
        std::fs::remove_file(game.join("version.dll")).unwrap();
        std::fs::write(game.join("winhttp.dll"), "").unwrap();
        let l = probe(&game.join("X.exe")).loader.unwrap();
        assert_eq!(l.proxy_dll.as_deref(), Some("winhttp.dll"));
        assert!(l.enabled);
    }

    fn dated_state(changed: Option<&str>, log: Option<&str>) -> ModState {
        let mut l = parse_doorstop(INI, Path::new(ROOT)).unwrap();
        l.changed = changed.map(str::to_string);
        let mut f = parse_player_log(LOG);
        f.modified = log.map(str::to_string);
        ModState { loader: Some(l), plugins: vec![], log: Some(f) }
    }

    #[test]
    fn log_is_current_only_when_newer_than_the_loader() {
        let (old, new) = ("2026-12-08T10:00:00+01:00", "2026-12-09T10:00:00+01:00");
        assert!(dated_state(Some(old), Some(new)).log_is_current());
        assert!(!dated_state(Some(new), Some(old)).log_is_current());
        // Sin alguna de las fechas, o sin cargador, no se sabe.
        assert!(!dated_state(None, Some(new)).log_is_current());
        assert!(!dated_state(Some(old), None).log_is_current());
        assert!(!ModState { loader: None, ..dated_state(Some(old), Some(new)) }.log_is_current());
    }

    #[test]
    fn renaming_the_loader_counts_as_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("doorstop_config.ini"), INI_TEMP).unwrap();
        std::fs::write(game.join("winhttp.dll"), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        let before = std::time::SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::rename(game.join("winhttp.dll"), game.join("winhttp.dll.disabled")).unwrap();
        let changed = probe(&game.join("X.exe")).loader.unwrap().changed.unwrap();
        let changed = chrono::DateTime::parse_from_rfc3339(&changed).unwrap();
        assert!(changed > chrono::DateTime::<chrono::Local>::from(before));
    }

    #[test]
    fn probe_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let st = probe(&dir.path().join("Nada.exe"));
        assert_eq!(st, ModState { loader: None, plugins: vec![], log: None });
        let st = probe(&dir.path().join("no/existe/Nada.exe"));
        assert_eq!(st.loader, None);
    }
}
