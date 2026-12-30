//! Fuente de datos de OBS por obs-websocket. SOLO LECTURA (lo único que cambia algo en OBS
//! abierto es `obsmeasure`, a petición del usuario): existen dos listas,
//! `ALLOWED_REQUESTS` (peticiones estándar Get*) y `ALLOWED_VENDOR_REQUESTS`
//! (peticiones al vendor del plugin vertical); nunca se envía nada fuera de ellas.
//!
//! `obws` es asíncrono pero `Source::read` es síncrono y no puede bloquear:
//! un hilo de fondo (con un runtime tokio pequeño) conecta, consulta cada
//! segundo y guarda la última lectura; `read()` solo copia ese valor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use obws::client::HandshakeError;
use obws::error::Error as ObsError;
use obws::Client;

use super::Source;
use crate::model::{ObsStats, VerticalStatus};

/// Las únicas peticiones de obs-websocket que esta fuente puede emitir.
pub const ALLOWED_REQUESTS: &[&str] = &[
    "GetVersion",
    "GetStats",
    "GetStreamStatus",
    "GetRecordStatus",
    "GetReplayBufferStatus",
    "GetOutputList",
    "GetVideoSettings",
    "GetCurrentProgramScene",
    "GetProfileParameter",
];

/// Vendor de obs-websocket del plugin Aitum Vertical.
pub const VERTICAL_VENDOR: &str = "aitum-vertical-canvas";

/// Las únicas peticiones al vendor vertical que esta fuente puede emitir.
pub const ALLOWED_VENDOR_REQUESTS: &[&str] = &["status", "version", "current_scene", "get_scenes"];

pub fn vendor_request_allowed(vendor: &str, request: &str) -> bool {
    vendor == VERTICAL_VENDOR && ALLOWED_VENDOR_REQUESTS.contains(&request)
}

pub const KEYRING_SERVICE: &str = "VRStreamTuner";
pub const KEYRING_USER: &str = "obs-websocket";
const POLL_EVERY: Duration = Duration::from_secs(1);
const RETRY_EVERY: Duration = Duration::from_secs(5);
const POLL_TIMEOUT: Duration = Duration::from_secs(2);
/// Límite propio de la petición al vendor vertical: si Aitum se atasca, se pierde solo
/// ese dato y no el resto de la lectura.
const VENDOR_TIMEOUT: Duration = Duration::from_millis(500);
/// Tiempo máximo para conectar y completar el handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Una lectura más vieja que esto se considera caducada.
const STALE_AFTER: Duration = Duration::from_secs(3);
/// El códec no cambia a menudo: se relee cada tantas consultas.
const ENCODER_REFRESH_POLLS: u32 = 10;

/// `(delta_parte, delta_total)` entre dos lecturas de un par de contadores. `None`
/// si algún contador baja (reinicio) o el total no avanza: intervalo no válido.
pub fn interval_delta(prev: (u64, u64), cur: (u64, u64)) -> Option<(u64, u64)> {
    if cur.0 < prev.0 || cur.1 < prev.1 || cur.1 == prev.1 {
        return None;
    }
    Some((cur.0 - prev.0, cur.1 - prev.1))
}

fn interval_pct(prev: (u64, u64), cur: (u64, u64)) -> Option<f32> {
    let (part, total) = interval_delta(prev, cur)?;
    Some((part as f64 * 100.0 / total as f64) as f32)
}

/// (perdidos, total) de la transmisión; `None` si no se transmite.
pub fn dropped_counts(s: &ObsStats) -> Option<(u64, u64)> {
    Some((s.stream_dropped_frames?, s.stream_total_frames?))
}

/// (saltados, total) del codificador de salida.
pub fn skipped_counts(s: &ObsStats) -> Option<(u64, u64)> {
    Some((s.output_skipped_frames, s.output_total_frames))
}

/// (con retraso, total) del render de OBS.
pub fn render_counts(s: &ObsStats) -> Option<(u64, u64)> {
    Some((s.render_skipped_frames, s.render_total_frames))
}

