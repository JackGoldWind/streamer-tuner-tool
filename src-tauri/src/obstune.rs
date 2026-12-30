//! Busca el ajuste con más calidad que va fluido: cambia preset y resolución del directo principal,
//! mide con el búfer de repetición y se queda con el mejor. No reinicia OBS: al arrancar el búfer,
//! OBS vuelve a leer `streamEncoder.json`, y la resolución se cambia por WebSocket. Reglas:
//! - nunca con un directo o una grabación en marcha;
//! - antes del primer cambio se anota lo original en `obs-tune.json` y al acabar, parar o fallar se
//!   devuelve; si la app se cierra a mitad, se devuelve al abrirla.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use obws::requests::config::SetVideoSettings;
use obws::requests::general::CallVendorRequest;
use obws::responses::StatusCode;
use obws::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::changes::write_atomic;
use crate::model::Snapshot;
use crate::obsapply::{bytes, ini_put, ObsFiles};
use crate::obscfg::{family, ini_get, obs_running, plain_name, preset_key, profile_path, read_active, Family, NVENC_PRESETS};
use crate::obsmeasure::{busy, check_idle, limit, runtime};
use crate::rules::Mode;
use crate::session::summarize;
use crate::sources::obs::{connect_saved, VERTICAL_VENDOR};
use crate::store::ObsSettings;

/// Lo que tarda OBS en estabilizarse tras arrancar el búfer.
const SETTLE: Duration = Duration::from_secs(8);
const TAKE: Duration = Duration::from_secs(40);
const NO_DATA_LIMIT: Duration = Duration::from_secs(8);
const MAX_RUNGS: usize = 20;

/// Porcentaje de frames a partir del cual se nota.
const MAX_LOST: f32 = 1.0;
const MAX_ENCODER: f32 = 90.0;
/// El juego no puede perder más de un 5 % de FPS ni reproyectar 5 puntos más que al empezar.
const MIN_FPS_KEPT: f32 = 0.95;
const MAX_REPROJECTION_RISE: f32 = 5.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rung {
    pub height: u32,
    pub preset: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Measured {
    pub lag: Option<f32>,
    pub skipped: Option<f32>,
    pub encoder: Option<f32>,
    pub game_fps: Option<f32>,
    pub reprojection: Option<f32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Row {
    #[serde(flatten)]
    pub rung: Rung,
    #[serde(flatten)]
    pub measured: Measured,
    /// `None`: va fluido. Si no, clave de `tune.r_<reason>`.
    pub reason: Option<&'static str>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Progress {
    /// `running`, `restoring`, `done` o el motivo por el que paró.
    pub state: &'static str,
    pub current: Option<Rung>,
    pub rows: Vec<Row>,
    pub best: Option<Rung>,
    /// `false`: los ajustes originales aún no se han podido devolver.
    pub restored: bool,
}

/// Qué falla con este ajuste. `base`: medida del ajuste con el que se empezó.
fn judge(m: &Measured, base: Option<&Measured>) -> Result<Option<&'static str>, &'static str> {
    // Sin datos de OBS no se puede decir que vaya bien.
    let (Some(lag), Some(skipped)) = (m.lag, m.skipped) else { return Err("no_obs_samples") };
    if skipped > MAX_LOST {
        return Ok(Some("skipped"));
    }
    if lag > MAX_LOST {
        return Ok(Some("lag"));
    }
    if m.encoder.is_some_and(|e| e > MAX_ENCODER) {
        return Ok(Some("encoder"));
    }
    if let Some(b) = base {
        match (b.game_fps, m.game_fps) {
            (Some(_), None) => return Err("game_not_running"),
            (Some(b), Some(now)) if now < b * MIN_FPS_KEPT => return Ok(Some("game")),
            _ => {}
        }
        if let (Some(b), Some(now)) = (b.reprojection, m.reprojection) {
            if now > b + MAX_REPROJECTION_RISE {
                return Ok(Some("reprojection"));
            }
        }
    }
    Ok(None)
}

trait Port {
    /// Pone el ajuste y lo mide. `resize_blocked`: OBS no deja cambiar la resolución ahora.
    async fn test(&mut self, r: &Rung) -> Result<Measured, &'static str>;
}

/// `rungs`: de menos a más calidad. Sube desde el actual hasta el primer fallo o, si el actual ya
/// falla, baja hasta el primero que vaya bien.
async fn climb<P: Port>(
    port: &mut P,
    rungs: &[Rung],
    start: usize,
    mut tell: impl FnMut(Option<&Rung>, Option<Row>),
) -> Result<Option<Rung>, &'static str> {
    let mut base: Option<Measured> = None;
    let mut best = None;
    let mut up = true;
    let mut i = start;
    loop {
        let rung = &rungs[i];
        tell(Some(rung), None);
        let (measured, reason) = match port.test(rung).await {
            Ok(m) => {
                // Con un comienzo malo, el juego ya iba mal: solo cuenta lo que pierde OBS.
                let reason = judge(&m, base.as_ref().filter(|_| up))?;
                (m, reason)
            }
            Err("resize_blocked") => (Measured::default(), Some("resize_blocked")),
            Err(e) => return Err(e),
        };
        tell(None, Some(Row { rung: rung.clone(), measured: measured.clone(), reason }));
        if i == start {
            up = reason.is_none();
            base = Some(measured);
        }
        match reason {
            None => {
                best = Some(rung.clone());
                if !up {
                    return Ok(best);
                }
            }
            Some("resize_blocked") => {}
            Some(_) if up => return Ok(best),
            Some(_) => {}
        }
        match if up { i.checked_add(1).filter(|n| *n < rungs.len()) } else { i.checked_sub(1) } {
            Some(n) => i = n,
            None => return Ok(best),
        }
    }
}

// --- lo original, anotado hasta que se devuelve ---

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Original {
    profile: String,
    profile_dir: String,
    /// `streamEncoder.json` tal cual.
    stream: String,
    output: (u32, u32),
}

pub fn pending_path() -> PathBuf {
    crate::store::Store::default_root().join("obs-tune.json")
}

/// ¿Hay ajustes de prueba puestos en OBS? Mientras tanto no se guarda ni se cambia nada más.
pub fn pending() -> bool {
    pending_path().exists()
}

fn read_original(path: &Path) -> Option<Original> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok().filter(|o: &Original| plain_name(&o.profile_dir))
}

