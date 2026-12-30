//! Datos propios de VR embebidos: mods que rai-pal-db no trae, rasgos de los
//! mods universales y problemas conocidos del motor "Algo falla".

use serde::{Deserialize, Serialize};

use crate::headset::{ConnectionMode, Cost};
use crate::raipal::GameIds;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ExtraMod {
    pub id: String,
    pub title: String,
    pub author: String,
    pub website: String,
    #[serde(default)]
    pub game_ids: GameIds,
    #[serde(default)]
    pub motion_controls: Option<bool>,
    #[serde(default)]
    pub cost: Cost,
    #[serde(default)]
    pub price_key: Option<String>,
    /// Claves de es.json de los pasos de la guía.
    #[serde(default)]
    pub guide_steps: Vec<String>,
    /// Nombres en minúsculas que identifican el mod en plugins de BepInEx o en "Loading [" del registro.
    #[serde(default)]
    pub detect_names: Vec<String>,
    /// Conexiones con el visor que el mod admite. Vacío = no se sabe (nunca "todas").
    #[serde(default)]
    pub connections: Vec<ConnectionMode>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniversalKind {
    Uuvr,
    Uevr,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct UniversalTraits {
    pub kind: UniversalKind,
    pub motion_controls: Option<bool>,
    pub needs_steamvr: bool,
    pub detect_names: Vec<String>,
    /// Vacío = no se sabe (nunca "todas").
    #[serde(default)]
    pub connections: Vec<ConnectionMode>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symptom {
    UpsideDown,
    NoControls,
    BlackInHeadset,
    Stutter,
    NoVr,
    Crash,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct KnownIssue {
    pub id: String,
    pub symptoms: Vec<Symptom>,
    /// Ids de condiciones que evalúa el motor de diagnóstico.
    pub conditions: Vec<String>,
    pub weight: u32,
    pub explain_key: String,
    pub solution_key: String,
}

/// Preajuste de un archivo `.cfg` del mod. Solo con fuente escrita: ninguno inventado.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Preset {
    pub id: String,
    /// Texto (en minúsculas) que debe aparecer en el nombre del `.cfg`.
    pub file_contains: String,
    pub section: String,
    pub key: String,
    pub value: String,
    /// Clave de es.json con la razón y su fuente.
    pub why_key: String,
}

/// Guía de preparación de un mod: qué hacer antes, preajustes, cómo comprobar y cómo quitarlo.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Guide {
    /// Id del mod específico, o `uuvr`/`uevr` para los universales.
    pub mod_id: String,
    #[serde(default)]
    pub before: Vec<String>,
    #[serde(default)]
    pub presets: Vec<Preset>,
    #[serde(default)]
    pub verify: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

fn parse<T: serde::de::DeserializeOwned>(text: &str, what: &str) -> Vec<T> {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{what} embebido inválido: {e}"))
}

pub fn extra_mods() -> Vec<ExtraMod> {
    parse(include_str!("../data/vr/mods-extra.json"), "mods-extra.json")
}

pub fn universal() -> Vec<UniversalTraits> {
    parse(include_str!("../data/vr/universal.json"), "universal.json")
}

pub fn known_issues() -> Vec<KnownIssue> {
    parse(include_str!("../data/vr/known-issues.json"), "known-issues.json")
}

pub fn load_guides() -> Vec<Guide> {
    [
        include_str!("../data/vr/guides/stanley-vr.json"),
        include_str!("../data/vr/guides/uuvr.json"),
        include_str!("../data/vr/guides/uevr.json"),
    ]
    .iter()
    .map(|t| serde_json::from_str(t).unwrap_or_else(|e| panic!("guía embebida inválida: {e}")))
    .collect()
}

/// Guía de un mod por su id (los universales, por `uuvr`/`uevr`).
pub fn guide_for(mod_id: &str) -> Option<&'static Guide> {
    static GUIDES: std::sync::OnceLock<Vec<Guide>> = std::sync::OnceLock::new();
    GUIDES.get_or_init(load_guides).iter().find(|g| g.mod_id == mod_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn extra_mods_load() {
        let m = extra_mods().into_iter().find(|m| m.id == "stanley-vr").unwrap();
        assert_eq!(m.game_ids.steam, vec!["1703340".to_string()]);
        assert_eq!(m.cost, Cost::Free);
        assert_eq!(m.motion_controls, Some(true));
    }

    #[test]
    fn extra_mods_have_connections() {
        let m = extra_mods().into_iter().find(|m| m.id == "stanley-vr").unwrap();
        for c in [ConnectionMode::LinkCable, ConnectionMode::AirLink, ConnectionMode::VirtualDesktop] {
            assert!(m.connections.contains(&c), "{c:?}");
        }
        assert!(!m.connections.contains(&ConnectionMode::SteamLink));
        assert!(universal().iter().all(|u| u.connections.is_empty()));
    }

    #[test]
    fn universal_load() {
        let u = universal();
        assert_eq!(u.len(), 2);
        let uuvr = u.iter().find(|t| t.kind == UniversalKind::Uuvr).unwrap();
        assert_eq!(uuvr.motion_controls, Some(false));
        assert!(uuvr.needs_steamvr);
    }

    #[test]
    fn issues_load_ids_unique() {
        let issues = known_issues();
        assert_eq!(issues.len(), 14);
        let ids: HashSet<_> = issues.iter().map(|i| i.id.clone()).collect();
        assert_eq!(ids.len(), issues.len());
        for i in &issues {
            assert!(!i.symptoms.is_empty(), "{} sin síntomas", i.id);
            assert!(!i.conditions.is_empty(), "{} sin condiciones", i.id);
        }
    }

    #[test]
    fn vr_keys_exist_in_es_json() {
        let es: serde_json::Value =
            serde_json::from_str(include_str!("../../src/i18n/es.json")).unwrap();
        let es = es.as_object().unwrap();
        let has = |k: &str| assert!(es.contains_key(k), "falta {k}");
        for m in extra_mods() {
            m.guide_steps.iter().for_each(|k| has(k));
            if let Some(k) = &m.price_key {
                has(k);
            }
        }
        for g in load_guides() {
            g.before.iter().chain(&g.verify).chain(&g.remove).for_each(|k| has(k));
            g.presets.iter().for_each(|p| has(&p.why_key));
        }
        for i in known_issues() {
            has(&i.explain_key);
            has(&i.solution_key);
        }
        for s in [
            Symptom::UpsideDown,
            Symptom::NoControls,
            Symptom::BlackInHeadset,
            Symptom::Stutter,
            Symptom::NoVr,
            Symptom::Crash,
        ] {
            has(&format!("symptom.{s:?}"));
        }
    }

    #[test]
    fn guides_reference_known_texts() {
        // vr_keys_exist_in_es_json recorre las claves; aquí, que cada mod tenga su guía.
        for id in ["stanley-vr", "uuvr", "uevr"] {
            assert!(guide_for(id).is_some(), "{id}");
        }
        assert!(guide_for("otro").is_none());
        let es: serde_json::Value =
            serde_json::from_str(include_str!("../../src/i18n/es.json")).unwrap();
        for g in load_guides() {
            for k in g.before.iter().chain(&g.verify).chain(&g.remove) {
                assert!(es.get(k).is_some(), "falta {k}");
            }
        }
    }

    #[test]
    fn no_invented_presets() {
        let cfg = crate::modcfg::parse_cfg(include_str!("fixtures/uuvr-legacy.cfg"));
        for g in load_guides() {
            for p in &g.presets {
                assert!(!p.why_key.is_empty(), "{} sin why_key", p.id);
                assert!(
                    cfg.iter().any(|e| e.section == p.section && e.key == p.key),
                    "{} no existe en el cfg de ejemplo",
                    p.id
                );
            }
        }
    }
}
