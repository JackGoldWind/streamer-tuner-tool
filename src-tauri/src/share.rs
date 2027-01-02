//! Resultados compartidos. Con permiso del usuario envía un resumen de cada prueba y directo, sin nada
//! personal, y descarga lo que les funciona a otros equipos. Aquí se decide qué sale del PC: solo `Record`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::commands::{blocking, SessionState};
use crate::net;
use crate::obscfg::{Family, ObsSetup};
use crate::profiles::{self, Profiles, MODS, QUALITIES};
use crate::rules::Mode;
use crate::store::{write_json_atomic, GameSession};
use crate::timeline::{LiveReport, Timeline};

const MIN_LIVE_S: u32 = 600;
const MIN_TEST_S: u32 = 120;
/// Envíos por pasada: el receptor admite 20 por minuto y 60 al día.
const PER_RUN: usize = 10;
const CACHE_S: u64 = 12 * 3600;
const MAX_ROWS: usize = 5000;
/// Sube cuando se envía algo nuevo: el permiso anterior no lo cubre y se vuelve a preguntar.
const TERMS: u32 = 2;
/// Pueden estar en primer plano durante un directo y no son juegos.
const NOT_GAMES: [&str; 14] = [
    "obs64.exe", "explorer.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe", "discord.exe",
    "vesktop.exe", "spotify.exe", "steamwebhelper.exe", "streamer-tuner-tool.exe", "applicationframehost.exe", "vlc.exe",
];

/// Todo lo que se envía de jugar y transmitir, ni un campo más. El receptor comprueba lo mismo.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Record {
    /// Al azar: permite corregir este resultado sin decir cuándo se midió.
    pub rid: String,
    pub game: String,
    pub gpu: String,
    pub vram_gb: Option<u32>,
    pub cpu: Option<String>,
    pub ram_gb: Option<u32>,
    pub headset: Option<String>,
    pub vr: bool,
    pub height: u32,
    pub fps: u32,
    pub family: Family,
    pub preset: Option<String>,
    pub bitrate: Option<u32>,
    pub vertical: bool,
    /// Gráficos del juego, si el usuario los dijo.
    pub quality: Option<String>,
    pub game_fps: Option<f32>,
    pub game_low: Option<f32>,
    pub lag: f32,
    pub skipped: f32,
    pub vram_pct: Option<f32>,
    pub gpu_pct: Option<f32>,
    pub minutes: u32,
    pub mods: Option<String>,
}

/// Todo lo que se envía de una prueba de solo jugar.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PlayRecord {
    pub rid: String,
    pub game: String,
    pub gpu: String,
    pub vram_gb: Option<u32>,
    pub cpu: Option<String>,
    pub ram_gb: Option<u32>,
    pub headset: Option<String>,
    pub vr: bool,
    /// Tamaño del juego en pantalla; 0 en VR.
    pub width: u32,
    pub height: u32,
    pub quality: String,
    pub upscale: String,
    pub framegen: bool,
    pub mods: String,
    pub game_fps: f32,
    pub game_low: Option<f32>,
    pub vram_pct: Option<f32>,
    pub gpu_pct: Option<f32>,
    pub minutes: u32,
    /// Se ve tal cual en la página de resultados. Solo si el usuario pulsó «Publicar» en esta prueba.
    pub public: bool,
    /// Opciones del archivo del juego; van solo con lo publicado.
    pub settings: Option<BTreeMap<String, String>>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Shared {
    Stream(Record),
    Play(PlayRecord),
}

impl Shared {
    fn game(&self) -> &str {
        match self {
            Shared::Stream(r) => &r.game,
            Shared::Play(r) => &r.game,
        }
    }

    fn set_rid(&mut self, rid: &str) {
        match self {
            Shared::Stream(r) => r.rid = rid.into(),
            Shared::Play(r) => r.rid = rid.into(),
        }
    }

    fn post(&self, token: &str) -> Result<(), String> {
        let to = match self {
            Shared::Stream(_) => "results",
            Shared::Play(_) => "plays",
        };
        net::share_post(to, token, &serde_json::to_vec(self).map_err(|_| "failed")?)
    }
}

/// Lo que el usuario dijo de cómo juega.
#[derive(Clone, Copy, Default)]
struct Told<'a> {
    quality: Option<&'a String>,
    mods: Option<&'a String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Hardware {
    gpu: String,
    vram_gb: Option<u32>,
    cpu: Option<String>,
    ram_gb: Option<u32>,
    headset: Option<String>,
}

/// Quita marcas y coletillas: "NVIDIA GeForce RTX 3070 Ti" → "RTX 3070 Ti".
fn short_name(name: &str) -> String {
    let mut s = name.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace("(C)", "");
    for brand in ["NVIDIA ", "GeForce ", "AMD ", "Intel ", "Radeon ", "Core "] {
        // «Radeon» solo sobra si detrás va el modelo.
        let model = s.trim_start().strip_prefix(brand).filter(|r| r.trim_start().chars().next().is_some_and(char::is_alphabetic) && !r.trim_start().starts_with("Graphics"));
        if let Some(rest) = model.map(str::to_string) {
            s = rest;
        }
    }
    let words: Vec<&str> = s
        .split_whitespace()
        .take_while(|w| *w != "@" && *w != "w/" && *w != "with")
        .filter(|w| !w.ends_with("-Core") && !matches!(*w, "Processor" | "CPU"))
        .collect();
    let kept: String = words.join(" ").chars().filter(|c| c.is_alphanumeric() || " .()+-".contains(*c)).take(48).collect();
    kept.trim().to_string()
}

fn hardware(headset: Option<String>) -> Hardware {
    const GB: f64 = 1_073_741_824.0;
    let (gpu, vram_mb) = crate::sampler::gpu_info();
    let mut hw = Hardware {
        gpu: short_name(&gpu),
        vram_gb: Some((vram_mb / 1024.0).round() as u32).filter(|v| *v > 0),
        headset,
        ..Default::default()
    };
    if let Ok(mut sys) = sysinfo::System::new() {
        sys.refresh_cpu_all();
        sys.refresh_memory();
        hw.cpu = sys.cpus().first().map(|c| short_name(c.brand())).filter(|c| c.len() > 1);
        hw.ram_gb = Some((sys.total_memory() as f64 / GB).round() as u32).filter(|v| *v > 0);
    }
    hw
}

