//! "Algo falla": casa un síntoma con los problemas conocidos según lo observado
//! (soporte del juego, mod cargado, programas de VR en marcha, comprobación OpenXR).

use serde::Serialize;

use crate::connection::{Check, CheckStatus};
use crate::crash::CrashFacts;
use crate::headset::ConnectionMode;
use crate::modstate::{LoaderHealth, ModState};
use crate::vrconn::modes_for;
use crate::vrdata::{ExtraMod, KnownIssue, Symptom, UniversalTraits};
use crate::vrenv::VrEnv;
use crate::vrsupport::VrSupport;

pub struct DiagInput<'a> {
    pub support: &'a VrSupport,
    pub state: &'a ModState,
    pub env: &'a VrEnv,
    pub openxr_check: Option<&'a Check>,
    pub universal: &'a [UniversalTraits],
    pub crash: Option<&'a CrashFacts>,
    pub extra: &'a [ExtraMod],
}

/// Todos los ids que `conditions` puede devolver, en el orden en que los evalúa.
pub const CONDITION_IDS: &[&str] = &[
    "universal_loaded",
    "specific_exists",
    "universal_without_controls",
    "controllers_unknown",
    "several_streamers",
    "openxr_mismatch",
    "mod_needs_steamvr",
    "steamvr_not_running",
    "not_native",
    "no_mod_loaded",
    "connection_unsupported",
    "loader_in_temp",
    "loader_target_missing",
    "loader_not_loaded",
    "crash_recent",
    "crash_after_controller_reconnect",
    "crash_in_steamvr",
    "crash_low_memory",
];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct IssueMatch {
    pub id: String,
    pub explain_key: String,
    pub solution_key: String,
    pub weight: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Diagnosis {
    pub symptom: Symptom,
    pub matches: Vec<IssueMatch>,
    pub facts: Vec<&'static str>,
}

fn universal_named<'a>(
    names: impl Iterator<Item = &'a str>,
    universal: &[UniversalTraits],
) -> Vec<&UniversalTraits> {
    let names: Vec<String> = names.map(str::to_lowercase).collect();
    universal
        .iter()
        .filter(|u| {
            u.detect_names
                .iter()
                .any(|d| !d.is_empty() && names.iter().any(|n| n.contains(&d.to_lowercase())))
        })
        .collect()
}

/// ¿Hay un mod universal en la carpeta de plugins del cargador, esté activo o no?
pub fn universal_in_plugins(state: &ModState, universal: &[UniversalTraits]) -> bool {
    !universal_named(state.plugins.iter().map(String::as_str), universal).is_empty()
}

/// Mods universales que se cargan ahora. Con cargador solo cuenta su carpeta de plugins, y nada si
/// está desactivado o su destino no existe (el registro es historia). Sin cargador detectado, lo
/// que digan las carpetas y el registro.
pub fn universal_loaded<'a>(state: &ModState, universal: &'a [UniversalTraits]) -> Vec<&'a UniversalTraits> {
    let plugins = state.plugins.iter().map(String::as_str);
    match &state.loader {
        Some(l) if !l.active() => vec![],
        Some(_) => universal_named(plugins, universal),
        None => {
            let log = state.log.iter().flat_map(|l| l.mods.iter().map(|m| m.name.as_str()));
            universal_named(plugins.chain(log), universal)
        }
    }
}

fn loaded_universal<'a>(input: &'a DiagInput) -> Vec<&'a UniversalTraits> {
    universal_loaded(input.state, input.universal)
}

fn streamer_groups(running: &[String]) -> usize {
    const GROUPS: [&str; 3] = ["virtualdesktop.streamer.exe", "oculusclient.exe", "vrserver.exe"];
    GROUPS.iter().filter(|g| running.iter().any(|r| r.eq_ignore_ascii_case(g))).count()
}

/// Conexiones que admite el mod de referencia: el específico recomendado si existe
/// (los de Rai Pal no traen lista: vacío); si no, el primer universal cargado. Vacío = no se sabe.
pub fn reference_connections(
    support: &VrSupport,
    state: &ModState,
    extra: &[ExtraMod],
    universal: &[UniversalTraits],
) -> Vec<ConnectionMode> {
    if let Some(specific) = support.specific.first() {
        return extra
            .iter()
            .find(|m| m.id == specific.id)
            .map(|m| m.connections.clone())
            .unwrap_or_default();
    }
    universal_loaded(state, universal)
        .first()
        .map(|u| u.connections.clone())
        .unwrap_or_default()
}

