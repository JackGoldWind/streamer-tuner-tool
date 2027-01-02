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
    "https://api.github.com/repos/optiscaler/OptiScaler/releases?per_page=20",
    "https://api.github.com/repos/artur-graniszewski/DLSS-Enabler/releases?per_page=20",
    // Cada una lleva un archivo por juego: pocas, o la respuesta pesa demasiado.
    "https://api.github.com/repos/clshortfuse/renodx/releases?per_page=4",
    "https://api.github.com/repos/Blinue/Magpie/releases?per_page=12",
    "https://api.github.com/repos/praydog/REFramework-nightly/releases/latest",
    "https://api.github.com/repos/UE4SS-RE/RE-UE4SS/releases/latest",
    "https://api.github.com/repos/BepInEx/BepInEx/releases/latest",
    "https://api.github.com/repos/LavaGang/MelonLoader/releases/latest",
    "https://api.github.com/repos/ThirteenAG/Ultimate-ASI-Loader/releases/latest",
    "https://api.github.com/repos/SRMM-Studio/ShinRyuModManager/releases/latest",
    "https://api.github.com/repos/Reloaded-Project/Reloaded-II/releases/latest",
    "https://api.github.com/repos/hedge-dev/HedgeModManager/releases/latest",
    "https://api.github.com/repos/X-Hax/SA-Mod-Manager/releases/latest",
    "https://api.github.com/repos/BlueHeisenberg/SCSKiller/releases/latest",
];

/// De dónde se bajan los mods que elige el usuario.
const DOWNLOADS: &[&str] = &[
    "https://github.com/optiscaler/OptiScaler/releases/download/",
    "https://github.com/artur-graniszewski/DLSS-Enabler/releases/download/",
    "https://github.com/clshortfuse/renodx/releases/download/",
    "https://github.com/Blinue/Magpie/releases/download/",
    "https://reshade.me/downloads/",
    "https://github.com/praydog/REFramework-nightly/releases/download/",
    "https://github.com/UE4SS-RE/RE-UE4SS/releases/download/",
    "https://github.com/BepInEx/BepInEx/releases/download/",
    "https://github.com/LavaGang/MelonLoader/releases/download/",
    "https://github.com/ThirteenAG/Ultimate-ASI-Loader/releases/download/",
    "https://github.com/SRMM-Studio/ShinRyuModManager/releases/download/",
    "https://github.com/Reloaded-Project/Reloaded-II/releases/download/",
    "https://github.com/hedge-dev/HedgeModManager/releases/download/",
    "https://github.com/X-Hax/SA-Mod-Manager/releases/download/",
    "https://github.com/BlueHeisenberg/SCSKiller/releases/download/",
];

/// GitHub guarda los archivos en otro servidor suyo y redirige a él.
const GITHUB_FILES: &[&str] = &["https://release-assets.githubusercontent.com/", "https://objects.githubusercontent.com/"];
const NEXUS: &str = "https://api.nexusmods.com/v2/graphql";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Dirección del receptor, fija al compilar. Vacía: en esta versión no se comparte nada.
const SHARE_URL: &str = include_str!("../../servidor/direccion.txt");


const TIMEOUT: Duration = Duration::from_secs(10);
/// Las listas de versiones pesan varios megas.
const LIST_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub fn allowed(url: &str) -> bool {
    ALLOWED_PREFIXES
        .iter()
        .any(|p| if p.ends_with('?') { url.starts_with(p) } else { url == *p })
}

/// Cliente sin redirecciones (una redirección podría salir de la lista) y solo HTTPS.
fn agent() -> ureq::Agent {
    agent_for(TIMEOUT)
}

fn agent_for(time: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(time))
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
    let time = if url.contains("/releases?") { LIST_TIMEOUT } else { TIMEOUT };
    let mut resp = agent_for(time).get(url).call().map_err(|_| "network".to_string())?;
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

fn downloadable(url: &str) -> bool {
    DOWNLOADS.iter().any(|p| url.starts_with(p)) && !url.contains("..") && !url.contains(['?', '#', '\\', '%'])
}