/// Nombre del programa, sin carpeta. `None` si no parece un juego.
pub fn game_name(exe: &str) -> Option<String> {
    let name = exe.rsplit(['\\', '/']).next()?.to_lowercase();
    let stem = name.strip_suffix(".exe")?;
    let fine = !stem.is_empty()
        && stem.chars().count() <= 60
        && stem.chars().all(|c| c.is_alphabetic() || c.is_numeric() || " _.+'()&!-".contains(c));
    (fine && !NOT_GAMES.contains(&name.as_str())).then_some(name)
}

fn mean(it: impl Iterator<Item = f32>) -> Option<f32> {
    let v: Vec<f32> = it.collect();
    (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
}

fn tenth(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

struct Measured {
    vr: bool,
    vertical: bool,
    game_fps: Option<f32>,
    game_low: Option<f32>,
    lag: f32,
    skipped: f32,
    vram_pct: Option<f32>,
    gpu_pct: Option<f32>,
    seconds: u32,
}

fn pct(v: Option<f32>) -> Option<f32> {
    v.map(|v| tenth(v.clamp(0.0, 100.0)))
}

fn fps(v: Option<f32>) -> Option<f32> {
    v.filter(|v| (1.0..=1000.0).contains(v)).map(tenth)
}

fn record(rid: &str, game: &str, setup: &ObsSetup, m: Measured, hw: &Hardware, told: Told) -> Option<Record> {
    let video = setup.video.as_ref()?;
    let main = setup.encodes.iter().find(|e| e.target == "main")?;
    if main.family == Family::Other || hw.gpu.is_empty() {
        return None;
    }
    Some(Record {
        rid: rid.into(),
        game: game_name(game)?,
        gpu: hw.gpu.clone(),
        vram_gb: hw.vram_gb,
        cpu: hw.cpu.clone(),
        ram_gb: hw.ram_gb,
        headset: hw.headset.clone().filter(|_| m.vr),
        vr: m.vr,
        height: video.output.1,
        fps: video.fps?,
        family: main.family,
        preset: main.preset.clone().filter(|p| !p.is_empty() && p.len() <= 16 && p.chars().all(|c| c.is_ascii_alphanumeric())),
        bitrate: main.bitrate_kbps.filter(|b| (200..=100_000).contains(b)),
        vertical: m.vertical,
        quality: told.quality.cloned(),
        mods: told.mods.cloned(),
        game_fps: fps(m.game_fps),
        game_low: fps(m.game_low),
        lag: tenth(m.lag.clamp(0.0, 100.0)),
        skipped: tenth(m.skipped.clamp(0.0, 100.0)),
        vram_pct: pct(m.vram_pct),
        gpu_pct: pct(m.gpu_pct),
        minutes: (m.seconds / 60).clamp(2, 1440),
    })
}

fn has_vertical(setup: &ObsSetup) -> bool {
    setup.encodes.iter().any(|e| e.target == "vertical")
}

fn from_live(r: &LiveReport, rid: &str, hw: &Hardware, told: Told) -> Option<Record> {
    if r.duration_s < MIN_LIVE_S {
        return None;
    }
    let setup = r.setup.as_ref()?;
    let vr = r.points.iter().filter(|p| p.vr_fps.is_some()).count() * 2 > r.points.len();
    let mut fps: Vec<f32> = r.points.iter().filter_map(|p| if vr { p.vr_fps } else { p.fps }).collect();
    fps.sort_by(f32::total_cmp);
    let m = Measured {
        vr,
        vertical: has_vertical(setup),
        game_fps: mean(fps.iter().copied()),
        game_low: fps.get(fps.len() / 20).copied(),
        lag: mean(r.points.iter().filter_map(|p| p.lag))?,
        skipped: mean(r.points.iter().filter_map(|p| p.skipped))?,
        vram_pct: mean(r.points.iter().filter_map(|p| p.vram)),
        gpu_pct: mean(r.points.iter().filter_map(|p| p.gpu)),
        seconds: r.duration_s,
    };
    record(rid, r.game.as_deref()?, setup, m, hw, told)
}

/// FPS medios de una prueba de solo jugar: en VR, los de las gafas.
fn play_fps(s: &GameSession) -> Option<f32> {
    let sum = &s.summary;
    fps(if s.mode == Mode::VrOff { sum.headset.as_ref().map(|h| h.fps) } else { sum.game_fps.as_ref().map(|f| f.avg) })
}

/// Por qué una prueba de solo jugar no sirve para comparar. Lo que falte por contar no es un impedimento.
fn unfit(s: &GameSession) -> Option<&'static str> {
    if matches!(s.mode, Mode::VrStream | Mode::FlatStream) {
        return Some("stream");
    }
    let sum = &s.summary;
    let obs_quiet = match &sum.obs_outputs {
        Some(o) => o.is_empty(),
        // OBS abierto pero sin conexión con la app: podría estar transmitiendo.
        None => !sum.role_usage.iter().any(|p| p.role == crate::model::Role::Obs),
    };
    let played = s.played.as_ref();
    let checks = [
        (s.incomplete || s.duration_s < MIN_TEST_S, "short"),
        (!obs_quiet, "obs"),
        // Con un límite o el escalado cambiado desde NVIDIA, los FPS no dicen de qué es capaz el equipo.
        (played.and_then(|p| p.nvidia.as_ref()).is_some_and(|n| !n.fair()), "nvidia"),
        (s.mode == Mode::FlatOff && played.and_then(|p| p.screen).is_none(), "screen"),
        (game_name(&s.game_exe).is_none() || play_fps(s).is_none(), "fps"),
    ];
    checks.into_iter().find(|(bad, _)| *bad).map(|(_, why)| why)
}

/// Solo jugar: con el juego descrito y sin OBS trabajando, para que los FPS se puedan comparar.
fn from_play(s: &GameSession, rid: &str, hw: &Hardware) -> Option<PlayRecord> {
    if unfit(s).is_some() || hw.gpu.is_empty() {
        return None;
    }
    let (sum, played, vr) = (&s.summary, s.played.as_ref()?, s.mode == Mode::VrOff);
    let (width, height) = if vr { (0, 0) } else { played.screen? };
    // El 95 % de los frames tardaron menos que esto.
    let low = sum.detail.game_frametime_ms.as_ref().filter(|f| !vr && f.p95 > 0.0).map(|f| 1000.0 / f.p95);
    Some(PlayRecord {
        rid: rid.into(),
        game: game_name(&s.game_exe)?,
        gpu: hw.gpu.clone(),
        vram_gb: hw.vram_gb,
        cpu: hw.cpu.clone(),
        ram_gb: hw.ram_gb,
        headset: hw.headset.clone().filter(|_| vr),
        vr,
        width,
        height,
        quality: played.setup.quality.clone()?,
        upscale: played.setup.upscale.clone()?,
        framegen: played.setup.framegen,
        mods: played.setup.mods.clone()?,
        game_fps: play_fps(s)?,
        game_low: fps(low),
        vram_pct: pct(sum.vram_pct.as_ref().map(|v| v.avg)),
        gpu_pct: pct(sum.detail.gpu_pct.as_ref().map(|v| v.avg)),
        minutes: (s.duration_s / 60).clamp(2, 1440),
        public: played.public,
        settings: played.settings.clone().filter(|_| played.public),
    })
}

fn from_test(s: &GameSession, rid: &str, hw: &Hardware, told: Told) -> Option<Record> {
    let vr = match s.mode {
        Mode::VrStream => true,
        Mode::FlatStream => false,
        // Sin OBS codificando no dice nada del directo.
        Mode::VrOff | Mode::FlatOff => return None,
    };
    let sum = &s.summary;
    if s.incomplete || s.duration_s < MIN_TEST_S || sum.obs_outputs.as_ref().is_none_or(Vec::is_empty) {
        return None;
    }
    let setup = s.obs_setup.as_ref()?;
    let game_fps = if vr { sum.headset.as_ref().map(|h| h.fps) } else { None }.or(sum.game_fps.as_ref().map(|f| f.avg));
    let m = Measured {
        vr,
        vertical: sum.vertical_active.unwrap_or_else(|| has_vertical(setup)),
        game_fps,
        game_low: None,
        lag: sum.obs_render_lag_pct?,
        skipped: sum.obs_skipped_pct?,
        vram_pct: sum.vram_pct.as_ref().map(|v| v.avg),
        gpu_pct: sum.detail.gpu_pct.as_ref().map(|v| v.avg),
        seconds: s.duration_s,
    };
    // Si la prueba se hizo con un perfil, manda lo que decía el perfil.
    let own = s.played.as_ref().map(|p| &p.setup);
    let told = Told { quality: own.and_then(|p| p.quality.as_ref()).or(told.quality), mods: own.and_then(|p| p.mods.as_ref()).or(told.mods) };
    record(rid, &s.game_exe, setup, m, hw, told)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Sent {
    rid: String,
    /// Falta enviarlo, o cambió después de enviarlo.
    pending: bool,
}

/// `share.json`. `enabled` vacío = aún no se ha preguntado.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Saved {
    enabled: Option<bool>,
    /// Versión de lo que se aceptó compartir.
    terms: u32,
    /// Clave al azar de este equipo: solo sirve para corregir o borrar lo enviado desde aquí.
    token: String,
    /// Por programa, en minúsculas.
    quality: BTreeMap<String, String>,
    mods: BTreeMap<String, String>,
    sent: BTreeMap<String, Sent>,
}

impl Saved {
    /// `None`: hay que preguntar, por primera vez o porque ahora se envía algo más.
    fn consent(&self) -> Option<bool> {
        self.enabled.filter(|on| !on || self.terms >= TERMS)
    }
}

pub fn random_hex(bytes: usize) -> Result<String, &'static str> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut buf = vec![0u8; bytes];
    unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|_| "failed")?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Un solo cambio a la vez en `share.json`.
