//! Base de rai-pal-db en caché: mods (`mods.json`) y motores (`games.db`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::net;

const MODS_URL: &str = net::ALLOWED_PREFIXES[0];
const GAMES_DB_URL: &str = net::ALLOWED_PREFIXES[1];
const SQLITE_HEADER: &[u8] = b"SQLite format 3\0";
const STALE_HOURS: u64 = 24;
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(15 * 60);

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
pub struct GameIds {
    #[serde(default, rename = "Steam")]
    pub steam: Vec<String>,
    #[serde(default, rename = "Gog")]
    pub gog: Vec<String>,
    #[serde(default, rename = "Epic")]
    pub epic: Vec<String>,
    #[serde(default, rename = "Xbox")]
    pub xbox: Vec<String>,
    #[serde(default, rename = "Itch")]
    pub itch: Vec<String>,
    #[serde(default, rename = "NormalizedTitle")]
    pub normalized_title: Vec<String>,
    #[serde(default, rename = "NormalizedExecutable")]
    pub normalized_executable: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct RaiMod {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub website: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, rename = "gameIds")]
    pub game_ids: GameIds,
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default, rename = "unityBackend")]
    pub unity_backend: Option<String>,
    #[serde(default)]
    pub installable: bool,
}

pub struct ModDb {
    pub mods: Vec<RaiMod>,
    pub skipped: usize,
}

/// Instalable = tiene `download.url`, `hash` e `install` con `extract` o `copy`.
fn is_installable(entry: &serde_json::Value) -> bool {
    let has_str = |v: Option<&serde_json::Value>| v.and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty());
    let install = entry.get("install");
    has_str(entry.get("download").and_then(|d| d.get("url")))
        && has_str(entry.get("hash"))
        && install.is_some_and(|i| i.get("extract").is_some() || i.get("copy").is_some())
}

