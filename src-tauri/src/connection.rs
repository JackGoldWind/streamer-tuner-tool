//! Motor de conexión: recomienda el modo y lista las comprobaciones (puro y determinista).

use serde::Serialize;

use crate::headset::{ConnectionMode, Cost, HeadsetProfile, ModeSpec};
use crate::vrconn::{self, LiveConnection};
use crate::vrenv::{NetInfo, NetKind, VrEnv};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModeAdvice {
    pub mode: Option<ConnectionMode>,
    pub reason_key: String,
    /// Coste del modo recomendado (`Unknown` si no hay modo).
    pub cost: Cost,
    /// Si el modo recomendado es de pago, el modo gratis que mejor encaja.
    pub free_alternative: Option<ConnectionMode>,
}

/// ¿Está instalado lo que pide el modo? Un valor desconocido cuenta como no instalado.
fn installed(requires: &str, env: &VrEnv) -> bool {
    match requires {
        "virtual_desktop" => env.virtual_desktop,
        "meta_link" => env.meta_link,
        "steamvr" => env.steamvr,
        _ => false,
    }
}

fn advice(p: &HeadsetProfile, env: &VrEnv, mode: Option<ConnectionMode>, key: &str) -> ModeAdvice {
    let cost = mode
        .and_then(|m| p.modes.iter().find(|s| s.mode == m))
        .map_or(Cost::Unknown, |s| s.cost);
    let free_alternative = mode.and_then(|m| free_alternative(p, m, env));
    ModeAdvice { mode, reason_key: key.into(), cost, free_alternative }
}

/// Alternativa gratis a un modo de pago: el primer modo gratis del perfil con su programa instalado;
/// si ninguno lo está, el primer modo gratis. `None` si `chosen` no es de pago o no hay modo gratis.
pub fn free_alternative(p: &HeadsetProfile, chosen: ConnectionMode, env: &VrEnv) -> Option<ConnectionMode> {
    let chosen_cost = p.modes.iter().find(|m| m.mode == chosen)?.cost;
    if chosen_cost != Cost::Paid {
        return None;
    }
    let free: Vec<&ModeSpec> = p.modes.iter().filter(|m| m.cost == Cost::Free).collect();
    free.iter()
        .find(|m| m.requires.iter().all(|r| installed(r, env)))
        .or_else(|| free.first())
        .map(|m| m.mode)
}