fn stream_path(root: &Path, profile_dir: &str) -> PathBuf {
    profile_path(root, profile_dir).join("streamEncoder.json")
}

/// Devuelve lo original en los archivos. Solo vale si OBS no tiene ese perfil cargado.
fn restore_files(root: &Path, o: &Original) -> Result<(), &'static str> {
    let path = profile_path(root, &o.profile_dir).join("basic.ini");
    let mut ini = std::fs::read_to_string(&path).map_err(|_| "io")?;
    for (key, v) in [("OutputCX", o.output.0), ("OutputCY", o.output.1)] {
        ini = ini_put(&ini, "Video", key, &v.to_string()).ok_or("io")?;
    }
    write_atomic(&path, ini.as_bytes()).map_err(|_| "io")?;
    write_atomic(&stream_path(root, &o.profile_dir), o.stream.as_bytes()).map_err(|_| "io")
}

/// Devuelve lo original con OBS abierto. `replay`: si el búfer debe quedar encendido (`None`: como esté).
async fn restore_live(c: &Client, root: &Path, path: &Path, replay: Option<bool>) -> Result<(), &'static str> {
    if !path.exists() {
        return Ok(());
    }
    let o = read_original(path).ok_or("io")?;
    if limit(c.profiles().current()).await? == o.profile {
        check_idle(c).await?;
        let on = match replay {
            Some(on) => on,
            None => limit(c.replay_buffer().status()).await.unwrap_or(false),
        };
        write_atomic(&stream_path(root, &o.profile_dir), o.stream.as_bytes()).map_err(|_| "io")?;
        replay_off(c).await?;
        resize_all(c, o.output).await?;
        std::fs::remove_file(path).map_err(|_| "io")?;
        if on {
            replay_on(c).await?;
        }
        return Ok(());
    }
    restore_files(root, &o)?;
    std::fs::remove_file(path).map_err(|_| "io")
}

// --- OBS ---

async fn replay_off(c: &Client) -> Result<(), &'static str> {
    // Si el búfer está desactivado en OBS, el estado da error: no hay nada que parar.
    if !limit(c.replay_buffer().status()).await.unwrap_or(false) {
        return Ok(());
    }
    limit(c.replay_buffer().stop()).await?;
    for _ in 0..25 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if !limit(c.replay_buffer().status()).await? {
            return Ok(());
        }
    }
    Err("replay_failed")
}