/// Ids de las condiciones que se cumplen, en el orden de `CONDITION_IDS`.
pub fn conditions(input: &DiagInput) -> Vec<&'static str> {
    let loaded = loaded_universal(input);
    let log = input.state.log.as_ref();
    let steamvr_running = input.env.running.iter().any(|r| r.eq_ignore_ascii_case("vrserver.exe"));
    let reference = reference_connections(input.support, input.state, input.extra, input.universal);
    let connection_unsupported = input.env.connection.as_ref().is_some_and(|c| {
        !reference.is_empty() && !modes_for(c.kind).iter().any(|m| reference.contains(m))
    });
    let loader = input.state.loader.as_ref();
    let crash_recent = input.crash.filter(|c| c.newer_than_log);
    let checks = [
        ("universal_loaded", !loaded.is_empty()),
        ("specific_exists", !input.support.specific.is_empty()),
        ("universal_without_controls", loaded.iter().any(|u| u.motion_controls == Some(false))),
        ("controllers_unknown", log.is_some_and(|l| l.unknown_controllers)),
        ("several_streamers", streamer_groups(&input.env.running) >= 2),
        ("openxr_mismatch", input.openxr_check.is_some_and(|c| c.status == CheckStatus::Fail)),
        ("mod_needs_steamvr", loaded.iter().any(|u| u.needs_steamvr)),
        ("steamvr_not_running", !steamvr_running),
        ("not_native", input.support.native.is_none()),
        (
            "no_mod_loaded",
            match loader {
                Some(l) => !l.active(),
                None => input.state.plugins.is_empty() && log.is_none_or(|l| l.mods.is_empty()),
            },
        ),
        ("connection_unsupported", connection_unsupported),
        ("loader_in_temp", loader.is_some_and(|l| l.in_temp || l.health == LoaderHealth::TargetInTemp)),
        ("loader_target_missing", loader.is_some_and(|l| l.health == LoaderHealth::TargetMissing)),
        (
            "loader_not_loaded",
            loader.is_some_and(|l| l.enabled) && input.state.log_is_current() && log.is_some_and(|l| !l.bepinex),
        ),
        ("crash_recent", crash_recent.is_some()),
        (
            "crash_after_controller_reconnect",
            crash_recent.is_some_and(|c| c.controllers_reconnected),
        ),
        (
            "crash_in_steamvr",
            crash_recent.is_some_and(|c| {
                c.module.as_deref().is_some_and(|m| {
                    let m = m.to_lowercase();
                    m == "vrclient_x64.dll" || m.starts_with("vrserver")
                })
            }),
        ),
        ("crash_low_memory", crash_recent.is_some_and(|c| c.memory_used_pct.is_some_and(|p| p >= 85))),
    ];
    checks.into_iter().filter(|(_, ok)| *ok).map(|(id, _)| id).collect()
}

