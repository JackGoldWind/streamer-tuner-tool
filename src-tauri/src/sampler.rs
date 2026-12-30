//! Muestreador de 1 Hz: lee todas las fuentes, emite el evento `snapshot` y
//! reenvía cada muestra a los suscriptores.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::model::{GpuGlobal, HeadsetStats, ObsStats, ProcUsage, Snapshot, SystemStats};
use crate::procs::{GameTracker, ProcLookup, SysLookup};
use crate::roles::aggregate;
use crate::sources::obs::{ObsSource, ObsState};
use crate::sources::Source;

pub const TICK: Duration = Duration::from_millis(1000);

/// Asa compartida de la fuente de OBS: sirve de `Source` para el muestreador y,
/// a la vez, deja consultar el estado de la conexión (`ObsSource::state`).
pub struct ObsHandle(Arc<Mutex<ObsSource>>);

impl ObsHandle {
    pub fn new(src: ObsSource) -> Self {
        Self(Arc::new(Mutex::new(src)))
    }
}

impl Source<ObsStats> for ObsHandle {
    fn read(&mut self) -> Option<ObsStats> {
        self.0.lock().ok()?.read()
    }
}

pub struct Sources {
    pub pdh: Option<Box<dyn Source<Vec<ProcUsage>>>>,
    /// NVML en NVIDIA; en AMD e Intel, los contadores de Windows.
    pub gpu: Option<Box<dyn Source<GpuGlobal>>>,
    pub obs: Option<Box<dyn Source<ObsStats>>>,
    pub rtss: Option<Box<dyn Source<(f32, f32)>>>,
    pub steamvr: Option<Box<dyn Source<HeadsetStats>>>,
    pub system: Option<Box<dyn Source<SystemStats>>>,
    /// Estado de OBS; `None` si OBS nunca se configuró.
    pub obs_state: Option<Box<dyn Fn() -> ObsState + Send>>,
    /// Juego vigilado; si su PID desaparece se vuelve a buscar por nombre.
    pub game: GameTracker,
    /// Consulta de procesos para seguir al juego; `None` desactiva el seguimiento.
    pub lookup: Option<Box<dyn ProcLookup>>,
}

impl Sources {
    /// Fuentes reales. OBS arranca con el equipo y puerto guardados (por defecto localhost:4455).
    pub fn real(obs: &crate::store::ObsSettings) -> Self {
        let mut s = Self {
            pdh: crate::sources::pdh::PdhSource::new().map(|x| Box::new(x) as _),
            gpu: crate::sources::nvml::NvmlSource::new()
                .map(|x| Box::new(x) as _)
                .or_else(|| crate::sources::gpu::WindowsGpu::new().map(|x| Box::new(x) as _)),
            obs: None,
            rtss: Some(Box::new(crate::sources::rtss::RtssSource::new())),
            steamvr: crate::sources::steamvr::SteamVrSource::new().map(|x| Box::new(x) as _),
            system: crate::sources::system::SystemSource::new().map(|x| Box::new(x) as _),
            obs_state: None,
            game: GameTracker::default(),
            lookup: SysLookup::new().map(|x| Box::new(x) as _),
        };
        s.set_obs(ObsSource::new(&obs.host, obs.port));
        s
    }

    /// Sustituye la fuente de OBS (la anterior se detiene al soltarse).
    pub fn set_obs(&mut self, src: ObsSource) {
        let handle = ObsHandle::new(src);
        let probe = handle.0.clone();
        self.obs_state = Some(Box::new(move || {
            probe.lock().map(|g| g.state()).unwrap_or(ObsState::NotRunning)
        }));
        self.obs = Some(Box::new(handle));
    }

