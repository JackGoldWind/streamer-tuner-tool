//! Mide cuánto cuesta cada fuente de la escena: la oculta unos segundos, compara y la vuelve a
//! mostrar. Es lo único de la app que cambia algo en OBS abierto, y solo si el usuario lo pide.
//! Reglas:
//! - nunca con un directo o una grabación en marcha (ni si empiezan a mitad de la prueba);
//! - antes de ocultar se anota la fuente en `obs-hidden.json`; si la app se cierra o se corta la
//!   conexión a mitad, se vuelve a mostrar al recuperar OBS.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use obws::requests::scene_items::SetEnabled;
use obws::requests::scenes::SceneId;
use obws::responses::scene_items::{SceneItem, SourceType};
use obws::Client;
use serde::{Deserialize, Serialize};

use crate::model::{ObsStats, Role, Snapshot};
use crate::obscfg::source_kind;
use crate::sources::obs::connect_saved;
use crate::store::ObsSettings;

/// Muestras que se descartan tras cada cambio: OBS da medias de un segundo y la lectura llega con retraso.
const SETTLE: usize = 3;
const TAKE: usize = 3;
/// Más fuentes alargarían demasiado la prueba; van primero las que suelen pesar.
const MAX_ITEMS: usize = 30;
const CALL_LIMIT: Duration = Duration::from_secs(3);
const NO_DATA_LIMIT: Duration = Duration::from_secs(8);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub scene: String,
    pub item_id: i64,
    pub name: String,
    /// Clave de `obskind.<kind>`.
    pub kind: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    ms: f32,
    gpu: Option<f32>,
    cpu: Option<f32>,
}

/// Lo que baja OBS al ocultar la fuente. `*_noise`: cuánto varió la medida sin cambiar nada.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Row {
    #[serde(flatten)]
    pub item: Item,
    pub ms: f32,
    pub ms_noise: f32,
    pub gpu: Option<f32>,
    pub gpu_noise: Option<f32>,
    pub cpu: Option<f32>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Progress {
    /// `running`, `done` o el motivo por el que paró.
    pub state: &'static str,
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub rows: Vec<Row>,
}

fn row(item: Item, before: Sample, hidden: Sample, after: Sample) -> Row {
    let cost = |b: f32, h: f32, a: f32| (b + a) / 2.0 - h;
    let opt = |f: fn(Sample) -> Option<f32>| Some((f(before)?, f(hidden)?, f(after)?));
    let gpu = opt(|s| s.gpu);
    Row {
        item,
        ms: cost(before.ms, hidden.ms, after.ms),
        ms_noise: (before.ms - after.ms).abs(),
        gpu: gpu.map(|(b, h, a)| cost(b, h, a)),
        gpu_noise: gpu.map(|(b, _, a)| (b - a).abs()),
        cpu: opt(|s| s.cpu).map(|(b, h, a)| cost(b, h, a)),
    }
}

/// ¿Hay algo en marcha que el público o una grabación verían cambiar?
pub(crate) fn busy(o: &ObsStats) -> bool {
    o.streaming || o.recording || o.vertical.as_ref().is_some_and(|v| v.streaming || v.recording)
}

/// Salida de OBS que emite o graba (Aitum Multistream incluido). El búfer de repetición no cuenta.
fn live_output(kind: &str) -> bool {
    ["rtmp", "whip", "srt", "rist", "hls", "flv", "muxer", "ffmpeg_output"].iter().any(|k| kind.contains(k))
}

pub(crate) async fn limit<T>(f: impl std::future::Future<Output = obws::error::Result<T>>) -> Result<T, &'static str> {
    tokio::time::timeout(CALL_LIMIT, f).await.ok().and_then(Result::ok).ok_or("obs_lost")
}

pub(crate) async fn check_idle(c: &Client) -> Result<(), &'static str> {
    let outputs = limit(c.outputs().list()).await?;
    if outputs.iter().any(|o| o.active && live_output(&o.kind)) {
        return Err("obs_busy");
    }
    Ok(())
}

async fn set_visible(c: &Client, scene: &str, item_id: i64, enabled: bool) -> obws::error::Result<()> {
    c.scene_items().set_enabled(SetEnabled { scene: SceneId::Name(scene), item_id, enabled }).await
}

fn kind_of(i: &SceneItem) -> &'static str {
    if i.source_type == SourceType::Scene {
        return if i.is_group == Some(true) { "group" } else { "scene" };
    }
    i.input_kind.as_deref().map_or("other", kind_of_id)
}

