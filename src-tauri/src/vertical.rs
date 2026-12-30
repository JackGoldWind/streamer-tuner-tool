//! Ajustes del directo vertical (Aitum Vertical) leídos del archivo de
//! configuración del plugin. SOLO LECTURA. Nunca se leen ni se devuelven la
//! clave ni el servidor de emisión: la estructura ni siquiera tiene campos para ellos.

use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VerticalConfig {
    pub width: u32,
    pub height: u32,
    pub stream_encoder: Option<String>,
    pub stream_bitrate_kbps: Option<u32>,
    pub record_encoder: Option<String>,
    pub record_bitrate_kbps: Option<u32>,
    pub backtrack_enabled: bool,
    pub backtrack_seconds: Option<u32>,
}

fn text(c: &Value, key: &str) -> Option<String> {
    c.get(key)?.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn num(c: &Value, key: &str) -> Option<u32> {
    c.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// Primer canvas del archivo de configuración; cadena vacía = sin dato.
pub fn parse_config(json: &str) -> Option<VerticalConfig> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("canvas")?.as_array()?.first()?;
    Some(VerticalConfig {
        width: num(c, "width")?,
        height: num(c, "height")?,
        stream_encoder: text(c, "stream_encoder"),
        stream_bitrate_kbps: num(c, "streaming_video_bitrate"),
        record_encoder: text(c, "record_encoder"),
        record_bitrate_kbps: num(c, "record_video_bitrate"),
        backtrack_enabled: c.get("backtrack").and_then(Value::as_bool).unwrap_or(false),
        backtrack_seconds: num(c, "backtrack_seconds"),
    })
}

/// Lee `%APPDATA%/obs-studio/plugin_config/vertical-canvas/config.json`.
pub fn read_config() -> Option<VerticalConfig> {
    // El archivo completo (incluye la clave de emisión) se parsea solo en memoria:
    // se conservan únicamente los campos de `VerticalConfig`; nada se registra ni se devuelve.
    let appdata = std::env::var_os("APPDATA")?;
    let path = std::path::Path::new(&appdata)
        .join("obs-studio/plugin_config/vertical-canvas/config.json");
    parse_config(&std::fs::read_to_string(path).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("fixtures/vertical-config.json");

    #[test]
    fn parse_config_reference() {
        let cfg = parse_config(FIXTURE).unwrap();
        assert_eq!((cfg.width, cfg.height), (720, 1280));
        assert_eq!(cfg.stream_encoder.as_deref(), Some("obs_nvenc_h264_tex"));
        assert_eq!(cfg.stream_bitrate_kbps, Some(3000));
        assert_eq!(cfg.record_encoder, None);
        assert_eq!(cfg.record_bitrate_kbps, Some(8000));
        assert!(!cfg.backtrack_enabled);
        assert_eq!(cfg.backtrack_seconds, Some(193));
        let dbg = format!("{:?}", cfg);
        assert!(!dbg.contains("CLAVE") && !dbg.contains("servidor"));
    }

    /// Manual: `cargo test live_vertical -- --ignored --nocapture`. Solo lee el archivo.
    #[test]
    #[ignore]
    fn live_vertical_config() {
        println!("{:?}", read_config());
    }

    #[test]
    fn parse_config_bad_json_is_none() {
        assert_eq!(parse_config("no es json"), None);
        assert_eq!(parse_config("{\"canvas\":[]}"), None);
    }
}
