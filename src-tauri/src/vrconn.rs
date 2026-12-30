//! Conexión real que alimenta el visor, leída del registro propio de SteamVR (solo lectura).
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use chrono::TimeZone;
use serde::{Deserialize, Serialize};

use crate::headset::ConnectionMode;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveConnection {
    SteamLink,
    MetaLink,
    VirtualDesktop,
    Other,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DetectedConnection {
    pub kind: LiveConnection,
    pub driver: String,
    pub hmd: String,
    pub logged_at: Option<String>,
    pub file_modified: Option<String>,
}

const MAX_READ: u64 = 1024 * 1024;
/// Margen entre el reloj del registro y la hora de inicio del proceso (en segundos enteros).
const START_TOLERANCE_S: i64 = 5;
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Última línea `Using existing HMD <driver>.<hmd>` / `Using HMD ...` del registro.
pub fn parse_vrserver_log(text: &str) -> Option<DetectedConnection> {
    let (line, rest) = text.lines().rev().find_map(|line| {
        ["Using existing HMD ", "Using HMD "]
            .iter()
            .find_map(|m| line.find(m).map(|i| (line, &line[i + m.len()..])))
    })?;
    let token = rest.split(' ').next().unwrap_or("").trim();
    let (driver, hmd) = token.split_once('.').unwrap_or((token, ""));
    let driver = driver.to_ascii_lowercase();
    // Solo el prefijo `vrlink` está verificado con un registro real; `oculus` y
    // `virtualdesktop`/`vdxr` son suposiciones sin comprobar en el equipo.
    let kind = if driver == "vrlink" {
        LiveConnection::SteamLink
    } else if driver == "oculus" {
        LiveConnection::MetaLink
    } else if driver.starts_with("virtualdesktop") || driver.starts_with("vdxr") {
        LiveConnection::VirtualDesktop
    } else {
        LiveConnection::Other
    };
    let logged_at = line
        .get(..28)
        .filter(|head| WEEKDAYS.iter().any(|d| head.starts_with(d)))
        .map(str::to_string);
    Some(DetectedConnection {
        kind,
        driver,
        hmd: hmd.to_string(),
        logged_at,
        file_modified: None,
    })
}

/// Modos de conexión del perfil que corresponden a lo detectado.
pub fn modes_for(kind: LiveConnection) -> &'static [ConnectionMode] {
    match kind {
        LiveConnection::SteamLink => &[ConnectionMode::SteamLink],
        LiveConnection::MetaLink => &[ConnectionMode::LinkCable, ConnectionMode::AirLink],
        LiveConnection::VirtualDesktop => &[ConnectionMode::VirtualDesktop],
        LiveConnection::Other => &[],
    }
}

/// ¿Es de la sesión de SteamVR que está abierta? Manda la hora de la línea; si no se entiende, la
/// del archivo; sin ninguna, no se afirma.
pub fn is_current(
    logged_at: Option<&str>,
    file_modified: Option<chrono::DateTime<chrono::Local>>,
    server_start: chrono::DateTime<chrono::Local>,
) -> bool {
    let logged = logged_at
        .and_then(|s| chrono::NaiveDateTime::parse_from_str(s.trim(), "%a %b %d %Y %H:%M:%S%.f").ok())
        .and_then(|n| chrono::Local.from_local_datetime(&n).latest());
    logged
        .or(file_modified)
        .is_some_and(|t| t + chrono::Duration::seconds(START_TOLERANCE_S) >= server_start)
}

