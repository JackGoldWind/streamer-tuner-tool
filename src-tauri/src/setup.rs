//! Motor de Configurar: decide la lista ordenada de pasos (automáticos y manuales)
//! para que un juego funcione en VR. Es puro: no escribe nada; Task 8 aplica los pasos.

use serde::Serialize;

use crate::connection::{self, CheckStatus, Fix};
use crate::headset::{ConnectionMode, Cost, HeadsetProfile};
use crate::issues;
use crate::modcfg::{self, CfgFile};
use crate::modstate::{LoaderHealth, ModState};
use crate::vrconn;
use crate::vrdata::{self, ExtraMod, Guide, UniversalKind, UniversalTraits};
use crate::vrenv::VrEnv;
use crate::vrsupport::{GameVrReport, VrSupport};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub enum StepAction {
    CloseProgram { exe: String },
    SetOpenXr { manifest: String },
    DisableRaiPalLoader { dll: String },
    ApplyPreset { preset_id: String },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub enum StepKind {
    Auto(StepAction),
    Manual,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SetupStep {
    pub id: String,
    pub kind: StepKind,
    pub text_key: String,
    pub evidence: Option<String>,
    /// `Some` solo si la app lo comprobó; `None` si lo marca el usuario o no se sabe.
    pub done: Option<bool>,
    /// Claves de texto de los sub-pasos (solo `install_specific`); vacío en los demás.
    pub substeps: Vec<String>,
    /// Conexión que se sugiere cambiar (solo en `connection` cuando no encaja).
    pub suggested: Option<ConnectionMode>,
}

pub struct SetupInput<'a> {
    pub report: &'a GameVrReport,
    pub env: &'a VrEnv,
    pub profile: Option<&'a HeadsetProfile>,
    pub mode: Option<ConnectionMode>,
    /// La elegida (o la que funcionó) para este juego en "Probar conexiones".
    pub chosen: Option<ConnectionMode>,
    pub guide: Option<&'a Guide>,
    /// Archivos `.cfg` leídos del mod cargado (para saber si un preajuste ya está puesto).
    pub cfg: &'a [CfgFile],
}

/// Guía que corresponde al juego: la del mod específico recomendado si lo hay (aunque no
/// tenga guía propia, no se mezcla con la de otro mod); si no, la del universal cargado.
pub fn pick_guide(
    support: &VrSupport,
    state: &ModState,
    universal: &[UniversalTraits],
) -> Option<&'static Guide> {
    if let Some(specific) = support.specific.first() {
        return vrdata::guide_for(&specific.id);
    }
    let loaded = issues::universal_loaded(state, universal);
    let kind = loaded.first()?.kind;
    vrdata::guide_for(match kind {
        UniversalKind::Uuvr => "uuvr",
        UniversalKind::Uevr => "uevr",
    })
}

fn step(id: &str, kind: StepKind, text_key: &str, evidence: Option<String>, done: Option<bool>) -> SetupStep {
    SetupStep { id: id.into(), kind, text_key: text_key.into(), evidence, done, substeps: vec![], suggested: None }
}

fn manual(id: &str, text_key: &str, evidence: Option<String>, done: Option<bool>) -> SetupStep {
    step(id, StepKind::Manual, text_key, evidence, done)
}

/// Modo gratis que el mod admite al que cambiar: (a) misma forma de conexión (con o sin cable)
/// que la actual y con su programa instalado; (b) con su programa instalado; (c) misma forma;
/// (d) el primero gratis.
fn suggest_mode(
    p: &HeadsetProfile,
    supported: &[ConnectionMode],
    live: &[ConnectionMode],
    env: &VrEnv,
) -> Option<ConnectionMode> {
    let wireless = p.modes.iter().find(|m| live.contains(&m.mode)).map(|m| m.wireless);
    let free: Vec<_> = p.modes.iter().filter(|m| m.cost == Cost::Free && supported.contains(&m.mode)).collect();
    let same = |m: &&&crate::headset::ModeSpec| Some(m.wireless) == wireless;
    let inst = |m: &&&crate::headset::ModeSpec| connection::software_installed(p, m.mode, env);
    free.iter()
        .find(|m| same(m) && inst(m))
        .or_else(|| free.iter().find(inst))
        .or_else(|| free.iter().find(same))
        .or_else(|| free.first())
        .map(|m| m.mode)
}

