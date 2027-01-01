//! SCSKiller (https://github.com/BlueHeisenberg/SCSKiller): prepara los shaders de un juego antes de jugar,
//! para que no dé tirones la primera vez que sale cada efecto. Es un programa aparte que instala el usuario;
//! la app lee lo que sabe de cada juego y le pide el trabajo por su consola.

use crate::mods::{go_on, key_of, tell, Res, Spot};
use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const HIDDEN: u32 = 0x0800_0000;

fn local() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Su carpeta, si está instalado.
pub(crate) fn home() -> Option<PathBuf> {
    local().map(|l| l.join("SCSKiller.App").join("current")).filter(|d| console(d).is_file())
}

fn console(home: &Path) -> PathBuf {
    home.join("cli").join("scskiller.exe")
}

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Shaders {
    installed: bool,
    /// Aún no ha mirado este juego: hay que abrirlo una vez.
    listed: bool,
    /// `unsupported`, `needs_recording`, `ready`, `warmed` o `stale`.
    status: &'static str,
    count: Option<u64>,
    seconds: Option<u64>,
    bytes: Option<u64>,
    recorder: bool,
    can_record: bool,
    /// Lo que se ha grabado jugando, en bytes.
    recording: u64,
    /// SCSKiller graba por su cuenta en todos los juegos que puede.
    auto: bool,
    /// En cuántos tiene puesto ahora su grabador.
    recorders: usize,
    /// La app aún no lo ha dejado en «solo cuando yo lo pida»: se hace sola una vez.
    first: bool,
    /// Grabadores puestos por su cuenta que siguen ahí con la opción ya apagada.
    stray: usize,
}

fn status(s: &str) -> &'static str {
    match s {
        "NeedsRecording" => "needs_recording",
        "Ready" => "ready",
        "Warmed" => "warmed",
        "Stale" => "stale",
        _ => "unsupported",
    }
}

/// «00:04:44.36» en segundos.
fn seconds(t: &str) -> Option<u64> {
    let mut p = t.split('.').next()?.split(':').map(|x| x.parse::<u64>().ok());
    Some(p.next()?? * 3600 + p.next()?? * 60 + p.next()??)
}

/// La ficha de ese juego en la lista de SCSKiller.
fn entry<'a>(all: &'a Value, app: Option<&str>, root: &Path) -> Option<&'a Value> {
    let games = all["Games"].as_array()?;
    let steam = app.map(|a| format!("steam:{a}"));
    let same = |g: &&Value| g["Game"]["InstallDir"].as_str().is_some_and(|d| key_of(Path::new(d)) == key_of(root));
    games.iter().find(|g| steam.is_some() && g["Game"]["Id"].as_str() == steam.as_deref()).or_else(|| games.iter().find(same))
}

fn about(g: &Value) -> Shaders {
    let cheat = g["AntiCheat"].as_str().is_some_and(|a| a != "None");
    let status = status(g["Status"].as_str().unwrap_or_default());
    Shaders {
        installed: true,
        listed: true,
        status,
        count: g["ShaderCount"].as_u64().filter(|n| *n > 0),
        seconds: g["EstimatedWarmTime"].as_str().and_then(seconds).filter(|n| *n > 0),
        bytes: g["EstimatedCacheBytes"].as_u64().filter(|n| *n > 0),
        recorder: g["RecorderInstalled"] == true,
        can_record: !cheat && g["RecorderSkip"].is_null() && status != "unsupported",
        recording: g["RecordingBytes"].as_u64().unwrap_or(0),
        ..Default::default()
    }
}

fn recorders(all: &Value) -> usize {
    all["Games"].as_array().map_or(0, |g| g.iter().filter(|g| g["RecorderInstalled"] == true).count())
}

/// Los que nadie encendió a mano.
fn strays(all: &Value) -> usize {
    all["Games"].as_array().map_or(0, |g| g.iter().filter(|g| g["RecorderInstalled"] == true && g["RecorderOverride"] == "Default").count())
}

/// Recuerda que ya se apagó una vez: si después el usuario lo enciende en SCSKiller, se respeta.
fn mark(app: &AppHandle) -> PathBuf {
    use tauri::Manager;
    app.state::<crate::commands::SessionState>().store.root().join("scskiller.json")
}

fn config() -> Option<PathBuf> {
    Some(local()?.join("SCSKiller").join("settings.json"))
}

fn read_config(file: &Path) -> Option<Value> {
    let b = std::fs::read(file).ok()?;
    serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok().filter(Value::is_object)
}

