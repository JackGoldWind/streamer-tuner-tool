//! Único punto de salida a la red: GET a direcciones de una lista fija y, con permiso del usuario,
//! el envío de resultados al receptor de la app.

use std::io::Read;
use std::time::Duration;

/// Direcciones permitidas. Las que no terminan en `?` se comparan
/// exactas; las dos de la tienda de Steam son prefijos que terminan en `?`
/// (solo se admite la consulta, no otras rutas).
pub const ALLOWED_PREFIXES: &[&str] = &[
    "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/mod-db/4/mods.json",
    "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/game-db/3/games.db",
    "https://store.steampowered.com/api/storesearch/?",
    "https://store.steampowered.com/api/appdetails?",
    "https://api.github.com/repos/JackGoldWind/streamer-tuner-tool/releases/latest",
    "https://raw.githubusercontent.com/JackGoldWind/streamer-tuner-tool/datos/resultados.json",
];

/// Dirección del receptor, fija al compilar. Vacía: en esta versión no se comparte nada.
const SHARE_URL: &str = include_str!("../../servidor/direccion.txt");


const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub fn allowed(url: &str) -> bool {
    ALLOWED_PREFIXES
        .iter()
        .any(|p| if p.ends_with('?') { url.starts_with(p) } else { url == *p })
}

/// Cliente sin redirecciones (una redirección podría salir de la lista) y solo HTTPS.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .https_only(true)
        .build()
        .into()
}

/// GET de una dirección permitida. Errores: "not_allowed" o "network".
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !allowed(url) {
        return Err("not_allowed".into());
    }
    let mut resp = agent().get(url).call().map_err(|_| "network".to_string())?;
    if resp.status().as_u16() != 200 {
        return Err("network".into());
    }
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| "network".to_string())?;
    if buf.len() as u64 > MAX_BYTES {
        return Err("network".into());
    }
    Ok(buf)
}

/// `None` si no hay receptor o la dirección no es segura.
pub fn share_url() -> Option<&'static str> {
    // Las pruebas en vivo usan el receptor de este PC (`node servidor/local.mjs`).
    if cfg!(test) {
        return Some(option_env!("SHARE_TEST_URL").unwrap_or("http://127.0.0.1:8787"));
    }
    Some(SHARE_URL.trim()).filter(|u| u.starts_with("https://") && !u.ends_with('/'))
}

fn share_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .https_only(!cfg!(test))
        .http_status_as_error(false)
        .build()
        .into()
}

/// 400 y 413 no se arreglan reintentando; lo demás, sí.
fn share_result(resp: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<(), String> {
    match resp.map(|r| r.status().as_u16()) {
        Ok(204) => Ok(()),
        Ok(400 | 413) => Err("rejected".into()),
        _ => Err("network".into()),
    }
}

/// `to`: `results`, `plays` o `votes`.
pub fn share_post(to: &str, token: &str, body: &[u8]) -> Result<(), String> {
    let url = share_url().ok_or("not_allowed")?;
    share_result(
        share_agent()
            .post(format!("{url}/v1/{to}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .send(body),
    )
}

pub fn share_delete(token: &str) -> Result<(), String> {
    let url = share_url().ok_or("not_allowed")?;
    share_result(share_agent().delete(format!("{url}/v1/results")).header("Authorization", format!("Bearer {token}")).call())
}

#[cfg(test)]
pub fn share_get_summary() -> Result<Vec<u8>, String> {
    let url = share_url().ok_or("not_allowed")?;
    let mut r = share_agent().get(format!("{url}/v1/summary")).call().map_err(|e| e.to_string())?;
    r.body_mut().read_to_vec().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist() {
        for u in [
            "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/mod-db/4/mods.json",
            "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/game-db/3/games.db",
            "https://store.steampowered.com/api/storesearch/?term=half&l=spanish&cc=US",
            "https://store.steampowered.com/api/appdetails?appids=620&filters=categories",
        ] {
            assert!(allowed(u), "{u}");
        }
        for u in [
            "https://evil.example/mods.json",
            "https://api.github.com/repos/JackGoldWind/streamer-tuner-tool/releases",
            "https://api.github.com/repos/otro/streamer-tuner-tool/releases/latest",
            "http://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/mod-db/4/mods.json",
            "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/main/public/mod-db/4/mods.json",
            "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/mod-db/4/mods.json.evil",
            "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/mod-db/4/mods.json?x=1",
            "https://raw.githubusercontent.com/Raicuparta/rai-pal-db/production/public/mod-db/4/../../other",
            "https://store.steampowered.com/api/storesearch/term=x",
            "https://store.steampowered.com/api/appdetails/x?appids=1",
        ] {
            assert!(!allowed(u), "{u}");
        }
    }

    #[test]
    fn receiver_is_empty_or_https() {
        let u = SHARE_URL.trim();
        assert!(u.is_empty() || (u.starts_with("https://") && !u.ends_with('/') && !u.contains(char::is_whitespace)), "{u}");
    }

    #[test]
    fn agent_config_blocks_redirects_and_plain_http() {
        let agent = agent();
        let cfg = agent.config();
        assert_eq!(cfg.max_redirects(), 0);
        assert!(cfg.https_only());
    }

    #[test]
    fn get_bytes_refuses_others_without_network() {
        assert_eq!(get_bytes("https://evil.example/x"), Err("not_allowed".to_string()));
    }
}
