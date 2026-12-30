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
use crate::rules::Mode;
use crate::store::{write_json_atomic, GameSession};
use crate::timeline::{LiveReport, Timeline};

const MIN_LIVE_S: u32 = 600;
const MIN_TEST_S: u32 = 120;
/// Envíos por pasada: el receptor admite 20 por minuto y 60 al día.
const PER_RUN: usize = 10;
const CACHE_S: u64 = 12 * 3600;
const MAX_ROWS: usize = 5000;
const QUALITIES: [&str; 4] = ["low", "medium", "high", "ultra"];
/// Pueden estar en primer plano durante un directo y no son juegos.
const NOT_GAMES: [&str; 14] = [
    "obs64.exe", "explorer.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe", "discord.exe",
    "vesktop.exe", "spotify.exe", "steamwebhelper.exe", "streamer-tuner-tool.exe", "applicationframehost.exe", "vlc.exe",
];

/// Todo lo que se envía, ni un campo más. El receptor comprueba lo mismo.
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
fn game_name(exe: &str) -> Option<String> {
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

fn record(rid: &str, game: &str, setup: &ObsSetup, m: Measured, hw: &Hardware, quality: Option<&String>) -> Option<Record> {
    let video = setup.video.as_ref()?;
    let main = setup.encodes.iter().find(|e| e.target == "main")?;
    if main.family == Family::Other || hw.gpu.is_empty() {
        return None;
    }
    let pct = |v: Option<f32>| v.map(|v| tenth(v.clamp(0.0, 100.0)));
    let fps = |v: Option<f32>| v.filter(|v| (1.0..=1000.0).contains(v)).map(tenth);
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
        quality: quality.cloned(),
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

fn from_live(r: &LiveReport, rid: &str, hw: &Hardware, quality: Option<&String>) -> Option<Record> {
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
    record(rid, r.game.as_deref()?, setup, m, hw, quality)
}

fn from_test(s: &GameSession, rid: &str, hw: &Hardware, quality: Option<&String>) -> Option<Record> {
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
    record(rid, &s.game_exe, setup, m, hw, quality)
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
    /// Clave al azar de este equipo: solo sirve para corregir o borrar lo enviado desde aquí.
    token: String,
    /// Por programa, en minúsculas.
    quality: BTreeMap<String, String>,
    sent: BTreeMap<String, Sent>,
}

fn random_hex(bytes: usize) -> Result<String, &'static str> {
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
    fn records(lives: &[LiveReport], tests: &[GameSession], saved: &Saved, hw: &Hardware) -> Vec<(String, Record)> {
        let rid = |id: &str| saved.sent.get(id).map(|s| s.rid.clone()).unwrap_or_default();
        let quality = |exe: &str| saved.quality.get(&game_name(exe)?);
        let mut out: Vec<(String, Record)> = Vec::new();
        for r in lives {
            let id = format!("live:{}", r.id);
            out.extend(from_live(r, &rid(&id), hw, r.game.as_deref().and_then(quality)).map(|x| (id, x)));
        }
        for s in tests {
            let id = format!("test:{}", s.id);
            out.extend(from_test(s, &rid(&id), hw, quality(&s.game_exe)).map(|x| (id, x)));
        }
        out
    }

    /// Envía lo que falte. Para en el primer fallo y lo intenta otra vez más tarde.
    fn run(&self, all: Vec<(String, Record)>, post: impl Fn(&str, &Record) -> Result<(), String>) -> Result<usize, String> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut saved = self.load();
        if saved.enabled != Some(true) || saved.token.is_empty() {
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
            r.rid = match entry {
                Some(e) => e.rid,
                None => random_hex(8)?,
            };
            // Se apunta antes de enviar: si se corta a medias, el reintento no crea un duplicado.
            saved.sent.insert(id.clone(), Sent { rid: r.rid.clone(), pending: true });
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

    fn set_enabled(&self, on: bool) -> Result<(), &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.load();
        if on && s.token.is_empty() {
            s.token = random_hex(16)?;
        }
        s.enabled = Some(on);
        self.save(&s)
    }

    fn set_quality(&self, game: &str, quality: Option<&str>, ids: &[String]) -> Result<(), &'static str> {
        let game = game_name(game).ok_or("invalid_value")?;
        if quality.is_some_and(|q| !QUALITIES.contains(&q)) {
            return Err("invalid_value");
        }
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.load();
        match quality {
            Some(q) => s.quality.insert(game, q.into()),
            None => s.quality.remove(&game),
        };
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
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Published {
    v: u32,
    updated: String,
    pcs: u32,
    rows: Vec<Row>,
}

fn parse_published(body: &[u8]) -> Option<Published> {
    let mut p: Published = serde_json::from_slice(body).ok()?;
    p.rows.retain(|r| r.pcs >= 3 && r.stable <= r.pcs && (240..=4320).contains(&r.height) && (10..=240).contains(&r.fps));
    p.rows.truncate(MAX_ROWS);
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
    sent: usize,
    quality: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct Community {
    /// Gráfica de este equipo, escrita igual que en `rows`.
    gpu: String,
    updated: String,
    pcs: u32,
    rows: Vec<Row>,
}

fn share(app: &AppHandle) -> Share {
    Share { root: app.state::<SessionState>().store.root().to_path_buf() }
}

fn collect(app: &AppHandle) -> Vec<(String, Record)> {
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
            enabled: s.enabled,
            sent: s.sent.values().filter(|e| !e.pending).count(),
            quality: s.quality,
        }
    })
    .await
}