async fn replay_on(c: &Client) -> Result<(), &'static str> {
    limit(c.replay_buffer().start()).await.map_err(|_| "replay_failed")?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    if limit(c.replay_buffer().status()).await? { Ok(()) } else { Err("replay_failed") }
}

async fn resize(c: &Client, (w, h): (u32, u32)) -> Result<(), &'static str> {
    let now = limit(c.config().video_settings()).await?;
    if (now.output_width, now.output_height) == (w, h) {
        return Ok(());
    }
    for _ in 0..4 {
        let set = SetVideoSettings { output_width: Some(w), output_height: Some(h), ..Default::default() };
        match tokio::time::timeout(Duration::from_secs(8), c.config().set_video_settings(set)).await {
            Ok(Ok(())) => return Ok(()),
            // Otra salida sigue activa (por ejemplo, el búfer del vertical) o esta aún se está cerrando.
            Ok(Err(obws::error::Error::Api { code: StatusCode::OutputRunning, .. })) => {
                tokio::time::sleep(Duration::from_millis(500)).await
            }
            _ => return Err("obs_lost"),
        }
    }
    Err("resize_blocked")
}

/// Enciende o apaga el búfer de Aitum Vertical y comprueba que hizo caso.
async fn backtrack(c: &Client, on: bool) -> Result<(), &'static str> {
    if vertical_backtrack(c).await.ok_or("no_vertical")? == on {
        return Ok(());
    }
    vendor(c, if on { "start_backtrack" } else { "stop_backtrack" }).await.ok_or("obs_lost")?;
    for _ in 0..15 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if vertical_backtrack(c).await == Some(on) {
            return Ok(());
        }
    }
    Err("vertical_failed")
}

/// `None`: el plugin no está o no responde.
async fn vertical_backtrack(c: &Client) -> Option<bool> {
    vendor(c, "status").await?.get("backtrack")?.as_bool()
}

async fn vendor(c: &Client, request: &str) -> Option<Value> {
    let data = json!({});
    let r: obws::responses::general::VendorResponse<Value> = limit(c.general().call_vendor_request(CallVendorRequest {
        vendor_name: VERTICAL_VENDOR,
        request_type: request,
        request_data: &data,
    }))
    .await
    .ok()?;
    Some(r.response_data)
}

/// Como `resize`, pero si el búfer del vertical lo impide, lo apaga un momento y lo vuelve a encender.
async fn resize_all(c: &Client, size: (u32, u32)) -> Result<(), &'static str> {
    match resize(c, size).await {
        Err("resize_blocked") if vertical_backtrack(c).await == Some(true) => {}
        r => return r,
    }
    backtrack(c, false).await?;
    let r = resize(c, size).await;
    backtrack(c, true).await?;
    r
}

/// Ancho par con la proporción del lienzo.
fn width(base: (u32, u32), height: u32) -> u32 {
    (base.0 as f64 * height as f64 / base.1 as f64 / 2.0).round() as u32 * 2
}

fn with_preset(stream: &str, encoder: &str, preset: &str) -> Result<Vec<u8>, &'static str> {
    let mut v: Value = serde_json::from_str(stream.trim_start_matches('\u{feff}')).map_err(|_| "io")?;
    v.as_object_mut().ok_or("io")?.insert(preset_key(encoder).into(), json!(preset));
    bytes(&v)
}

struct Obs<'a> {
    client: &'a Client,
    root: &'a Path,
    original: Original,
    encoder: String,
    base: (u32, u32),
    /// El directo se reescala aparte: cambiar la salida no cambiaría nada.
    rescaled: bool,
}

