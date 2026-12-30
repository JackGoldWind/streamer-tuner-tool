use serde::{Deserialize, Serialize};

use crate::model::{HeadsetStats, ProcUsage};
use crate::stats::SeriesStats;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    FlatOff,
    FlatStream,
    VrOff,
    VrStream,
}

impl Mode {
    fn is_vr(self) -> bool {
        matches!(self, Mode::VrOff | Mode::VrStream)
    }
    fn is_stream(self) -> bool {
        matches!(self, Mode::FlatStream | Mode::VrStream)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionSummary {
    pub mode: Mode,
    pub vram_pct: Option<SeriesStats>,
    pub encoder_pct: Option<SeriesStats>,
    pub obs_dropped_pct: Option<f32>,
    pub obs_skipped_pct: Option<f32>,
    /// % de frames que OBS no pudo renderizar a tiempo. `None` en sesiones guardadas antes.
    #[serde(default)]
    pub obs_render_lag_pct: Option<f32>,
    pub obs_output_fps: Option<f32>,
    pub obs_encoder: Option<String>,
    pub vr_streamer_encode_pct: Option<f32>,
    pub game_fps: Option<SeriesStats>,
    pub headset: Option<HeadsetStats>,
    /// Consumo medio por papel (juego, OBS, streaming VR, runtime VR), en las
    /// muestras donde aparece ese papel. Vacío en sesiones guardadas antes.
    #[serde(default)]
    pub role_usage: Vec<ProcUsage>,
    /// ¿Estaba activo el vertical (Aitum) durante la prueba? `None` si no se pudo saber
    /// o en sesiones guardadas antes.
    #[serde(default)]
    pub vertical_active: Option<bool>,
    /// Qué estaba codificando OBS durante la prueba (ids de `ObsStats::outputs`). `None` sin
    /// lecturas de OBS o en sesiones guardadas antes; vacío = OBS parado.
    #[serde(default)]
    pub obs_outputs: Option<Vec<String>>,
    /// Vacío en sesiones guardadas antes.
    #[serde(default)]
    pub detail: Detail,
}

/// Medidas añadidas para saber si el directo irá fluido y qué lo frena.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Detail {
    pub cpu_pct: Option<SeriesStats>,
    /// El núcleo más ocupado.
    pub cpu_core_pct: Option<SeriesStats>,
    pub ram_pct: Option<SeriesStats>,
    pub gpu_pct: Option<SeriesStats>,
    pub game_frametime_ms: Option<SeriesStats>,
    pub obs_fps_avg: Option<f32>,
    pub obs_fps_min: Option<f32>,
    pub obs_render_ms: Option<SeriesStats>,
    pub lag: Option<LagDetail>,
}

/// Qué pasaba en los segundos en que OBS dibujaba con retraso (medias de esos segundos).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LagDetail {
    pub seconds: u32,
    /// Segundo de la prueba con más retraso y su %.
    pub worst_at_s: u32,
    pub worst_pct: f32,
    pub gpu_pct: Option<f32>,
    pub vram_pct: Option<f32>,
    pub cpu_core_pct: Option<f32>,
}

/// Consejo según lo que estaba al límite mientras había retraso de render.
fn lag_rec(total_pct: f32, lag: Option<&LagDetail>) -> Recommendation {
    let Some(l) = lag else { return rec("obs_render_lag", total_pct, "rec.obs_render_lag") };
    match (l.vram_pct, l.gpu_pct, l.cpu_core_pct) {
        (Some(v), _, _) if v > 95.0 => rec("lag_vram", v, "rec.lag_vram"),
        (_, Some(g), _) if g >= 95.0 => rec("lag_gpu", g, "rec.obs_render_lag"),
        (_, _, Some(c)) if c >= 95.0 => rec("lag_cpu", c, "rec.lag_cpu"),
        (_, Some(g), _) => rec("lag_other", g, "rec.lag_other"),
        _ => rec("obs_render_lag", total_pct, "rec.obs_render_lag"),
    }
}

/// Codificador de la GPU por encima de este % (p95) = saturado (umbral estricto).
const ENCODER_HIGH_PCT: f32 = 85.0;

/// En fase 1 todas las recomendaciones son guiadas (la app nunca cambia ajustes).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Guided,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Recommendation {
    pub id: String,
    pub kind: Kind,
    /// Solo el valor medido con un decimal; la frase sale de `ev.<id>` en es.json.
    pub evidence: String,
    /// Clave de es.json con el texto de la acción.
    pub action_key: String,
}

fn rec(id: &str, value: f32, action_key: &str) -> Recommendation {
    Recommendation {
        id: id.to_string(),
        kind: Kind::Guided,
        evidence: format!("{value:.1}"),
        action_key: action_key.to_string(),
    }
}

