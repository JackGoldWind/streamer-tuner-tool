//! Clasifica un juego para VR: nativo, con mod específico o solo con mod universal.

use serde::{Deserialize, Serialize};

use crate::headset::Cost;
use crate::modstate::ModState;
use crate::steam::SteamGame;
use crate::raipal::{EngineInfo, Engine, GameIds, ModDb, RaiMod};
use crate::vrdata::{ExtraMod, UniversalKind, UniversalTraits};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum NativeVr {
    VrOnly,
    VrSupported,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum ModSource {
    Own,
    RaiPal,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModRef {
    pub id: String,
    pub title: String,
    pub author: String,
    pub website: String,
    pub source: ModSource,
    pub motion_controls: Option<bool>,
    pub cost: Cost,
    pub price_key: Option<String>,
    pub installable: bool,
    pub guide_steps: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct UniversalPick {
    pub kind: UniversalKind,
    pub mods: Vec<ModRef>,
    pub tested_config: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum SupportKind {
    Native,
    SpecificMod,
    UniversalMod,
    Unknown,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VrSupport {
    pub kind: SupportKind,
    pub native: Option<NativeVr>,
    pub specific: Vec<ModRef>,
    pub universal: Option<UniversalPick>,
    pub engine: Option<EngineInfo>,
}

/// Todo lo que se sabe de un juego para VR: qué mod hay, cuál está cargado y su estado.
#[derive(Serialize, Clone, Debug)]
pub struct GameVrReport {
    pub steam: Option<SteamGame>,
    pub support: VrSupport,
    pub state: ModState,
    pub loaded_is_worse: bool,
    pub universal_traits: Option<UniversalTraits>,
    /// Nombres de detección de los mods universales cargados (para nombrar el cargado en el aviso).
    #[serde(default)]
    pub loaded_detect_names: Vec<String>,
    /// Último cierre del juego según sus informes (con su fecha); `None` si no hay.
    #[serde(default)]
    pub crash: Option<crate::crash::CrashFacts>,
    /// Conexión real de las gafas en este momento; `None` si SteamVR está cerrado o no se pudo leer.
    #[serde(default)]
    pub connection: Option<crate::vrconn::DetectedConnection>,
}

pub struct GameKeys {
    pub steam: Option<String>,
    pub exe: Option<String>,
    pub title: Option<String>,
}

/// Minúsculas, sin `.exe` final, solo `[a-z0-9]`.
pub fn normalize(s: &str) -> String {
    let lower = s.trim().to_lowercase();
    let base = lower.strip_suffix(".exe").unwrap_or(&lower);
    base.chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

fn matches(ids: &GameIds, keys: &GameKeys) -> bool {
    if let Some(steam) = keys.steam.as_deref().filter(|s| !s.is_empty()) {
        if ids.steam.iter().any(|x| x == steam) {
            return true;
        }
    }
    if let Some(exe) = keys.exe.as_deref().map(normalize).filter(|s| !s.is_empty()) {
        if ids.normalized_executable.iter().any(|x| *x == exe) {
            return true;
        }
    }
    if let Some(title) = keys.title.as_deref().map(normalize).filter(|s| !s.is_empty()) {
        if ids.normalized_title.iter().any(|x| *x == title) {
            return true;
        }
    }
    false
}

fn rai_ref(m: &RaiMod) -> ModRef {
    ModRef {
        id: m.id.clone(),
        title: m.title.clone(),
        author: m.author.clone(),
        website: m.website.clone(),
        source: ModSource::RaiPal,
        motion_controls: None,
        cost: Cost::Unknown,
        price_key: None,
        installable: m.installable,
        guide_steps: Vec::new(),
    }
}

fn extra_ref(m: &ExtraMod) -> ModRef {
    ModRef {
        id: m.id.clone(),
        title: m.title.clone(),
        author: m.author.clone(),
        website: m.website.clone(),
        source: ModSource::Own,
        motion_controls: m.motion_controls,
        cost: m.cost,
        price_key: m.price_key.clone(),
        installable: false,
        guide_steps: m.guide_steps.clone(),
    }
}

pub fn classify(
    keys: &GameKeys,
    native: Option<NativeVr>,
    engine: Option<EngineInfo>,
    db: &ModDb,
    extra: &[ExtraMod],
    // Los rasgos de cada tipo (controles, SteamVR) los usa quien muestra el resultado.
    _universal: &[UniversalTraits],
) -> VrSupport {
    let mut specific: Vec<ModRef> = extra.iter().filter(|m| matches(&m.game_ids, keys)).map(extra_ref).collect();
    for m in db.mods.iter().filter(|m| m.tags.iter().any(|t| t == "game-specific-vr") && matches(&m.game_ids, keys)) {
        if !specific.iter().any(|s| s.website == m.website) {
            specific.push(rai_ref(m));
        }
    }

    let universal = engine.as_ref().and_then(|e| {
        let (kind, tag, config_tag) = match e.engine {
            Engine::Unity => (UniversalKind::Uuvr, "uuvr", "uuvr-config"),
            Engine::Unreal => (UniversalKind::Uevr, "uevr", "uevr-config"),
            _ => return None,
        };
        let has = |m: &&RaiMod, t: &str| m.tags.iter().any(|x| x == t);
        Some(UniversalPick {
            kind,
            mods: db.mods.iter().filter(|m| has(m, tag)).map(rai_ref).collect(),
            tested_config: db.mods.iter().any(|m| has(&m, config_tag) && matches(&m.game_ids, keys)),
        })
    });

    let kind = if native.is_some() {
        SupportKind::Native
    } else if !specific.is_empty() {
        SupportKind::SpecificMod
    } else if universal.is_some() {
        SupportKind::UniversalMod
    } else {
        SupportKind::Unknown
    };
    VrSupport { kind, native, specific, universal, engine }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raipal::parse_mods;
    use crate::vrdata::{extra_mods, universal};

    fn db() -> ModDb {
        parse_mods(include_str!("fixtures/raipal-mods.json")).unwrap()
    }

    fn keys(steam: Option<&str>, exe: Option<&str>, title: Option<&str>) -> GameKeys {
        GameKeys { steam: steam.map(Into::into), exe: exe.map(Into::into), title: title.map(Into::into) }
    }

    fn eng(engine: Engine, version: Option<(u32, u32, u32)>) -> Option<EngineInfo> {
        Some(EngineInfo { engine, version })
    }

    #[test]
    fn normalize_examples() {
        assert_eq!(normalize("The Stanley Parable Ultra Deluxe.exe"), "thestanleyparableultradeluxe");
    }

    #[test]
    fn stanley_specific_own_first() {
        let r = classify(&keys(Some("1703340"), None, None), None, eng(Engine::Unity, Some((2019, 4, 33))), &db(), &extra_mods(), &universal());
        assert_eq!(r.kind, SupportKind::SpecificMod);
        assert_eq!(r.specific[0].id, "stanley-vr");
        assert_eq!(r.specific[0].source, ModSource::Own);
        let u = r.universal.unwrap();
        assert_eq!(u.kind, UniversalKind::Uuvr);
        assert!(!u.tested_config);
        assert_eq!(u.mods.len(), 2);
    }

    #[test]
    fn neon_white_specific_raipal() {
        let r = classify(&keys(Some("1533420"), None, None), None, eng(Engine::Unity, None), &db(), &extra_mods(), &universal());
        assert_eq!(r.specific[0].id, "HeavenVr");
        assert!(r.specific[0].installable);
        assert_eq!(r.specific[0].source, ModSource::RaiPal);
        assert_eq!(r.specific[0].cost, Cost::Unknown);
    }

    #[test]
    fn native_wins() {
        let r = classify(&keys(Some("1703340"), None, None), Some(NativeVr::VrOnly), None, &db(), &extra_mods(), &universal());
        assert_eq!(r.kind, SupportKind::Native);
        assert_eq!(r.native, Some(NativeVr::VrOnly));
    }

    #[test]
    fn unreal_universal() {
        let r = classify(&keys(Some("1"), None, None), None, eng(Engine::Unreal, None), &db(), &extra_mods(), &universal());
        assert_eq!(r.kind, SupportKind::UniversalMod);
        let u = r.universal.unwrap();
        assert_eq!(u.kind, UniversalKind::Uevr);
        assert_eq!(u.mods[0].id, "chihuahua-uevr");
        assert!(!u.tested_config);
    }

    #[test]
    fn tested_config_detected() {
        // config-uuvr-peak: Steam 3527290, exe "peak".
        let r = classify(&keys(Some("3527290"), None, None), None, eng(Engine::Unity, None), &db(), &extra_mods(), &universal());
        assert!(r.universal.unwrap().tested_config);
        let r = classify(&keys(Some("384190"), None, None), None, eng(Engine::Unreal, None), &db(), &extra_mods(), &universal());
        assert!(r.universal.unwrap().tested_config);
    }

    #[test]
    fn unknown_without_data() {
        let r = classify(&keys(None, None, None), None, None, &db(), &extra_mods(), &universal());
        assert_eq!(r.kind, SupportKind::Unknown);
        assert!(r.specific.is_empty());
        assert!(r.universal.is_none());
    }

    #[test]
    fn match_by_exe() {
        let mut d = db();
        d.mods.push(RaiMod {
            id: "exe-mod".into(),
            title: "Exe".into(),
            author: String::new(),
            website: "https://example.com/exe".into(),
            description: String::new(),
            tags: vec!["game-specific-vr".into()],
            game_ids: GameIds { normalized_executable: vec!["mygame".into()], ..Default::default() },
            engine: None,
            unity_backend: None,
            installable: false,
        });
        let r = classify(&keys(None, Some("MyGame.exe"), None), None, None, &d, &[], &[]);
        assert_eq!(r.kind, SupportKind::SpecificMod);
        assert_eq!(r.specific[0].id, "exe-mod");
    }
}