static LOCK: Mutex<()> = Mutex::new(());

struct Share {
    root: PathBuf,
}

impl Share {
    fn file(&self) -> PathBuf {
        self.root.join("share.json")
    }

    fn load(&self) -> Saved {
        std::fs::read_to_string(self.file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    fn save(&self, s: &Saved) -> Result<(), &'static str> {
        write_json_atomic(&self.file(), s).map_err(|_| "failed")
    }

    /// Resultados que valen, con su identificador local, del más reciente al más antiguo.
    fn records(lives: &[LiveReport], tests: &[GameSession], saved: &Saved, hw: &Hardware) -> Vec<(String, Shared)> {
        let rid = |id: &str| saved.sent.get(id).map(|s| s.rid.clone()).unwrap_or_default();
        let told = |exe: &str| {
            let name = game_name(exe).unwrap_or_default();
            Told { quality: saved.quality.get(&name), mods: saved.mods.get(&name) }
        };
        let mut out: Vec<(String, Shared)> = Vec::new();
        for r in lives {
            let id = format!("live:{}", r.id);
            out.extend(from_live(r, &rid(&id), hw, r.game.as_deref().map(told).unwrap_or_default()).map(|x| (id, Shared::Stream(x))));
        }
        for s in tests {
            let id = format!("test:{}", s.id);
            let found = from_test(s, &rid(&id), hw, told(&s.game_exe)).map(Shared::Stream).or_else(|| from_play(s, &rid(&id), hw).map(Shared::Play));
            out.extend(found.map(|x| (id, x)));
        }
        out
    }

    /// Envía lo que falte. Para en el primer fallo y lo intenta otra vez más tarde.
    fn run(&self, all: Vec<(String, Shared)>, post: impl Fn(&str, &Shared) -> Result<(), String>) -> Result<usize, String> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut saved = self.load();
        if saved.consent() != Some(true) || saved.token.is_empty() {
            return Ok(0);
        }
        let mut done = 0;
        for (id, mut r) in all {
            if done >= PER_RUN {
                break;
            }
            let entry = saved.sent.get(&id).cloned();
            if entry.as_ref().is_some_and(|e| !e.pending) {
                continue;
            }
            let rid = match entry {
                Some(e) => e.rid,
                None => random_hex(8)?,
            };
            r.set_rid(&rid);
            // Se apunta antes de enviar: si se corta a medias, el reintento no crea un duplicado.
            saved.sent.insert(id.clone(), Sent { rid, pending: true });
            self.save(&saved)?;
            match post(&saved.token, &r) {
                // Un resultado que el receptor no admite no se reintenta.
                Ok(()) => done += 1,
                Err(e) if e == "rejected" => {}
                Err(e) => return Err(e),
            }
            if let Some(e) = saved.sent.get_mut(&id) {
                e.pending = false;
            }
            self.save(&saved)?;
        }
        Ok(done)
    }