/// % de frames perdidos de red entre dos lecturas.
pub fn dropped_pct(prev: &ObsStats, cur: &ObsStats) -> Option<f32> {
    interval_pct(dropped_counts(prev)?, dropped_counts(cur)?)
}

/// % de frames saltados por el codificador de salida entre dos lecturas.
pub fn skipped_pct(prev: &ObsStats, cur: &ObsStats) -> Option<f32> {
    interval_pct(skipped_counts(prev)?, skipped_counts(cur)?)
}

/// % de frames con retraso de render entre dos lecturas.
pub fn render_lag_pct(prev: &ObsStats, cur: &ObsStats) -> Option<f32> {
    interval_pct(render_counts(prev)?, render_counts(cur)?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsState {
    Connected,
    NotRunning,
    AuthFailed,
}

struct Shared {
    state: ObsState,
    latest: Option<(ObsStats, Instant)>,
}

pub struct ObsSource {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl ObsSource {
    /// Arranca el hilo de fondo. No bloquea.
    pub fn new(host: &str, port: u16) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            state: ObsState::NotRunning,
            latest: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (h, s, st) = (host.to_string(), shared.clone(), stop.clone());
        std::thread::Builder::new()
            .name("obs-source".into())
            .spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .enable_io()
                    .build()
                {
                    rt.block_on(worker(h, port, s, st));
                }
            })
            .ok();
        Self { shared, stop }
    }

    pub fn state(&self) -> ObsState {
        self.shared.lock().map(|g| g.state).unwrap_or(ObsState::NotRunning)
    }
}

impl Drop for ObsSource {
    fn drop(&mut self) {
        // El hilo termina solo en cuanto ve la bandera (en menos de POLL_TIMEOUT).
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Source<ObsStats> for ObsSource {
    fn read(&mut self) -> Option<ObsStats> {
        let g = self.shared.lock().ok()?;
        match &g.latest {
            Some((s, at)) if g.state == ObsState::Connected && at.elapsed() < STALE_AFTER => {
                Some(s.clone())
            }
            _ => None,
        }
    }
}

fn set_state(shared: &Mutex<Shared>, state: ObsState) {
    if let Ok(mut g) = shared.lock() {
        g.state = state;
        if state != ObsState::Connected {
            g.latest = None;
        }
    }
}

/// Duerme `d` en tramos cortos para reaccionar rápido a `stop`.
async fn sleep_or_stop(d: Duration, stop: &AtomicBool) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::Relaxed) && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Contraseña del almacén de credenciales de Windows; sin entrada, sin contraseña.
/// Nunca se registra ni se imprime.
pub(crate) fn read_password() -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .ok()?
        .get_password()
        .ok()
}

fn classify(err: &ObsError) -> ObsState {
    match err {
        ObsError::Handshake(HandshakeError::ConnectionClosed(_))
        | ObsError::Handshake(HandshakeError::NoIdentified) => ObsState::AuthFailed,
        _ => ObsState::NotRunning,
    }
}

/// Conecta con límite de tiempo: un servidor que no responde cuenta como OBS no disponible.
async fn connect(
    host: &str,
    port: u16,
    password: Option<String>,
    limit: Duration,
) -> Result<Client, ObsState> {
    match tokio::time::timeout(limit, Client::connect(host, port, password)).await {
        Ok(Ok(client)) => Ok(client),
        Ok(Err(e)) => Err(classify(&e)),
        Err(_) => Err(ObsState::NotRunning),
    }
}

/// Conexión aparte con la contraseña guardada (para la medición de fuentes).
pub(crate) async fn connect_saved(host: &str, port: u16) -> Option<Client> {
    connect(host, port, read_password(), CONNECT_TIMEOUT).await.ok()
}