/// Lee `{"mods":[…]}` entrada a entrada; una que no se entiende suma a `skipped`.
pub fn parse_mods(json: &str) -> Result<ModDb, String> {
    let root: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let entries = root
        .get("mods")
        .and_then(|m| m.as_array())
        .ok_or_else(|| "no_mods".to_string())?;
    let mut mods = Vec::new();
    let mut skipped = 0;
    for entry in entries {
        match RaiMod::deserialize(entry) {
            Ok(mut m) => {
                m.installable = is_installable(entry);
                mods.push(m);
            }
            Err(_) => skipped += 1,
        }
    }
    Ok(ModDb { mods, skipped })
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum Engine {
    GameMaker,
    Unity,
    Godot,
    Unreal,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct EngineInfo {
    pub engine: Engine,
    pub version: Option<(u32, u32, u32)>,
}

/// Motor de un juego según `games.db` (solo lectura). `kind`: "Steam",
/// "NormalizedExecutable", etc. Sin dato o sin archivo: `None`.
pub fn engine_for(db: &Path, kind: &str, external_id: &str) -> Option<EngineInfo> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let (name, major, minor, patch): (String, Option<i64>, Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT e.name, g.engine_version_major, g.engine_version_minor, g.engine_version_patch \
             FROM games g \
             JOIN game_id_kinds k ON k.id = g.game_id_kind_id \
             JOIN engines e ON e.id = g.engine_brand \
             WHERE k.name = ?1 AND g.external_id = ?2",
            [kind, external_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok()?;
    let engine = match name.as_str() {
        "GameMaker" => Engine::GameMaker,
        "Unity" => Engine::Unity,
        "Godot" => Engine::Godot,
        "Unreal" => Engine::Unreal,
        _ => return None,
    };
    let version = match (major, minor, patch) {
        (Some(a), Some(b), Some(c)) => Some((u32::try_from(a).ok()?, u32::try_from(b).ok()?, u32::try_from(c).ok()?)),
        _ => None,
    };
    Some(EngineInfo { engine, version })
}

/// Comprueba que lo descargado sirve antes de tocar la caché.
pub fn validate_download(mods: &[u8], db: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(mods).map_err(|_| "bad_mods".to_string())?;
    let parsed = parse_mods(text).map_err(|_| "bad_mods".to_string())?;
    if parsed.mods.is_empty() || parsed.skipped > parsed.mods.len() {
        return Err("bad_mods".into());
    }
    if !db.starts_with(SQLITE_HEADER) {
        return Err("bad_games_db".into());
    }
    Ok(())
}

/// Escribe en un archivo temporal vecino y lo renombra sobre el destino.
#[cfg(test)]
fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_pair_atomic((path, bytes), (path, bytes))
}

/// Escribe los dos temporales primero y renombra solo si ambos se escribieron;
/// si algo falla, borra los temporales y deja la caché anterior intacta.
fn write_pair_atomic(a: (&Path, &[u8]), b: (&Path, &[u8])) -> Result<(), String> {
    let tmp_a = a.0.with_extension("tmp");
    let tmp_b = b.0.with_extension("tmp");
    let cleanup = || {
        let _ = fs::remove_file(&tmp_a);
        let _ = fs::remove_file(&tmp_b);
    };
    let written = fs::write(&tmp_a, a.1).and_then(|_| if tmp_a == tmp_b { Ok(()) } else { fs::write(&tmp_b, b.1) });
    if let Err(e) = written {
        cleanup();
        return Err(e.to_string());
    }
    let renamed = fs::rename(&tmp_a, a.0).and_then(|_| if tmp_a == tmp_b { Ok(()) } else { fs::rename(&tmp_b, b.0) });
    if let Err(e) = renamed {
        cleanup();
        return Err(e.to_string());
    }
    Ok(())
}

/// ¿Hay que ir a la red? Sí si no hay caché o tiene 24 h o más, salvo que el
/// último intento fallido sea de hace menos de 15 minutos.
pub fn should_try(now: SystemTime, mods_age_hours: Option<u64>, last_failure: Option<SystemTime>) -> bool {
    let stale = mods_age_hours.is_none_or(|h| h >= STALE_HOURS);
    if !stale {
        return false;
    }
    match last_failure.and_then(|t| now.duration_since(t).ok()) {
        Some(since) => since >= RETRY_AFTER,
        None => true,
    }
}

/// Un solo refresco a la vez: dos comparten los mismos `.tmp` y descargarían lo mismo.
static REFRESH: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct Cache {
    pub dir: PathBuf,
}

impl Cache {
    /// `%APPDATA%/VRStreamTuner/cache/raipal/`.
    pub fn default_dir() -> Cache {
        Cache { dir: crate::store::Store::default_root().join("cache").join("raipal") }
    }

    pub fn mods_path(&self) -> PathBuf {
        self.dir.join("mods.json")
    }

    pub fn games_db_path(&self) -> PathBuf {
        self.dir.join("games.db")
    }

    /// Horas desde la última descarga de `mods.json`; `None` si no hay caché.
    pub fn age_hours(&self, now: SystemTime) -> Option<u64> {
        let modified = fs::metadata(self.mods_path()).ok()?.modified().ok()?;
        let secs = now.duration_since(modified).map(|d| d.as_secs()).unwrap_or(0);
        Some(secs / 3600)
    }

    /// Descarga ambos archivos y, solo si son válidos, los escribe atómicamente.
    pub fn refresh(&self) -> Result<(), String> {
        self.refresh_with(&net::get_bytes)
    }

    fn mods_modified(&self) -> Option<SystemTime> {
        fs::metadata(self.mods_path()).ok()?.modified().ok()
    }

    /// Uno a la vez: si otro refresco terminó bien mientras se esperaba, no se descarga otra vez.
    fn refresh_with(&self, fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
        let before = self.mods_modified();
        let _guard = REFRESH.lock().unwrap_or_else(|p| p.into_inner());
        if self.mods_modified() != before {
            return Ok(());
        }
        self.download(fetch)
    }

    /// Con `REFRESH` tomado.
    fn download(&self, fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
        let mods = fetch(MODS_URL)?;
        let db = fetch(GAMES_DB_URL)?;
        validate_download(&mods, &db)?;
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        write_pair_atomic((&self.games_db_path(), &db), (&self.mods_path(), &mods))
    }

    fn last_failure_path(&self) -> PathBuf {
        self.dir.join("last-failed-attempt")
    }

    fn last_failure(&self) -> Option<SystemTime> {
        fs::metadata(self.last_failure_path()).ok()?.modified().ok()
    }

    /// Refresca si no hay caché o tiene 24 h o más; devuelve si refrescó.
    /// Tras un fallo no vuelve a la red hasta pasados 15 minutos (`Ok(false)`).
    pub fn refresh_if_stale(&self, now: SystemTime) -> Result<bool, String> {
        let stale = || {
            let age = if self.games_db_path().exists() { self.age_hours(now) } else { None };
            should_try(now, age, self.last_failure())
        };
        if !stale() {
            return Ok(false);
        }
        let _guard = REFRESH.lock().unwrap_or_else(|p| p.into_inner());
        // Otro refresco pudo terminar (o fallar) mientras se esperaba.
        if !stale() {
            return Ok(false);
        }
        match self.download(&net::get_bytes) {
            Ok(()) => {
                let _ = fs::remove_file(self.last_failure_path());
                Ok(true)
            }
            Err(e) => {
                let _ = fs::create_dir_all(&self.dir);
                let _ = fs::write(self.last_failure_path(), b"");
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("fixtures/raipal-mods.json");

    fn find<'a>(db: &'a ModDb, id: &str) -> &'a RaiMod {
        db.mods.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("falta {id}"))
    }

    #[test]
    fn parses_fixture() {
        let db = parse_mods(FIXTURE).unwrap();
        assert_eq!(db.mods.len(), 7);
        assert_eq!(db.skipped, 1);
        let heaven = find(&db, "HeavenVr");
        assert!(heaven.installable);
        assert_eq!(heaven.game_ids.steam, vec!["1533420".to_string()]);
        assert!(!find(&db, "7-days-to-die-vr").installable);
        assert!(find(&db, "uuvr-mono-legacy").tags.iter().any(|t| t == "uuvr"));
    }

    #[test]
    fn unknown_fields_ignored() {
        let json = r#"{"mods":[{"id":"x","title":"X","foo":{}}]}"#;
        let db = parse_mods(json).unwrap();
        assert_eq!(db.mods.len(), 1);
        assert_eq!(db.skipped, 0);
    }

    #[test]
    fn engine_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("games.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE game_id_kinds(id INTEGER PRIMARY KEY, name TEXT);
             INSERT INTO game_id_kinds VALUES (1,'Amazon'),(2,'Epic'),(3,'Gog'),(4,'Itch'),(5,'Steam'),(6,'Xbox'),(7,'NormalizedTitle'),(8,'NormalizedExecutable');
             CREATE TABLE engines(id INTEGER PRIMARY KEY, name TEXT);
             INSERT INTO engines VALUES (1,'GameMaker'),(2,'Unity'),(3,'Godot'),(4,'Unreal');
             CREATE TABLE games(game_id_kind_id INTEGER, external_id TEXT, engine_brand INTEGER, engine_version_major INTEGER, engine_version_minor INTEGER, engine_version_patch INTEGER, release_date INTEGER, PRIMARY KEY(game_id_kind_id, external_id)) WITHOUT ROWID;
             INSERT INTO games VALUES (5,'1703340',2,2019,4,33,19109);",
        )
        .unwrap();
        drop(conn);
        assert_eq!(
            engine_for(&path, "Steam", "1703340"),
            Some(EngineInfo { engine: Engine::Unity, version: Some((2019, 4, 33)) })
        );
        assert_eq!(engine_for(&path, "Steam", "999"), None);
        assert_eq!(engine_for(&path, "Nope", "1703340"), None);
        assert_eq!(engine_for(&dir.path().join("no.db"), "Steam", "1703340"), None);
    }

    #[test]
    fn refresh_keeps_old_cache_on_bad_download() {
        let good_db = [SQLITE_HEADER, b"rest"].concat();
        assert!(validate_download(FIXTURE.as_bytes(), &good_db).is_ok());
        assert!(validate_download(b"not json", &good_db).is_err());
        assert!(validate_download(FIXTURE.as_bytes(), b"<html>").is_err());
    }

    #[test]
    fn validate_rejects_empty_or_all_broken_mods() {
        let db = [SQLITE_HEADER, b"x"].concat();
        assert!(validate_download(br#"{"mods":[]}"#, &db).is_err());
        assert!(validate_download(br#"{"mods":[{"id":1},{"id":2}]}"#, &db).is_err());
        assert!(validate_download(br#"{"mods":[{"id":"a","title":"A"},{"id":2}]}"#, &db).is_ok());
    }

    #[test]
    fn should_try_decision() {
        let now = SystemTime::now();
        let ago = |m: u64| now - std::time::Duration::from_secs(m * 60);
        assert!(should_try(now, None, None));
        assert!(!should_try(now, Some(3), None));
        assert!(should_try(now, Some(24), None));
        assert!(!should_try(now, None, Some(ago(5))));
        assert!(should_try(now, None, Some(ago(16))));
        assert!(!should_try(now, Some(30), Some(ago(1))));
    }

    #[test]
    fn pair_write_failure_leaves_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        fs::write(&a, b"old").unwrap();
        let bad = dir.path().join("missing-dir").join("b.bin");
        assert!(write_pair_atomic((&a, b"new"), (&bad, b"new")).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"old");
        assert!(!dir.path().join("a.tmp").exists());
    }

    #[test]
    fn concurrent_refreshes_download_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let calls = AtomicUsize::new(0);
        let (started, first_started) = std::sync::mpsc::channel();
        let fetch = |url: &str| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                started.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Ok(if url == MODS_URL { FIXTURE.as_bytes().to_vec() } else { [SQLITE_HEADER, b"rest"].concat() })
        };
        let cache = || Cache { dir: dir.path().to_path_buf() };
        std::thread::scope(|s| {
            let fetch = &fetch;
            let first = s.spawn(move || cache().refresh_with(fetch));
            first_started.recv().unwrap();
            assert_eq!(cache().refresh_with(fetch), Ok(()));
            assert_eq!(first.join().unwrap(), Ok(()));
        });
        assert_eq!(calls.load(Ordering::SeqCst), 2, "una sola descarga de los dos archivos");
        assert!(cache().mods_path().exists());
    }

    #[test]
    fn cache_age_and_atomic_write() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache { dir: dir.path().to_path_buf() };
        assert_eq!(cache.age_hours(SystemTime::now()), None);
        write_bytes_atomic(&cache.mods_path(), b"{}").unwrap();
        assert_eq!(cache.age_hours(SystemTime::now()), Some(0));
        let later = SystemTime::now() + std::time::Duration::from_secs(25 * 3600);
        assert_eq!(cache.age_hours(later), Some(25));
        assert!(!dir.path().join("mods.tmp").exists());
    }
}
