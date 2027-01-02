//! Perfiles de visor: datos fijos (resolución, codecs, modos de conexión) embebidos en el binario.

use serde::{Deserialize, Serialize};

/// Cómo llega la imagen del PC al visor.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionMode {
    VirtualDesktop,
    LinkCable,
    AirLink,
    SteamLink,
}

/// Runtime OpenXR que usa un modo.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum RuntimeKind {
    VirtualDesktop,
    Meta,
    SteamVr,
    Other,
}

/// Si el modo cuesta dinero. Sin dato = `Unknown` (nunca se presenta como gratis).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub enum Cost {
    Free,
    Paid,
    #[default]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ModeSpec {
    pub mode: ConnectionMode,
    pub wireless: bool,
    /// "virtual_desktop" | "meta_link" | "steamvr".
    pub requires: Vec<String>,
    pub openxr: RuntimeKind,
    /// Ejecutables (en minúsculas) que estorban a este modo.
    pub conflicts: Vec<String>,
    /// Claves de es.json con los pasos para conectar.
    pub steps: Vec<String>,
    #[serde(default)]
    pub cost: Cost,
    /// Clave de es.json con el precio aproximado.
    #[serde(default)]
    pub price_key: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HeadsetProfile {
    pub id: String,
    pub name_key: String,
    pub per_eye: (u32, u32),
    pub refresh_hz: Vec<u32>,
    pub codecs: Vec<String>,
    pub modes: Vec<ModeSpec>,
}

/// Perfiles incluidos en el programa.
pub fn builtin() -> Vec<HeadsetProfile> {
    [
        include_str!("../data/headsets/quest2.json"),
        include_str!("../data/headsets/quest3.json"),
        include_str!("../data/headsets/quest3s.json"),
        include_str!("../data/headsets/questpro.json"),
    ]
        .iter()
        .map(|t| serde_json::from_str(t).expect("perfil de visor embebido inválido"))
        .collect()
}

pub fn find(id: &str) -> Option<HeadsetProfile> {
    builtin().into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quest2_loads() {
        let p = find("quest2").unwrap();
        assert_eq!(p.modes.len(), 4);
        assert_eq!(p.per_eye, (1832, 1920));
        assert_eq!(p.refresh_hz, vec![72, 80, 90, 120]);
    }

    #[test]
    fn quest2_has_no_av1() {
        let p = find("quest2").unwrap();
        assert!(!p.codecs.iter().any(|c| c == "av1"));
    }

    #[test]
    fn profile_keys_exist_in_es_json() {
        let es: serde_json::Value =
            serde_json::from_str(include_str!("../../src/i18n/es.json")).unwrap();
        let es = es.as_object().unwrap();
        for p in builtin() {
            assert!(es.contains_key(&p.name_key), "falta {}", p.name_key);
            for m in &p.modes {
                for s in &m.steps {
                    assert!(es.contains_key(s), "falta {s}");
                }
                if let Some(k) = &m.price_key {
                    assert!(es.contains_key(k), "falta {k}");
                }
            }
        }
    }

    #[test]
    fn quest2_costs() {
        let p = find("quest2").unwrap();
        let m = |mode| p.modes.iter().find(|m| m.mode == mode).unwrap();
        let vd = m(ConnectionMode::VirtualDesktop);
        assert_eq!(vd.cost, Cost::Paid);
        assert_eq!(vd.price_key.as_deref(), Some("price.virtual_desktop"));
        for mode in [ConnectionMode::LinkCable, ConnectionMode::AirLink, ConnectionMode::SteamLink] {
            assert_eq!(m(mode).cost, Cost::Free);
        }
    }

    #[test]
    fn missing_cost_is_unknown() {
        let json = r#"{"mode":"LinkCable","wireless":false,"requires":[],"openxr":"Meta","conflicts":[],"steps":[]}"#;
        let m: ModeSpec = serde_json::from_str(json).unwrap();
        assert_eq!(m.cost, Cost::Unknown);
        assert_eq!(m.price_key, None);
    }
}
