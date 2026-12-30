//! Registro de eventos de Windows (solo lectura): fallos de la gráfica y cierres forzados de OBS.

use chrono::{DateTime, Duration, Local, NaiveDateTime};
use windows::core::HSTRING;
use windows::Win32::System::EventLog::{EvtClose, EvtNext, EvtQuery, EvtRender, EVT_HANDLE};

/// EvtQueryChannelPath | EvtQueryReverseDirection: del más nuevo al más viejo.
const CHANNEL_REVERSE: u32 = 0x1 | 0x200;
/// EvtRenderEventXml.
const RENDER_XML: u32 = 1;
const MAX_EVENTS: usize = 2000;

#[derive(Clone, Debug, PartialEq)]
pub struct ObsFailure {
    pub at: NaiveDateTime,
    /// `true`: dejó de responder; `false`: se cerró por un error.
    pub hang: bool,
}

/// Eventos en XML. `None` si no se puede leer el registro.
fn query(channel: &str, xpath: &str) -> Option<Vec<String>> {
    let set = unsafe { EvtQuery(None, &HSTRING::from(channel), &HSTRING::from(xpath), CHANNEL_REVERSE) }.ok()?;
    let mut out = Vec::new();
    let mut batch = [0isize; 32];
    while out.len() < MAX_EVENTS {
        let mut n = 0u32;
        if unsafe { EvtNext(set, &mut batch, 1000, 0, &mut n) }.is_err() || n == 0 {
            break;
        }
        for h in &batch[..n as usize] {
            let h = EVT_HANDLE(*h as _);
            out.extend(render(h));
            let _ = unsafe { EvtClose(h) };
        }
    }
    let _ = unsafe { EvtClose(set) };
    Some(out)
}

fn render(event: EVT_HANDLE) -> Option<String> {
    let (mut used, mut props) = (0u32, 0u32);
    // La primera llamada solo dice cuánto ocupa.
    let _ = unsafe { EvtRender(None, event, RENDER_XML, 0, None, &mut used, &mut props) };
    let mut buf = vec![0u16; used as usize / 2 + 1];
    let size = (buf.len() * 2) as u32;
    unsafe { EvtRender(None, event, RENDER_XML, size, Some(buf.as_mut_ptr().cast()), &mut used, &mut props) }.ok()?;
    Some(String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string())
}

/// Hora local del evento (en el XML viene en UTC).
fn time_of(xml: &str) -> Option<NaiveDateTime> {
    let t = xml.split_once("SystemTime=")?.1.get(1..)?.split(['\'', '"']).next()?;
    Some(DateTime::parse_from_rfc3339(t).ok()?.with_timezone(&Local).naive_local())
}

fn since(days: u32) -> String {
    format!("TimeCreated[timediff(@SystemTime) <= {}]", u64::from(days) * 86_400_000)
}

/// Veces que OBS se colgó o falló, según Windows.
pub fn obs_failures(days: u32) -> Vec<ObsFailure> {
    let when = since(days);
    let mut all = Vec::new();
    // Reiniciar el PC con OBS abierto deja otros avisos; no son cuelgues y no se cuentan.
    for (provider, id) in [("Application Hang", 1002), ("Application Error", 1000)] {
        let q = format!("*[System[Provider[@Name='{provider}'] and EventID={id} and {when}]]");
        let found = query("Application", &q).unwrap_or_default();
        all.extend(
            found
                .iter()
                .filter(|x| x.contains("obs64.exe"))
                .filter_map(|x| Some(ObsFailure { at: time_of(x)?, hang: id != 1000 })),
        );
    }
    all
}

/// Horas de los errores graves del controlador de la gráfica, agrupadas: uno escribe decenas de eventos.
/// `Display` 4101 es el aviso de Windows de que se reinició el controlador, sea de la marca que sea.
pub fn gpu_errors(days: u32) -> Option<Vec<NaiveDateTime>> {
    let q = format!("*[System[((Provider[@Name='nvlddmkm'] and (EventID=13 or EventID=14 or EventID=153)) or (Provider[@Name='Display'] and EventID=4101)) and {}]]", since(days));
    Some(group(query("System", &q)?.iter().filter_map(|x| time_of(x)).collect()))
}

/// Los que van seguidos (menos de 10 minutos) cuentan como un solo fallo.
fn group(mut times: Vec<NaiveDateTime>) -> Vec<NaiveDateTime> {
    times.sort();
    let mut out: Vec<NaiveDateTime> = Vec::new();
    let mut last: Option<NaiveDateTime> = None;
    for t in times {
        if last.is_none_or(|l| t - l > Duration::minutes(10)) {
            out.push(t);
        }
        last = Some(t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_time_and_groups_bursts() {
        assert!(time_of("<TimeCreated SystemTime='2026-12-10T21:21:35.1234567Z'/>").is_some());
        assert_eq!(time_of("<nada/>"), None);
        let t = |m: i64| DateTime::from_timestamp(1_700_000_000 + m * 60, 0).unwrap().naive_utc();
        assert_eq!(group(vec![t(5), t(0), t(12), t(60)]), [t(0), t(60)]);
        assert!(group(vec![]).is_empty());
    }
}