/// Baja un archivo de la lista y lo entrega por trozos. Quien llama comprueba su huella.
pub fn download(url: &str, each: impl FnMut(&[u8]) -> Result<(), &'static str>) -> Result<(), &'static str> {
    if !downloadable(url) {
        return Err("not_allowed");
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(DOWNLOAD_TIMEOUT)).timeout_connect(Some(TIMEOUT)).max_redirects(0).https_only(true).build().into();
    let mut resp = agent.get(url).call().map_err(|_| "network")?;
    if resp.status().is_redirection() {
        let to = resp.headers().get("location").and_then(|l| l.to_str().ok()).ok_or("network")?.to_string();
        if !GITHUB_FILES.iter().any(|p| to.starts_with(p)) {
            return Err("not_allowed");
        }
        resp = agent.get(&to).call().map_err(|_| "network")?;
    }
    if resp.status().as_u16() != 200 {
        return Err("network");
    }
    pour(resp, each)
}

fn pour(mut resp: ureq::http::Response<ureq::Body>, mut each: impl FnMut(&[u8]) -> Result<(), &'static str>) -> Result<(), &'static str> {
    let mut body = resp.body_mut().as_reader();
    let mut buf = vec![0; 256 * 1024];
    loop {
        match body.read(&mut buf).map_err(|_| "network")? {
            0 => return Ok(()),
            n => each(&buf[..n])?,
        }
    }
}

/// Consulta de solo lectura a GameBanana. `path` lo escribe `banana.rs`.
pub fn banana(path: &str) -> Result<Vec<u8>, String> {
    let mut r = agent().get(format!("https://gamebanana.com/apiv11/{path}")).call().map_err(|_| "network".to_string())?;
    if r.status().as_u16() != 200 {
        return Err("network".into());
    }
    r.body_mut().with_config().limit(4 * 1024 * 1024).read_to_vec().map_err(|_| "network".to_string())
}

/// Modrinth pide que cada app diga su nombre.
const ME: &str = concat!("streamer-tuner-tool/", env!("CARGO_PKG_VERSION"));

/// Consulta de solo lectura a Modrinth. `path` lo escribe `modrinth.rs`.
pub fn modrinth(path: &str) -> Result<Vec<u8>, String> {
    let mut r = agent().get(format!("https://api.modrinth.com/v2/{path}")).header("User-Agent", ME).call().map_err(|_| "network".to_string())?;
    if r.status().as_u16() != 200 {
        return Err("network".into());
    }
    r.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec().map_err(|_| "network".to_string())
}

fn modrinth_url(url: &str) -> bool {
    let low = url.to_lowercase();
    url.starts_with("https://cdn.modrinth.com/data/") && !["..", "%2e", "%2f", "%5c", "?", "#", "\\", "@"].iter().any(|x| low.contains(x))
}

/// Baja un archivo de Modrinth. Quien llama comprueba su huella.
pub fn modrinth_file(url: &str, each: impl FnMut(&[u8]) -> Result<(), &'static str>) -> Result<(), &'static str> {
    if !modrinth_url(url) {
        return Err("not_allowed");
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(DOWNLOAD_TIMEOUT)).timeout_connect(Some(TIMEOUT)).max_redirects(0).https_only(true).build().into();
    let r = agent.get(url).header("User-Agent", ME).call().map_err(|_| "network")?;
    if r.status().as_u16() == 200 { pour(r, each) } else { Err("network") }
}

fn banana_host(url: &str) -> bool {
    url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).is_some_and(|h| h == "gamebanana.com" || (h.ends_with(".gamebanana.com") && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')))
}

/// Baja un archivo de GameBanana por su número, sin salir de sus servidores.
pub fn banana_file(id: u64, each: impl FnMut(&[u8]) -> Result<(), &'static str>) -> Result<(), &'static str> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(DOWNLOAD_TIMEOUT)).timeout_connect(Some(TIMEOUT)).max_redirects(0).https_only(true).build().into();
    let mut url = format!("https://gamebanana.com/dl/{id}");
    for _ in 0..5 {
        let r = agent.get(&url).call().map_err(|_| "network")?;
        if r.status().is_redirection() {
            url = r.headers().get("location").and_then(|l| l.to_str().ok()).filter(|u| banana_host(u)).ok_or("not_allowed")?.to_string();
        } else {
            return if r.status().as_u16() == 200 { pour(r, each) } else { Err("network") };
        }
    }
    Err("network")
}

const IMAGES: &[&str] = &["https://cdn.modrinth.com/data/", "https://images.gamebanana.com/img/ss/mods/", "https://staticdelivery.nexusmods.com/mods/", "https://images.nexusmods.com/mod-images/", "https://media.nexusmods.com/"];
const MAX_IMAGE: u64 = 8_000_000;

fn is_image_url(url: &str) -> bool {
    IMAGES.iter().any(|p| url.starts_with(p)) && !url.contains("..") && !url.contains(['?', '#', '\\', '%', '@'])
}

/// Imagen de un mod de Nexus.
pub fn image(url: &str) -> Option<Vec<u8>> {
    if !is_image_url(url) {
        return None;
    }
    let mut r = agent().get(url).call().ok().filter(|r| r.status().as_u16() == 200)?;
    r.body_mut().with_config().limit(MAX_IMAGE).read_to_vec().ok().filter(|b| is_picture(b))
}

pub fn is_picture(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8]) || b.starts_with(b"\x89PNG") || b.starts_with(b"GIF8") || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
}

pub fn nexus(body: &str) -> Result<Vec<u8>, String> {
    let mut resp = agent()
        .post(NEXUS)
        .header("Content-Type", "application/json")
        .header("Application-Name", "streamer-tuner-tool")
        .header("Application-Version", env!("CARGO_PKG_VERSION"))
        .send(body)
        .map_err(|_| "network".to_string())?;
    let mut buf = Vec::new();
    resp.body_mut().as_reader().take(4 * 1024 * 1024).read_to_end(&mut buf).map_err(|_| "network".to_string())?;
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
    fn mods_come_only_from_their_pages() {
        assert!(downloadable("https://github.com/optiscaler/OptiScaler/releases/download/v0.9.5/Optiscaler_0.9.5-final.20261116.7z"));
        assert!(downloadable("https://reshade.me/downloads/ReShade_Setup_6.9.1_Addon.exe"));
        for u in [
            "https://github.com/otro/OptiScaler/releases/download/v1/x.7z",
            "https://github.com/optiscaler/OptiScaler/releases/download/../../../otro/x.7z",
            "https://github.com/optiscaler/OptiScaler/releases/download/%2e%2e/x.7z",
            "http://reshade.me/downloads/ReShade_Setup_6.9.1_Addon.exe",
            "https://reshade.me.evil/downloads/x.exe",
        ] {
            assert!(!downloadable(u), "{u}");
        }
    }

    #[test]
    fn images_come_only_from_nexus() {
        assert!(is_image_url("https://staticdelivery.nexusmods.com/mods/3333/images/thumbnails/1/1-2-3.jpg") && is_image_url("https://media.nexusmods.com/e/e/t/small/a.webp"));
        for u in ["http://media.nexusmods.com/a", "https://media.nexusmods.com.evil.com/a", "https://media.nexusmods.com/../a", "https://evil.com/a.jpg"] {
            assert!(!is_image_url(u), "{u}");
        }
        assert!(modrinth_url("https://cdn.modrinth.com/data/A/versions/B/a%2Bmc1.jar") && !modrinth_url("https://cdn.modrinth.com/data/%2E%2e/a") && !modrinth_url("https://cdn.modrinth.com.evil/data/a"));
        assert!(banana_host("https://files.gamebanana.com/mods/a.zip") && !banana_host("https://gamebanana.com.evil.com/a") && !banana_host("https://evil.com/.gamebanana.com") && !banana_host("https://a@b.gamebanana.com/") && !banana_host("http://gamebanana.com/"));
        assert!(is_picture(b"RIFF1234WEBPx") && is_picture(b"GIF89a") && !is_picture(b"<svg") && !is_picture(b"RIFF"));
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