fn connection_step(input: &SetupInput, refs: &[ConnectionMode]) -> Option<SetupStep> {
    let detected = input.env.connection.as_ref();
    let Some(d) = detected else {
        return (!refs.is_empty()).then(|| manual("connection", "setup.connection_check", None, None));
    };
    let driver = Some(d.driver.clone());
    let live = vrconn::modes_for(d.kind);
    if live.is_empty() {
        return Some(manual("connection", "setup.connection_unidentified", driver, None));
    }
    if refs.is_empty() {
        return Some(manual("connection", "setup.connection_unverified", driver, None));
    }
    if live.iter().any(|m| refs.contains(m)) {
        return Some(manual("connection", "setup.connection_ok", driver, Some(true)));
    }
    // Lo que el usuario eligió para este juego manda, si el mod lo admite.
    let suggested = input
        .chosen
        .filter(|m| refs.contains(m))
        .or_else(|| input.profile.and_then(|p| suggest_mode(p, refs, live, input.env)));
    let installed = match (input.profile, suggested) {
        (Some(p), Some(m)) => connection::software_installed(p, m, input.env),
        _ => true,
    };
    let key = if installed { "setup.switch_connection" } else { "setup.switch_connection_install" };
    let mut st = manual("connection", key, driver, Some(false));
    st.suggested = suggested;
    Some(st)
}

fn push_check_steps(input: &SetupInput, out: &mut Vec<SetupStep>) {
    let (Some(profile), Some(mode)) = (input.profile, checks_mode(out, input.mode)) else { return };
    for c in connection::checks(profile, mode, input.env) {
        if c.status != CheckStatus::Fail {
            continue;
        }
        match c.fix {
            Fix::CloseProgram(exe) => out.push(step(
                &format!("close:{exe}"),
                StepKind::Auto(StepAction::CloseProgram { exe: exe.clone() }),
                "setup.close_program",
                Some(exe),
                Some(false),
            )),
            Fix::SetOpenXr(manifest) => out.push(step(
                "openxr",
                StepKind::Auto(StepAction::SetOpenXr { manifest }),
                "setup.set_openxr",
                c.evidence,
                Some(false),
            )),
            _ => {}
        }
    }
}

/// Modo contra el que se calculan y validan los pasos de cerrar programas y OpenXR.
/// Si se sugiere cambiar de conexión son los de la sugerida, para no contradecir ese paso.
pub fn checks_mode(steps: &[SetupStep], saved: Option<ConnectionMode>) -> Option<ConnectionMode> {
    steps.iter().find_map(|s| s.suggested).or(saved)
}

/// ¿El mod específico recomendado ya está cargado? Por los nombres de detección o, sin ellos, por su título.
fn specific_loaded(state: &ModState, specific_id: &str, title: &str, extra: &[ExtraMod]) -> bool {
    let detect: Vec<String> = match extra.iter().find(|m| m.id == specific_id) {
        Some(m) => m.detect_names.iter().map(|d| d.to_lowercase()).collect(),
        None => vec![title.to_lowercase()],
    };
    // Un cargador parado no carga nada, y un registro anterior al cargador es historia.
    if state.loader.as_ref().is_some_and(|l| !l.active()) {
        return false;
    }
    let log = state.log.as_ref().filter(|_| state.loader.is_none() || state.log_is_current());
    let log_names = log.iter().flat_map(|l| l.mods.iter().map(|m| m.name.as_str()));
    state
        .plugins
        .iter()
        .map(String::as_str)
        .chain(log_names)
        .map(str::to_lowercase)
        .any(|n| detect.iter().any(|d| !d.is_empty() && n.contains(d.as_str())))
}

fn preset_steps(input: &SetupInput, guide: &Guide, out: &mut Vec<SetupStep>) {
    for p in &guide.presets {
        let found = input
            .cfg
            .iter()
            .filter(|f| f.name.to_lowercase().contains(&p.file_contains.to_lowercase()))
            .flat_map(|f| f.entries.iter())
            .find(|e| e.section == p.section && e.key == p.key);
        // Sin la clave en el archivo, o con un valor que el propio ajuste no admite, no se ofrece.
        let Some(entry) = found else { continue };
        let Ok(wanted) = modcfg::validate(entry, &p.value) else { continue };
        let done = modcfg::validate(entry, &entry.value).map_or(entry.value == wanted, |cur| cur == wanted);
        out.push(step(
            &format!("preset:{}", p.id),
            StepKind::Auto(StepAction::ApplyPreset { preset_id: p.id.clone() }),
            &p.why_key,
            Some(format!("{} / {} = {}", p.section, p.key, wanted)),
            Some(done),
        ));
    }
}