impl<'a> Obs<'a> {
    /// Comprueba que el perfil sirve: modo avanzado, NVENC y el búfer con el códec del directo.
    async fn open(client: &'a Client, root: &'a Path) -> Result<Self, &'static str> {
        check_idle(client).await?;
        let active = read_active(root).ok_or("not_found")?;
        if limit(client.profiles().current()).await? != active.profile {
            return Err("not_found");
        }
        let ini = std::fs::read_to_string(profile_path(root, &active.profile_dir).join("basic.ini")).map_err(|_| "not_found")?;
        let adv = |k| ini_get(&ini, "AdvOut", k);
        let encoder = adv("Encoder").unwrap_or_default().to_string();
        if ini_get(&ini, "Output", "Mode") != Some("Advanced") || family(&encoder) != Family::Nvenc {
            return Err("tune_profile");
        }
        if adv("RecRB") != Some("true") || adv("RecEncoder").is_some_and(|e| e != "none") {
            return Err("replay_setup");
        }
        let v = limit(client.config().video_settings()).await?;
        let stream = std::fs::read_to_string(stream_path(root, &active.profile_dir)).map_err(|_| "not_found")?;
        Ok(Self {
            client,
            root,
            encoder,
            base: (v.base_width, v.base_height),
            rescaled: adv("RescaleFilter").is_some_and(|f| f != "0") || adv("Rescale") == Some("true"),
            original: Original {
                profile: active.profile,
                profile_dir: active.profile_dir,
                stream,
                output: (v.output_width, v.output_height),
            },
        })
    }

    fn valid(&self, r: &Rung) -> bool {
        NVENC_PRESETS.contains(&r.preset.as_str())
            && r.height % 2 == 0
            && (r.height == self.original.output.1 || (480..=self.base.1).contains(&r.height))
    }

    fn note(&self, path: &Path) -> Result<(), &'static str> {
        let data = serde_json::to_vec(&self.original).map_err(|_| "io")?;
        write_atomic(path, &data).map_err(|_| "io")
    }

    async fn switch(&self, r: &Rung) -> Result<(), &'static str> {
        check_idle(self.client).await?;
        replay_off(self.client).await?;
        let size = if r.height == self.original.output.1 { self.original.output } else { (width(self.base, r.height), r.height) };
        if self.rescaled && size != self.original.output {
            return Err("resize_blocked");
        }
        resize_all(self.client, size).await?;
        let data = with_preset(&self.original.stream, &self.encoder, &r.preset)?;
        write_atomic(&stream_path(self.root, &self.original.profile_dir), &data).map_err(|_| "io")
    }
}

struct Live<'a> {
    obs: &'a Obs<'a>,
    rx: &'a Receiver<Snapshot>,
    cancel: &'a AtomicBool,
}

impl Live<'_> {
    async fn collect(&self, time: Duration) -> Result<Vec<Snapshot>, &'static str> {
        while self.rx.try_recv().is_ok() {}
        let (start, mut last) = (Instant::now(), Instant::now());
        let mut out = Vec::new();
        while start.elapsed() < time {
            if self.cancel.load(Ordering::Relaxed) {
                return Err("stopped");
            }
            if last.elapsed() > NO_DATA_LIMIT {
                return Err("obs_lost");
            }
            let Ok(s) = self.rx.try_recv() else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            if let Some(o) = &s.obs {
                if busy(o) {
                    return Err("obs_busy");
                }
                last = Instant::now();
            }
            out.push(s);
        }
        Ok(out)
    }
}

impl Port for Live<'_> {
    async fn test(&mut self, r: &Rung) -> Result<Measured, &'static str> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err("stopped");
        }
        self.obs.switch(r).await?;
        replay_on(self.obs.client).await?;
        self.collect(SETTLE).await?;
        let snaps = self.collect(TAKE).await?;
        // Si el búfer se paró a mitad, no se ha medido la carga.
        if snaps.iter().filter_map(|s| s.obs.as_ref()).any(|o| o.replay_buffer == Some(false)) {
            return Err("replay_failed");
        }
        let s = summarize(Mode::VrStream, &snaps);
        Ok(Measured {
            lag: s.obs_render_lag_pct,
            skipped: s.obs_skipped_pct,
            encoder: s.encoder_pct.map(|e| e.p95),
            game_fps: s.game_fps.map(|f| f.avg),
            reprojection: s.headset.map(|h| h.reprojected_pct),
        })
    }
}

