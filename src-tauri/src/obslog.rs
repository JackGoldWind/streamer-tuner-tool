//! Historial de directos: lo que OBS deja escrito en sus registros al terminar cada salida.
//! De las líneas con direcciones solo se usa el nombre de la salida; nunca se devuelve el texto.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{Duration, NaiveDateTime, NaiveTime};
use serde::Serialize;

use crate::winlog::ObsFailure;

/// Una reconexión dentro de este margen sigue siendo el mismo directo.
const SAME_STREAM_S: i64 = 120;
const MAX_STREAMS: usize = 10;
const MAX_LOGS: usize = 40;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct OutputResult {
    /// `stream`, `multi` o `v_stream`, como en `OutputRef`.
    pub id: &'static str,
    pub name: String,
    pub frames: u64,
    /// Frames que OBS no llegó a dibujar a tiempo.
    pub lagged_pct: f32,
    /// Frames que no cupieron por la red.
    pub dropped_pct: f32,
    /// Cortes de conexión que no pidió el usuario.
    pub cuts: u32,
    #[serde(skip)]
    lagged: u64,
    #[serde(skip)]
    dropped: u64,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Ok,
    /// Sigue en marcha.
    Live,
    /// El registro se corta sin que OBS terminara.
    Lost,
    /// Igual, y Windows anotó que OBS se colgó.
    Hang,
    /// Igual, y Windows anotó que OBS falló.
    Crash,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct EncoderUsed {
    pub preset: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct StreamReport {
    /// Hora local, ISO sin zona.
    pub started: String,
    pub duration_s: i64,
    pub end: End,
    pub outputs: Vec<OutputResult>,
    pub skipped_pct: Option<f32>,
    pub main: Option<EncoderUsed>,
    pub vertical: Option<EncoderUsed>,
    /// Programa que más tiempo estuvo en la captura de juego.
    pub game: Option<String>,
}

struct Building {
    start: NaiveDateTime,
    end: NaiveDateTime,
    active: BTreeSet<String>,
    out: Vec<OutputResult>,
    skipped: Option<f32>,
    encoders: BTreeMap<String, EncoderUsed>,
    games: BTreeMap<String, i64>,
}

fn classify(output: &str) -> Option<(&'static str, String)> {
    let rest = |p: &str| output.strip_prefix(p).map(|r| r.trim_start_matches('_').to_string());
    if output == "adv_stream" || output == "simple_stream" {
        return Some(("stream", String::new()));
    }
    rest("aitum_multi_output")
        .map(|n| ("multi", n))
        .or_else(|| rest("vertical_canvas_stream").map(|n| ("v_stream", n)))
}

/// `open` + nombre + `close` + resto. El nombre puede llevar apóstrofos: manda `close`.
fn named<'a>(body: &'a str, open: &str, close: &str) -> Option<(&'a str, &'a str)> {
    body.strip_prefix(open)?.split_once(close)
}

fn first_number(s: &str) -> Option<u64> {
    s.trim().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn pct(part: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (part as f64 * 100.0 / total as f64) as f32 }
}

impl Building {
    fn new(now: NaiveDateTime) -> Self {
        Building {
            start: now,
            end: now,
            active: BTreeSet::new(),
            out: Vec::new(),
            skipped: None,
            encoders: BTreeMap::new(),
            games: BTreeMap::new(),
        }
    }

    fn output(&mut self, name: &str) -> Option<&mut OutputResult> {
        let (id, name) = classify(name)?;
        let at = self.out.iter().position(|o| o.id == id && o.name == name).unwrap_or_else(|| {
            self.out.push(OutputResult { id, name, ..Default::default() });
            self.out.len() - 1
        });
        Some(&mut self.out[at])
    }
}

/// El modo simple y el avanzado llaman distinto al mismo directo principal.
fn key(output: &str) -> String {
    output.replace("simple_stream", "adv_stream")
}

/// Directos de un registro. `start`: la fecha del nombre del archivo (dentro solo van las horas).
pub fn parse(text: &str, start: NaiveDateTime) -> Vec<StreamReport> {
    let mut done: Vec<Building> = Vec::new();
    let mut cur: Option<Building> = None;
    let mut now = start;
    let mut encoders: BTreeMap<String, EncoderUsed> = BTreeMap::new();
    let mut reading: Option<String> = None;
    let mut game: Option<(String, NaiveDateTime)> = None;

    for line in text.lines() {
        let Some((clock, body)) = line.split_once(": ") else { continue };
        let Ok(clock) = NaiveTime::parse_from_str(clock, "%H:%M:%S%.f") else { continue };
        let mut at = now.date().and_time(clock);
        // Solo hay horas: si el reloj retrocede mucho, ha pasado la medianoche.
        if at < now - Duration::hours(1) {
            at += Duration::days(1);
        }
        now = at;
        let body = body.trim_end();

        if let Some(enc) = &reading {
            if let Some((k, v)) = body.strip_prefix('\t').and_then(|l| l.split_once(':')) {
                let (e, v) = (encoders.entry(enc.clone()).or_default(), v.trim());
                match k.trim() {
                    "preset" => e.preset = Some(v.to_string()),
                    "bitrate" => e.bitrate_kbps = v.parse().ok(),
                    "width" => e.width = v.parse().ok(),
                    "height" => e.height = v.parse().ok(),
                    _ => {}
                }
                continue;
            }
            reading = None;
        }
        if let Some(head) = body.strip_suffix("'] settings:") {
            let name = head.rsplit_once('\'').map_or(head, |(_, n)| n).to_string();
            encoders.insert(name.clone(), EncoderUsed::default());
            reading = Some(name);
            continue;
        }

        // Captura de juego: cuánto tiempo estuvo enganchado cada programa.
        let hook = body.split_once("] attempting to hook process: ").map(|(_, p)| p.trim().to_string());
        let unhook = body.contains("] capture stopped") || (body.contains("] cannot capture ") && body.contains("blacklisted"));
        if hook.is_some() || unhook {
            count_game(&mut cur, &game, now);
            game = hook.map(|g| (g, now));
            continue;
        }

        let opens = if body.starts_with("==== Streaming Start") {
            Some("adv_stream")
        } else {
            named(body, "[rtmp stream: '", "'] ")
                .filter(|(_, r)| r.starts_with("Connection to ") && r.ends_with(" successful"))
                .map(|(n, _)| n)
        };
        if let Some(name) = opens.filter(|n| classify(n).is_some()) {
            if cur.as_ref().is_some_and(|c| c.active.is_empty() && now - c.end > Duration::seconds(SAME_STREAM_S)) {
                done.extend(cur.take());
            }
            let c = cur.get_or_insert_with(|| Building::new(now));
            c.active.insert(key(name));
            c.output(name);
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        if !c.active.is_empty() {
            c.end = now;
            c.encoders.clone_from(&encoders);
        }
        if let Some((name, rest)) = named(body, "[rtmp stream: '", "'] ") {
            if rest.starts_with("Disconnected from ") {
                if let Some(o) = c.output(name) {
                    o.cuts += 1;
                }
            }
        } else if let Some((name, rest)) = named(body, "Output '", "': ") {
            if rest == "stopping" {
                count_game(&mut cur, &game, now);
                game = game.map(|(g, _)| (g, now));
                if let Some(c) = cur.as_mut() {
                    c.active.remove(&key(name));
                }
            } else if let (Some(o), Some((what, n))) = (c.output(name), rest.rsplit_once(": ")) {
                let n = first_number(n).unwrap_or(0);
                if what == "Total frames output" {
                    o.frames += n;
                } else if what.contains("rendering lag") {
                    o.lagged += n;
                } else if what.contains("insufficient bandwidth") {
                    o.dropped += n;
                }
            }
        } else if body.contains("skipped frames due to encoding lag: ") && now - c.end < Duration::seconds(SAME_STREAM_S) {
            let nums = body.rsplit_once(": ").and_then(|(_, n)| n.split_once('/'));
            if let Some((a, b)) = nums.and_then(|(a, b)| Some((first_number(a)?, first_number(b)?))) {
                c.skipped = Some(c.skipped.unwrap_or(0.0).max(pct(a, b)));
            }
        }
    }
    count_game(&mut cur, &game, now);
    done.extend(cur);
    done.into_iter().map(finish).collect()
}

fn count_game(cur: &mut Option<Building>, game: &Option<(String, NaiveDateTime)>, now: NaiveDateTime) {
    if let (Some(c), Some((g, since))) = (cur.as_mut().filter(|c| !c.active.is_empty()), game) {
        *c.games.entry(g.clone()).or_default() += (now - (*since).max(c.start)).num_seconds();
    }
}

fn finish(mut c: Building) -> StreamReport {
    for o in &mut c.out {
        o.lagged_pct = pct(o.lagged, o.frames + o.dropped + o.lagged);
        o.dropped_pct = pct(o.dropped, o.frames + o.dropped);
    }
    let vertical = c.out.iter().any(|o| o.id == "v_stream");
    let main = ["advanced_video_stream", "simple_video_stream"].iter().find_map(|n| c.encoders.remove(*n));
    StreamReport {
        started: c.start.format("%Y-%m-%dT%H:%M:%S").to_string(),
        duration_s: (c.end - c.start).num_seconds(),
        end: if c.active.is_empty() { End::Ok } else { End::Lost },
        outputs: c.out,
        skipped_pct: c.skipped,
        main,
        vertical: c.encoders.remove("vertical_canvas_video_encoder").filter(|_| vertical),
        game: c.games.into_iter().filter(|(_, s)| *s >= 60).max_by_key(|(_, s)| *s).map(|(g, _)| g),
    }
}

/// Los últimos directos, del más reciente al más antiguo.
pub fn history(root: &Path, obs_running: bool, failures: &[ObsFailure]) -> Vec<StreamReport> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(root.join("logs"))
        .map(|d| d.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect())
        .unwrap_or_default();
    logs.sort(); // el nombre es la fecha
    let mut res = Vec::new();
    for (i, path) in logs.iter().rev().take(MAX_LOGS).enumerate() {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let Ok(start) = NaiveDateTime::parse_from_str(name, "%Y-%m-%d %H-%M-%S") else { continue };
        let Ok(bytes) = std::fs::read(path) else { continue };
        let mut found = parse(&String::from_utf8_lossy(&bytes), start);
        for s in found.iter_mut().filter(|s| s.end == End::Lost) {
            if i == 0 && obs_running {
                s.end = End::Live;
            } else if let Some(f) = failures.iter().find(|f| near(s, f.at)) {
                s.end = if f.hang { End::Hang } else { End::Crash };
            }
        }
        res.extend(found.into_iter().rev());
        if res.len() >= MAX_STREAMS {
            break;
        }
    }
    res.truncate(MAX_STREAMS);
    res
}

/// Windows lo anota al cerrarse el programa: un poco después de la última línea.
fn near(s: &StreamReport, at: NaiveDateTime) -> bool {
    let Ok(start) = NaiveDateTime::parse_from_str(&s.started, "%Y-%m-%dT%H:%M:%S") else { return false };
    let gap = at - (start + Duration::seconds(s.duration_s));
    gap > Duration::minutes(-2) && gap < Duration::minutes(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
23:00:00.000: [obs-nvenc: 'advanced_video_stream'] settings:
23:00:00.000: \tbitrate:      8000
23:00:00.000: \tpreset:       p4
23:00:00.000: \twidth:        1920
23:00:00.000: \theight:       1080
23:00:00.000:
23:00:01.000: ==== Streaming Start ===============================================
23:00:02.000: [rtmp stream: 'aitum_multi_output_YT'] Connecting to RTMP URL rtmp://SECRETO/live
23:00:02.500: [rtmp stream: 'aitum_multi_output_YT'] Connection to rtmp://SECRETO/live (::1) successful
23:00:03.000: [game-capture: 'G'] attempting to hook process: firefox.exe
23:00:03.100: [game-capture: 'G'] cannot capture firefox.exe due to being blacklisted
23:01:00.000: [game-capture: 'G'] attempting to hook process: P5R.exe
00:30:00.000: [rtmp stream: 'aitum_multi_output_YT'] Disconnected from rtmp://SECRETO/live
00:30:00.000: Output 'aitum_multi_output_YT': stopping
00:30:00.000: Output 'aitum_multi_output_YT': Total frames output: 900 (1000 attempted)
00:30:00.000: Output 'aitum_multi_output_YT': Number of dropped frames due to insufficient bandwidth/connection stalls: 100 (10.0%)
00:30:02.000: [rtmp stream: 'aitum_multi_output_YT'] Connection to rtmp://SECRETO/live (::1) successful
01:00:00.000: Output 'adv_stream': stopping
01:00:00.000: Output 'adv_stream': Total frames output: 980
01:00:00.000: Output 'adv_stream': Number of lagged frames due to rendering lag/stalls: 20 (2.0%)
01:00:00.100: ==== Streaming Stop ================================================
01:00:00.200: Output 'aitum_multi_output_YT': stopping
01:00:00.200: Output 'aitum_multi_output_YT': Total frames output: 1000
01:00:00.300: Video stopped, number of skipped frames due to encoding lag: 15/1000 (1.5%)
01:00:01.000: Output 'Replay Buffer': Total frames output: 5
";

    fn start() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-11-19 22-59-00", "%Y-%m-%d %H-%M-%S").unwrap()
    }

    #[test]
    fn reads_a_stream_across_midnight_and_a_reconnection() {
        let r = parse(LOG, start());
        assert_eq!(r.len(), 1);
        let s = &r[0];
        assert_eq!((s.started.as_str(), s.duration_s, s.end), ("2026-11-19T23:00:01", 7199, End::Ok));
        assert_eq!(s.game.as_deref(), Some("P5R.exe"));
        assert_eq!(s.skipped_pct, Some(1.5));
        assert_eq!(s.main.as_ref().unwrap().preset.as_deref(), Some("p4"));
        assert_eq!(s.main.as_ref().unwrap().width, Some(1920));
        assert_eq!(s.vertical, None);
        let show: Vec<_> = s.outputs.iter().map(|o| (o.id, o.name.as_str(), o.frames, o.lagged_pct, o.dropped_pct, o.cuts)).collect();
        assert_eq!(show, [("stream", "", 980, 2.0, 0.0, 0), ("multi", "YT", 1900, 0.0, 5.0, 1)]);
        assert!(!serde_json::to_string(&r).unwrap().contains("SECRETO"));
    }

    #[test]
    fn a_log_without_the_ending_is_lost_and_windows_says_why() {
        let cut = LOG.split("00:30:00.000: [rtmp").next().unwrap();
        let s = &parse(cut, start())[0];
        assert_eq!(s.end, End::Lost);
        assert!(s.outputs.iter().all(|o| o.frames == 0));
        let end = start() + Duration::minutes(2);
        assert!(near(s, end + Duration::seconds(30)));
        assert!(!near(s, end + Duration::hours(1)));
    }

    #[test]
    fn separate_streams_and_logs_without_any() {
        let one = "10:00:00.000: ==== Streaming Start ====\n10:05:00.000: Output 'adv_stream': stopping\n";
        assert_eq!(parse(&format!("{one}{}", one.replace("10:0", "10:3")), start()).len(), 2);
        assert!(parse("10:00:00.000: Output 'Replay Buffer': stopping\nbasura\n", start()).is_empty());
    }

    /// Manual, solo lee: `cargo test live_history -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_history() {
        let root = crate::obscfg::obs_root().unwrap();
        for s in history(&root, crate::obscfg::obs_running(), &crate::winlog::obs_failures(60)) {
            println!("{} {}s {:?} {:?} salto={:?} {:?} {:?}", s.started, s.duration_s, s.end, s.game, s.skipped_pct, s.main, s.vertical);
            for o in s.outputs {
                println!("   {} «{}» {} frames lag={:.2} red={:.2} cortes={}", o.id, o.name, o.frames, o.lagged_pct, o.dropped_pct, o.cuts);
            }
        }
    }
}