    /// Esa prueba cambió: hay que volver a enviarla. La que no se envió nunca ya está pendiente.
    fn again(&self, id: &str) -> Result<(), &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.load();
        if let Some(e) = s.sent.get_mut(id) {
            e.pending = true;
        }
        self.save(&s)
    }

    fn set_enabled(&self, on: bool) -> Result<(), &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.load();
        if on && s.token.is_empty() {
            s.token = random_hex(16)?;
        }
        s.enabled = Some(on);
        s.terms = TERMS;
        self.save(&s)
    }

    fn set_details(&self, game: &str, quality: Option<&str>, mods: Option<&str>, ids: &[String]) -> Result<(), &'static str> {
        let game = game_name(game).ok_or("invalid_value")?;
        if quality.is_some_and(|q| !QUALITIES.contains(&q)) || mods.is_some_and(|m| !MODS.contains(&m)) {
            return Err("invalid_value");
        }
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.load();
        for (map, value) in [(&mut s.quality, quality), (&mut s.mods, mods)] {
            match value {
                Some(v) => map.insert(game.clone(), v.into()),
                None => map.remove(&game),
            };
        }
        // El último resultado de ese juego se corrige; los anteriores pudieron ser con otros gráficos.
        if let Some(e) = ids.first().and_then(|id| s.sent.get_mut(id)) {
            e.pending = true;
        }
        self.save(&s)
    }

    /// Borra en el receptor todo lo enviado desde aquí y deja de compartir.
    fn forget(&self, delete: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.load();
        if !s.token.is_empty() {
            delete(&s.token)?;
        }
        s.token.clear();
        s.sent.clear();
        s.enabled = Some(false);
        Ok(self.save(&s)?)
    }
}

/// Fila publicada en GitHub: lo que les funciona a varios equipos.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Row {
    pub game: String,
    pub gpu: String,
    pub vr: bool,
    pub height: u32,
    pub fps: u32,
    pub vertical: bool,
    pub pcs: u32,
    pub stable: u32,
    pub game_fps: Option<f32>,
    pub bitrate: Option<u32>,
    pub family: Option<String>,
    pub preset: Option<String>,
    pub quality: Option<String>,
    /// Cuántos de esos equipos usan mods.
    #[serde(default)]
    pub modded: u32,
    #[serde(default)]
    pub up: u32,
    #[serde(default)]
    pub down: u32,
}

/// Lo mismo para solo jugar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlayRow {
    pub game: String,
    pub gpu: String,
    pub vr: bool,
    pub width: u32,
    pub height: u32,
    pub quality: String,
    pub upscale: String,
    pub framegen: bool,
    pub mods: String,
    pub pcs: u32,
    pub game_fps: f32,
    pub game_low: Option<f32>,
    pub gpu_pct: Option<f32>,
    pub up: u32,
    pub down: u32,
    /// De una prueba publicada a propósito.
    #[serde(default)]
    pub settings: Option<BTreeMap<String, String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Published {
    v: u32,
    updated: String,
    pcs: u32,
    rows: Vec<Row>,
    #[serde(default)]
    play: Vec<PlayRow>,
}

fn parse_published(body: &[u8]) -> Option<Published> {
    let mut p: Published = serde_json::from_slice(body).ok()?;
    p.rows.retain(|r| r.pcs >= 3 && r.stable <= r.pcs && (240..=4320).contains(&r.height) && (10..=240).contains(&r.fps));
    p.rows.truncate(MAX_ROWS);
    for r in &mut p.play {
        r.settings = r.settings.take().map(|s| s.into_iter().filter(|(k, v)| crate::gamefiles::shareable(k, v)).take(120).collect());
    }
    p.play.retain(|r| {
        r.pcs >= 1
            && QUALITIES.contains(&r.quality.as_str())
            && profiles::UPSCALES.contains(&r.upscale.as_str())
            && MODS.contains(&r.mods.as_str())
            && (1.0..=1000.0).contains(&r.game_fps)
    });
    p.play.truncate(MAX_ROWS);
    (p.v == 1).then_some(p)
}

/// Copia de menos de 12 horas; si no, se descarga; sin internet vale la antigua.
fn published(root: &Path) -> Result<Published, String> {
    let file = root.join("cache").join("resultados.json");
    let cached = || parse_published(&std::fs::read(&file).ok()?);
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < CACHE_S));
    if let Some(p) = fresh.then(cached).flatten() {
        return Ok(p);
    }
    let got = net::get_bytes(net::ALLOWED_PREFIXES[5]).and_then(|b| parse_published(&b).ok_or_else(|| "network".into()));
    match got {
        Ok(p) => {
            let _ = write_json_atomic(&file, &p);
            Ok(p)
        }
        Err(e) => cached().ok_or(e),
    }
}