/// Lo que se enviaría ahora, tal cual. No envía nada.
#[tauri::command]
pub async fn share_preview(app: AppHandle) -> Result<Vec<Record>, String> {
    blocking(move || collect(&app).into_iter().take(3).map(|(_, r)| r).collect()).await
}

#[tauri::command]
pub async fn share_set(on: bool, app: AppHandle) -> Result<(), String> {
    blocking(move || share(&app).set_enabled(on)).await?.map_err(String::from)
}

#[tauri::command]
pub async fn share_quality(game: String, quality: Option<String>, app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let name = game_name(&game);
        let ids: Vec<String> = collect(&app).into_iter().filter(|(_, r)| Some(&r.game) == name.as_ref()).map(|(id, _)| id).collect();
        share(&app).set_quality(&game, quality.as_deref(), &ids)
    })
    .await?
    .map_err(String::from)
}

/// Envía lo pendiente si el usuario dio permiso. Devuelve cuántos resultados salieron.
#[tauri::command]
pub async fn share_run(app: AppHandle) -> Result<usize, String> {
    blocking(move || {
        let s = share(&app);
        if net::share_url().is_none() || s.load().enabled != Some(true) {
            return Ok(0);
        }
        s.run(collect(&app), |token, r| net::share_post(token, &serde_json::to_vec(r).map_err(|_| "failed")?))
    })
    .await?
}

#[tauri::command]
pub async fn share_forget(app: AppHandle) -> Result<(), String> {
    blocking(move || share(&app).forget(net::share_delete)).await?
}