async fn worker(host: String, port: u16, shared: Arc<Mutex<Shared>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        let password = read_password();
        match connect(host.as_str(), port, password, CONNECT_TIMEOUT).await {
            Ok(client) => {
                // GetVersion: confirma que el enlace funciona antes de empezar.
                if tokio::time::timeout(POLL_TIMEOUT, client.general().version())
                    .await
                    .is_ok_and(|r| r.is_ok())
                {
                    set_state(&shared, ObsState::Connected);
                    poll_loop(&client, &shared, &stop).await;
                }
                set_state(&shared, ObsState::NotRunning);
            }
            Err(state) => set_state(&shared, state),
        }
        sleep_or_stop(RETRY_EVERY, &stop).await;
    }
}

/// Consulta cada segundo hasta que falle una petición (OBS cerrado) o se pida parar.
async fn poll_loop(client: &Client, shared: &Mutex<Shared>, stop: &AtomicBool) {
    let mut encoder: Option<String> = None;
    let mut polls: u32 = 0;
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        let refresh_encoder = polls % ENCODER_REFRESH_POLLS == 0;
        let res = tokio::time::timeout(POLL_TIMEOUT, async {
            let enc = if refresh_encoder {
                Some(read_encoder(client).await)
            } else {
                None
            };
            Ok::<_, ObsError>((poll_once(client).await?, enc))
        })
        .await;
        match res {
            Ok(Ok((mut stats, enc))) => {
                if let Some(e) = enc {
                    encoder = e;
                }
                stats.encoder = encoder.clone();
                if let Ok(mut g) = shared.lock() {
                    g.latest = Some((stats, Instant::now()));
                }
            }
            _ => return,
        }
        polls = polls.wrapping_add(1);
        let rest = POLL_EVERY.saturating_sub(started.elapsed());
        sleep_or_stop(rest, stop).await;
    }
}

/// Única puerta de salida de peticiones al vendor: sin permiso no se envía nada.
/// Cualquier fallo (error, respuesta vacía) devuelve `None`.
async fn call_vendor(client: &Client, request: &str) -> Option<serde_json::Value> {
    if !vendor_request_allowed(VERTICAL_VENDOR, request) {
        return None;
    }
    let data = serde_json::json!({});
    let resp: obws::responses::general::VendorResponse<serde_json::Value> = with_limit(
        VENDOR_TIMEOUT,
        client
            .general()
            .call_vendor_request(obws::requests::general::CallVendorRequest {
                vendor_name: VERTICAL_VENDOR,
                request_type: request,
                request_data: &data,
            }),
    )
    .await?
    .ok()?;
    Some(resp.response_data)
}

/// Espera `fut` como máximo `limit`; si no termina, `None`.
async fn with_limit<F: std::future::Future>(limit: Duration, fut: F) -> Option<F::Output> {
    tokio::time::timeout(limit, fut).await.ok()
}

/// Respuesta de `status` del plugin vertical; `None` si no fue exitosa o falta algún campo.
pub fn parse_vertical_status(v: &serde_json::Value) -> Option<VerticalStatus> {
    if v.get("success")?.as_bool()? != true {
        return None;
    }
    Some(VerticalStatus {
        streaming: v.get("streaming")?.as_bool()?,
        recording: v.get("recording")?.as_bool()?,
        backtrack: v.get("backtrack")?.as_bool()?,
        virtual_camera: v.get("virtual_camera")?.as_bool()?,
    })
}