/// Clave de `obskind.<kind>` según el tipo de fuente de OBS.
pub(crate) fn kind_of_id(k: &str) -> &'static str {
    source_kind(k).unwrap_or(match k {
        _ if k.starts_with("text_") => "text",
        _ if k.starts_with("image_") || k == "slideshow" => "image",
        _ if k.contains("wasapi") => "audio",
        _ => "other",
    })
}

/// Fuentes visibles de la escena, también las de dentro de otras escenas y grupos.
async fn visible_items(c: &Client, scene: &str) -> Result<Vec<Item>, &'static str> {
    let mut out: Vec<Item> = Vec::new();
    let mut seen = HashSet::from([scene.to_string()]);
    let mut todo = vec![(scene.to_string(), false)];
    while let Some((scene, group)) = todo.pop() {
        let id = SceneId::Name(&scene);
        let list = if group {
            limit(c.scene_items().list_group(id)).await?
        } else {
            limit(c.scene_items().list(id)).await?
        };
        for i in list {
            let kind = kind_of(&i);
            if kind == "audio" || !limit(c.scene_items().enabled(SceneId::Name(&scene), i.id)).await? {
                continue;
            }
            if matches!(kind, "scene" | "group") && seen.insert(i.source_name.clone()) {
                todo.push((i.source_name.clone(), kind == "group"));
            }
            out.push(Item { scene: scene.clone(), item_id: i.id, name: i.source_name, kind: kind.into() });
        }
    }
    // Orden estable: primero lo que suele pesar, por si se para antes de acabar.
    out.sort_by_key(|i| match i.kind.as_str() {
        "browser" | "media" | "game" | "window" | "monitor" | "camera" => 0,
        "other" | "scene" | "group" => 1,
        _ => 2,
    });
    out.truncate(MAX_ITEMS);
    Ok(out)
}

// --- fuente oculta pendiente de volver a mostrar ---

pub fn pending_path() -> PathBuf {
    crate::store::Store::default_root().join("obs-hidden.json")
}

fn read_pending(path: &Path) -> Option<Item> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Vuelve a mostrar la fuente anotada. `Ok` si ya no queda nada pendiente.
async fn recover(c: &Client, path: &Path) -> Result<(), &'static str> {
    let Some(i) = read_pending(path) else { return Ok(()) };
    match tokio::time::timeout(CALL_LIMIT, set_visible(c, &i.scene, i.item_id, true)).await {
        // Si esa escena o fuente ya no existe, no hay nada que recuperar.
        Ok(Ok(()))
        | Ok(Err(obws::error::Error::Api { code: obws::responses::StatusCode::ResourceNotFound, .. })) => {
            std::fs::remove_file(path).map_err(|_| "io")
        }
        _ => Err("obs_lost"),
    }
}

// --- prueba ---

trait Port {
    async fn set(&mut self, item: &Item, visible: bool) -> Result<(), &'static str>;
    /// Espera a que la medida se asiente y devuelve la media.
    async fn window(&mut self) -> Result<Sample, &'static str>;
}

/// Pase lo que pase con la medida, la fuente se vuelve a mostrar antes de salir.
async fn run<P: Port>(
    port: &mut P,
    items: &[Item],
    mut tell: impl FnMut(usize, Option<Row>),
) -> Result<(), &'static str> {
    let mut before = port.window().await?;
    for (n, item) in items.iter().enumerate() {
        tell(n, None);
        let hidden = match port.set(item, false).await {
            Ok(()) => port.window().await,
            Err(e) => Err(e),
        };
        port.set(item, true).await?;
        let hidden = hidden?;
        let after = port.window().await?;
        tell(n + 1, Some(row(item.clone(), before, hidden, after)));
        before = after;
    }
    Ok(())
}

struct Live<'a> {
    client: &'a Client,
    rx: &'a Receiver<Snapshot>,
    cancel: &'a AtomicBool,
    scene: &'a str,
    pending: &'a Path,
}

