//! Aviso opcional de versión nueva: pregunta a GitHub cuál es la última y nada más.
//! No envía datos, no descarga ni instala: la interfaz solo ofrece abrir la página.

use crate::net;

const LATEST: &str = net::ALLOWED_PREFIXES[4];

type Version = (u32, u32, u32);

/// Solo números: así nada raro de la respuesta llega a la pantalla.
fn parse(tag: &str) -> Option<Version> {
    let mut n = tag.strip_prefix('v').unwrap_or(tag).split('.').map(|p| p.parse::<u32>().ok());
    let v = (n.next()??, n.next()??, n.next()??);
    n.next().is_none().then_some(v)
}

/// La versión publicada, si es posterior a `current`.
fn newer(body: &[u8], current: &str) -> Result<Option<String>, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| "network")?;
    let latest = v.get("tag_name").and_then(|t| t.as_str()).and_then(parse).ok_or("network")?;
    let mine = parse(current).ok_or("failed")?;
    Ok((latest > mine).then(|| format!("{}.{}.{}", latest.0, latest.1, latest.2)))
}

/// `None` si ya está la última.
#[tauri::command]
pub async fn new_version() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| newer(&net::get_bytes(LATEST)?, env!("CARGO_PKG_VERSION")))
        .await
        .map_err(|_| "failed".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_numbers_not_text() {
        let get = |tag: &str| newer(format!(r#"{{"tag_name":"{tag}"}}"#).as_bytes(), "0.14.0");
        assert_eq!(get("v0.14.0"), Ok(None));
        assert_eq!(get("v0.9.9"), Ok(None));
        assert_eq!(get("v0.14.1"), Ok(Some("0.14.1".into())));
        assert_eq!(get("v1.0.0"), Ok(Some("1.0.0".into())));
        for bad in ["v0.15", "v0.15.0-beta", "<b>9.9.9</b>", ""] {
            assert!(get(bad).is_err(), "{bad}");
        }
        assert!(newer(b"no es json", "0.14.0").is_err());
    }

    #[test]
    #[ignore]
    fn live_github_answers() {
        println!("{:?}", newer(&net::get_bytes(LATEST).unwrap(), "0.0.1"));
    }
}