/// Pasos en orden fijo. Solo decide: no escribe nada. `done` es `Some` solo si la app lo comprobó.
pub fn setup_steps(input: &SetupInput) -> Vec<SetupStep> {
    let report = input.report;
    let state = &report.state;
    let extra = vrdata::extra_mods();
    let universal = vrdata::universal();
    let mut out = Vec::new();

    // 1. Conexión.
    let refs = issues::reference_connections(&report.support, state, &extra, &universal);
    out.extend(connection_step(input, &refs));

    // 2. Programas que estorban y OpenXR.
    push_check_steps(input, &mut out);

    let specific = report.support.specific.first();
    let has_specific = specific.is_some_and(|s| specific_loaded(state, &s.id, &s.title, &extra));
    if let Some(loader) = &state.loader {
        // 3. Cargador instalado en una carpeta temporal o que ya no existe.
        if loader.health != LoaderHealth::Ok || loader.in_temp {
            out.push(manual("loader_reinstall", "setup.reinstall_fixed_folder", None, None));
        }
        // 4. Cargador que trae el mod universal en vez del específico.
        if !loader.rai_pal {
            // Quitarlo se llevaría también el mod específico si es ese cargador el que lo carga.
            if report.loaded_is_worse && !has_specific {
                out.push(manual("remove_other_loader", "setup.remove_other_loader", None, None));
            }
        } else if specific.is_some() && issues::universal_in_plugins(state, &universal) {
            // Sigue a la vista ya desactivado: hecho, con su Deshacer.
            if let Some(dll) = &loader.proxy_dll {
                out.push(step(
                    "disable_raipal",
                    StepKind::Auto(StepAction::DisableRaiPalLoader { dll: dll.clone() }),
                    "setup.disable_raipal",
                    Some(dll.clone()),
                    Some(!loader.enabled),
                ));
            }
        }
    }

    // 5. Mod específico recomendado que aún no está cargado.
    if let Some(s) = specific {
        if !has_specific {
            let mut st = manual("install_specific", "setup.install_specific", Some(s.title.clone()), None);
            st.substeps = extra.iter().find(|m| m.id == s.id).map(|m| m.guide_steps.clone()).unwrap_or_default();
            out.push(st);
        }
    }

    if let Some(guide) = input.guide {
        // 6. Antes de jugar.
        for (n, key) in guide.before.iter().enumerate() {
            out.push(manual(&format!("before:{n}"), key, None, None));
        }
        // 7. Preajustes.
        preset_steps(input, guide, &mut out);
        // 8. Comprobar.
        for (n, key) in guide.verify.iter().enumerate() {
            // Solo con un registro posterior al cargador: uno viejo no dice nada de lo de ahora.
            let done = (key == "guide.verify.bepinex_line" && state.log_is_current())
                .then(|| state.log.as_ref().map(|l| l.bepinex))
                .flatten();
            out.push(manual(&format!("verify:{n}"), key, None, done));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modstate::{Loader, LogFacts};
    use crate::raipal::ModDb;
    use crate::vrenv::{OpenXrRuntime, VrEnv};
    use crate::vrsupport::{classify, GameKeys};

    const BEFORE: &str = "2026-12-08T10:00:00+01:00";
    const LOADER_AT: &str = "2026-12-09T10:00:00+01:00";
    const AFTER: &str = "2026-12-09T12:00:00+01:00";

    fn loader(rai_pal: bool, enabled: bool, health: LoaderHealth) -> Loader {
        Loader {
            target: "BepInEx/core/BepInEx.Preloader.dll".into(),
            rai_pal,
            enabled,
            proxy_dll: Some("winhttp.dll".into()),
            health,
            in_temp: false,
            changed: Some(LOADER_AT.into()),
        }
    }

    fn report(loader: Option<Loader>, bepinex: Option<bool>) -> GameVrReport {
        let extra = vrdata::extra_mods();
        let universal = vrdata::universal();
        let db = ModDb { mods: vec![], skipped: 0 };
        let keys = GameKeys { steam: Some("1703340".into()), exe: None, title: None };
        let support = classify(&keys, None, None, &db, &extra, &universal);
        let state = ModState {
            loader,
            plugins: vec!["UUVR.dll".into()],
            log: bepinex.map(|b| LogFacts {
                mods: vec![],
                openvr: false,
                openxr: false,
                unknown_controllers: false,
                bepinex: b,
                modified: Some(AFTER.into()),
            }),
        };
        GameVrReport {
            steam: None,
            loaded_is_worse: crate::commands::loaded_is_worse(&state, &universal, &support),
            universal_traits: None,
            loaded_detect_names: vec!["uuvr".into()],
            crash: None,
            connection: None,
            support,
            state,
        }
    }

    fn env(connection: Option<vrconn::LiveConnection>, running: &[&str]) -> VrEnv {
        VrEnv {
            virtual_desktop: true,
            meta_link: true,
            steamvr: true,
            openxr_active: Some(OpenXrRuntime { path: "a".into(), kind: crate::headset::RuntimeKind::SteamVr }),
            openxr_available: vec![],
            network: None,
            running: running.iter().map(|s| s.to_string()).collect(),
            connection: connection.map(|kind| vrconn::DetectedConnection {
                kind,
                driver: "vrlink".into(),
                hmd: "x".into(),
                logged_at: None,
                file_modified: None,
            }),
        }
    }

    fn steps(r: &GameVrReport, e: &VrEnv, mode: ConnectionMode) -> Vec<SetupStep> {
        let p = crate::headset::find("quest2").unwrap();
        let guide = vrdata::guide_for("stanley-vr");
        setup_steps(&SetupInput { report: r, env: e, profile: Some(&p), mode: Some(mode), chosen: None, guide, cfg: &[] })
    }

    fn ids(s: &[SetupStep]) -> Vec<&str> {
        s.iter().map(|x| x.id.as_str()).collect()
    }

    fn get<'a>(s: &'a [SetupStep], id: &str) -> &'a SetupStep {
        s.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("falta {id}"))
    }

    #[test]
    fn stanley_case_steps() {
        let r = report(Some(loader(true, true, LoaderHealth::Ok)), Some(true));
        let e = env(Some(vrconn::LiveConnection::SteamLink), &["oculusclient.exe", "vrserver.exe"]);
        let s = steps(&r, &e, ConnectionMode::SteamLink);
        assert_eq!(
            ids(&s),
            // Para Air Link (la sugerida) la app de Meta no estorba, aunque el modo guardado sea Steam Link.
            ["connection", "disable_raipal", "install_specific", "before:0", "before:1", "verify:0"]
        );
        let c = get(&s, "connection");
        assert_eq!(c.kind, StepKind::Manual);
        assert_eq!(c.text_key, "setup.switch_connection");
        assert_eq!(c.done, Some(false));
        assert_eq!(c.evidence.as_deref(), Some("vrlink"));
        assert_eq!(c.suggested, Some(ConnectionMode::AirLink));
        let guide = vrdata::extra_mods().into_iter().find(|m| m.id == "stanley-vr").unwrap().guide_steps;
        assert_eq!(get(&s, "install_specific").substeps, guide);
        assert!(get(&s, "before:0").substeps.is_empty());
        assert_eq!(
            get(&s, "disable_raipal").kind,
            StepKind::Auto(StepAction::DisableRaiPalLoader { dll: "winhttp.dll".into() })
        );
        assert_eq!(get(&s, "disable_raipal").done, Some(false));
        assert_eq!(get(&s, "verify:0").done, Some(true));
    }

    #[test]
    fn connection_chosen_for_the_game_wins_if_the_mod_supports_it() {
        let r = report(Some(loader(true, true, LoaderHealth::Ok)), Some(true));
        let e = env(Some(vrconn::LiveConnection::SteamLink), &["oculusclient.exe", "vrserver.exe"]);
        let p = crate::headset::find("quest2").unwrap();
        let suggested = |chosen: ConnectionMode| {
            let s = setup_steps(&SetupInput {
                report: &r,
                env: &e,
                profile: Some(&p),
                mode: Some(chosen),
                chosen: Some(chosen),
                guide: None,
                cfg: &[],
            });
            get(&s, "connection").suggested
        };
        assert_eq!(suggested(ConnectionMode::LinkCable), Some(ConnectionMode::LinkCable));
        // Steam Link no lo admite StanleyVR: sigue la sugerencia de siempre.
        assert_eq!(suggested(ConnectionMode::SteamLink), Some(ConnectionMode::AirLink));
    }

    #[test]
    fn checks_follow_the_suggested_connection() {
        let r = report(Some(loader(true, true, LoaderHealth::Ok)), Some(true));
        let mut e = env(
            Some(vrconn::LiveConnection::SteamLink),
            &["oculusclient.exe", "virtualdesktop.streamer.exe", "vrserver.exe"],
        );
        e.openxr_available =
            vec![OpenXrRuntime { path: "meta.json".into(), kind: crate::headset::RuntimeKind::Meta }];
        let s = steps(&r, &e, ConnectionMode::SteamLink);
        assert_eq!(get(&s, "connection").suggested, Some(ConnectionMode::AirLink));
        assert_eq!(
            s.iter().filter(|x| x.id.starts_with("close:")).map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["close:virtualdesktop.streamer.exe"]
        );
        assert_eq!(get(&s, "openxr").kind, StepKind::Auto(StepAction::SetOpenXr { manifest: "meta.json".into() }));
        // Al aplicar se valida contra ese mismo modo, con su lista de conflictos de siempre.
        let mode = checks_mode(&s, Some(ConnectionMode::SteamLink));
        assert_eq!(mode, Some(ConnectionMode::AirLink));
        let p = crate::headset::find("quest2").unwrap();
        assert!(crate::commands::close_allowed(&p, mode.unwrap(), "virtualdesktop.streamer.exe"));
        assert!(!crate::commands::close_allowed(&p, mode.unwrap(), "oculusclient.exe"));
        // Sin sugerencia manda el modo guardado.
        let s = steps(&r, &env(Some(vrconn::LiveConnection::MetaLink), &[]), ConnectionMode::LinkCable);
        assert_eq!(checks_mode(&s, Some(ConnectionMode::LinkCable)), Some(ConnectionMode::LinkCable));
    }

    fn uuvr_log(modified: &str) -> LogFacts {
        let mut l = crate::modstate::parse_player_log(include_str!("fixtures/player-uuvr.log"));
        l.modified = Some(modified.into());
        l
    }

    #[test]
    fn stanley_installed_after_uuvr_ignores_the_old_log() {
        let mut r = report(Some(loader(false, true, LoaderHealth::Ok)), None);
        r.state.plugins = vec!["StanleyVR".into()];
        r.state.log = Some(uuvr_log(BEFORE));
        r.loaded_is_worse = crate::commands::loaded_is_worse(&r.state, &vrdata::universal(), &r.support);
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        for id in ["remove_other_loader", "disable_raipal", "install_specific"] {
            assert!(!ids(&s).contains(&id), "{id}");
        }
        assert_eq!(get(&s, "verify:0").done, None);
    }

    #[test]
    fn never_removes_the_loader_that_loads_the_specific_mod() {
        let mut r = report(Some(loader(false, true, LoaderHealth::Ok)), None);
        r.state.plugins = vec!["StanleyVR".into(), "uuvr-mono-legacy".into()];
        r.loaded_is_worse = crate::commands::loaded_is_worse(&r.state, &vrdata::universal(), &r.support);
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        assert!(!ids(&s).contains(&"remove_other_loader"));
    }

    #[test]
    fn disabled_raipal_with_old_log_keeps_its_done_row() {
        let mut r = report(Some(loader(true, false, LoaderHealth::Ok)), None);
        r.state.log = Some(uuvr_log(BEFORE));
        r.loaded_is_worse = crate::commands::loaded_is_worse(&r.state, &vrdata::universal(), &r.support);
        assert!(!r.loaded_is_worse);
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        assert_eq!(get(&s, "disable_raipal").done, Some(true));
        assert!(ids(&s).contains(&"install_specific"));
        assert_eq!(get(&s, "verify:0").done, None);
        // Un Rai Pal sin el mod universal en sus carpetas no se toca.
        r.state.plugins = vec!["otro".into()];
        assert!(!ids(&steps(&r, &env(None, &[]), ConnectionMode::SteamLink)).contains(&"disable_raipal"));
    }

    #[test]
    fn specific_in_an_inactive_loader_is_not_loaded() {
        let mut r = report(Some(loader(false, false, LoaderHealth::Ok)), None);
        r.state.plugins = vec!["StanleyVR".into()];
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        assert!(ids(&s).contains(&"install_specific"));
    }

    #[test]
    fn existing_target_in_temp_adds_reinstall() {
        let mut l = loader(true, true, LoaderHealth::Ok);
        l.in_temp = true;
        let s = steps(&report(Some(l), None), &env(None, &[]), ConnectionMode::SteamLink);
        assert!(ids(&s).contains(&"loader_reinstall"));
    }

    #[test]
    fn live_connection_check_adds_no_extra_step() {
        // Modo Air Link con conexión Steam Link: `live_connection` falla, pero su arreglo es guiado
        // y no genera paso propio; el aviso sigue siendo el único paso `connection`.
        let r = report(Some(loader(true, true, LoaderHealth::Ok)), Some(true));
        let e = env(Some(vrconn::LiveConnection::SteamLink), &["oculusclient.exe", "vrserver.exe"]);
        let p = crate::headset::find("quest2").unwrap();
        let cs = connection::checks(&p, ConnectionMode::AirLink, &e);
        assert_eq!(cs.iter().find(|c| c.id == "live_connection").unwrap().status, CheckStatus::Fail);
        let s = steps(&r, &e, ConnectionMode::AirLink);
        assert_eq!(s.iter().filter(|x| x.id == "connection").count(), 1);
        assert!(s.iter().all(|x| !x.id.contains("live_connection")));
        assert_eq!(ids(&s), ["connection", "disable_raipal", "install_specific", "before:0", "before:1", "verify:0"]);
    }

    #[test]
    fn supported_connection_is_done_and_unknown_is_none() {
        let r = report(None, None);
        let s = steps(&r, &env(Some(vrconn::LiveConnection::MetaLink), &[]), ConnectionMode::LinkCable);
        assert_eq!(get(&s, "connection").done, Some(true));
        // Conexión no detectada pero lista conocida: lo marca el usuario.
        let s = steps(&r, &env(None, &[]), ConnectionMode::LinkCable);
        assert_eq!(get(&s, "connection").done, None);
        assert_eq!(get(&s, "verify:0").done, None);
    }

    #[test]
    fn unknown_reference_list_is_never_unsupported() {
        // Sin mod específico y con UUVR cargado: lista vacía (no se sabe).
        let mut r = report(None, None);
        r.support.specific.clear();
        let s = steps(&r, &env(Some(vrconn::LiveConnection::SteamLink), &[]), ConnectionMode::SteamLink);
        assert_eq!(get(&s, "connection").done, None);
        // Ni lista ni conexión: no hay paso.
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        assert!(!ids(&s).contains(&"connection"));
    }

    #[test]
    fn temp_loader_adds_reinstall() {
        let r = report(Some(loader(true, true, LoaderHealth::TargetInTemp)), None);
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        let i = ids(&s);
        let a = i.iter().position(|x| *x == "loader_reinstall").unwrap();
        let b = i.iter().position(|x| *x == "disable_raipal").unwrap();
        assert!(a < b);
        assert_eq!(get(&s, "loader_reinstall").text_key, "setup.reinstall_fixed_folder");
    }

    #[test]
    fn non_raipal_loader_is_manual() {
        let r = report(Some(loader(false, true, LoaderHealth::Ok)), None);
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        assert!(!s.iter().any(|x| matches!(x.kind, StepKind::Auto(StepAction::DisableRaiPalLoader { .. }))));
        let m = get(&s, "remove_other_loader");
        assert_eq!(m.kind, StepKind::Manual);
        assert_eq!(m.text_key, "setup.remove_other_loader");
    }

    #[test]
    fn already_disabled_is_done() {
        let r = report(Some(loader(true, false, LoaderHealth::Ok)), None);
        let s = steps(&r, &env(None, &[]), ConnectionMode::SteamLink);
        assert_eq!(get(&s, "disable_raipal").done, Some(true));
    }

    #[test]
    fn presets_done_when_value_already_set() {
        let cfg_text = include_str!("fixtures/uuvr-legacy.cfg");
        let cfg = [CfgFile { name: "raicuparta.uuvr-legacy.cfg".into(), entries: modcfg::parse_cfg(cfg_text), modified: None }];
        let guide = Guide {
            mod_id: "uuvr".into(),
            before: vec![],
            presets: vec![
                vrdata::Preset { id: "a".into(), file_contains: "uuvr".into(), section: "Camera".into(), key: "Align To Horizon".into(), value: "false".into(), why_key: "k".into() },
                vrdata::Preset { id: "b".into(), file_contains: "uuvr".into(), section: "Camera".into(), key: "Align To Horizon".into(), value: "true".into(), why_key: "k".into() },
                vrdata::Preset { id: "c".into(), file_contains: "uuvr".into(), section: "Camera".into(), key: "No Existe".into(), value: "1".into(), why_key: "k".into() },
            ],
            verify: vec![],
            remove: vec![],
        };
        let r = report(None, None);
        let s = setup_steps(&SetupInput { report: &r, env: &env(None, &[]), profile: None, mode: None, chosen: None, guide: Some(&guide), cfg: &cfg });
        assert_eq!(get(&s, "preset:a").done, Some(true));
        assert_eq!(get(&s, "preset:b").done, Some(false));
        assert_eq!(get(&s, "preset:b").kind, StepKind::Auto(StepAction::ApplyPreset { preset_id: "b".into() }));
        // Sin la clave en el archivo no se puede aplicar: no se ofrece.
        assert!(!ids(&s).contains(&"preset:c"));
    }

    #[test]
    fn pick_guide_prefers_specific_then_universal() {
        let universal = vrdata::universal();
        let r = report(None, None);
        assert_eq!(pick_guide(&r.support, &r.state, &universal).unwrap().mod_id, "stanley-vr");
        let mut r2 = report(None, None);
        r2.support.specific.clear();
        assert_eq!(pick_guide(&r2.support, &r2.state, &universal).unwrap().mod_id, "uuvr");
        r2.state.plugins.clear();
        assert!(pick_guide(&r2.support, &r2.state, &universal).is_none());
    }

    #[test]
    fn serialized_report_shape_is_unchanged() {
        let r = report(None, None);
        let v = serde_json::to_value(&r).unwrap();
        for k in ["steam", "support", "state", "loaded_is_worse", "universal_traits", "loaded_detect_names", "crash", "connection"] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }

    #[test]
    fn suggestion_prefers_installed_software() {
        let r = report(None, None);
        // Steam Link (inalámbrico): AirLink si Meta está instalado.
        let mut e = env(Some(vrconn::LiveConnection::SteamLink), &[]);
        let s = steps(&r, &e, ConnectionMode::SteamLink);
        assert_eq!(get(&s, "connection").suggested, Some(ConnectionMode::AirLink));
        assert_eq!(get(&s, "connection").text_key, "setup.switch_connection");
        // Sin Meta Link instalado no se prefiere un modo sin programa: ninguno gratis lo tiene,
        // se sugiere el inalámbrico y se avisa de que hay que instalarlo.
        e.meta_link = false;
        let s = steps(&r, &e, ConnectionMode::SteamLink);
        assert_eq!(get(&s, "connection").suggested, Some(ConnectionMode::AirLink));
        assert_eq!(get(&s, "connection").text_key, "setup.switch_connection_install");
    }

    #[test]
    fn unidentified_live_connection_has_own_text() {
        let r = report(None, None);
        let e = env(Some(vrconn::LiveConnection::Other), &[]);
        let s = steps(&r, &e, ConnectionMode::SteamLink);
        assert_eq!(get(&s, "connection").text_key, "setup.connection_unidentified");
        assert_eq!(get(&s, "connection").done, None);
    }

    #[test]
    fn suggestion_does_not_prefer_uninstalled_over_installed() {
        let p = crate::headset::find("quest2").unwrap();
        let mut e = env(None, &[]);
        e.meta_link = false;
        let got = suggest_mode(&p, &[ConnectionMode::AirLink, ConnectionMode::SteamLink], &[ConnectionMode::LinkCable], &e);
        assert_eq!(got, Some(ConnectionMode::SteamLink));
        e.meta_link = true;
        e.steamvr = false;
        let got = suggest_mode(&p, &[ConnectionMode::AirLink, ConnectionMode::SteamLink], &[ConnectionMode::LinkCable], &e);
        assert_eq!(got, Some(ConnectionMode::AirLink));
    }
}
