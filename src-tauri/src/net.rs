//! Único punto de salida a la red: solo GET a direcciones de una lista fija.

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
];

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