/// Su opción «grabar en todos los juegos compatibles». Antes de la bienvenida aún no hace nada.
fn automatic(c: &Value) -> bool {
    c["RecordAllGames"] == true && c["WelcomeSeen"] == true
}

/// Apaga esa opción y nada más. Guarda al lado cómo estaba.
fn stop_automatic(file: &Path) -> Res<()> {
    let mut c = read_config(file).ok_or("sh_config")?;
    if !automatic(&c) {
        return Ok(());
    }
    let copy = file.with_extension("json.antes");
    if !copy.exists() {
        std::fs::copy(file, &copy).map_err(|_| "sh_config")?;
    }
    c["RecordAllGames"] = false.into();
    crate::store::write_json_atomic(file, &c).map_err(|_| "sh_config")
}

/// Abierto, guardaría encima lo que tiene en memoria.
fn closed() -> Res<()> {
    if crate::gamefiles::processes().iter().any(|(n, _)| n == "scskiller.exe") { Err("sh_open") } else { Ok(()) }
}

/// Una orden de SCSKiller, sin ventana. `stop`: se puede cortar a medias sin dejar nada a medio quitar.
fn order(exe: &Path, args: &[&str], stop: bool) -> Res<bool> {
    let mut child = Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(HIDDEN).spawn().map_err(|_| "sh_failed")?;
    loop {
        if let Some(s) = child.try_wait().map_err(|_| "sh_failed")? {
            return Ok(s.success());
        }
        if stop {
            if let Err(e) = go_on() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Los juegos en los que el usuario encendió el grabador.
fn chosen_ones(all: &Value) -> Vec<String> {
    let on = |g: &&Value| g["RecorderInstalled"] == true && g["RecorderOverride"] == "On";
    all["Games"].as_array().map_or(vec![], |g| g.iter().filter(on).filter_map(|g| Some(g["Game"]["Id"].as_str()?.to_string())).collect())
}

/// Quita el grabador de todos los juegos y lo devuelve a los que encendió el usuario. Su repaso (`scan`) no lo quita:
/// solo pone al día la lista. Lo que no se pueda quitar ahora, por ejemplo de un juego abierto, sigue saliendo en ella.
fn take_out(exe: &Path, keep: &[String]) -> Res<()> {
    tell("sh_clean", 0, 0);
    order(exe, &["record", "remove-all"], false)?;
    for id in keep {
        order(exe, &["record", "install", id], false)?;
    }
    go_on()?;
    tell("sh_list", 0, 0);
    if order(exe, &["scan"], true)? { Ok(()) } else { Err("sh_failed") }
}

fn games() -> Option<Value> {
    let b = std::fs::read(local()?.join("SCSKiller").join("games.json")).ok()?;
    serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok()
}

/// Cómo llama SCSKiller a este juego. Solo letras, números y «:_-.»: va en una orden.
fn id_of(spot: &Spot) -> Res<String> {
    let all = games().ok_or("sh_unknown")?;
    let id = entry(&all, spot.app.as_deref(), &spot.root).and_then(|g| g["Game"]["Id"].as_str()).ok_or("sh_unknown")?;
    if id.len() < 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || ":_-.".contains(c)) { Ok(id.into()) } else { Err("sh_unknown") }
}

#[derive(Debug, PartialEq)]
enum Line {
    Step(&'static str, u64, u64),
    Done,
    Failed,
    Stopped,
    Other,
}

/// «12:34:56 steam:1 Warming 100/2000 (0 failed) 50/s».
fn read_line(l: &str, id: &str) -> Line {
    if l.starts_with("error:") {
        return Line::Failed;
    }
    let mut w = l.split_whitespace().skip(1);
    if w.next() != Some(id) {
        return Line::Other;
    }
    let stage = w.next().unwrap_or_default().trim_end_matches(':');
    let (done, total) = w.find_map(|x| x.split_once('/').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((0, 0));
    match stage {
        "Done" => Line::Done,
        "Failed" => Line::Failed,
        "Stopped" => Line::Stopped,
        "Warming" => Line::Step("sh_warm", done, total),
        "Merging" | "Saving" | "Finishing" => Line::Step("sh_save", done, total),
        "Waiting" | "Paused" => Line::Step("sh_wait", 0, 0),
        _ => Line::Step("sh_plan", done, total),
    }
}

/// Lo prepara y espera. Al cancelar se le pide parar: así el controlador guarda lo que ya hizo.
fn warm(exe: &Path, id: &str) -> Res<()> {
    tell("sh_plan", 0, 0);
    let mut child = Command::new(exe).arg("queue").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(HIDDEN).spawn().map_err(|_| "sh_failed")?;
    let (mut orders, out) = (child.stdin.take().ok_or("sh_failed")?, child.stdout.take().ok_or("sh_failed")?);
    let (send, lines) = channel();
    std::thread::spawn(move || std::io::BufReader::new(out).lines().map_while(Result::ok).try_for_each(|l| send.send(l)));
    let mut order = |t: &str| orders.write_all(t.as_bytes()).and_then(|()| orders.flush()).map_err(|_| "sh_failed");
    let mut result = order(&format!("add {id}\nstart\n"));
    let mut asked: Option<Instant> = None;
    while result.is_ok() {
        if asked.is_none() && go_on().is_err() {
            tell("sh_save", 0, 0);
            asked = Some(Instant::now());
            result = order("stop\n");
        }
        match lines.recv_timeout(Duration::from_millis(300)) {
            Ok(l) => match read_line(&l, id) {
                Line::Step(phase, done, total) if asked.is_none() => tell(phase, done, total),
                Line::Done => break,
                Line::Failed => result = Err("sh_failed"),
                Line::Stopped => result = Err("cancelled"),
                _ => {}
            },
            Err(RecvTimeoutError::Timeout) => {
                if asked.is_some_and(|t| t.elapsed() > Duration::from_secs(90)) {
                    result = Err("cancelled");
                }
            }
            Err(RecvTimeoutError::Disconnected) => result = Err("sh_failed"),
        }
    }
    // Sale solo en cuanto el controlador termina de escribir.
    let _ = order("quit\n");
    drop(orders);
    let _ = child.wait();
    result
}

fn record(exe: &Path, id: &str, on: bool) -> Res<()> {
    let ok = Command::new(exe).args(["record", if on { "install" } else { "uninstall" }, id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(HIDDEN).status();
    if ok.is_ok_and(|s| s.success()) { Ok(()) } else { Err("sh_refused") }
}

#[tauri::command]
pub async fn shaders_state(game: String, app: AppHandle) -> Result<Shaders, String> {
    let find = move || {
        let g = crate::library::chosen(&game)?;
        if home().is_none() {
            return Some(Shaders::default());
        }
        let all = games();
        let (auto, count) = (config().and_then(|f| read_config(&f)).is_some_and(|c| automatic(&c)), all.as_ref().map_or(0, recorders));
        let s = all.as_ref().and_then(|a| entry(a, g.app.as_deref(), &g.dir)).map_or(Shaders { installed: true, status: "unsupported", ..Default::default() }, about);
        let stray = if auto { 0 } else { all.as_ref().map_or(0, strays) };
        Some(Shaders { auto, recorders: count, first: (auto || stray > 0) && !mark(&app).exists(), stray, ..s })
    };
    tauri::async_runtime::spawn_blocking(find).await.ok().flatten().ok_or_else(|| "game_gone".into())
}

#[tauri::command]
pub async fn shaders_warm(game: String, exe: String, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, |_, spot| warm(&console(&home().ok_or("sh_missing")?), &id_of(spot)?)).await
}

/// El grabador va junto al juego y anota los shaders que usa mientras se juega.
#[tauri::command]
pub async fn shaders_record(game: String, exe: String, on: bool, accept: bool, app: AppHandle) -> Result<(), String> {
    crate::mods::change(app, game, exe, move |shelf, spot| {
        if on {
            spot.accepted(shelf, accept)?;
        }
        record(&console(&home().ok_or("sh_missing")?), &id_of(spot)?, on)
    })
    .await
}

/// Que grabe solo en los juegos que encienda el usuario.
#[tauri::command]
pub async fn shaders_by_hand(game: String, exe: String, app: AppHandle) -> Result<(), String> {
    let mark = mark(&app);
    crate::mods::change(app, game, exe, move |_, _| {
        let home = home().ok_or("sh_missing")?;
        closed()?;
        stop_automatic(&config().ok_or("sh_config")?)?;
        let _ = crate::store::write_json_atomic(&mark, &serde_json::json!({ "by_hand": true }));
        take_out(&console(&home), &games().as_ref().map_or(vec![], chosen_ones))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_recording_on_its_own_and_keeps_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        assert_eq!(stop_automatic(&file), Err("sh_config"));
        std::fs::write(&file, "\u{feff}{\"Threads\":32,\"WelcomeSeen\":true,\"RecordAllGames\":true,\"Gpu\":null}").unwrap();
        assert!(automatic(&read_config(&file).unwrap()));
        stop_automatic(&file).unwrap();
        assert_eq!(read_config(&file).unwrap(), serde_json::json!({ "Threads": 32, "WelcomeSeen": true, "RecordAllGames": false, "Gpu": null }));
        assert!(automatic(&read_config(&tmp.path().join("settings.json.antes")).unwrap()));
        stop_automatic(&file).unwrap();
        assert_eq!(recorders(&serde_json::json!({ "Games": [{ "RecorderInstalled": true }, { "RecorderInstalled": false }, {}] })), 1);
        let mixed = serde_json::json!({ "Games": [{ "RecorderInstalled": true, "RecorderOverride": "Default" }, { "RecorderInstalled": true, "RecorderOverride": "On" }, { "RecorderInstalled": false, "RecorderOverride": "Default" }] });
        assert_eq!((recorders(&mixed), strays(&mixed)), (2, 1));
    }

    #[test]
    fn takes_the_recorders_out_and_keeps_the_ones_the_user_turned_on() {
        let tmp = tempfile::tempdir().unwrap();
        let (exe, log) = (tmp.path().join("scs.cmd"), tmp.path().join("log.txt"));
        // Con un juego abierto, quitar termina en error y lo demás sigue.
        std::fs::write(&exe, "@echo %*>>\"%~dp0log.txt\"\r\n@if \"%2\"==\"remove-all\" exit /b 1\r\n@exit /b 0\r\n").unwrap();
        let all = serde_json::json!({ "Games": [
            { "Game": { "Id": "steam:1" }, "RecorderInstalled": true, "RecorderOverride": "Default" },
            { "Game": { "Id": "steam:2" }, "RecorderInstalled": true, "RecorderOverride": "On" },
        ] });
        take_out(&exe, &chosen_ones(&all)).unwrap();
        let lines: Vec<String> = std::fs::read_to_string(log).unwrap().lines().map(|l| l.trim().to_string()).collect();
        assert_eq!(lines, ["record remove-all", "record install steam:2", "scan"]);
    }

    #[test]
    fn reads_what_scskiller_knows() {
        let all: Value = serde_json::from_str(r#"{"Games":[{"Game":{"Id":"steam:1","InstallDir":"C:\\A"},"AntiCheat":"None","Status":"Stale","ShaderCount":94236,"EstimatedWarmTime":"00:04:44.36","EstimatedCacheBytes":3439234674,"RecorderInstalled":false,"RecorderSkip":null,"RecordingBytes":182035},
            {"Game":{"Id":"epic:x","InstallDir":"D:\\B\\"},"AntiCheat":"EasyAntiCheat","Status":"NeedsRecording","RecorderSkip":"anti-cheat"}]}"#).unwrap();
        let a = about(entry(&all, Some("1"), Path::new("Z:\\")).unwrap());
        assert_eq!((a.status, a.seconds, a.count, a.can_record), ("stale", Some(284), Some(94236), true));
        let b = about(entry(&all, None, Path::new("d:\\b")).unwrap());
        assert_eq!((b.status, b.can_record, b.seconds), ("needs_recording", false, None));
        assert!(entry(&all, Some("2"), Path::new("C:\\otro")).is_none());
    }

    #[test]
    fn reads_the_progress() {
        let r = |l: &str| read_line(l, "steam:1");
        assert_eq!(r("12:34:56 steam:1 Warming 100/2000 (0 failed) 50/s"), Line::Step("sh_warm", 100, 2000));
        assert_eq!(r("12:34:56 steam:1 Planning 12.5% 3/24 reading"), Line::Step("sh_plan", 3, 24));
        assert_eq!(r("12:34:56 steam:1 Merging: writing, 4%, 1/20 MB"), Line::Step("sh_save", 1, 20));
        assert_eq!(r("12:34:56 steam:1 Done 5/5 (0 failed) 1/s - 1 failed"), Line::Done);
        assert_eq!(r("12:34:56 steam:1 Failed - x"), Line::Failed);
        assert_eq!(r("12:34:56 steam:2 Done"), Line::Other);
        assert_eq!(r("error: no game matches"), Line::Failed);
        assert_eq!(r(""), Line::Other);
    }

    #[test]
    #[ignore = "lee el SCSKiller de este PC"]
    fn live_entry() {
        println!("{:?} {:?}", home().is_some(), entry(&games().unwrap(), Some("2486820"), Path::new("")).map(about));
    }
}