/// Bloquea hasta terminar; `emit` recibe cada avance. `start`: el ajuste que hay ahora en OBS.
pub fn search(
    cfg: &ObsSettings,
    (rungs, start): (&[Rung], usize),
    rx: &Receiver<Snapshot>,
    cancel: &AtomicBool,
    path: &Path,
    emit: impl Fn(&Progress),
) {
    let p = std::cell::RefCell::new(Progress { state: "running", restored: true, ..Default::default() });
    let result = runtime().and_then(|rt| {
        rt.block_on(async {
            let root = crate::obscfg::obs_root().ok_or("not_found")?;
            let client = connect_saved(&cfg.host, cfg.port).await.ok_or("obs_lost")?;
            restore_live(&client, &root, path, None).await?;
            let obs = Obs::open(&client, &root).await?;
            let now = rungs.get(start).ok_or("invalid_value")?;
            let same = with_preset(&obs.original.stream, &obs.encoder, &now.preset)
                .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|_| "io"))?
                == serde_json::from_str::<Value>(obs.original.stream.trim_start_matches('\u{feff}')).map_err(|_| "io")?;
            if rungs.len() > MAX_RUNGS || !rungs.iter().all(|r| obs.valid(r)) || !same || now.height != obs.original.output.1 {
                return Err("invalid_value");
            }
            let replay = limit(client.replay_buffer().status()).await.map_err(|_| "replay_setup")?;
            obs.note(path)?;
            let found = climb(&mut Live { obs: &obs, rx, cancel }, rungs, start, |current, row| {
                let mut p = p.borrow_mut();
                p.current = current.cloned();
                p.rows.extend(row);
                emit(&p);
            })
            .await;
            p.borrow_mut().state = "restoring";
            emit(&p.borrow());
            for _ in 0..3 {
                if restore_live(&client, &root, path, Some(replay)).await.is_ok() || !path.exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            found
        })
    });
    let mut p = p.into_inner();
    p.current = None;
    p.restored = !path.exists();
    match result {
        Ok(best) => {
            p.state = "done";
            p.best = best;
        }
        Err(e) => p.state = e,
    }
    emit(&p);
}

/// Deja puesto un ajuste con OBS abierto, con copia previa. Si algo falla, vuelve a lo que había.
pub fn apply(cfg: &ObsSettings, r: &Rung, path: &Path) -> Result<(), &'static str> {
    let files = ObsFiles::real().ok_or("not_found")?;
    runtime()?.block_on(async {
        let client = connect_saved(&cfg.host, cfg.port).await.ok_or("obs_lost")?;
        restore_live(&client, &files.obs, path, None).await?;
        let obs = Obs::open(&client, &files.obs).await?;
        if !obs.valid(r) {
            return Err("invalid_value");
        }
        let replay = limit(client.replay_buffer().status()).await.unwrap_or(false);
        files.backup("")?;
        obs.note(path)?;
        if let Err(e) = obs.switch(r).await {
            let _ = restore_live(&client, &files.obs, path, Some(replay)).await;
            return Err(e);
        }
        std::fs::remove_file(path).map_err(|_| "io")?;
        if replay { replay_on(&client).await } else { Ok(()) }
    })
}

/// Enciende o apaga el búfer de repetición de OBS o el de Aitum Vertical, a petición del usuario al empezar o acabar una prueba.
pub fn replay(cfg: &ObsSettings, vertical: bool, on: bool) -> Result<(), &'static str> {
    runtime()?.block_on(async {
        let c = connect_saved(&cfg.host, cfg.port).await.ok_or("obs_lost")?;
        if vertical {
            return backtrack(&c, on).await;
        }
        // Con el búfer desactivado en los ajustes de OBS, ni siquiera el estado responde.
        match limit(c.replay_buffer().status()).await {
            Err(_) if on => Err("replay_setup"),
            Ok(false) if on => replay_on(&c).await,
            Ok(true) if !on => replay_off(&c).await,
            _ => Ok(()),
        }
    })
}