    pub fn obs_state(&self) -> &'static str {
        match self.obs_state.as_ref().map(|f| f()) {
            None => "not_configured",
            Some(ObsState::Connected) => "connected",
            Some(ObsState::NotRunning) => "not_running",
            Some(ObsState::AuthFailed) => "auth_failed",
        }
    }

    pub fn set_game(&mut self, exe: Option<&str>, pid: Option<u32>) {
        self.game.set(exe, pid);
        self.push_game(exe, pid);
    }

    /// Si el PID del juego cambió (se cerró o se reinició), avisa a las fuentes.
    fn track_game(&mut self) {
        let Some(lookup) = self.lookup.as_mut() else { return };
        if let Some(pid) = self.game.tick(lookup.as_mut()) {
            let exe = self.game.exe().map(str::to_owned);
            self.push_game(exe.as_deref(), pid);
        }
    }

    fn push_game(&mut self, exe: Option<&str>, pid: Option<u32>) {
        if let Some(s) = self.pdh.as_mut() { s.set_game(exe, pid); }
        if let Some(s) = self.gpu.as_mut() { s.set_game(exe, pid); }
        if let Some(s) = self.obs.as_mut() { s.set_game(exe, pid); }
        if let Some(s) = self.rtss.as_mut() { s.set_game(exe, pid); }
        if let Some(s) = self.steamvr.as_mut() { s.set_game(exe, pid); }
    }
}

pub fn take_snapshot(src: &mut Sources, t_ms: u64) -> Snapshot {
    src.track_game();
    let procs = src
        .pdh
        .as_mut()
        .and_then(|s| s.read())
        .map(aggregate)
        .unwrap_or_default();
    let gpu = src.gpu.as_mut().and_then(|s| s.read());
    let obs = src.obs.as_mut().and_then(|s| s.read());
    let rtss = src.rtss.as_mut().and_then(|s| s.read());
    let headset = src.steamvr.as_mut().and_then(|s| s.read());
    let system = src.system.as_mut().and_then(|s| s.read());
    Snapshot {
        t_ms,
        procs,
        gpu,
        obs,
        game_fps: rtss.map(|(fps, _)| fps),
        game_frametime_ms: rtss.map(|(_, ft)| ft),
        headset,
        system,
    }
}

type Subscribers = Arc<Mutex<Vec<Sender<Snapshot>>>>;

pub struct Sampler {
    subscribers: Subscribers,
    stop: Sender<()>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Sampler {
    /// Arranca el hilo. `emit` se llama con cada muestra (p. ej. `app.emit("snapshot", ..)`).
    pub fn start(
        sources: Arc<Mutex<Sources>>,
        emit: impl Fn(&Snapshot) + Send + 'static,
        tick: Duration,
    ) -> Self {
        let subscribers: Subscribers = Arc::new(Mutex::new(Vec::new()));
        let subs = subscribers.clone();
        let (stop, stop_rx) = mpsc::channel::<()>();
        let handle = std::thread::Builder::new()
            .name("sampler".into())
            .spawn(move || {
                let start = Instant::now();
                let mut next = start + tick;
                loop {
                    // Espera hasta el instante previsto (sin deriva ni espera activa).
                    match stop_rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => return,
                    }
                    next += tick;
                    let now = Instant::now();
                    if next < now {
                        next = now + tick; // nos retrasamos: no acumular ráfagas
                    }
                    let t_ms = start.elapsed().as_millis() as u64;
                    // Un mutex envenenado no debe parar el muestreo.
                    let snap = {
                        let mut g = sources.lock().unwrap_or_else(|e| e.into_inner());
                        take_snapshot(&mut g, t_ms)
                    };
                    emit(&snap);
                    if let Ok(mut v) = subs.lock() {
                        v.retain(|tx| tx.send(snap.clone()).is_ok());
                    }
                }
            })
            .expect("no se pudo crear el hilo del muestreador");
        Self { subscribers, stop, handle: Some(handle) }
    }

    pub fn subscribe(&self) -> Receiver<Snapshot> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut v) = self.subscribers.lock() {
            v.push(tx);
        }
        rx
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Environment {
    pub gpu_name: String,
    pub vram_total_mb: f32,
    pub obs_installed: bool,
    pub obs_websocket_config: bool,
    pub virtual_desktop_installed: bool,
    pub meta_link_installed: bool,
    pub steamvr_installed: bool,
    pub rtss_running: bool,
}

/// Rutas de instalación conocidas; `exists` se inyecta para poder probarlo.
pub fn detect_installs(
    exists: &dyn Fn(&Path) -> bool,
    appdata: Option<&Path>,
    local_appdata: Option<&Path>,
) -> (bool, bool, bool, bool, bool) {
    let obs = exists(Path::new("C:/Program Files/obs-studio/bin/64bit/obs64.exe"));
    let ws = appdata
        .map(|a| exists(&a.join("obs-studio/plugin_config/obs-websocket/config.json")))
        .unwrap_or(false);
    let vd = exists(Path::new("C:/Program Files/Virtual Desktop Streamer"));
    let meta = exists(Path::new("C:/Program Files/Meta Horizon"))
        || exists(Path::new("C:/Program Files/Oculus"));
    let svr = local_appdata
        .map(|a| exists(&a.join("openvr/openvrpaths.vrpath")))
        .unwrap_or(false);
    (obs, ws, vd, meta, svr)
}