/// GetStats + GetStreamStatus + GetRecordStatus + GetReplayBufferStatus + GetOutputList + GetVideoSettings.
async fn poll_once(client: &Client) -> Result<ObsStats, ObsError> {
    let st = client.general().stats().await?;
    let stream = client.streaming().status().await?;
    let rec = client.recording().status().await?;
    // Con el búfer desactivado en los ajustes de OBS la petición falla: es "sin dato", no un corte.
    let replay_buffer = client.replay_buffer().status().await.ok();
    // Los nombres los ponen los plugins de Aitum: prefijo fijo + el nombre que eligió el usuario.
    let active = client.outputs().list().await.unwrap_or_default();
    let names = |prefix: &str| -> Vec<String> {
        active
            .iter()
            .filter(|o| o.active)
            .filter_map(|o| Some(o.name.strip_prefix(prefix)?.trim_start_matches('_').to_string()))
            .collect()
    };
    let video = client.config().video_settings().await?;
    let scene = client.scenes().current_program_scene().await.ok().map(|s| s.id.name);
    // Un fallo del vendor (plugin ausente, sin canvas) deja `None`, no rompe la lectura.
    let vertical = call_vendor(client, "status")
        .await
        .and_then(|v| parse_vertical_status(&v));
    let output_fps = if video.fps_denominator == 0 {
        0.0
    } else {
        video.fps_numerator as f32 / video.fps_denominator as f32
    };
    Ok(ObsStats {
        output_skipped_frames: st.output_skipped_frames as u64,
        output_total_frames: st.output_total_frames as u64,
        render_skipped_frames: st.render_skipped_frames as u64,
        render_total_frames: st.render_total_frames as u64,
        stream_dropped_frames: stream.active.then_some(stream.skipped_frames as u64),
        stream_total_frames: stream.active.then_some(stream.total_frames as u64),
        active_fps: st.active_fps as f32,
        output_fps,
        render_ms: Some(st.average_frame_render_time as f32),
        streaming: stream.active,
        recording: rec.active,
        replay_buffer,
        encoder: None,
        scene,
        vertical,
        multi: names("aitum_multi_output"),
        vertical_streams: names("vertical_canvas_stream"),
    })
}