#[derive(Serialize)]
pub struct ShareStatus {
    /// Hay receptor en esta versión.
    available: bool,
    enabled: Option<bool>,
    /// Ya había aceptado, pero ahora se comparte algo más.
    renew: bool,
    sent: usize,
    quality: BTreeMap<String, String>,
    mods: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct Community {
    /// Gráfica de este equipo, escrita igual que en `rows`.
    gpu: String,
    updated: String,
    pcs: u32,
    rows: Vec<Row>,
    play: Vec<PlayRow>,
}

fn share(app: &AppHandle) -> Share {
    Share { root: app.state::<SessionState>().store.root().to_path_buf() }
}

fn collect(app: &AppHandle) -> Vec<(String, Shared)> {
    let store = &app.state::<SessionState>().store;
    let hw = hardware(store.load_vr_settings().headset);
    let t = app.state::<Timeline>();
    let reports = t.reports();
    let lives: Vec<LiveReport> = reports.list().iter().filter(|h| !t.is_current(&h.id)).filter_map(|h| reports.load(&h.id)).collect();
    Share::records(&lives, &store.all_sessions(), &share(app).load(), &hw)
}

#[tauri::command]
pub async fn share_status(app: AppHandle) -> Result<ShareStatus, String> {
    blocking(move || {
        let s = share(&app).load();
        ShareStatus {
            available: net::share_url().is_some(),
            enabled: s.consent(),
            renew: s.enabled == Some(true) && s.consent().is_none(),
            sent: s.sent.values().filter(|e| !e.pending).count(),
            quality: s.quality,
            mods: s.mods,
        }
    })
    .await
}

/// Lo que se enviaría ahora, tal cual: el último resultado de cada clase. No envía nada.
#[tauri::command]
pub async fn share_preview(app: AppHandle) -> Result<Vec<Shared>, String> {
    blocking(move || {
        let all = collect(&app);
        let last = |play: bool| all.iter().map(|(_, r)| r).find(|r| matches!(r, Shared::Play(_)) == play).cloned();
        [last(false), last(true)].into_iter().flatten().collect()
    })
    .await
}

#[tauri::command]
pub async fn share_set(on: bool, app: AppHandle) -> Result<(), String> {
    blocking(move || share(&app).set_enabled(on)).await?.map_err(String::from)
}

#[tauri::command]
pub async fn share_details(game: String, quality: Option<String>, mods: Option<String>, app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let name = game_name(&game);
        let ids: Vec<String> = collect(&app).into_iter().filter(|(_, r)| Some(r.game()) == name.as_deref()).map(|(id, _)| id).collect();
        share(&app).set_details(&game, quality.as_deref(), mods.as_deref(), &ids)
    })
    .await?
    .map_err(String::from)
}

/// Una prueba de solo jugar, lista para decidir si se publica.
#[derive(Serialize)]
pub struct Look {
    /// Qué impide compararla; con esto no se puede publicar.
    why: Option<&'static str>,
    setup: profiles::GameSetup,
    fps: Option<f32>,
    settings: Option<BTreeMap<String, String>>,
    /// Son los que tiene el juego ahora: la prueba es anterior a que se guardaran.
    now: bool,
    public: bool,
    /// Ya salió de este PC.
    sent: bool,
    /// Compartir está activado.
    enabled: bool,
}

fn session(app: &AppHandle, id: &str) -> Result<GameSession, &'static str> {
    app.state::<SessionState>().store.all_sessions().into_iter().find(|s| s.id == id).ok_or("invalid_value")
}

fn settings_of(app: &AppHandle, s: &GameSession, game: Option<&str>) -> (Option<BTreeMap<String, String>>, bool) {
    match s.played.as_ref().and_then(|p| p.settings.clone()) {
        Some(x) => (Some(x), false),
        None => {
            let now = crate::gamefiles::snapshot(share(app).root, &s.game_exe, game);
            let some = now.is_some();
            (now, some)
        }
    }
}

#[tauri::command]
pub async fn share_look(id: String, game: Option<String>, app: AppHandle) -> Result<Look, String> {
    blocking(move || {
        let s = session(&app, &id)?;
        let saved = share(&app).load();
        let (settings, now) = settings_of(&app, &s, game.as_deref());
        let played = s.played.clone().unwrap_or_default();
        Ok(Look {
            why: unfit(&s),
            setup: played.setup,
            fps: play_fps(&s),
            settings,
            now,
            public: played.public,
            sent: saved.sent.get(&format!("test:{id}")).is_some_and(|e| !e.pending),
            enabled: saved.consent() == Some(true),
        })
    })
    .await?
}

/// Publica esa prueba con lo que el usuario contó y los ajustes del juego, o deja de publicarla.
#[tauri::command]
pub async fn share_publish(id: String, game: Option<String>, setup: profiles::GameSetup, on: bool, app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let x = share(&app);
        if net::share_url().is_none() {
            return Err("not_allowed".into());
        }
        if x.load().consent() != Some(true) {
            return Err("share_need".into());
        }
        if !setup.valid() || [&setup.quality, &setup.upscale, &setup.mods].into_iter().any(Option::is_none) {
            return Err("share_setup".into());
        }
        let mut s = session(&app, &id)?;
        if unfit(&s).is_some() {
            return Err("share_unfit".into());
        }
        let settings = settings_of(&app, &s, game.as_deref()).0;
        let played = s.played.get_or_insert_with(Default::default);
        (played.setup, played.settings, played.public) = (setup, settings, on);
        let store = &app.state::<SessionState>().store;
        store.save_session(&s).map_err(|_| "failed")?;
        let key = format!("test:{id}");
        let hw = hardware(store.load_vr_settings().headset);
        let r = from_play(&s, "", &hw).ok_or("share_unfit")?;
        x.again(&key)?;
        match x.run(vec![(key, Shared::Play(r))], |token, r| r.post(token))? {
            0 => Err("share_refused".into()),
            _ => Ok(()),
        }
    })
    .await?
}

/// Envía lo pendiente si el usuario dio permiso. Devuelve cuántos resultados salieron.
#[tauri::command]
pub async fn share_run(app: AppHandle) -> Result<usize, String> {
    blocking(move || {
        let s = share(&app);
        if net::share_url().is_none() || s.load().consent() != Some(true) {
            return Ok(0);
        }
        s.run(collect(&app), |token, r| r.post(token))
    })
    .await?
}

#[tauri::command]
pub async fn share_forget(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let s = share(&app);
        s.forget(net::share_delete)?;
        Ok(Profiles::new(&s.root).clear_votes()?)
    })
    .await?
}

/// «Me funcionó» o no, de un perfil que salió de la comunidad y ya se probó aquí.
#[tauri::command]
pub async fn share_vote(id: String, ok: bool, app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let s = share(&app);
        let saved = s.load();
        if saved.consent() != Some(true) || saved.token.is_empty() {
            return Err("share_off".into());
        }
        let book = Profiles::new(&s.root);
        let p = book.get(&id).ok_or("invalid_value")?;
        let from = p.from.as_ref().ok_or("invalid_value")?;
        if !profiles::tested(&p, &app.state::<SessionState>().store.list_sessions(&p.game)) {
            return Err("not_tested".into());
        }
        let body = serde_json::json!({ "kind": from.kind, "combo": from.combo, "ok": ok });
        net::share_post("votes", &saved.token, &serde_json::to_vec(&body).map_err(|_| "failed")?)?;
        Ok(book.set_vote(&id, ok)?)
    })
    .await?
}

