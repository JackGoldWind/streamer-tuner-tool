//! Búsqueda en la tienda de Steam (nombre → app id) y si un juego es VR nativo.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::net;
use crate::store::Store;
use crate::vrsupport::NativeVr;

const MAX_TERM_CHARS: usize = 100;
const MAX_HITS: usize = 10;
const CACHE_DAYS: i64 = 7;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct StoreHit {
    pub app_id: String,
    pub name: String,
}

/// Codifica cada byte fuera de `A-Z a-z 0-9 - . _ ~`, así el texto nunca añade `&`, `#` ni parámetros.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn search_url(term: &str) -> String {
    let cut = term.char_indices().nth(MAX_TERM_CHARS).map_or(term.len(), |(i, _)| i);
    format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=spanish&cc=US",
        percent_encode(&term[..cut])
    )
}

fn details_url(app_id: &str) -> Option<String> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("https://store.steampowered.com/api/appdetails?appids={app_id}&filters=categories"))
}

pub fn parse_search(json: &str) -> Vec<StoreHit> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(items) = v.get("items").and_then(|i| i.as_array()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|i| i.get("type").and_then(|t| t.as_str()) == Some("app"))
        .filter_map(|i| {
            let id = i.get("id")?.as_u64()?;
            let name = i.get("name")?.as_str()?;
            Some(StoreHit { app_id: id.to_string(), name: name.to_string() })
        })
        .take(MAX_HITS)
        .collect()
}

/// `None`: la respuesta no trae `success: true` para ese id. `Some(None)`: no es VR.
pub fn parse_vr_category(json: &str, app_id: &str) -> Option<Option<NativeVr>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let entry = v.get(app_id)?;
    if entry.get("success")?.as_bool()? != true {
        return None;
    }
    let ids: Vec<u64> = entry
        .get("data")?
        .get("categories")
        .and_then(|c| c.as_array())
        .map(|c| c.iter().filter_map(|x| x.get("id")?.as_u64()).collect())
        .unwrap_or_default();
    Some(if ids.contains(&54) {
        Some(NativeVr::VrOnly)
    } else if ids.contains(&31) || ids.contains(&53) {
        Some(NativeVr::VrSupported)
    } else {
        None
    })
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct CacheEntry {
    #[serde(default)]
    native: Option<NativeVr>,
    checked_at: String,
}

impl CacheEntry {
    fn is_fresh(&self, now: DateTime<Utc>) -> bool {
        DateTime::parse_from_rfc3339(&self.checked_at)
            .is_ok_and(|t| now.signed_duration_since(t.with_timezone(&Utc)) < Duration::days(CACHE_DAYS))
    }
}

pub struct VrCategoryCache {
    path: PathBuf,
    entries: HashMap<String, CacheEntry>,
}

impl VrCategoryCache {
    pub fn load_default() -> Self {
        Self::load(Store::default_root().join("cache").join("steam-vr.json"))
    }

    pub fn load(path: PathBuf) -> Self {
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        VrCategoryCache { path, entries }
    }

    pub fn native_vr(&mut self, app_id: &str, now: DateTime<Utc>) -> Option<NativeVr> {
        self.native_vr_with(app_id, now, &mut |url| net::get_bytes(url))
    }

    /// Como `native_vr`, y dice si la petición a la red falló (para dejar de intentarlo).
    pub fn native_vr_tracked(&mut self, app_id: &str, now: DateTime<Utc>) -> (Option<NativeVr>, bool) {
        let mut failed = false;
        let native = self.native_vr_with(app_id, now, &mut |url| {
            net::get_bytes(url).inspect_err(|_| failed = true)
        });
        (native, failed)
    }

    /// Valor guardado de cualquier edad, sin red.
    pub fn cached(&self, app_id: &str) -> Option<NativeVr> {
        self.entries.get(app_id)?.native
    }