impl Port for Live<'_> {
    async fn set(&mut self, item: &Item, visible: bool) -> Result<(), &'static str> {
        if visible {
            for _ in 0..3 {
                if recover(self.client, self.pending).await.is_ok() {
                    return Ok(());
                }
            }
            return Err("obs_lost");
        }
        let data = serde_json::to_vec(item).map_err(|_| "io")?;
        crate::changes::write_atomic(self.pending, &data).map_err(|_| "io")?;
        limit(set_visible(self.client, &item.scene, item.item_id, false)).await
    }

    async fn window(&mut self) -> Result<Sample, &'static str> {
        while self.rx.try_recv().is_ok() {}
        let mut got: Vec<Sample> = Vec::new();
        let mut last = Instant::now();
        while got.len() < SETTLE + TAKE {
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
            let Some(obs) = &s.obs else { continue };
            if busy(obs) {
                return Err("obs_busy");
            }
            if obs.scene.as_deref() != Some(self.scene) {
                return Err("scene_changed");
            }
            let Some(ms) = obs.render_ms else { continue };
            let p = s.procs.iter().find(|p| p.role == Role::Obs);
            got.push(Sample { ms, gpu: p.map(|p| p.gpu_3d_pct), cpu: p.map(|p| p.cpu_pct) });
            last = Instant::now();
        }
        Ok(mean(&got[SETTLE..]))
    }
}

fn mean(s: &[Sample]) -> Sample {
    let n = s.len() as f32;
    let opt = |f: fn(&Sample) -> Option<f32>| s.iter().map(f).sum::<Option<f32>>().map(|v| v / n);
    Sample { ms: s.iter().map(|x| x.ms).sum::<f32>() / n, gpu: opt(|x| x.gpu), cpu: opt(|x| x.cpu) }
}

pub(crate) fn runtime() -> Result<tokio::runtime::Runtime, &'static str> {
    tokio::runtime::Builder::new_current_thread().enable_time().enable_io().build().map_err(|_| "io")
}

/// Prueba en curso, para poder pararla y para no lanzar dos.
#[derive(Default)]
pub struct MeasureState(Mutex<Option<Arc<AtomicBool>>>);