/// Conexión actual. Con SteamVR cerrado (sin hora de inicio de `vrserver.exe`) o con una línea de
/// antes de ese inicio no hay conexión actual: `None`, nunca la de la última sesión.
pub fn detect(
    steam_root: Option<&Path>,
    server_start: Option<chrono::DateTime<chrono::Local>>,
) -> Option<DetectedConnection> {
    let server_start = server_start?;
    let path = steam_root?.join("logs").join("vrserver.txt");
    let mut file = std::fs::File::open(&path).ok()?;
    let meta = file.metadata().ok()?;
    let start = meta.len().saturating_sub(MAX_READ);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_READ).read_to_end(&mut bytes).ok()?;
    let mut found = parse_vrserver_log(&String::from_utf8_lossy(&bytes))?;
    let modified = meta.modified().ok().map(chrono::DateTime::<chrono::Local>::from);
    if !is_current(found.logged_at.as_deref(), modified, server_start) {
        return None;
    }
    found.file_modified = modified.map(|t| t.to_rfc3339());
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(s: &str) -> chrono::DateTime<chrono::Local> {
        let naive = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap();
        chrono::Local.from_local_datetime(&naive).unwrap()
    }

    const STEAMLINK: &str = include_str!("fixtures/vrserver-steamlink.txt");
    const OCULUS: &str = include_str!("fixtures/vrserver-oculus.txt");

    #[test]
    fn steamlink_from_real_log() {
        let c = parse_vrserver_log(STEAMLINK).unwrap();
        assert_eq!(c.kind, LiveConnection::SteamLink);
        assert_eq!(c.driver, "vrlink");
        assert_eq!(c.hmd, "VRLINKHMDQUEST2");
        assert_eq!(c.logged_at.as_deref(), Some("Wed Dec 09 2026 14:05:00.523"));
    }

    #[test]
    fn oculus_driver_is_meta_link() {
        let c = parse_vrserver_log(OCULUS).unwrap();
        assert_eq!(c.kind, LiveConnection::MetaLink);
        assert_eq!(c.hmd, "1WMHH000X00000");
    }

    #[test]
    fn last_line_wins() {
        let text = "Using existing HMD oculus.AAA\nUsing existing HMD vrlink.BBB\n";
        assert_eq!(parse_vrserver_log(text).unwrap().kind, LiveConnection::SteamLink);
    }

    #[test]
    fn no_hmd_line_is_none() {
        assert_eq!(parse_vrserver_log("nada\n[Info] - otra cosa\n"), None);
    }

    #[test]
    fn closed_steamvr_is_none() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("logs")).unwrap();
        std::fs::write(dir.path().join("logs").join("vrserver.txt"), STEAMLINK).unwrap();
        assert_eq!(detect(Some(dir.path()), None), None);
        let open = detect(Some(dir.path()), Some(local("2026-12-09 14:04:00"))).unwrap();
        assert_eq!(open.kind, LiveConnection::SteamLink);
        assert!(open.file_modified.is_some());
    }

    #[test]
    fn log_from_a_previous_session_is_none() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("logs")).unwrap();
        std::fs::write(dir.path().join("logs").join("vrserver.txt"), STEAMLINK).unwrap();
        // SteamVR abierto otra vez, más tarde: la línea es de la sesión anterior.
        assert_eq!(detect(Some(dir.path()), Some(local("2026-12-09 18:00:00"))), None);
    }

    #[test]
    fn current_session_rule() {
        let start = local("2026-12-09 14:05:03");
        let at = Some("Wed Dec 09 2026 14:05:00.523");
        // Unos segundos de tolerancia.
        assert!(is_current(at, None, start));
        assert!(!is_current(at, None, local("2026-12-09 14:05:30")));
        // La hora de la línea manda sobre la del archivo.
        assert!(!is_current(at, Some(local("2026-12-09 19:00:00")), local("2026-12-09 18:00:00")));
        // Sin hora legible: la del archivo.
        for bad in [None, Some("no es una fecha")] {
            assert!(is_current(bad, Some(local("2026-12-09 14:06:00")), start));
            assert!(!is_current(bad, Some(local("2026-12-09 13:00:00")), start));
            assert!(!is_current(bad, None, start));
        }
    }

    #[test]
    fn modes_for_meta_is_cable_or_air() {
        assert_eq!(
            modes_for(LiveConnection::MetaLink),
            &[ConnectionMode::LinkCable, ConnectionMode::AirLink]
        );
    }
}