#[tauri::command]
pub async fn community(app: AppHandle) -> Result<Community, String> {
    blocking(move || {
        let p = published(&share(&app).root)?;
        Ok(Community { gpu: short_name(&crate::sampler::gpu_info().0), updated: p.updated, pcs: p.pcs, rows: p.rows, play: p.play })
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::Point;
    use std::cell::RefCell;

    fn setup() -> ObsSetup {
        serde_json::from_value(serde_json::json!({
            "video": {"base": [1920, 1080], "output": [1664, 936], "fps": 60},
            "encodes": [
                {"target": "main", "name": "", "encoder": "obs_nvenc_h264_tex", "family": "nvenc", "preset": "p3", "bitrate_kbps": 6000, "tune": null, "profile": null, "multipass": false, "lookahead": false, "sends": 1, "editable": true},
                {"target": "vertical", "name": "Mi canal secreto", "encoder": "obs_nvenc_h264_tex", "family": "nvenc", "preset": "p2", "bitrate_kbps": 3000, "tune": null, "profile": null, "multipass": false, "lookahead": false, "sends": 1, "editable": true}
            ]
        }))
        .unwrap()
    }

    fn live(id: &str, game: Option<&str>) -> LiveReport {
        let point = |i: u32| Point { t: i * 10, fps: Some(if i < 5 { 40.0 } else { 90.0 }), lag: Some(0.2), skipped: Some(0.0), vram: Some(80.0), gpu: Some(91.26), scene: Some("Escena privada".into()), ..Default::default() };
        LiveReport { id: id.into(), started: "2026-12-30T10:00:00".into(), duration_s: 1200, game: game.map(Into::into), setup: Some(setup()), points: (0..120).map(point).collect(), hitches: None }
    }

    fn hw() -> Hardware {
        Hardware { gpu: "RTX 3070 Ti".into(), vram_gb: Some(8), cpu: Some("Ryzen 9 7950X3D".into()), ram_gb: Some(32), headset: Some("quest2".into()) }
    }

    fn on(dir: &Path) -> Share {
        let s = Share { root: dir.into() };
        s.set_enabled(true).unwrap();
        s
    }

    #[test]
    fn names_are_short_and_equal_everywhere() {
        for (long, short) in [
            ("NVIDIA GeForce RTX 3070 Ti", "RTX 3070 Ti"),
            ("NVIDIA GeForce RTX 4070 Laptop GPU", "RTX 4070 Laptop GPU"),
            ("AMD Radeon RX 7800 XT", "RX 7800 XT"),
            ("AMD Radeon(TM) Graphics", "Radeon Graphics"),
            ("Intel(R) Arc(TM) A770 Graphics", "Arc A770 Graphics"),
            ("AMD Ryzen 9 7950X3D 16-Core Processor", "Ryzen 9 7950X3D"),
            ("Intel(R) Core(TM) i7-10700K CPU @ 3.80GHz", "i7-10700K"),
        ] {
            assert_eq!(short_name(long), short, "{long}");
        }
    }

    #[test]
    fn only_games_and_without_folders() {
        assert_eq!(game_name(r"C:\Users\Ana\Juegos\RE4.exe").as_deref(), Some("re4.exe"));
        for bad in ["chrome.exe", "OBS64.exe", "juego", ".exe", "a<b>.exe", ""] {
            assert_eq!(game_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn record_has_exactly_the_agreed_fields() {
        let r = from_live(&live("1", Some("RE4.exe")), "ab", &hw(), Told { quality: Some(&"high".into()), mods: None }).unwrap();
        assert_eq!((r.height, r.fps, r.vertical, r.game_low, r.gpu_pct), (936, 60, true, Some(90.0), Some(91.3)));
        // Sin VR no se dicen las gafas.
        assert_eq!((r.vr, r.headset.clone(), r.minutes), (false, None, 20));
        let v = serde_json::to_value(&r).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["bitrate", "cpu", "family", "fps", "game", "game_fps", "game_low", "gpu", "gpu_pct", "headset", "height", "lag", "minutes", "mods", "preset", "quality", "ram_gb", "rid", "skipped", "vertical", "vr", "vram_gb", "vram_pct"]);
        let text = v.to_string();
        for private in ["secreto", "privada", "2026"] {
            assert!(!text.contains(private), "{private}");
        }
    }

    #[test]
    fn weak_results_are_left_out() {
        assert!(from_live(&LiveReport { duration_s: 300, ..live("1", Some("re4.exe")) }, "", &hw(), Told::default()).is_none());
        assert!(from_live(&live("1", None), "", &hw(), Told::default()).is_none());
        assert!(from_live(&LiveReport { setup: None, ..live("1", Some("re4.exe")) }, "", &hw(), Told::default()).is_none());
        let mut blind = live("1", Some("re4.exe"));
        blind.points.iter_mut().for_each(|p| p.lag = None);
        assert!(from_live(&blind, "", &hw(), Told::default()).is_none());
    }

    #[test]
    fn nothing_leaves_without_permission() {
        let dir = tempfile::tempdir().unwrap();
        let s = Share { root: dir.path().into() };
        let all = || Share::records(&[live("1", Some("re4.exe"))], &[], &s.load(), &hw());
        let never = |_: &str, _: &Shared| -> Result<(), String> { panic!("no debía enviar") };
        assert_eq!(all().len(), 1);
        assert_eq!(s.run(all(), never), Ok(0));
        s.set_enabled(true).unwrap();
        s.set_enabled(false).unwrap();
        assert_eq!(s.run(all(), never), Ok(0));
    }

    #[test]
    fn sends_once_retries_and_corrects_the_same_result() {
        let dir = tempfile::tempdir().unwrap();
        let s = on(dir.path());
        let lives = [live("2", Some("re4.exe")), live("1", Some("re4.exe"))];
        let all = || Share::records(&lives, &[], &s.load(), &hw());
        assert_eq!(s.run(all(), |_, _| Err("network".into())), Err("network".to_string()));
        let seen = RefCell::new(Vec::new());
        let post = |token: &str, r: &Shared| {
            assert_eq!(token.len(), 32);
            let Shared::Stream(r) = r else { panic!("era de directo") };
            seen.borrow_mut().push((r.rid.clone(), r.quality.clone()));
            Ok(())
        };
        assert_eq!(s.run(all(), post), Ok(2));
        assert_eq!(s.run(all(), post), Ok(0));
        s.set_details("RE4.exe", Some("high"), Some("none"), &["live:2".into(), "live:1".into()]).unwrap();
        assert_eq!(s.run(all(), post), Ok(1));
        let seen = seen.into_inner();
        assert_ne!(seen[0].0, seen[1].0);
        assert_eq!(seen[2], (seen[0].0.clone(), Some("high".into())));
        assert_eq!(s.set_details("re4.exe", Some("god"), None, &[]), Err("invalid_value"));
    }

    #[test]
    fn a_rejected_result_does_not_block_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let s = on(dir.path());
        let all = || Share::records(&[live("2", Some("a.exe")), live("1", Some("b.exe"))], &[], &s.load(), &hw());
        let post = |_: &str, r: &Shared| if r.game() == "a.exe" { Err("rejected".to_string()) } else { Ok(()) };
        assert_eq!(s.run(all(), post), Ok(1));
        assert_eq!(s.run(all(), |_, _| panic!("ya está")), Ok(0));
    }

    #[test]
    fn forgetting_deletes_first_and_then_stops() {
        let dir = tempfile::tempdir().unwrap();
        let s = on(dir.path());
        let token = s.load().token;
        // Sin internet no se da por borrado.
        assert!(s.forget(|_| Err("network".into())).is_err());
        assert_eq!(s.load().token, token);
        s.forget(|t| { assert_eq!(t, token); Ok(()) }).unwrap();
        let after = s.load();
        assert_eq!((after.enabled, after.token.as_str(), after.sent.len()), (Some(false), "", 0));
    }

    #[test]
    fn published_data_is_checked() {
        let row = |pcs: u32, height: u32| format!(r#"{{"game":"re4.exe","gpu":"RTX 3070 Ti","vr":false,"height":{height},"fps":60,"vertical":true,"pcs":{pcs},"stable":2,"game_fps":90,"bitrate":6000,"family":"nvenc","preset":"p3","quality":null}}"#);
        let body = format!(r#"{{"v":1,"updated":"2027-01-10","pcs":9,"rows":[{},{},{}]}}"#, row(3, 936), row(1, 936), row(5, 9));
        assert_eq!(parse_published(body.as_bytes()).unwrap().rows.len(), 1);
        assert!(parse_published(b"404: Not Found").is_none());
    }

    /// Contra el receptor de verdad: compilar con `SHARE_TEST_URL`. Envía un resultado inventado y lo borra.
    #[test]
    #[ignore]
    fn live_remote_receiver() {
        let dir = tempfile::tempdir().unwrap();
        let s = on(dir.path());
        let all = Share::records(&[live("1", Some("prueba-interna.exe"))], &[], &s.load(), &hw());
        assert_eq!(s.run(all, |t, r| r.post(t)), Ok(1));
        assert_eq!(net::share_post("results", &s.load().token, b"{}"), Err("rejected".to_string()));
        s.forget(net::share_delete).unwrap();
    }

    fn play_test(outputs: Option<Vec<String>>) -> GameSession {
        use crate::stats::SeriesStats;
        let st = |avg: f32, p95: f32| Some(SeriesStats { avg, p95, max: p95, n: 150 });
        let mut summary: crate::rules::SessionSummary = serde_json::from_value(serde_json::json!({
            "mode": "FlatOff", "vram_pct": null, "encoder_pct": null, "obs_dropped_pct": null, "obs_skipped_pct": null, "obs_output_fps": null,
            "obs_encoder": null, "vr_streamer_encode_pct": null, "game_fps": null, "headset": null
        }))
        .unwrap();
        summary.game_fps = st(92.34, 110.0);
        summary.detail.game_frametime_ms = st(10.8, 12.5);
        summary.obs_outputs = outputs;
        GameSession {
            id: "p1".into(),
            game_exe: "RE4.exe".into(),
            mode: Mode::FlatOff,
            started_at: "2026-12-31T10:00:00".into(),
            duration_s: 150,
            incomplete: false,
            summary,
            recommendations: vec![],
            obs_setup: Some(setup()),
            played: Some(crate::profiles::Played {
                profile: Some("perfil-secreto".into()),
                setup: crate::profiles::GameSetup { quality: Some("high".into()), upscale: Some("quality".into()), framegen: false, mods: Some("none".into()) },
                screen: Some((2560, 1440)),
                nvidia: None,
                settings: Some([("vsync".to_string(), "on".to_string())].into()),
                public: false,
            }),
        }
    }

    #[test]
    fn play_tests_have_exactly_the_agreed_fields() {
        let r = from_play(&play_test(Some(vec![])), "ab", &hw()).unwrap();
        assert_eq!((r.width, r.height, r.game_fps, r.game_low, r.headset.clone()), (2560, 1440, 92.3, Some(80.0), None));
        let v = serde_json::to_value(Shared::Play(r)).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["cpu", "framegen", "game", "game_fps", "game_low", "gpu", "gpu_pct", "headset", "height", "minutes", "mods", "public", "quality", "ram_gb", "rid", "settings", "upscale", "vr", "vram_gb", "vram_pct", "width"]);
        // Los ajustes del juego solo salen con lo que el usuario publica.
        assert_eq!((&v["public"], &v["settings"]), (&false.into(), &serde_json::Value::Null));
        let mut open = play_test(None);
        open.played.as_mut().unwrap().public = true;
        assert_eq!(from_play(&open, "", &hw()).unwrap().settings.unwrap()["vsync"], "on");
        for private in ["secreto", "2026"] {
            assert!(!v.to_string().contains(private), "{private}");
        }
    }

    #[test]
    fn play_tests_that_cannot_be_compared_stay_here() {
        assert!(from_play(&play_test(None), "", &hw()).is_some());
        // OBS transmitiendo, sin describir el juego, sin tamaño, corta o en modo directo.
        assert!(from_play(&play_test(Some(vec!["stream".into()])), "", &hw()).is_none());
        let base = || play_test(Some(vec![]));
        let mut vague = base();
        vague.played.as_mut().unwrap().setup.mods = None;
        let mut blind = base();
        blind.played.as_mut().unwrap().screen = None;
        let mut capped = base();
        capped.played.as_mut().unwrap().nvidia = serde_json::from_str(r#"{"limit":60,"vsync":"app"}"#).unwrap();
        for s in [vague, blind, capped, GameSession { played: None, ..base() }, GameSession { duration_s: 60, ..base() }, GameSession { mode: Mode::FlatStream, ..base() }] {
            assert!(from_play(&s, "", &hw()).is_none());
        }
    }

    #[test]
    fn says_why_a_test_cannot_be_compared() {
        assert_eq!(unfit(&play_test(None)), None);
        assert_eq!(unfit(&GameSession { duration_s: 60, ..play_test(None) }), Some("short"));
        assert_eq!(unfit(&GameSession { mode: Mode::FlatStream, ..play_test(None) }), Some("stream"));
        assert_eq!(unfit(&play_test(Some(vec!["replay".into()]))), Some("obs"));
        // Sin contar cómo se jugó no se envía, pero eso se puede completar después.
        let mut vague = play_test(None);
        vague.played.as_mut().unwrap().setup = Default::default();
        assert_eq!((unfit(&vague), from_play(&vague, "", &hw())), (None, None));
    }

    #[test]
    fn publishing_sends_it_again_with_the_same_id() {
        let dir = tempfile::tempdir().unwrap();
        let s = on(dir.path());
        let seen = RefCell::new(Vec::new());
        let go = |public: bool| {
            let mut p = play_test(None);
            p.played.as_mut().unwrap().public = public;
            s.again("test:p1").unwrap();
            s.run(vec![("test:p1".into(), Shared::Play(from_play(&p, "", &hw()).unwrap()))], |_, r| {
                let Shared::Play(r) = r else { panic!() };
                seen.borrow_mut().push((r.rid.clone(), r.public));
                Ok(())
            })
        };
        assert_eq!((go(false), go(true)), (Ok(1), Ok(1)));
        let seen = seen.into_inner();
        assert_eq!((seen[0].0 == seen[1].0, seen[0].1, seen[1].1), (true, false, true));
    }

    #[test]
    fn old_permission_does_not_cover_new_data() {
        let dir = tempfile::tempdir().unwrap();
        let s = Share { root: dir.path().into() };
        std::fs::write(s.file(), r#"{"enabled":true,"token":"00000000000000000000000000000000","sent":{}}"#).unwrap();
        assert_eq!(s.load().consent(), None);
        assert_eq!(s.run(Share::records(&[], &[play_test(None)], &s.load(), &hw()), |_, _| panic!("no debía enviar")), Ok(0));
        s.set_enabled(true).unwrap();
        assert_eq!(s.load().consent(), Some(true));
        // Quien dijo que no, no vuelve a ser preguntado.
        std::fs::write(s.file(), r#"{"enabled":false}"#).unwrap();
        assert_eq!(s.load().consent(), Some(false));
    }

    #[test]
    fn published_data_from_before_play_tests_still_works() {
        let row = r#"{"game":"re4.exe","gpu":"RTX 3070 Ti","vr":false,"width":2560,"height":1440,"quality":"high","upscale":"quality","framegen":false,"mods":"none","pcs":3,"game_fps":90,"game_low":null,"gpu_pct":97,"up":1,"down":0}"#;
        let bad = row.replace("\"none\"", "\"<b>\"");
        let p = parse_published(format!(r#"{{"v":1,"updated":"2027-01-10","pcs":9,"rows":[],"play":[{row},{bad}]}}"#).as_bytes()).unwrap();
        assert_eq!(p.play.len(), 1);
        assert_eq!(parse_published(br#"{"v":1,"updated":"2027-01-10","pcs":0,"rows":[]}"#).unwrap().play, []);
    }

    /// Con `node servidor/local.mjs 8787` en marcha: envía, opina y borra de verdad, con datos inventados.
    #[test]
    #[ignore]
    fn live_local_receiver() {
        let dir = tempfile::tempdir().unwrap();
        let pcs: Vec<Share> = (0..3).map(|i| on(&dir.path().join(i.to_string()))).collect();
        for s in &pcs {
            let all = Share::records(&[live("1", Some("re4.exe"))], &[play_test(Some(vec![]))], &s.load(), &hw());
            assert_eq!(s.run(all, |t, r| r.post(t)), Ok(2));
        }
        let summary = || parse_published(&net::share_get_summary().unwrap()).unwrap();
        println!("{:?}", summary());
        assert_eq!((summary().pcs, summary().rows[0].stable, summary().play[0].pcs), (3, 3, 3));
        let vote = |combo: &str| net::share_post("votes", &pcs[1].load().token, serde_json::json!({"kind": "play", "combo": combo, "ok": true}).to_string().as_bytes());
        assert_eq!(vote("re4.exe|RTX 3070 Ti|0|2560|1440|high|quality|0|none"), Ok(()));
        assert_eq!(vote("re4.exe|RTX 3070 Ti|0|640|480|high|quality|0|none"), Err("rejected".to_string()));
        assert_eq!(summary().play[0].up, 1);
        // Lo publicado a propósito se ve con un solo equipo y lleva los ajustes del juego.
        let mut mine = play_test(None);
        (mine.id, mine.game_exe) = ("p2".into(), "otro.exe".into());
        mine.played.as_mut().unwrap().public = true;
        assert_eq!(pcs[0].run(Share::records(&[], &[mine], &pcs[0].load(), &hw()), |t, r| r.post(t)), Ok(1));
        let found = summary().play.into_iter().find(|r| r.game == "otro.exe").unwrap();
        assert_eq!((found.pcs, found.settings.unwrap()["vsync"].as_str()), (1, "on"));
        pcs[0].forget(net::share_delete).unwrap();
        assert_eq!((summary().pcs, summary().rows.len(), summary().play.len()), (2, 0, 0));
        println!("este PC: {:?}", hardware(None));
    }
}
