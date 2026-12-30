//! Informes de cierre del juego (Unity): `Crashes/Crash_*/error.log` y el bloque `Crash!!!` del `Player.log`.
//! Cada dato lleva su fecha para no culpar a un cierre viejo del de hoy.

use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CrashFacts {
    pub module: Option<String>,
    pub managed_frame: Option<String>,
    pub controllers_reconnected: bool,
    pub eye_texture_error: bool,
    pub memory_used_pct: Option<u8>,
    /// Modificación del `error.log`, hora local ISO 8601.
    pub happened_at: Option<String>,
    /// El informe es del último arranque (no anterior al `Player.log`).
    pub newer_than_log: bool,
    /// Se conoce la fecha del último arranque (la del `Player.log`).
    pub log_date_known: bool,
}

/// Módulo del fallo y porcentaje de memoria física en uso.
pub fn parse_error_log(text: &str) -> (Option<String>, Option<u8>) {
    let text = text.trim_start_matches('\u{feff}');
    let mut caused: Option<&str> = None;
    let mut in_module: Option<&str> = None;
    let mut memory = None;
    for line in text.lines() {
        let line = line.trim();
        if caused.is_none() {
            if let Some((who, _)) = line.split_once(" caused an Access Violation") {
                caused = Some(who.trim());
            }
        }
        if in_module.is_none() {
            if let Some(rest) = line.strip_prefix("in module ") {
                in_module = rest.split_whitespace().next();
            }
        }
        if memory.is_none() {
            if let Some((n, _)) = line.split_once("% physical memory in use") {
                memory = n.trim().parse::<u8>().ok();
            }
        }
    }
    let real = |m: &&str| !m.is_empty() && !m.eq_ignore_ascii_case("unknown");
    let module = in_module.filter(real).or(caused.filter(real)).map(str::to_string);
    (module, memory)
}