#[tauri::command]
pub async fn community(app: AppHandle) -> Result<Community, String> {
    blocking(move || {
        let p = published(&share(&app).root)?;
        Ok(Community { gpu: short_name(&crate::sampler::gpu_info().0), updated: p.updated, pcs: p.pcs, rows: p.rows })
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
        LiveReport { id: id.into(), started: "2026-12-30T10:00:00".into(), duration_s: 1200, game: game.map(Into::into), setup: Some(setup()), points: (0..120).map(point).collect() }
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
        let r = from_live(&live("1", Some("RE4.exe")), "ab", &hw(), Some(&"high".into())).unwrap();
        assert_eq!((r.height, r.fps, r.vertical, r.game_low, r.gpu_pct), (936, 60, true, Some(90.0), Some(91.3)));
        // Sin VR no se dicen las gafas.
        assert_eq!((r.vr, r.headset.clone(), r.minutes), (false, None, 20));
        let v = serde_json::to_value(&r).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["bitrate", "cpu", "family", "fps", "game", "game_fps", "game_low", "gpu", "gpu_pct", "headset", "height", "lag", "minutes", "preset", "quality", "ram_gb", "rid", "skipped", "vertical", "vr", "vram_gb", "vram_pct"]);
        let text = v.to_string();
        for private in ["secreto", "privada", "2026"] {
            assert!(!text.contains(private), "{private}");
        }
    }

    #[test]
    fn weak_results_are_left_out() {
        assert!(from_live(&LiveReport { duration_s: 300, ..live("1", Some("re4.exe")) }, "", &hw(), None).is_none());
        assert!(from_live(&live("1", None), "", &hw(), None).is_none());
        assert!(from_live(&LiveReport { setup: None, ..live("1", Some("re4.exe")) }, "", &hw(), None).is_none());
        let mut blind = live("1", Some("re4.exe"));
        blind.points.iter_mut().for_each(|p| p.lag = None);
        assert!(from_live(&blind, "", &hw(), None).is_none());
    }

    #[test]
    fn nothing_leaves_without_permission() {
        let dir = tempfile::tempdir().unwrap();
        let s = Share { root: dir.path().into() };
        let all = || Share::records(&[live("1", Some("re4.exe"))], &[], &s.load(), &hw());
        let never = |_: &str, _: &Record| -> Result<(), String> { panic!("no debía enviar") };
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
        let post = |token: &str, r: &Record| {
            assert_eq!(token.len(), 32);
            seen.borrow_mut().push((r.rid.clone(), r.quality.clone()));
            Ok(())
        };
        assert_eq!(s.run(all(), post), Ok(2));
        assert_eq!(s.run(all(), post), Ok(0));
        s.set_quality("RE4.exe", Some("high"), &["live:2".into(), "live:1".into()]).unwrap();
        assert_eq!(s.run(all(), post), Ok(1));
        let seen = seen.into_inner();
        assert_ne!(seen[0].0, seen[1].0);
        assert_eq!(seen[2], (seen[0].0.clone(), Some("high".into())));
        assert_eq!(s.set_quality("re4.exe", Some("god"), &[]), Err("invalid_value"));
    }

    #[test]
    fn a_rejected_result_does_not_block_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let s = on(dir.path());
        let all = || Share::records(&[live("2", Some("a.exe")), live("1", Some("b.exe"))], &[], &s.load(), &hw());
        let post = |_: &str, r: &Record| if r.game == "a.exe" { Err("rejected".to_string()) } else { Ok(()) };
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
        let post = |t: &str, r: &Record| net::share_post(t, &serde_json::to_vec(r).unwrap());
        assert_eq!(s.run(all, post), Ok(1));
        assert_eq!(net::share_post(&s.load().token, b"{}"), Err("rejected".to_string()));
        s.forget(net::share_delete).unwrap();
    }

    /// Con `node servidor/local.mjs 8787` en marcha: envía y borra de verdad, con datos inventados.
    #[test]
    #[ignore]
    fn live_local_receiver() {
        let dir = tempfile::tempdir().unwrap();
        let pcs: Vec<Share> = (0..3).map(|i| on(&dir.path().join(i.to_string()))).collect();
        let post = |t: &str, r: &Record| net::share_post(t, &serde_json::to_vec(r).unwrap());
        for s in &pcs {
            let all = Share::records(&[live("1", Some("re4.exe"))], &[], &s.load(), &hw());
            assert_eq!(s.run(all, post), Ok(1));
        }
        let summary = || parse_published(&net::share_get_summary().unwrap()).unwrap();
        println!("{:?}", summary());
        assert_eq!((summary().pcs, summary().rows[0].stable), (3, 3));
        pcs[0].forget(net::share_delete).unwrap();
        assert_eq!((summary().pcs, summary().rows.len()), (2, 0));
        assert_eq!(net::share_post(&pcs[1].load().token, b"{}"), Err("rejected".to_string()));
        println!("este PC: {:?}", hardware(None));
    }
}