/// GetProfileParameter: modo simple y, si está vacío, modo avanzado.
async fn read_encoder(client: &Client) -> Option<String> {
    for (cat, name) in [("SimpleOutput", "StreamEncoder"), ("AdvOut", "Encoder")] {
        if let Ok(p) = client.profiles().parameter(cat, name).await {
            if let Some(v) = p.value.filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ObsStats;

    fn stats(out_skip: u64, out_tot: u64, drop: Option<u64>, tot: Option<u64>) -> ObsStats {
        ObsStats {
            output_skipped_frames: out_skip,
            output_total_frames: out_tot,
            render_skipped_frames: 0,
            render_total_frames: 0,
            stream_dropped_frames: drop,
            stream_total_frames: tot,
            active_fps: 60.0,
            output_fps: 60.0,
            render_ms: None,
            streaming: true,
            recording: false,
            replay_buffer: None,
            encoder: None,
            scene: None,
            vertical: None,
            multi: vec![],
            vertical_streams: vec![],
        }
    }

    #[test]
    fn dropped_normal() {
        let p = stats(0, 0, Some(0), Some(1000));
        let c = stats(0, 0, Some(15), Some(2000));
        assert_eq!(dropped_pct(&p, &c), Some(1.5));
    }

    #[test]
    fn dropped_counter_reset() {
        let p = stats(0, 0, Some(500), Some(9000));
        let c = stats(0, 0, Some(2), Some(100));
        assert_eq!(dropped_pct(&p, &c), None);
    }

    #[test]
    fn dropped_no_progress() {
        let p = stats(0, 0, Some(5), Some(1000));
        let c = stats(0, 0, Some(5), Some(1000));
        assert_eq!(dropped_pct(&p, &c), None);
        let n = stats(0, 0, None, None);
        assert_eq!(dropped_pct(&p, &n), None);
    }

    #[test]
    fn skipped_normal() {
        let p = stats(10, 1000, None, None);
        let c = stats(20, 2000, None, None);
        assert_eq!(skipped_pct(&p, &c), Some(1.0));
        let r = stats(0, 50, None, None);
        assert_eq!(skipped_pct(&p, &r), None);
    }

    #[test]
    fn render_lag_normal_and_reset() {
        let mut p = stats(0, 0, None, None);
        p.render_skipped_frames = 10;
        p.render_total_frames = 1000;
        let mut c = p.clone();
        c.render_skipped_frames = 30;
        c.render_total_frames = 2000;
        assert_eq!(render_lag_pct(&p, &c), Some(2.0));
        assert_eq!(render_lag_pct(&c, &p), None);
    }

    #[test]
    fn silent_server_times_out_as_not_running() {
        // Acepta la conexión TCP pero nunca contesta al handshake.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let _keep = std::thread::spawn(move || {
            let conns: Vec<_> = listener.incoming().take(1).collect();
            std::thread::sleep(Duration::from_secs(5));
            drop(conns);
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let started = Instant::now();
        let r = rt.block_on(connect("127.0.0.1", port, None, Duration::from_millis(300)));
        assert_eq!(r.err(), Some(ObsState::NotRunning));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn vendor_allowlist_exact() {
        assert_eq!(
            ALLOWED_VENDOR_REQUESTS,
            &["status", "version", "current_scene", "get_scenes"]
        );
        for r in ["start_streaming", "update_stream_key", "toggle_recording"] {
            assert!(!vendor_request_allowed(VERTICAL_VENDOR, r));
        }
        assert!(vendor_request_allowed(VERTICAL_VENDOR, "status"));
        assert!(!vendor_request_allowed("otro-vendor", "status"));
    }

    #[test]
    fn obs_source_only_calls_vendor_through_gate() {
        let src = include_str!("obs.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap();
        assert_eq!(prod.matches("call_vendor_request(").count(), 1);
    }

    #[test]
    fn parse_vertical_status_ok() {
        let v = serde_json::json!({"streaming": true, "recording": false, "backtrack": false, "virtual_camera": true, "success": true});
        assert_eq!(
            parse_vertical_status(&v),
            Some(VerticalStatus { streaming: true, recording: false, backtrack: false, virtual_camera: true })
        );
    }

    #[test]
    fn parse_vertical_status_unsuccessful_is_none() {
        let v = serde_json::json!({"success": false});
        assert_eq!(parse_vertical_status(&v), None);
        let v = serde_json::json!({"streaming": true, "recording": false, "backtrack": false, "virtual_camera": false});
        assert_eq!(parse_vertical_status(&v), None);
    }

    #[test]
    fn parse_vertical_status_missing_fields_is_none() {
        let v = serde_json::json!({"streaming": true, "success": true});
        assert_eq!(parse_vertical_status(&v), None);
    }

    #[test]
    fn with_limit_gives_none_when_future_stalls() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async {
            let r = with_limit(Duration::from_millis(50), std::future::pending::<u8>()).await;
            assert_eq!(r, None);
            let ok = with_limit(Duration::from_millis(500), async { 7u8 }).await;
            assert_eq!(ok, Some(7));
        });
    }

    #[test]
    fn only_read_requests() {
        assert_eq!(ALLOWED_REQUESTS.len(), 9);
        assert!(ALLOWED_REQUESTS.iter().all(|r| r.starts_with("Get")));
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Manual, solo lee: qué está en marcha y con qué codificador.
    /// `cargo test live_groups -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_groups() {
        let cfg = crate::store::Store::new(crate::store::Store::default_root()).load_obs_settings();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        match rt.block_on(async { poll_once(&connect_saved(&cfg.host, cfg.port).await?).await.ok() }) {
            Some(s) => println!("en marcha: {:?} multi={:?} vertical={:?}", s.outputs(), s.multi, s.vertical_streams),
            None => println!("en marcha: OBS no responde"),
        }
        let root = crate::obscfg::obs_root().unwrap();
        for g in crate::obscfg::report(&root, None).unwrap().groups {
            println!("grupo {} {} {:?}: {:?}", g.target, g.encoder, g.preset, g.outputs.iter().map(|o| (o.id, &o.name, o.enabled)).collect::<Vec<_>>());
        }
    }

    /// Manual: `cargo test live_obs -- --ignored --nocapture`.
    /// Con OBS cerrado: estado NotRunning y `read()` vuelve en < 100 ms.
    #[test]
    #[ignore]
    fn live_obs() {
        let mut src = ObsSource::new("127.0.0.1", 4455);
        std::thread::sleep(Duration::from_secs(3));
        let t = Instant::now();
        let r = src.read();
        let elapsed = t.elapsed();
        println!("estado = {:?}, read = {:?}, tardó {:?}", src.state(), r, elapsed);
        assert!(elapsed < Duration::from_millis(100));
    }
}