/// Si quedaron ajustes de prueba puestos, los quita en cuanto se pueda: por OBS si está abierto o en
/// los archivos si está cerrado.
pub fn recover_later(load: impl Fn() -> ObsSettings + Send + 'static, working: impl Fn() -> bool + Send + 'static) {
    let path = pending_path();
    if !path.exists() {
        return;
    }
    std::thread::spawn(move || {
        let (Ok(rt), Some(root)) = (runtime(), crate::obscfg::obs_root()) else { return };
        // Si empieza otra búsqueda, ella misma lo devuelve antes de medir.
        while path.exists() && !working() {
            if obs_running() {
                let cfg = load();
                let _ = rt.block_on(async {
                    let c = connect_saved(&cfg.host, cfg.port).await.ok_or("obs_lost")?;
                    restore_live(&c, &root, &path, None).await
                });
            } else if let Some(o) = read_original(&path) {
                if restore_files(&root, &o).is_ok() {
                    let _ = std::fs::remove_file(&path);
                }
            }
            if path.exists() {
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: Measured = Measured { lag: Some(0.0), skipped: Some(0.0), encoder: Some(50.0), game_fps: Some(72.0), reprojection: None };

    /// Va bien hasta `limit`; por encima salta frames.
    struct Fake {
        limit: usize,
        blocked: Vec<usize>,
        stop_at: usize,
        tested: Vec<usize>,
    }

    impl Port for Fake {
        async fn test(&mut self, r: &Rung) -> Result<Measured, &'static str> {
            let i = r.height as usize;
            self.tested.push(i);
            if self.tested.len() == self.stop_at {
                return Err("stopped");
            }
            if self.blocked.contains(&i) {
                return Err("resize_blocked");
            }
            Ok(Measured { skipped: Some(if i < self.limit { 0.0 } else { 5.0 }), ..OK })
        }
    }

    fn go(limit: usize, start: usize, blocked: &[usize], stop_at: usize) -> (Result<Option<usize>, &'static str>, Vec<usize>) {
        let rungs: Vec<Rung> = (0..5).map(|i| Rung { height: i, preset: "p4".into() }).collect();
        let mut f = Fake { limit, blocked: blocked.to_vec(), stop_at, tested: vec![] };
        let mut rows = 0;
        let r = runtime().unwrap().block_on(climb(&mut f, &rungs, start, |_, r| rows += r.is_some() as usize));
        assert_eq!(rows, f.tested.len() - r.is_err() as usize);
        (r.map(|b| b.map(|b| b.height as usize)), f.tested)
    }

    #[test]
    fn climbs_up_or_down_from_the_current_settings() {
        assert_eq!(go(4, 2, &[], 0), (Ok(Some(3)), vec![2, 3, 4]));
        assert_eq!(go(9, 3, &[], 0), (Ok(Some(4)), vec![3, 4]));
        assert_eq!(go(2, 3, &[], 0), (Ok(Some(1)), vec![3, 2, 1]));
        assert_eq!(go(0, 2, &[], 0), (Ok(None), vec![2, 1, 0]));
        assert_eq!(go(9, 1, &[3], 0), (Ok(Some(4)), vec![1, 2, 3, 4]));
        assert_eq!(go(9, 1, &[], 2), (Err("stopped"), vec![1, 2]));
    }

    #[test]
    fn judges_what_people_would_notice() {
        let j = |m: Measured| judge(&m, Some(&OK));
        assert_eq!(j(OK), Ok(None));
        assert_eq!(j(Measured { lag: Some(1.5), ..OK }), Ok(Some("lag")));
        assert_eq!(j(Measured { encoder: Some(95.0), ..OK }), Ok(Some("encoder")));
        assert_eq!(j(Measured { game_fps: Some(60.0), ..OK }), Ok(Some("game")));
        assert_eq!(j(Measured { game_fps: None, ..OK }), Err("game_not_running"));
        assert_eq!(j(Measured { skipped: None, ..OK }), Err("no_obs_samples"));
        assert_eq!(judge(&Measured { game_fps: Some(60.0), ..OK }, None), Ok(None));
    }

    #[test]
    fn files_go_back_to_the_original() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("basic/profiles/P");
        std::fs::create_dir_all(&dir).unwrap();
        let ini = "[Video]\r\nOutputCX=1920\r\nOutputCY=1080\r\nFPSCommon=60\r\n";
        let stream = r#"{"preset":"p4","bitrate":8000}"#;
        std::fs::write(dir.join("basic.ini"), ini.replace("1920", "1280").replace("1080", "720")).unwrap();
        std::fs::write(dir.join("streamEncoder.json"), with_preset(stream, "obs_nvenc_h264_tex", "p6").unwrap()).unwrap();
        let now: Value = serde_json::from_slice(&std::fs::read(dir.join("streamEncoder.json")).unwrap()).unwrap();
        assert_eq!((&now["preset"], &now["bitrate"]), (&json!("p6"), &json!(8000)));
        let o = Original { profile: "P".into(), profile_dir: "P".into(), stream: stream.into(), output: (1920, 1080) };
        restore_files(t.path(), &o).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("basic.ini")).unwrap(), ini);
        assert_eq!(std::fs::read_to_string(dir.join("streamEncoder.json")).unwrap(), stream);
        assert_eq!((width((1920, 1080), 936), width((1920, 1080), 720)), (1664, 1280));
        // Una nota manipulada no saca la escritura de la carpeta de OBS.
        let note = t.path().join("n.json");
        std::fs::write(&note, serde_json::to_vec(&Original { profile_dir: "..".into(), ..o }).unwrap()).unwrap();
        assert!(read_original(&note).is_none());
    }
}