    fn native_vr_with(
        &mut self,
        app_id: &str,
        now: DateTime<Utc>,
        fetch: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Option<NativeVr> {
        let stale = self.entries.get(app_id).cloned();
        if let Some(e) = &stale {
            if e.is_fresh(now) {
                return e.native;
            }
        }
        let fallback = stale.and_then(|e| e.native);
        let Some(url) = details_url(app_id) else {
            return None;
        };
        let Ok(bytes) = fetch(&url) else {
            return fallback;
        };
        let Some(native) = parse_vr_category(&String::from_utf8_lossy(&bytes), app_id) else {
            return fallback;
        };
        self.entries.insert(
            app_id.to_string(),
            CacheEntry { native, checked_at: now.to_rfc3339() },
        );
        self.save();
        native
    }

    /// La caché es solo un acelerador: si no se puede escribir, se sigue sin ella.
    fn save(&self) {
        let Some(dir) = self.path.parent() else { return };
        let Ok(json) = serde_json::to_string_pretty(&self.entries) else { return };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        let tmp = self.path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_err() || fs::rename(&tmp, &self.path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
}

pub fn search(term: &str) -> Result<Vec<StoreHit>, String> {
    let bytes = net::get_bytes(&search_url(term))?;
    Ok(parse_search(&String::from_utf8_lossy(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = include_str!("fixtures/steam-search.json");
    const ALYX: &str = include_str!("fixtures/steam-appdetails-vr.json");
    const STANLEY: &str = include_str!("fixtures/steam-appdetails-flat.json");

    #[test]
    fn search_url_encodes() {
        let u = search_url("half life: alyx");
        assert_eq!(
            u,
            "https://store.steampowered.com/api/storesearch/?term=half%20life%3A%20alyx&l=spanish&cc=US"
        );
        assert!(net::allowed(&u));
        let evil = search_url("a&b#c=d?é");
        assert!(evil.contains("term=a%26b%23c%3Dd%3F%C3%A9&l="));
        assert_eq!(evil.matches('&').count(), 2);
        let long = search_url(&"é".repeat(300));
        assert_eq!(long.matches("%C3%A9").count(), 100);
    }

    #[test]
    fn details_url_only_digits() {
        assert!(details_url("546560").is_some_and(|u| net::allowed(&u)));
        assert!(details_url("1&x=2").is_none());
        assert!(details_url("").is_none());
    }

    #[test]
    fn parse_search_stanley() {
        let hits = parse_search(SEARCH);
        assert_eq!(hits[0], StoreHit { app_id: "1703340".into(), name: "The Stanley Parable: Ultra Deluxe".into() });
        assert!(hits.len() <= 10);
        assert!(parse_search("no json").is_empty());
    }

    #[test]
    fn parse_search_skips_non_apps() {
        let j = r#"{"items":[{"type":"bundle","name":"B","id":1},{"type":"app","name":"A","id":2}]}"#;
        assert_eq!(parse_search(j), vec![StoreHit { app_id: "2".into(), name: "A".into() }]);
    }

    #[test]
    fn parse_vr_alyx() {
        assert_eq!(parse_vr_category(ALYX, "546560"), Some(Some(NativeVr::VrOnly)));
    }

    #[test]
    fn parse_vr_supported() {
        let j = r#"{"7":{"success":true,"data":{"categories":[{"id":31}]}}}"#;
        assert_eq!(parse_vr_category(j, "7"), Some(Some(NativeVr::VrSupported)));
    }

    #[test]
    fn parse_vr_stanley() {
        assert_eq!(parse_vr_category(STANLEY, "1703340"), Some(None));
    }

    #[test]
    fn parse_vr_failure() {
        assert_eq!(parse_vr_category(r#"{"1":{"success":false}}"#, "1"), None);
        assert_eq!(parse_vr_category(STANLEY, "999"), None);
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-09T12:00:00Z").unwrap().with_timezone(&Utc)
    }

    fn cache_in(dir: &tempfile::TempDir, entries: &[(&str, Option<NativeVr>, DateTime<Utc>)]) -> VrCategoryCache {
        let mut c = VrCategoryCache::load(dir.path().join("cache").join("steam-vr.json"));
        for (id, native, at) in entries {
            c.entries.insert(id.to_string(), CacheEntry { native: *native, checked_at: at.to_rfc3339() });
        }
        c
    }

    #[test]
    fn cache_fresh_no_network() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cache_in(&dir, &[("546560", Some(NativeVr::VrOnly), now() - Duration::days(1))]);
        let mut calls = 0;
        let r = c.native_vr_with("546560", now(), &mut |_| {
            calls += 1;
            Err("network".into())
        });
        assert_eq!(r, Some(NativeVr::VrOnly));
        assert_eq!(calls, 0);
    }

    #[test]
    fn cache_old_refetches_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cache_in(&dir, &[("546560", None, now() - Duration::days(8))]);
        let mut urls = Vec::new();
        let r = c.native_vr_with("546560", now(), &mut |u| {
            urls.push(u.to_string());
            Ok(ALYX.as_bytes().to_vec())
        });
        assert_eq!(r, Some(NativeVr::VrOnly));
        assert_eq!(urls.len(), 1);
        assert!(net::allowed(&urls[0]));
        let again = VrCategoryCache::load(dir.path().join("cache").join("steam-vr.json"));
        assert_eq!(again.entries["546560"].native, Some(NativeVr::VrOnly));
        assert!(!dir.path().join("cache").join("steam-vr.json.tmp").exists());
    }

    #[test]
    fn cache_network_failure_returns_stale_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cache_in(&dir, &[("546560", Some(NativeVr::VrOnly), now() - Duration::days(30))]);
        let mut fail = |_: &str| Err::<Vec<u8>, String>("network".into());
        assert_eq!(c.native_vr_with("546560", now(), &mut fail), Some(NativeVr::VrOnly));
        assert_eq!(c.native_vr_with("1703340", now(), &mut fail), None);
    }

    #[test]
    fn cached_ignores_age_and_never_fetches() {
        let dir = tempfile::tempdir().unwrap();
        let c = cache_in(&dir, &[("546560", Some(NativeVr::VrOnly), now() - Duration::days(90))]);
        assert_eq!(c.cached("546560"), Some(NativeVr::VrOnly));
        assert_eq!(c.cached("1703340"), None);
    }

    #[test]
    fn non_numeric_id_makes_no_request() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cache_in(&dir, &[]);
        let mut calls = 0;
        let r = c.native_vr_with("1&x=2", now(), &mut |_| {
            calls += 1;
            Ok(Vec::new())
        });
        assert_eq!(r, None);
        assert_eq!(calls, 0);
    }
}