/// Aplica las reglas (umbrales estrictos, sobre p95 en las series) en orden fijo.
pub fn recommend(s: &SessionSummary) -> Vec<Recommendation> {
    let mut out = Vec::new();

    if let Some(v) = &s.vram_pct {
        if s.mode.is_vr() && v.p95 > 90.0 {
            out.push(rec("vram_high", v.p95, "rec.vram_vr"));
        }
    }
    if let (Some(e), Some(enc)) = (&s.encoder_pct, s.vr_streamer_encode_pct) {
        if s.mode.is_stream() && enc > 0.0 && e.p95 > ENCODER_HIGH_PCT {
            out.push(rec("encoder_high", e.p95, "rec.encoder_shared"));
        }
    }
    // El vertical es otra sesión de NVENC: aviso aparte, sin exigir el streaming de VR.
    if let Some(e) = &s.encoder_pct {
        if s.mode.is_stream() && s.vertical_active == Some(true) && e.p95 > ENCODER_HIGH_PCT {
            out.push(rec("vertical_encoder", e.p95, "rec.vertical_encoder"));
        }
    }
    if let Some(d) = s.obs_dropped_pct {
        if d > 1.0 {
            out.push(rec("obs_dropped", d, "rec.obs_network"));
        }
    }
    if let Some(k) = s.obs_skipped_pct {
        if k > 1.0 {
            out.push(rec("obs_skipped", k, "rec.obs_encoder_overload"));
        }
    }
    if let Some(l) = s.obs_render_lag_pct {
        if l > 1.0 {
            out.push(lag_rec(l, s.detail.lag.as_ref()));
        }
    }
    if let Some(f) = s.obs_output_fps {
        if s.mode == Mode::VrStream && (f - 60.0).abs() > 0.5 {
            out.push(rec("vr_stream_fps", f, "rec.obs_60fps"));
        }
    }
    if let Some(h) = &s.headset {
        if h.reprojected_pct > 10.0 {
            out.push(rec("reprojection", h.reprojected_pct, "rec.reprojection"));
        }
    }
    if let Some(c) = s.detail.cpu_pct.as_ref().filter(|c| c.p95 > 90.0) {
        out.push(rec("cpu_high", c.p95, "rec.cpu_high"));
    }
    if let Some(r) = s.detail.ram_pct.as_ref().filter(|r| r.p95 > 90.0) {
        out.push(rec("ram_high", r.p95, "rec.ram_high"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(p95: f32) -> SeriesStats {
        SeriesStats { avg: p95, p95, max: p95, n: 100 }
    }

    fn empty(mode: Mode) -> SessionSummary {
        SessionSummary {
            mode,
            vram_pct: None,
            encoder_pct: None,
            obs_dropped_pct: None,
            obs_skipped_pct: None,
            obs_render_lag_pct: None,
            obs_output_fps: None,
            obs_encoder: None,
            vr_streamer_encode_pct: None,
            game_fps: None,
            headset: None,
            role_usage: vec![],
            vertical_active: None,
            obs_outputs: None,
            detail: Default::default(),
        }
    }

    fn ids(s: &SessionSummary) -> Vec<String> {
        recommend(s).into_iter().map(|r| r.id).collect()
    }

    #[test]
    fn vram_high_fires_in_vr() {
        let mut s = empty(Mode::VrOff);
        s.vram_pct = Some(st(94.2));
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "vram_high");
        assert_eq!(r[0].action_key, "rec.vram_vr");
        assert_eq!(r[0].kind, Kind::Guided);
    }

    #[test]
    fn vram_flat_no_rule() {
        let mut s = empty(Mode::FlatOff);
        s.vram_pct = Some(st(95.0));
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn vram_threshold_is_strict() {
        let mut s = empty(Mode::VrOff);
        s.vram_pct = Some(st(90.0));
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn encoder_high_fires() {
        let mut s = empty(Mode::VrStream);
        s.encoder_pct = Some(st(88.0));
        s.vr_streamer_encode_pct = Some(30.0);
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "encoder_high");
        assert_eq!(r[0].action_key, "rec.encoder_shared");
        assert_eq!(r[0].evidence, "88.0");
    }

    #[test]
    fn encoder_needs_vr_streamer_and_stream_mode() {
        let mut s = empty(Mode::VrStream);
        s.encoder_pct = Some(st(88.0));
        s.vr_streamer_encode_pct = Some(0.0);
        assert!(ids(&s).is_empty());
        s.vr_streamer_encode_pct = None;
        assert!(ids(&s).is_empty());
        s.vr_streamer_encode_pct = Some(30.0);
        s.mode = Mode::VrOff;
        assert!(ids(&s).is_empty());
        s.mode = Mode::FlatStream;
        assert_eq!(ids(&s), vec!["encoder_high"]);
    }

    #[test]
    fn obs_dropped_fires() {
        let mut s = empty(Mode::FlatStream);
        s.obs_dropped_pct = Some(2.5);
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "obs_dropped");
        assert_eq!(r[0].action_key, "rec.obs_network");
        s.obs_dropped_pct = Some(1.0);
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn obs_skipped_fires() {
        let mut s = empty(Mode::FlatStream);
        s.obs_skipped_pct = Some(3.0);
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "obs_skipped");
        assert_eq!(r[0].action_key, "rec.obs_encoder_overload");
    }

    #[test]
    fn obs_render_lag_fires() {
        let mut s = empty(Mode::VrStream);
        s.obs_render_lag_pct = Some(4.24);
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "obs_render_lag");
        assert_eq!(r[0].action_key, "rec.obs_render_lag");
        assert_eq!(r[0].evidence, "4.2");
        s.obs_render_lag_pct = Some(1.0);
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn vr_stream_fps_fires() {
        let mut s = empty(Mode::VrStream);
        s.obs_output_fps = Some(30.0);
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "vr_stream_fps");
        assert_eq!(r[0].action_key, "rec.obs_60fps");
        assert_eq!(r[0].evidence, "30.0");
    }

    #[test]
    fn vr_stream_60_ok() {
        let mut s = empty(Mode::VrStream);
        s.obs_output_fps = Some(60.0);
        assert!(ids(&s).is_empty());
        s.obs_output_fps = Some(59.8);
        assert!(ids(&s).is_empty());
        s.mode = Mode::FlatStream;
        s.obs_output_fps = Some(30.0);
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn reprojection_fires() {
        let mut s = empty(Mode::VrOff);
        s.headset = Some(HeadsetStats { fps: 72.0, dropped_pct: 0.0, reprojected_pct: 15.0 });
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "reprojection");
        assert_eq!(r[0].action_key, "rec.reprojection");
    }

    #[test]
    fn lag_cause_follows_what_was_at_the_limit() {
        let lag = |vram, gpu, core| {
            let mut s = empty(Mode::VrStream);
            s.obs_render_lag_pct = Some(4.0);
            s.detail.lag = Some(LagDetail {
                seconds: 3, worst_at_s: 9, worst_pct: 20.0, gpu_pct: gpu, vram_pct: vram, cpu_core_pct: core,
            });
            ids(&s)
        };
        assert_eq!(lag(Some(97.0), Some(99.0), Some(99.0)), ["lag_vram"]);
        assert_eq!(lag(Some(60.0), Some(98.0), Some(99.0)), ["lag_gpu"]);
        assert_eq!(lag(Some(60.0), Some(70.0), Some(98.0)), ["lag_cpu"]);
        assert_eq!(lag(Some(60.0), Some(70.0), Some(50.0)), ["lag_other"]);
        // Sin datos de la GPU no se culpa a nadie.
        assert_eq!(lag(None, None, None), ["obs_render_lag"]);
    }

    #[test]
    fn cpu_and_ram_rules_are_strict() {
        let mut s = empty(Mode::FlatStream);
        s.detail.cpu_pct = Some(st(90.0));
        s.detail.ram_pct = Some(st(90.0));
        assert!(ids(&s).is_empty());
        s.detail.cpu_pct = Some(st(91.0));
        s.detail.ram_pct = Some(st(91.0));
        assert_eq!(ids(&s), ["cpu_high", "ram_high"]);
    }

    #[test]
    fn none_data_no_rules() {
        for m in [Mode::FlatOff, Mode::FlatStream, Mode::VrOff, Mode::VrStream] {
            assert!(recommend(&empty(m)).is_empty());
        }
    }

    #[test]
    fn evidence_has_number() {
        let mut s = empty(Mode::VrOff);
        s.vram_pct = Some(st(94.2));
        assert_eq!(recommend(&s)[0].evidence, "94.2");
        assert!(recommend(&s)[0].evidence.contains("94"));
    }

    #[test]
    fn vertical_encoder_fires() {
        let mut s = empty(Mode::FlatStream);
        s.encoder_pct = Some(st(88.0));
        s.vertical_active = Some(true);
        let r = recommend(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "vertical_encoder");
        assert_eq!(r[0].action_key, "rec.vertical_encoder");
        assert_eq!(r[0].evidence, "88.0");
    }

    #[test]
    fn vertical_encoder_needs_active_vertical_stream_mode_and_threshold() {
        let mut s = empty(Mode::VrStream);
        s.encoder_pct = Some(st(88.0));
        s.vertical_active = Some(false);
        assert!(ids(&s).is_empty());
        s.vertical_active = None;
        assert!(ids(&s).is_empty());
        s.vertical_active = Some(true);
        s.mode = Mode::VrOff;
        assert!(ids(&s).is_empty());
        s.mode = Mode::VrStream;
        s.encoder_pct = Some(st(85.0)); // umbral estricto
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn order_follows_rules() {
        let mut s = empty(Mode::VrStream);
        s.vertical_active = Some(true);
        s.vram_pct = Some(st(95.0));
        s.encoder_pct = Some(st(90.0));
        s.vr_streamer_encode_pct = Some(20.0);
        s.obs_dropped_pct = Some(2.0);
        s.obs_skipped_pct = Some(2.0);
        s.obs_render_lag_pct = Some(2.0);
        s.obs_output_fps = Some(30.0);
        s.headset = Some(HeadsetStats { fps: 72.0, dropped_pct: 0.0, reprojected_pct: 20.0 });
        assert_eq!(
            ids(&s),
            vec![
                "vram_high",
                "encoder_high",
                "vertical_encoder",
                "obs_dropped",
                "obs_skipped",
                "obs_render_lag",
                "vr_stream_fps",
                "reprojection"
            ]
        );
    }
}