impl MeasureState {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin(&self) -> Result<Arc<AtomicBool>, &'static str> {
        let mut g = self.slot();
        if g.is_some() {
            return Err("session_running");
        }
        Ok(g.insert(Arc::default()).clone())
    }

    pub fn end(&self) {
        *self.slot() = None;
    }

    pub fn running(&self) -> bool {
        self.slot().is_some()
    }

    pub fn stop(&self) {
        if let Some(c) = self.slot().as_ref() {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// Al cerrar la app: para y espera a que la fuente oculta vuelva a verse.
    pub fn stop_and_wait(&self, max: Duration) {
        self.stop();
        let end = Instant::now() + max;
        while self.running() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Bloquea hasta terminar; `emit` recibe cada avance.
pub fn measure(
    cfg: &ObsSettings,
    rx: &Receiver<Snapshot>,
    cancel: &AtomicBool,
    pending: &Path,
    emit: impl Fn(&Progress),
) {
    let p = std::cell::RefCell::new(Progress { state: "running", ..Default::default() });
    let result = runtime().and_then(|rt| {
        rt.block_on(async {
            let client = connect_saved(&cfg.host, cfg.port).await.ok_or("obs_lost")?;
            recover(&client, pending).await?;
            check_idle(&client).await?;
            let scene = limit(client.scenes().current_program_scene()).await?.id.name;
            let items = visible_items(&client, &scene).await?;
            p.borrow_mut().total = items.len();
            emit(&p.borrow());
            let mut port = Live { client: &client, rx, cancel, scene: &scene, pending };
            run(&mut port, &items, |done, row| {
                let mut p = p.borrow_mut();
                p.done = done;
                p.current = items.get(done).map(|i| i.name.clone()).unwrap_or_default();
                p.rows.extend(row);
                emit(&p);
            })
            .await
        })
    });
    let mut p = p.into_inner();
    p.state = result.err().unwrap_or("done");
    p.current.clear();
    emit(&p);
}

/// Oculta o muestra una fuente a petición del usuario; nunca durante un directo o grabación.
pub fn toggle(cfg: &ObsSettings, scene: &str, item_id: i64, visible: bool) -> Result<(), &'static str> {
    runtime()?.block_on(async {
        let client = connect_saved(&cfg.host, cfg.port).await.ok_or("obs_lost")?;
        check_idle(&client).await?;
        limit(set_visible(&client, scene, item_id, visible)).await
    })
}

/// Al abrir la app: si quedó una fuente oculta de una prueba cortada, la muestra cuando OBS responda.
pub fn recover_on_start(
    load: impl Fn() -> ObsSettings + Send + 'static,
    measuring: impl Fn() -> bool + Send + 'static,
) {
    let path = pending_path();
    if read_pending(&path).is_none() {
        return;
    }
    std::thread::spawn(move || {
        let Ok(rt) = runtime() else { return };
        // Si empieza otra prueba, ella misma lo recupera antes de medir.
        while read_pending(&path).is_some() && !measuring() {
            let cfg = load();
            let done = rt.block_on(async {
                match connect_saved(&cfg.host, cfg.port).await {
                    Some(c) if !measuring() => recover(&c, &path).await.is_ok(),
                    _ => false,
                }
            });
            if done {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64) -> Item {
        Item { scene: "S".into(), item_id: id, name: format!("f{id}"), kind: "browser".into() }
    }

    /// OBS de mentira: cada fuente visible suma su id en milisegundos.
    struct Fake {
        visible: Vec<i64>,
        windows: usize,
        fail_at: usize,
    }

    impl Port for Fake {
        async fn set(&mut self, i: &Item, visible: bool) -> Result<(), &'static str> {
            self.visible.retain(|v| *v != i.item_id);
            if visible {
                self.visible.push(i.item_id);
            }
            Ok(())
        }
        async fn window(&mut self) -> Result<Sample, &'static str> {
            self.windows += 1;
            if self.windows == self.fail_at {
                return Err("stopped");
            }
            Ok(Sample { ms: self.visible.iter().sum::<i64>() as f32, gpu: Some(10.0), cpu: None })
        }
    }

    fn go(fail_at: usize) -> (Result<(), &'static str>, Vec<Row>, Vec<i64>) {
        let mut f = Fake { visible: vec![1, 2, 4], windows: 0, fail_at };
        let mut rows = vec![];
        let r = runtime().unwrap().block_on(run(&mut f, &[item(1), item(2), item(4)], |_, r| rows.extend(r)));
        f.visible.sort();
        (r, rows, f.visible)
    }

    #[test]
    fn measures_each_source_and_leaves_everything_visible() {
        let (r, rows, visible) = go(0);
        assert_eq!((r, visible), (Ok(()), vec![1, 2, 4]));
        assert_eq!(rows.iter().map(|r| r.ms).collect::<Vec<_>>(), [1.0, 2.0, 4.0]);
        assert_eq!((rows[0].gpu, rows[0].cpu, rows[0].ms_noise), (Some(0.0), None, 0.0));
    }

    #[test]
    fn stopping_at_any_moment_shows_the_source_again() {
        for n in 1..=7 {
            let (r, _, visible) = go(n);
            assert_eq!((r, visible), (Err("stopped"), vec![1, 2, 4]), "ventana {n}");
        }
    }

    #[test]
    fn noise_is_what_moved_without_changes() {
        let s = |ms| Sample { ms, gpu: None, cpu: None };
        let r = row(item(1), s(3.0), s(2.0), s(4.0));
        assert_eq!((r.ms, r.ms_noise), (1.5, 1.0));
    }

    #[test]
    fn only_streams_and_recordings_block() {
        for k in ["rtmp_output", "ffmpeg_muxer", "whip_output", "ffmpeg_output"] {
            assert!(live_output(k), "{k}");
        }
        for k in ["replay_buffer", "virtualcam_output", "ndi_output"] {
            assert!(!live_output(k), "{k}");
        }
    }

    #[test]
    fn one_at_a_time_and_stop_waits() {
        let s = MeasureState::default();
        let c = s.begin().unwrap();
        assert!(s.begin().is_err());
        s.stop_and_wait(Duration::from_millis(60));
        assert!(c.load(Ordering::Relaxed));
        s.end();
        assert!(!s.running());
    }

    /// Manual, solo lee: lista lo que se mediría. `cargo test live_items -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_items() {
        let cfg = crate::store::Store::new(crate::store::Store::default_root()).load_obs_settings();
        runtime().unwrap().block_on(async {
            let c = connect_saved(&cfg.host, cfg.port).await.expect("OBS no responde");
            println!("libre: {:?}", check_idle(&c).await);
            for o in c.outputs().list().await.unwrap() {
                println!("salida {} «{}» activa={}", o.kind, o.name, o.active);
            }
            let scene = c.scenes().current_program_scene().await.unwrap().id.name;
            for i in visible_items(&c, &scene).await.unwrap() {
                println!("{:8} {} / {}", i.kind, i.scene, i.name);
            }
        });
    }
}