/// Elige el modo según lo instalado y la red del PC (primera regla que se cumpla).
pub fn recommend_mode(p: &HeadsetProfile, env: &VrEnv) -> ModeAdvice {
    let ethernet = matches!(env.network, Some(NetInfo { kind: NetKind::Ethernet, .. }));
    if env.virtual_desktop && ethernet {
        advice(p, env, Some(ConnectionMode::VirtualDesktop), "conn.why_vd")
    } else if env.meta_link {
        advice(p, env, Some(ConnectionMode::LinkCable), "conn.why_link_cable")
    } else if env.virtual_desktop {
        advice(p, env, Some(ConnectionMode::VirtualDesktop), "conn.why_vd_wifi")
    } else if env.steamvr {
        advice(p, env, Some(ConnectionMode::SteamLink), "conn.why_steamlink")
    } else {
        advice(p, env, None, "conn.none")
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum CheckStatus {
    Ok,
    Fail,
    Manual,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", content = "value")]
pub enum Fix {
    None,
    SetOpenXr(String),
    CloseProgram(String),
    Guided(String),
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Check {
    pub id: String,
    pub status: CheckStatus,
    pub evidence: Option<String>,
    pub fix: Fix,
}

fn check(id: &str, status: CheckStatus, evidence: Option<String>, fix: Fix) -> Check {
    Check { id: id.into(), status, evidence, fix }
}

fn check_openxr(spec: &ModeSpec, env: &VrEnv) -> Check {
    let missing = || Fix::Guided("fix.openxr_missing".into());
    match &env.openxr_active {
        Some(a) if a.kind == spec.openxr => check("openxr", CheckStatus::Ok, None, Fix::None),
        Some(a) => {
            let fix = match env.openxr_available.iter().find(|r| r.kind == spec.openxr) {
                Some(r) => Fix::SetOpenXr(r.path.clone()),
                None => missing(),
            };
            check("openxr", CheckStatus::Fail, Some(a.path.clone()), fix)
        }
        None => check("openxr", CheckStatus::Manual, None, missing()),
    }
}

/// Meta y Virtual Desktop: los nombres de su driver no están comprobados en un equipo real, así que
/// confundir uno con el otro no se da por fallo.
fn unverified_drivers(kind: LiveConnection, mode: ConnectionMode) -> bool {
    use ConnectionMode::{AirLink, LinkCable, VirtualDesktop};
    matches!(
        (kind, mode),
        (LiveConnection::MetaLink, VirtualDesktop) | (LiveConnection::VirtualDesktop, LinkCable | AirLink)
    )
}

/// ¿La conexión que SteamVR dice tener ahora es la del modo elegido? Sin dato o con una conexión
/// que no conocemos no se afirma nada (`Manual`). Meta Link cubre cable y Air Link: no se distinguen.
fn check_live_connection(mode: ConnectionMode, env: &VrEnv) -> Check {
    let Some(d) = &env.connection else {
        return check("live_connection", CheckStatus::Manual, None, Fix::None);
    };
    let evidence = Some(d.driver.clone());
    let known = vrconn::modes_for(d.kind);
    if known.is_empty() {
        check("live_connection", CheckStatus::Manual, evidence, Fix::None)
    } else if known.contains(&mode) {
        check("live_connection", CheckStatus::Ok, evidence, Fix::None)
    } else if unverified_drivers(d.kind, mode) {
        check("live_connection", CheckStatus::Manual, evidence, Fix::None)
    } else {
        check("live_connection", CheckStatus::Fail, evidence, Fix::Guided("step.switch_connection".into()))
    }
}

/// Comprobaciones del modo elegido, en orden: programas, cable del PC, OpenXR, conflictos y pasos.
pub fn checks(p: &HeadsetProfile, mode: ConnectionMode, env: &VrEnv) -> Vec<Check> {
    let Some(spec) = p.modes.iter().find(|m| m.mode == mode) else {
        return vec![];
    };
    let mut out = Vec::new();

    if spec.requires.iter().all(|r| installed(r, env)) {
        out.push(check("software", CheckStatus::Ok, None, Fix::None));
    } else {
        out.push(check("software", CheckStatus::Fail, None, Fix::Guided("fix.install_software".into())));
    }

    if spec.wireless {
        let cable = Fix::Guided("fix.pc_cable".into());
        out.push(match &env.network {
            Some(NetInfo { kind: NetKind::Ethernet, .. }) => check("pc_wired", CheckStatus::Ok, None, Fix::None),
            Some(NetInfo { kind: NetKind::Wifi, link_mbps }) => {
                check("pc_wired", CheckStatus::Fail, link_mbps.map(|m| m.to_string()), cable)
            }
            _ => check("pc_wired", CheckStatus::Manual, None, cable),
        });
    }

    out.push(check_openxr(spec, env));
    out.push(check_live_connection(mode, env));

    for exe in &spec.conflicts {
        if env.running.iter().any(|r| r == exe) {
            out.push(check(&format!("conflict:{exe}"), CheckStatus::Fail, None, Fix::CloseProgram(exe.clone())));
        }
    }

    for step in &spec.steps {
        out.push(check(&format!("step:{step}"), CheckStatus::Manual, None, Fix::Guided(step.clone())));
    }
    out
}

/// ¿Están instalados los programas que pide ese modo?
pub fn software_installed(p: &HeadsetProfile, mode: ConnectionMode, env: &VrEnv) -> bool {
    p.modes.iter().find(|m| m.mode == mode).is_some_and(|m| m.requires.iter().all(|r| installed(r, env)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headset::{find, RuntimeKind};
    use crate::vrconn::DetectedConnection;
    use crate::vrenv::{NetKind, OpenXrRuntime};

    const VD_PATH: &str = r"C:\Program Files\Virtual Desktop Streamer\OpenXR\virtualdesktop-openxr.json";
    const META_PATH: &str = r"C:\Program Files\Meta Horizon\Support\oculus-runtime\oculus_openxr_64.json";
    const STEAM_PATH: &str = r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\steamxr_win64.json";

    fn rt(path: &str, kind: RuntimeKind) -> OpenXrRuntime {
        OpenXrRuntime { path: path.into(), kind }
    }

    fn env(vd: bool, meta: bool, steam: bool, net: Option<NetKind>) -> VrEnv {
        VrEnv {
            virtual_desktop: vd,
            meta_link: meta,
            steamvr: steam,
            openxr_active: None,
            openxr_available: vec![],
            network: net.map(|kind| NetInfo { kind, link_mbps: None }),
            running: vec![],
            connection: None,
        }
    }

    fn quest2() -> HeadsetProfile {
        find("quest2").unwrap()
    }

    fn stanley() -> VrEnv {
        VrEnv {
            virtual_desktop: true,
            meta_link: true,
            steamvr: true,
            openxr_active: Some(rt(META_PATH, RuntimeKind::Meta)),
            openxr_available: vec![
                rt(VD_PATH, RuntimeKind::VirtualDesktop),
                rt(META_PATH, RuntimeKind::Meta),
                rt(STEAM_PATH, RuntimeKind::SteamVr),
            ],
            network: Some(NetInfo { kind: NetKind::Ethernet, link_mbps: Some(1000) }),
            running: vec![
                "virtualdesktop.streamer.exe".into(),
                "oculusclient.exe".into(),
                "ovrserver_x64.exe".into(),
                "vrserver.exe".into(),
            ],
            connection: None,
        }
    }

    fn get<'a>(cs: &'a [Check], id: &str) -> &'a Check {
        cs.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("falta {id}"))
    }

    #[test]
    fn rule1_vd_with_ethernet() {
        let a = recommend_mode(&quest2(), &env(true, true, true, Some(NetKind::Ethernet)));
        assert_eq!(a.mode, Some(ConnectionMode::VirtualDesktop));
        assert_eq!(a.reason_key, "conn.why_vd");
    }

    #[test]
    fn free_alt_prefers_installed() {
        let p = quest2();
        let vd = ConnectionMode::VirtualDesktop;
        assert_eq!(free_alternative(&p, vd, &env(true, true, false, None)), Some(ConnectionMode::LinkCable));
        assert_eq!(free_alternative(&p, vd, &env(true, false, true, None)), Some(ConnectionMode::SteamLink));
        assert_eq!(free_alternative(&p, vd, &env(false, false, false, None)), Some(ConnectionMode::LinkCable));
        let none = env(true, true, true, None);
        assert_eq!(free_alternative(&p, ConnectionMode::LinkCable, &none), None);
    }

    #[test]
    fn advice_carries_cost() {
        let a = recommend_mode(&quest2(), &env(true, true, true, Some(NetKind::Ethernet)));
        assert_eq!(a.cost, Cost::Paid);
        assert_eq!(a.free_alternative, Some(ConnectionMode::LinkCable));
        let a = recommend_mode(&quest2(), &env(false, false, false, None));
        assert_eq!((a.cost, a.free_alternative), (Cost::Unknown, None));
        let a = recommend_mode(&quest2(), &env(false, true, false, None));
        assert_eq!((a.cost, a.free_alternative), (Cost::Free, None));
    }

    #[test]
    fn rule2_link_cable() {
        let a = recommend_mode(&quest2(), &env(true, true, false, Some(NetKind::Wifi)));
        assert_eq!(a.mode, Some(ConnectionMode::LinkCable));
        assert_eq!(a.reason_key, "conn.why_link_cable");
    }

    #[test]
    fn rule3_vd_wifi() {
        let a = recommend_mode(&quest2(), &env(true, false, true, None));
        assert_eq!(a.mode, Some(ConnectionMode::VirtualDesktop));
        assert_eq!(a.reason_key, "conn.why_vd_wifi");
    }

    #[test]
    fn rule4_steamlink() {
        let a = recommend_mode(&quest2(), &env(false, false, true, Some(NetKind::Ethernet)));
        assert_eq!(a.mode, Some(ConnectionMode::SteamLink));
        assert_eq!(a.reason_key, "conn.why_steamlink");
    }

    #[test]
    fn rule5_none() {
        let a = recommend_mode(&quest2(), &env(false, false, false, None));
        assert_eq!(a.mode, None);
        assert_eq!(a.reason_key, "conn.none");
    }

    #[test]
    fn stanley_case_virtual_desktop() {
        let cs = checks(&quest2(), ConnectionMode::VirtualDesktop, &stanley());
        let ids: Vec<&str> = cs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["software", "pc_wired", "openxr", "live_connection", "conflict:oculusclient.exe", "step:step.vd_open_headset", "step:step.vd_connect"]
        );
        assert_eq!(get(&cs, "software").status, CheckStatus::Ok);
        assert_eq!(get(&cs, "pc_wired").status, CheckStatus::Ok);
        let ox = get(&cs, "openxr");
        assert_eq!(ox.status, CheckStatus::Fail);
        assert_eq!(ox.evidence.as_deref(), Some(META_PATH));
        assert_eq!(ox.fix, Fix::SetOpenXr(VD_PATH.into()));
        let cf = get(&cs, "conflict:oculusclient.exe");
        assert_eq!(cf.status, CheckStatus::Fail);
        assert_eq!(cf.fix, Fix::CloseProgram("oculusclient.exe".into()));
        let st = get(&cs, "step:step.vd_connect");
        assert_eq!(st.status, CheckStatus::Manual);
        assert_eq!(st.fix, Fix::Guided("step.vd_connect".into()));
    }

    #[test]
    fn software_missing_fails() {
        let cs = checks(&quest2(), ConnectionMode::VirtualDesktop, &env(false, true, true, Some(NetKind::Ethernet)));
        let c = get(&cs, "software");
        assert_eq!(c.status, CheckStatus::Fail);
        assert_eq!(c.fix, Fix::Guided("fix.install_software".into()));
    }

    #[test]
    fn wifi_pc_fails_with_mbps() {
        let mut e = stanley();
        e.network = Some(NetInfo { kind: NetKind::Wifi, link_mbps: Some(866) });
        let c = get(&checks(&quest2(), ConnectionMode::VirtualDesktop, &e), "pc_wired").clone();
        assert_eq!(c.status, CheckStatus::Fail);
        assert_eq!(c.evidence.as_deref(), Some("866"));
        assert_eq!(c.fix, Fix::Guided("fix.pc_cable".into()));
    }

    #[test]
    fn unknown_network_is_manual() {
        for net in [None, Some(NetKind::Other)] {
            let mut e = stanley();
            e.network = net.map(|kind| NetInfo { kind, link_mbps: None });
            let c = get(&checks(&quest2(), ConnectionMode::VirtualDesktop, &e), "pc_wired").clone();
            assert_eq!(c.status, CheckStatus::Manual);
            assert_eq!(c.fix, Fix::Guided("fix.pc_cable".into()));
        }
    }

    #[test]
    fn openxr_unknown_is_manual() {
        let mut e = stanley();
        e.openxr_active = None;
        let c = get(&checks(&quest2(), ConnectionMode::VirtualDesktop, &e), "openxr").clone();
        assert_eq!(c.status, CheckStatus::Manual);
        assert_eq!(c.fix, Fix::Guided("fix.openxr_missing".into()));
    }

    #[test]
    fn openxr_ok_and_missing_runtime() {
        let mut e = stanley();
        e.openxr_active = Some(rt(VD_PATH, RuntimeKind::VirtualDesktop));
        let c = get(&checks(&quest2(), ConnectionMode::VirtualDesktop, &e), "openxr").clone();
        assert_eq!(c.status, CheckStatus::Ok);
        e.openxr_active = Some(rt(META_PATH, RuntimeKind::Meta));
        e.openxr_available = vec![rt(META_PATH, RuntimeKind::Meta)];
        let c = get(&checks(&quest2(), ConnectionMode::VirtualDesktop, &e), "openxr").clone();
        assert_eq!(c.status, CheckStatus::Fail);
        assert_eq!(c.fix, Fix::Guided("fix.openxr_missing".into()));
    }

    #[test]
    fn link_cable_has_no_pc_wired() {
        let cs = checks(&quest2(), ConnectionMode::LinkCable, &stanley());
        assert!(cs.iter().all(|c| c.id != "pc_wired"));
        assert!(cs.iter().any(|c| c.id == "conflict:virtualdesktop.streamer.exe"));
    }

    fn detected(kind: LiveConnection, driver: &str) -> Option<DetectedConnection> {
        Some(DetectedConnection {
            kind,
            driver: driver.into(),
            hmd: String::new(),
            logged_at: None,
            file_modified: None,
        })
    }

    fn live(mode: ConnectionMode, conn: Option<DetectedConnection>) -> Check {
        let mut e = stanley();
        e.connection = conn;
        get(&checks(&quest2(), mode, &e), "live_connection").clone()
    }

    #[test]
    fn live_connection_mismatch() {
        let steam = detected(LiveConnection::SteamLink, "vrlink");
        let c = live(ConnectionMode::AirLink, steam.clone());
        assert_eq!(c.status, CheckStatus::Fail);
        assert_eq!(c.evidence.as_deref(), Some("vrlink"));
        assert_eq!(c.fix, Fix::Guided("step.switch_connection".into()));
        assert_eq!(live(ConnectionMode::SteamLink, steam).status, CheckStatus::Ok);
        let meta = detected(LiveConnection::MetaLink, "oculus");
        // Meta Link cubre cable y Air Link: la app no los distingue.
        assert_eq!(live(ConnectionMode::LinkCable, meta.clone()).status, CheckStatus::Ok);
        assert_eq!(live(ConnectionMode::AirLink, meta).status, CheckStatus::Ok);
        let c = live(ConnectionMode::AirLink, None);
        assert_eq!((c.status, c.fix), (CheckStatus::Manual, Fix::None));
    }

    #[test]
    fn meta_and_virtual_desktop_drivers_are_unverified_so_never_fail() {
        // Los nombres de driver de Meta y Virtual Desktop no están comprobados en un equipo real.
        let meta = detected(LiveConnection::MetaLink, "oculus");
        let vd = detected(LiveConnection::VirtualDesktop, "virtualdesktop");
        for (mode, conn) in [
            (ConnectionMode::VirtualDesktop, meta.clone()),
            (ConnectionMode::AirLink, vd.clone()),
            (ConnectionMode::LinkCable, vd),
        ] {
            let c = live(mode, conn);
            assert_eq!((c.status, c.fix), (CheckStatus::Manual, Fix::None), "{mode:?}");
        }
        // Con Steam Link de por medio sí se sabe.
        assert_eq!(live(ConnectionMode::SteamLink, meta).status, CheckStatus::Fail);
    }

    #[test]
    fn live_connection_other_is_manual_never_fail() {
        let c = live(ConnectionMode::AirLink, detected(LiveConnection::Other, "algo"));
        assert_eq!(c.status, CheckStatus::Manual);
        assert_eq!(c.evidence.as_deref(), Some("algo"));
    }

    #[test]
    fn requires_values_are_known() {
        for p in crate::headset::builtin() {
            for m in &p.modes {
                for r in &m.requires {
                    assert!(["virtual_desktop", "meta_link", "steamvr"].contains(&r.as_str()), "{r}");
                }
            }
        }
    }

    #[test]
    fn unknown_requires_counts_as_missing() {
        let mut p = quest2();
        p.modes[0].requires = vec!["algo_raro".into()];
        let cs = checks(&p, ConnectionMode::VirtualDesktop, &stanley());
        assert_eq!(get(&cs, "software").status, CheckStatus::Fail);
    }
}