/// Método de una línea de pila `... (Mono JIT Code) (wrapper ...) Ns.Clase:Metodo (args)`.
fn managed_method(line: &str) -> Option<String> {
    let mut rest = line.split_once("(Mono JIT Code)")?.1.trim();
    while rest.starts_with('(') {
        rest = rest.split_once(')')?.1.trim_start();
    }
    let name = rest.split(" (").next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// `None` si no hay `Crash!!!`. Si lo hay: (método de la primera pila gestionada,
/// mandos reconectados, error de textura de ojo) justo antes del cierre.
pub fn parse_player_crash(text: &str) -> Option<(Option<String>, bool, bool)> {
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().rposition(|l| l.contains("Crash!!!"))?;
    let frame = lines[at + 1..].iter().find_map(|l| managed_method(l));
    let before = &lines[at.saturating_sub(40)..at];
    let disc = before.iter().position(|l| l.contains("Device disconnecting"));
    let reconnected = disc.is_some_and(|i| before[i + 1..].iter().any(|l| l.contains("Device connect")));
    let eye = before.iter().any(|l| l.contains("Unable to submit eye texture"));
    Some((frame, reconnected, eye))
}

/// Primera carpeta `*_Data` de la del juego con `app.info` legible.
fn app_info(exe_dir: &Path) -> Option<String> {
    std::fs::read_dir(exe_dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with("_Data"))
        .find_map(|e| std::fs::read_to_string(e.path().join("app.info")).ok())
}

/// Solo la cabecera del informe importa: se leen como mucho 64 KiB.
fn read_head(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(64 * 1024).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Módulo nombrado en el bloque `Crash!!!` del `Player.log`, si lo hay.
fn player_block_module(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().rposition(|l| l.contains("Crash!!!"))?;
    let block = &lines[at + 1..lines.len().min(at + 61)];
    parse_error_log(&block.join("\n")).0
}

fn iso(t: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(t).to_rfc3339()
}

/// El cierre más reciente del juego. `log` = texto y fecha de modificación del `Player.log`.
pub fn latest(
    exe_dir: &Path,
    temp_dir: &Path,
    log: Option<(&str, Option<SystemTime>)>,
) -> Option<CrashFacts> {
    let (company, product) = crate::modstate::unity_ids(&app_info(exe_dir)?)?;
    let crashes = temp_dir.join(company).join(product).join("Crashes");
    let newest = std::fs::read_dir(crashes).ok().and_then(|rd| {
        rd.flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("Crash_"))
            .filter_map(|e| {
                let p = e.path().join("error.log");
                let m = std::fs::metadata(&p).ok()?.modified().ok()?;
                Some((p, m))
            })
            .max_by_key(|(_, m)| *m)
    });
    let player = log.and_then(|(t, m)| parse_player_crash(t).map(|c| (t, m, c)));
    let Some((path, modified)) = newest else {
        // Sin informe de Unity: el bloque Crash!!! del Player.log actual basta.
        let (t, m, (managed_frame, controllers_reconnected, eye_texture_error)) = player?;
        return Some(CrashFacts {
            module: player_block_module(t),
            managed_frame,
            controllers_reconnected,
            eye_texture_error,
            memory_used_pct: None,
            happened_at: m.map(iso),
            newer_than_log: true,
            log_date_known: m.is_some(),
        });
    };
    let (module, memory_used_pct) = parse_error_log(&read_head(&path)?);
    // Sin fecha del Player.log (o sin log) no se puede decir que sea del último arranque.
    let newer_than_log = match log.and_then(|(_, m)| m) {
        Some(lm) => modified >= lm.checked_sub(Duration::from_secs(120)).unwrap_or(SystemTime::UNIX_EPOCH),
        None => false,
    };
    // Solo se mezcla el Player.log si es del mismo arranque que el informe.
    let (managed_frame, controllers_reconnected, eye_texture_error) = match player {
        Some((_, _, c)) if newer_than_log => c,
        _ => (None, false, false),
    };
    Some(CrashFacts {
        module,
        managed_frame,
        controllers_reconnected,
        eye_texture_error,
        memory_used_pct,
        happened_at: Some(iso(modified)),
        newer_than_log,
        log_date_known: log.is_some_and(|(_, m)| m.is_some()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const ERROR_LOG: &str = include_str!("fixtures/crash-error.log");
    const PLAYER_CRASH: &str = include_str!("fixtures/player-crash.log");

    #[test]
    fn error_log_module_and_memory() {
        assert_eq!(parse_error_log(ERROR_LOG), (Some("UnityPlayer.dll".into()), Some(86)));
        let vr = "\u{feff}Game\n\nvrclient_x64.dll caused an Access Violation (0xc0000005)\n  in module vrclient_x64.dll at 0033:05067237.\n";
        assert_eq!(parse_error_log(vr), (Some("vrclient_x64.dll".into()), None));
        let unk = "Unknown caused an Access Violation (0xc0000005)\n  in module Unknown at 0033:0.\n";
        assert_eq!(parse_error_log(unk), (None, None));
        // sin "in module": se usa el nombre de la primera línea
        assert_eq!(
            parse_error_log("foo.dll caused an Access Violation (0x1)\n").0,
            Some("foo.dll".into())
        );
    }

    #[test]
    fn player_crash_after_reconnect() {
        let (frame, reconnected, eye) = parse_player_crash(PLAYER_CRASH).unwrap();
        assert_eq!(frame.as_deref(), Some("UnityEngine.XR.InputTracking:GetNodeStates_Internal"));
        assert!(reconnected);
        assert!(eye);
    }

    #[test]
    fn no_crash_line_is_none() {
        assert_eq!(parse_player_crash("Device disconnecting\nDevice connecting\nfin\n"), None);
    }

    #[test]
    fn connect_before_disconnect_is_not_reconnect() {
        let t = "Device connecting: A\nDevice disconnecting: A\nCrash!!!\n";
        assert_eq!(parse_player_crash(t), Some((None, false, false)));
    }

    fn setup(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("vrst-crash-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("game");
        fs::create_dir_all(game.join("X_Data")).unwrap();
        fs::write(game.join("X_Data/app.info"), "Co\nProd\n").unwrap();
        (game, root.join("temp"))
    }

    fn put_error(temp: &Path, folder: &str, text: &str, mtime: SystemTime) {
        let d = temp.join("Co/Prod/Crashes").join(folder);
        fs::create_dir_all(&d).unwrap();
        let f = fs::File::create(d.join("error.log")).unwrap();
        use std::io::Write;
        (&f).write_all(text.as_bytes()).unwrap();
        f.set_modified(mtime).unwrap();
    }

    #[test]
    fn latest_picks_newest_and_combines_player_log() {
        let (game, temp) = setup("newest");
        let now = SystemTime::now();
        put_error(&temp, "Crash_a", "vrclient_x64.dll caused an Access Violation\n  in module vrclient_x64.dll at 0.\n", now - Duration::from_secs(3600));
        put_error(&temp, "Crash_b", ERROR_LOG, now - Duration::from_secs(60));
        let f = latest(&game, &temp, Some((PLAYER_CRASH, Some(now)))).unwrap();
        assert_eq!(f.module.as_deref(), Some("UnityPlayer.dll"));
        assert_eq!(f.memory_used_pct, Some(86));
        assert_eq!(f.managed_frame.as_deref(), Some("UnityEngine.XR.InputTracking:GetNodeStates_Internal"));
        assert!(f.controllers_reconnected && f.eye_texture_error);
        assert!(f.newer_than_log && f.log_date_known);
        assert!(f.happened_at.is_some());
    }

    #[test]
    fn old_crash_not_newer() {
        let (game, temp) = setup("old");
        let now = SystemTime::now();
        put_error(&temp, "Crash_a", ERROR_LOG, now - Duration::from_secs(2 * 3600));
        let f = latest(&game, &temp, Some(("sin cierre\n", Some(now)))).unwrap();
        assert!(!f.newer_than_log);
        assert_eq!(f.managed_frame, None);
        assert!(!f.controllers_reconnected);
    }

    #[test]
    fn unknown_log_date_is_not_newer() {
        let (game, temp) = setup("nodate");
        put_error(&temp, "Crash_a", ERROR_LOG, SystemTime::now());
        assert!(!latest(&game, &temp, Some((PLAYER_CRASH, None))).unwrap().newer_than_log);
        assert!(!latest(&game, &temp, None).unwrap().newer_than_log);
        assert!(!latest(&game, &temp, None).unwrap().log_date_known);
        assert!(!latest(&game, &temp, Some((PLAYER_CRASH, None))).unwrap().log_date_known);
    }

    #[test]
    fn player_crash_without_error_log_is_reported() {
        let (game, temp) = setup("playeronly");
        let now = SystemTime::now();
        let f = latest(&game, &temp, Some((PLAYER_CRASH, Some(now)))).unwrap();
        assert_eq!(f.module.as_deref(), Some("UnityPlayer.dll"));
        assert_eq!(f.memory_used_pct, None);
        assert_eq!(f.managed_frame.as_deref(), Some("UnityEngine.XR.InputTracking:GetNodeStates_Internal"));
        assert!(f.controllers_reconnected && f.eye_texture_error && f.newer_than_log);
        assert!(f.happened_at.is_some());
        let g = latest(&game, &temp, Some(("Crash!!!
", Some(now)))).unwrap();
        assert_eq!(g.module, None);
    }

    #[test]
    fn old_error_log_does_not_take_player_crash_details() {
        let (game, temp) = setup("nomix");
        let now = SystemTime::now();
        put_error(&temp, "Crash_a", ERROR_LOG, now - Duration::from_secs(2 * 3600));
        let f = latest(&game, &temp, Some((PLAYER_CRASH, Some(now)))).unwrap();
        assert!(!f.newer_than_log);
        assert_eq!(f.module.as_deref(), Some("UnityPlayer.dll"));
        assert_eq!(f.managed_frame, None);
        assert!(!f.controllers_reconnected && !f.eye_texture_error);
    }

    #[test]
    fn caused_name_kept_when_in_module_unknown() {
        let t = "foo.dll caused an Access Violation (0x1)
  in module Unknown at 0.
";
        assert_eq!(parse_error_log(t).0, Some("foo.dll".into()));
    }

    #[test]
    fn latest_none_without_crashes_or_app_info() {
        let (game, temp) = setup("none");
        assert_eq!(latest(&game, &temp, None), None);
        let empty = std::env::temp_dir().join(format!("vrst-crash-noinfo-{}", std::process::id()));
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(latest(&empty, &temp, None), None);
    }
}