pub(crate) fn gpu_info() -> (String, f32) {
    if let Ok(nvml) = nvml_wrapper::Nvml::init() {
        if let Ok(dev) = nvml.device_by_index(0) {
            let vram = dev.memory_info().map(|m| (m.total as f64 / 1_048_576.0) as f32).unwrap_or(0.0);
            return (dev.name().unwrap_or_default(), vram);
        }
    }
    let Some(a) = crate::sources::gpu::main_adapter() else { return (String::new(), 0.0) };
    let vram = a.total_mb() as f32;
    (a.name, vram)
}

fn rtss_running() -> bool {
    let Ok(mut sys) = System::new() else { return false };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let found = sys.processes_by_exact_name("RTSS.exe".as_ref()).next().is_some();
    found
}

pub fn detect_environment() -> Environment {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let (obs, ws, vd, meta, svr) =
        detect_installs(&|p| p.exists(), appdata.as_deref(), local.as_deref());
    let (gpu_name, vram_total_mb) = gpu_info();
    Environment {
        gpu_name,
        vram_total_mb,
        obs_installed: obs,
        obs_websocket_config: ws,
        virtual_desktop_installed: vd,
        meta_link_installed: meta,
        steamvr_installed: svr,
        rtss_running: rtss_running(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakePdh;
    impl Source<Vec<ProcUsage>> for FakePdh {
        fn read(&mut self) -> Option<Vec<ProcUsage>> {
            let row = |gpu: f32| ProcUsage {
                role: crate::model::Role::Obs,
                exe: "obs64.exe".into(),
                gpu_3d_pct: gpu,
                gpu_encode_pct: 0.0,
                vram_mb: 100.0,
                cpu_pct: 1.0,
                ram_mb: 50.0,
            };
            Some(vec![row(10.0), row(5.0)])
        }
    }
    struct NoObs;
    impl Source<ObsStats> for NoObs {
        fn read(&mut self) -> Option<ObsStats> { None }
    }
    struct NoVr;
    impl Source<HeadsetStats> for NoVr {
        fn read(&mut self) -> Option<HeadsetStats> { None }
    }
    struct FakeRtss;
    impl Source<(f32, f32)> for FakeRtss {
        fn read(&mut self) -> Option<(f32, f32)> { Some((72.0, 13.9)) }
    }

    fn fakes() -> Sources {
        Sources {
            pdh: Some(Box::new(FakePdh)),
            gpu: None,
            obs: Some(Box::new(NoObs)),
            rtss: Some(Box::new(FakeRtss)),
            steamvr: Some(Box::new(NoVr)),
            system: None,
            obs_state: None,
            game: Default::default(),
            lookup: None,
        }
    }

    #[test]
    fn snapshot_with_fakes() {
        let mut src = fakes();
        let snap = take_snapshot(&mut src, 1000);
        assert!(snap.obs.is_none());
        assert!(snap.headset.is_none());
        assert!(snap.gpu.is_none());
        assert_eq!(snap.procs.len(), 1);
        assert_eq!(snap.procs[0].gpu_3d_pct, 15.0);
        assert_eq!(snap.game_fps, Some(72.0));
        assert_eq!(snap.game_frametime_ms, Some(13.9));
    }

    /// RTSS simulado que recuerda el último PID recibido.
    struct PidRtss(Arc<Mutex<Option<u32>>>);
    impl Source<(f32, f32)> for PidRtss {
        fn read(&mut self) -> Option<(f32, f32)> { None }
        fn set_game(&mut self, _exe: Option<&str>, pid: Option<u32>) {
            *self.0.lock().unwrap() = pid;
        }
    }
    struct Procs(Arc<Mutex<Vec<(u32, String)>>>);
    impl crate::procs::ProcLookup for Procs {
        fn name_of(&mut self, pid: u32) -> Option<String> {
            self.0.lock().unwrap().iter().find(|(p, _)| *p == pid).map(|(_, n)| n.clone())
        }
        fn find(&mut self, exe: &str) -> Option<u32> {
            crate::procs::find_pid(&self.0.lock().unwrap(), exe)
        }
    }

    #[test]
    fn snapshot_follows_restarted_game() {
        let seen = Arc::new(Mutex::new(None));
        let running = Arc::new(Mutex::new(vec![(10, "game.exe".to_string())]));
        let mut src = fakes();
        src.rtss = Some(Box::new(PidRtss(seen.clone())));
        src.lookup = Some(Box::new(Procs(running.clone())));
        src.set_game(Some("game.exe"), Some(10));
        assert_eq!(*seen.lock().unwrap(), Some(10));
        take_snapshot(&mut src, 0);
        assert_eq!(*seen.lock().unwrap(), Some(10));
        // El juego se reinicia con otro PID.
        *running.lock().unwrap() = vec![(55, "game.exe".to_string())];
        for t in 1..=10 {
            take_snapshot(&mut src, t * 1000);
        }
        assert_eq!(*seen.lock().unwrap(), Some(55));
    }

    #[test]
    fn obs_state_not_configured_without_source() {
        assert_eq!(fakes().obs_state(), "not_configured");
    }

    #[test]
    fn sampler_ticks_forwards_and_drops_dead_subscribers() {
        let src = Arc::new(Mutex::new(fakes()));
        let emitted = Arc::new(Mutex::new(0u32));
        let e = emitted.clone();
        let sampler = Sampler::start(src, move |_| *e.lock().unwrap() += 1, Duration::from_millis(20));
        let rx = sampler.subscribe();
        drop(sampler.subscribe()); // suscriptor muerto
        let a = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let b = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(b.t_ms > a.t_ms);
        assert!(*emitted.lock().unwrap() >= 2);
        assert_eq!(sampler.subscribers.lock().unwrap().len(), 1);
        drop(sampler); // debe parar y unirse sin colgarse
    }

    #[test]
    fn detect_installs_uses_known_paths() {
        let present = ["C:/Program Files/Oculus", "C:/Users/x/AppData/Local/openvr/openvrpaths.vrpath"];
        let exists = |p: &Path| present.iter().any(|x| Path::new(x) == p);
        let r = detect_installs(
            &exists,
            Some(Path::new("C:/Users/x/AppData/Roaming")),
            Some(Path::new("C:/Users/x/AppData/Local")),
        );
        assert_eq!(r, (false, false, false, true, true));
    }

    #[test]
    fn sampler_survives_poisoned_mutex() {
        let src = Arc::new(Mutex::new(fakes()));
        let p = src.clone();
        let _ = std::thread::spawn(move || {
            let _g = p.lock().unwrap();
            panic!("envenenar");
        })
        .join();
        assert!(src.is_poisoned());
        let sampler = Sampler::start(src, |_| {}, Duration::from_millis(20));
        let rx = sampler.subscribe();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok());
    }

    #[test]
    #[ignore]
    fn live_sampler_cpu() {
        let src = Arc::new(Mutex::new(Sources::real(&Default::default())));
        let sampler = Sampler::start(src.clone(), |_| {}, TICK);
        let rx = sampler.subscribe();
        for _ in 0..3 {
            rx.recv().unwrap(); // calentamiento
        }
        let cpu0 = process_cpu_ms();
        let wall = Instant::now();
        let mut n = 0;
        while wall.elapsed() < Duration::from_secs(60) {
            if rx.recv_timeout(Duration::from_secs(5)).is_ok() {
                n += 1;
            }
        }
        let cpu = process_cpu_ms() - cpu0;
        let w = wall.elapsed().as_millis() as f64;
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let one = cpu as f64 / w * 100.0;
        println!("muestras={n} CPU={cpu} ms en {w:.0} ms: {one:.2} % de un nucleo, {:.3} % del total ({cores} CPUs)", one / cores);
        println!("obs_state = {}", src.lock().unwrap().obs_state());
    }

    fn process_cpu_ms() -> u128 {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).unwrap(); }
        let t = |f: FILETIME| ((f.dwHighDateTime as u128) << 32 | f.dwLowDateTime as u128) / 10_000;
        t(k) + t(u)
    }
}