/// Problemas con ese síntoma cuyas condiciones se cumplen todas; mayor peso primero, luego id.
pub fn diagnose(symptom: Symptom, input: &DiagInput, issues: &[KnownIssue]) -> Diagnosis {
    let facts = conditions(input);
    let mut matches: Vec<IssueMatch> = issues
        .iter()
        .filter(|i| i.symptoms.contains(&symptom))
        .filter(|i| i.conditions.iter().all(|c| facts.contains(&c.as_str())))
        .map(|i| IssueMatch {
            id: i.id.clone(),
            explain_key: i.explain_key.clone(),
            solution_key: i.solution_key.clone(),
            weight: i.weight,
        })
        .collect();
    matches.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.id.cmp(&b.id)));
    Diagnosis { symptom, matches, facts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Fix;
    use crate::headset::Cost;
    use crate::headset::ConnectionMode;
    use crate::modstate::{parse_player_log, Loader, LoaderHealth, LoadedMod, LogFacts};
    use crate::vrconn::{DetectedConnection, LiveConnection};
    use crate::vrdata::extra_mods;
    use crate::vrdata::{known_issues, universal};
    use crate::vrsupport::{ModRef, ModSource, NativeVr, SupportKind, UniversalPick};
    use crate::vrdata::UniversalKind;
    use std::collections::HashSet;

    const LOG: &str = include_str!("fixtures/player-uuvr.log");
    const BEFORE: &str = "2026-12-08T10:00:00+01:00";
    const LOADER_AT: &str = "2026-12-09T10:00:00+01:00";
    const AFTER: &str = "2026-12-09T12:00:00+01:00";

    fn mod_ref(id: &str) -> ModRef {
        ModRef {
            id: id.into(),
            title: id.into(),
            author: "x".into(),
            website: "https://example.com".into(),
            source: ModSource::Own,
            motion_controls: Some(true),
            cost: Cost::Free,
            price_key: None,
            installable: false,
            guide_steps: vec![],
        }
    }

    fn stanley_support() -> VrSupport {
        VrSupport {
            kind: SupportKind::SpecificMod,
            native: None,
            specific: vec![mod_ref("stanley-vr")],
            universal: Some(UniversalPick {
                kind: UniversalKind::Uuvr,
                mods: vec![mod_ref("uuvr")],
                tested_config: false,
            }),
            engine: None,
        }
    }

    fn native_support() -> VrSupport {
        VrSupport {
            kind: SupportKind::Native,
            native: Some(NativeVr::VrSupported),
            specific: vec![],
            universal: None,
            engine: None,
        }
    }

    fn env(running: &[&str]) -> VrEnv {
        VrEnv {
            virtual_desktop: false,
            meta_link: false,
            steamvr: false,
            openxr_active: None,
            openxr_available: vec![],
            network: None,
            running: running.iter().map(|s| s.to_string()).collect(),
            connection: None,
        }
    }

    fn uuvr_state() -> ModState {
        ModState { loader: None, plugins: vec![], log: Some(parse_player_log(LOG)) }
    }

    fn ids(d: &Diagnosis) -> Vec<&str> {
        d.matches.iter().map(|m| m.id.as_str()).collect()
    }

    fn run(
        support: &VrSupport,
        state: &ModState,
        env: &VrEnv,
        check: Option<&Check>,
        symptom: Symptom,
    ) -> Diagnosis {
        let uni = universal();
        let extra = extra_mods();
        let input = DiagInput { support, state, env, openxr_check: check, universal: &uni, crash: None, extra: &extra };
        diagnose(symptom, &input, &known_issues())
    }

    fn run_crash(support: &VrSupport, state: &ModState, crash: &CrashFacts) -> Diagnosis {
        let uni = universal();
        let extra = extra_mods();
        let e = env(&["vrserver.exe"]);
        let input = DiagInput {
            support,
            state,
            env: &e,
            openxr_check: None,
            universal: &uni,
            crash: Some(crash),
            extra: &extra,
        };
        diagnose(Symptom::Crash, &input, &known_issues())
    }

    fn crash_facts() -> CrashFacts {
        CrashFacts {
            module: Some("UnityPlayer.dll".into()),
            managed_frame: None,
            controllers_reconnected: true,
            eye_texture_error: false,
            memory_used_pct: Some(86),
            happened_at: None,
            newer_than_log: true,
            log_date_known: true,
        }
    }

    fn stanley_loaded_state(health: LoaderHealth, bepinex: bool) -> ModState {
        ModState {
            loader: Some(Loader {
                target: "D:/Mods/StanleyVR".into(),
                rai_pal: true,
                enabled: true,
                proxy_dll: Some("winhttp.dll".into()),
                health,
                in_temp: false,
                changed: Some(LOADER_AT.into()),
            }),
            plugins: vec![],
            log: Some(LogFacts {
                mods: vec![LoadedMod { name: "StanleyVr".into(), version: Some("0.3.0".into()) }],
                openvr: false,
                openxr: true,
                unknown_controllers: false,
                bepinex,
                modified: Some(AFTER.into()),
            }),
        }
    }

    fn with_connection(kind: LiveConnection) -> VrEnv {
        let mut e = env(&["vrserver.exe"]);
        e.connection = Some(DetectedConnection {
            kind,
            driver: "x".into(),
            hmd: "y".into(),
            logged_at: None,
            file_modified: None,
        });
        e
    }

    #[test]
    fn stanley_on_steam_link() {
        let state = stanley_loaded_state(LoaderHealth::Ok, true);
        let sup = VrSupport { universal: None, ..stanley_support() };
        let d = run(&sup, &state, &with_connection(LiveConnection::SteamLink), None, Symptom::NoControls);
        assert_eq!(d.matches[0].id, "mod_unsupported_connection");
        assert!(d.facts.contains(&"connection_unsupported"));
    }

    #[test]
    fn stanley_on_air_link_is_fine() {
        let state = stanley_loaded_state(LoaderHealth::Ok, true);
        let sup = VrSupport { universal: None, ..stanley_support() };
        let d = run(&sup, &state, &with_connection(LiveConnection::MetaLink), None, Symptom::NoControls);
        assert!(!d.facts.contains(&"connection_unsupported"));
    }

    #[test]
    fn unknown_connections_never_unsupported() {
        // `uuvr` no está en mods-extra: sin lista de conexiones, nunca se acusa.
        let state = stanley_loaded_state(LoaderHealth::Ok, true);
        let sup = VrSupport { specific: vec![mod_ref("mod-sin-datos")], ..stanley_support() };
        let d = run(&sup, &state, &with_connection(LiveConnection::SteamLink), None, Symptom::NoControls);
        assert!(!d.facts.contains(&"connection_unsupported"));
        let none = reference_connections(&sup, &state, &extra_mods(), &universal());
        assert!(none.is_empty());
    }

    #[test]
    fn reference_connections_prefers_specific_then_universal() {
        let state = stanley_loaded_state(LoaderHealth::Ok, true);
        let sup = VrSupport { universal: None, ..stanley_support() };
        let c = reference_connections(&sup, &state, &extra_mods(), &universal());
        assert!(c.contains(&ConnectionMode::AirLink) && !c.contains(&ConnectionMode::SteamLink));
        // Sin específico: el primer universal cargado.
        let uni = vec![UniversalTraits {
            kind: UniversalKind::Uuvr,
            motion_controls: None,
            needs_steamvr: false,
            detect_names: vec!["stanleyvr".into()],
            connections: vec![ConnectionMode::SteamLink],
        }];
        let sup = VrSupport { specific: vec![], universal: None, ..stanley_support() };
        let state = ModState { plugins: vec!["StanleyVR".into()], ..state };
        let c = reference_connections(&sup, &state, &extra_mods(), &uni);
        assert_eq!(c, vec![ConnectionMode::SteamLink]);
        // Sin nada que sirva de referencia.
        assert!(reference_connections(&sup, &state, &extra_mods(), &[]).is_empty());
    }

    #[test]
    fn temp_loader_first() {
        let state = stanley_loaded_state(LoaderHealth::TargetInTemp, false);
        let sup = VrSupport { universal: None, ..stanley_support() };
        let d = run(&sup, &state, &env(&["vrserver.exe"]), None, Symptom::NoControls);
        assert_eq!(d.matches[0].id, "mod_installed_from_temp");
        assert!(ids(&d).contains(&"mod_not_loading"));
        let missing = stanley_loaded_state(LoaderHealth::TargetMissing, true);
        let d = run(&sup, &missing, &env(&["vrserver.exe"]), None, Symptom::NoVr);
        assert_eq!(d.matches[0].id, "mod_target_missing");
        assert!(!ids(&d).contains(&"mod_not_loading"));
    }

    /// Registro viejo con UUVR y un cargador instalado o cambiado después.
    fn old_uuvr_log(loader: Loader, plugins: &[&str]) -> ModState {
        let mut log = parse_player_log(LOG);
        log.modified = Some(BEFORE.into());
        ModState {
            loader: Some(loader),
            plugins: plugins.iter().map(|p| p.to_string()).collect(),
            log: Some(log),
        }
    }

    fn healthy_loader() -> Loader {
        stanley_loaded_state(LoaderHealth::Ok, true).loader.unwrap()
    }

    #[test]
    fn disabled_loader_with_old_uuvr_log_loads_nothing() {
        let st = old_uuvr_log(Loader { enabled: false, ..healthy_loader() }, &["uuvr-mono-legacy"]);
        assert!(universal_loaded(&st, &universal()).is_empty());
        assert!(!crate::commands::loaded_is_worse(&st, &universal(), &stanley_support()));
        let d = run(&stanley_support(), &st, &env(&["vrserver.exe"]), None, Symptom::NoControls);
        assert!(!d.facts.contains(&"universal_loaded"));
        assert!(d.facts.contains(&"no_mod_loaded"));
        assert!(!ids(&d).contains(&"universal_instead_of_specific"));
    }

    #[test]
    fn stanley_loader_with_old_uuvr_log_is_not_universal() {
        let st = old_uuvr_log(Loader { rai_pal: false, ..healthy_loader() }, &["StanleyVR"]);
        assert!(universal_loaded(&st, &universal()).is_empty());
        let d = run(&stanley_support(), &st, &env(&["vrserver.exe"]), None, Symptom::NoControls);
        assert!(!ids(&d).contains(&"universal_instead_of_specific"));
        // Con el destino borrado, el registro también es historia.
        let st = old_uuvr_log(Loader { health: LoaderHealth::TargetMissing, ..healthy_loader() }, &[]);
        assert!(universal_loaded(&st, &universal()).is_empty());
    }

    #[test]
    fn healthy_loader_counts_only_its_plugins() {
        let st = old_uuvr_log(healthy_loader(), &["uuvr-mono-legacy"]);
        assert_eq!(universal_loaded(&st, &universal()).len(), 1);
    }

    #[test]
    fn loader_not_loaded_needs_a_log_newer_than_the_loader() {
        let sup = VrSupport { universal: None, ..stanley_support() };
        let mut st = stanley_loaded_state(LoaderHealth::Ok, false);
        let facts = |st: &ModState| run(&sup, st, &env(&["vrserver.exe"]), None, Symptom::NoControls).facts;
        assert!(facts(&st).contains(&"loader_not_loaded"));
        st.log.as_mut().unwrap().modified = Some(BEFORE.into());
        assert!(!facts(&st).contains(&"loader_not_loaded"));
        st.log.as_mut().unwrap().modified = None;
        assert!(!facts(&st).contains(&"loader_not_loaded"));
    }

    #[test]
    fn existing_target_in_temp_is_warned() {
        let mut st = stanley_loaded_state(LoaderHealth::Ok, true);
        st.loader.as_mut().unwrap().in_temp = true;
        let sup = VrSupport { universal: None, ..stanley_support() };
        let d = run(&sup, &st, &env(&["vrserver.exe"]), None, Symptom::NoControls);
        assert_eq!(d.matches[0].id, "mod_installed_from_temp");
    }

    #[test]
    fn crash_reconnect() {
        let state = stanley_loaded_state(LoaderHealth::Ok, true);
        let sup = stanley_support();
        let d = run_crash(&sup, &state, &crash_facts());
        assert_eq!(d.matches[0].id, "crash_controller_reconnect");
        assert!(ids(&d).contains(&"crash_low_memory"));
        assert!(!ids(&d).contains(&"crash_steamvr"));
        let old = CrashFacts { newer_than_log: false, ..crash_facts() };
        let d = run_crash(&sup, &state, &old);
        assert!(!ids(&d).contains(&"crash_controller_reconnect"));
        assert!(!ids(&d).contains(&"crash_low_memory"));
    }

    #[test]
    fn crash_in_steamvr_module_any_case() {
        let state = stanley_loaded_state(LoaderHealth::Ok, true);
        for m in ["VRClient_x64.dll", "vrserver.exe"] {
            let c = CrashFacts { module: Some(m.into()), controllers_reconnected: false, ..crash_facts() };
            let d = run_crash(&stanley_support(), &state, &c);
            assert!(ids(&d).contains(&"crash_steamvr"), "{m}");
        }
        let c = CrashFacts { memory_used_pct: Some(84), ..crash_facts() };
        assert!(!ids(&run_crash(&stanley_support(), &state, &c)).contains(&"crash_low_memory"));
    }

    #[test]
    fn stanley_upside_down() {
        let d = run(
            &stanley_support(),
            &uuvr_state(),
            &env(&["vrserver.exe", "virtualdesktop.streamer.exe"]),
            None,
            Symptom::UpsideDown,
        );
        assert_eq!(d.matches[0].id, "universal_instead_of_specific");
        assert!(ids(&d).contains(&"several_streamers"));
    }

    #[test]
    fn stanley_no_controls() {
        let d = run(&stanley_support(), &uuvr_state(), &env(&["vrserver.exe"]), None, Symptom::NoControls);
        assert_eq!(d.matches[0].id, "universal_instead_of_specific");
        assert!(ids(&d).contains(&"controllers_unknown"));
        assert!(ids(&d).contains(&"universal_no_motion_controls"));
        let w: Vec<u32> = d.matches.iter().map(|m| m.weight).collect();
        assert!(w.windows(2).all(|p| p[0] >= p[1]));
    }

    #[test]
    fn single_streamer_no_several() {
        let d = run(&stanley_support(), &uuvr_state(), &env(&["vrserver.exe"]), None, Symptom::UpsideDown);
        assert!(!ids(&d).contains(&"several_streamers"));
        assert!(!d.facts.contains(&"several_streamers"));
    }

    #[test]
    fn no_match_returns_facts() {
        let state = ModState { loader: None, plugins: vec![], log: None };
        let d = run(&native_support(), &state, &env(&["vrserver.exe"]), None, Symptom::Stutter);
        assert!(d.matches.is_empty());
        assert!(d.facts.contains(&"no_mod_loaded"));
        assert!(!d.facts.contains(&"not_native"));
        assert!(!d.facts.contains(&"steamvr_not_running"));
    }

    #[test]
    fn needs_steamvr() {
        let d = run(&stanley_support(), &uuvr_state(), &env(&[]), None, Symptom::NoVr);
        assert!(ids(&d).contains(&"needs_steamvr"));
    }

    #[test]
    fn universal_by_plugin_folder_and_specific_name_never_universal() {
        let uni = universal();
        let sup = stanley_support();
        let e = env(&[]);
        let plugin = ModState { loader: None, plugins: vec!["uuvr-mono-legacy".into()], log: None };
        let input = DiagInput { support: &sup, state: &plugin, env: &e, openxr_check: None, universal: &uni, crash: None, extra: &[] };
        assert!(conditions(&input).contains(&"universal_loaded"));
        assert!(!conditions(&input).contains(&"no_mod_loaded"));

        let stanley = ModState {
            loader: None,
            plugins: vec!["StanleyVR".into()],
            log: Some(LogFacts {
                mods: vec![LoadedMod { name: "StanleyVR".into(), version: None }],
                openvr: false,
                openxr: false,
                unknown_controllers: false,
                bepinex: false,
                modified: None,
            }),
        };
        let input = DiagInput { support: &sup, state: &stanley, env: &e, openxr_check: None, universal: &uni, crash: None, extra: &[] };
        assert!(!conditions(&input).contains(&"universal_loaded"));
        for u in &uni {
            for n in &u.detect_names {
                assert!(!"stanleyvr".contains(n.as_str()));
            }
        }
    }

    #[test]
    fn openxr_mismatch_from_failed_check() {
        let fail = Check {
            id: "openxr".into(),
            status: CheckStatus::Fail,
            evidence: None,
            fix: Fix::None,
        };
        let d = run(&native_support(), &uuvr_state(), &env(&["vrserver.exe"]), Some(&fail), Symptom::NoVr);
        assert!(ids(&d).contains(&"openxr_mismatch"));
        let ok = Check { status: CheckStatus::Ok, ..fail };
        let d = run(&native_support(), &uuvr_state(), &env(&["vrserver.exe"]), Some(&ok), Symptom::NoVr);
        assert!(!ids(&d).contains(&"openxr_mismatch"));
    }

    #[test]
    fn issue_conditions_known() {
        let known: HashSet<&str> = CONDITION_IDS.iter().copied().collect();
        assert_eq!(known.len(), CONDITION_IDS.len(), "ids repetidos");
        for i in known_issues() {
            for c in &i.conditions {
                assert!(known.contains(c.as_str()), "{} usa la condición desconocida {c}", i.id);
            }
        }
        // Un escenario que activa todo lo posible: cada id emitido debe estar en la lista.
        let uni = universal();
        let sup = stanley_support();
        let state = uuvr_state();
        let e = env(&["virtualdesktop.streamer.exe", "oculusclient.exe"]);
        let fail = Check { id: "openxr".into(), status: CheckStatus::Fail, evidence: None, fix: Fix::None };
        let input = DiagInput { support: &sup, state: &state, env: &e, openxr_check: Some(&fail), universal: &uni, crash: None, extra: &[] };
        let empty = ModState { loader: None, plugins: vec![], log: None };
        let nat = native_support();
        let input2 = DiagInput { support: &nat, state: &empty, env: &e, openxr_check: None, universal: &uni, crash: None, extra: &[] };
        let mut emitted = conditions(&input);
        emitted.extend(conditions(&input2));
        assert!(!emitted.is_empty());
        for c in emitted {
            assert!(known.contains(c), "conditions() emite {c} que no está en CONDITION_IDS");
        }
    }
}
