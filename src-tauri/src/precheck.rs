//! Lo que hay que preguntar a OBS antes de transmitir: micrófonos y disco donde graba. Solo lee.

use std::collections::HashMap;
use std::time::Duration;

use obws::client::{ConnectConfig, DEFAULT_BROADCAST_CAPACITY, DEFAULT_CONNECT_TIMEOUT};
use obws::events::{Event, InputVolumeMeter};
use obws::requests::inputs::InputId;
use obws::requests::EventSubscription;
use obws::Client;
use serde::Serialize;
use tokio_stream::StreamExt;

use crate::obsmeasure::limit;
use crate::sources::obs::read_password;
use crate::store::ObsSettings;

/// Tiempo escuchando los niveles: hay que decir una frase.
const LISTEN: Duration = Duration::from_secs(5);
/// Por debajo de esto se trata como silencio total.
const FLOOR_DB: f32 = -100.0;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Mic {
    pub name: String,
    pub muted: bool,
    /// Lo más alto que sonó, en dB. `None`: no está en la escena actual, así que no se oye.
    pub peak_db: Option<f32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RecordDisk {
    pub name: String,
    pub free_gb: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Precheck {
    pub mics: Vec<Mic>,
    pub disk: Option<RecordDisk>,
}

/// Tipos de fuente de OBS que capturan una entrada de sonido.
fn is_mic(kind: &str) -> bool {
    ["wasapi_input_capture", "asio_input_capture"].iter().any(|k| kind.starts_with(k))
}

fn to_db(mul: f32) -> f32 {
    if mul > 0.0 { (20.0 * mul.log10()).max(FLOOR_DB) } else { FLOOR_DB }
}

/// Se queda con el pico más alto de cada fuente. Cada canal trae [media, pico, pico sin volumen].
fn add_levels(peaks: &mut HashMap<String, f32>, inputs: Vec<InputVolumeMeter>) {
    for i in inputs {
        let peak = i.levels.iter().map(|c| c[1]).fold(0.0, f32::max);
        let p = peaks.entry(i.name).or_insert(0.0);
        *p = p.max(peak);
    }
}

/// Disco que contiene `dir`: el punto de montaje más largo que coincide.
fn disk_of(dir: &str, disks: &[(String, u64)]) -> Option<RecordDisk> {
    let norm = |s: &str| s.replace('/', "\\").to_lowercase();
    let dir = norm(dir);
    disks
        .iter()
        .filter(|(mount, _)| !mount.is_empty() && dir.starts_with(&norm(mount)))
        .max_by_key(|(mount, _)| mount.len())
        .map(|(mount, free)| RecordDisk { name: mount.trim_end_matches('\\').to_string(), free_gb: *free as f64 / 1_073_741_824.0 })
}

async fn ask(cfg: &ObsSettings) -> Result<Precheck, &'static str> {
    let client = Client::connect_with_config(ConnectConfig {
        host: cfg.host.as_str(),
        port: cfg.port,
        dangerous: None,
        password: read_password(),
        event_subscriptions: Some(EventSubscription::INPUT_VOLUME_METERS),
        broadcast_capacity: DEFAULT_BROADCAST_CAPACITY,
        connect_timeout: DEFAULT_CONNECT_TIMEOUT,
    })
    .await
    .map_err(|_| "obs_lost")?;

    let events = client.events().map_err(|_| "obs_lost")?;
    tokio::pin!(events);
    let mut peaks = HashMap::new();
    let _ = tokio::time::timeout(LISTEN, async {
        while let Some(e) = events.next().await {
            if let Event::InputVolumeMeters { inputs } = e {
                add_levels(&mut peaks, inputs);
            }
        }
    })
    .await;

    let mut mics = Vec::new();
    for i in limit(client.inputs().list(None)).await? {
        if !is_mic(&i.unversioned_kind) {
            continue;
        }
        let muted = limit(client.inputs().muted(InputId::Name(&i.id.name))).await?;
        let peak_db = peaks.get(&i.id.name).map(|p| to_db(*p));
        mics.push(Mic { name: i.id.name, muted, peak_db });
    }
    // En otro equipo la carpeta no es de este PC.
    let local = matches!(cfg.host.as_str(), "localhost" | "127.0.0.1" | "::1");
    let dir = if local { limit(client.config().record_directory()).await.ok() } else { None };
    let disks: Vec<(String, u64)> = sysinfo::Disks::new_with_refreshed_list()
        .as_ref()
        .map_or(&[][..], |d| &d[..])
        .iter()
        .map(|d| (d.mount_point().to_string_lossy().into_owned(), d.available_space()))
        .collect();
    Ok(Precheck { mics, disk: dir.and_then(|d| disk_of(&d, &disks)) })
}

/// Bloquea unos segundos: se llama desde un hilo aparte.
pub fn run(cfg: &ObsSettings) -> Result<Precheck, &'static str> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().enable_io().build().map_err(|_| "failed")?;
    rt.block_on(async { tokio::time::timeout(LISTEN * 5, ask(cfg)).await.unwrap_or(Err("obs_lost")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_loudest_peak_of_each_input() {
        let m = |name: &str, peak: f32| InputVolumeMeter { name: name.into(), levels: vec![[0.0, peak / 2.0, 1.0], [0.0, peak, 1.0]] };
        let mut p = HashMap::new();
        add_levels(&mut p, vec![m("Mic", 0.1), m("Juego", 0.0)]);
        add_levels(&mut p, vec![m("Mic", 0.05), InputVolumeMeter { name: "Vacía".into(), levels: vec![] }]);
        assert_eq!((to_db(p["Mic"]).round(), to_db(p["Juego"]), to_db(p["Vacía"])), (-20.0, FLOOR_DB, FLOOR_DB));
    }

    #[test]
    fn finds_the_recording_disk() {
        const GB: u64 = 1_073_741_824;
        let disks = [("C:\\".to_string(), 50 * GB), ("D:\\".to_string(), 12 * GB), ("D:\\Videos\\".to_string(), 900 * GB)];
        let at = |d: &str| disk_of(d, &disks).map(|d| (d.name, d.free_gb));
        assert_eq!(at("d:/clips"), Some(("D:".into(), 12.0)));
        assert_eq!(at("D:/Videos/obs"), Some(("D:\\Videos".into(), 900.0)));
        assert_eq!(at("\\\\nas\\obs"), None);
    }

    #[test]
    fn knows_microphone_kinds() {
        assert!(is_mic("wasapi_input_capture") && is_mic("asio_input_capture"));
        assert!(!is_mic("wasapi_output_capture") && !is_mic("wasapi_process_output_capture") && !is_mic("browser_source"));
    }

    /// Manual, solo lee de OBS abierto: `cargo test live_precheck -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_precheck() {
        let mut cfg = crate::store::Store::new(crate::store::Store::default_root()).load_obs_settings();
        if let Some(port) = std::env::var("OBS_TEST_PORT").ok().and_then(|p| p.parse().ok()) {
            cfg.port = port;
        }
        println!("{:#?}", run(&cfg));
    }
}
