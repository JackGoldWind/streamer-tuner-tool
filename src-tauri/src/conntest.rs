//! "Probar conexiones": qué conexión de las gafas se ha probado en cada juego, cuál funcionó y en
//! qué orden conviene probar las demás. Todo lo de aquí es puro; los comandos están en
//! `conntest_commands.rs`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::connection::{self, Check};
use crate::headset::{ConnectionMode, Cost, HeadsetProfile};
use crate::vrenv::VrEnv;

/// Lo que el usuario dijo de una conexión en un juego.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ConnResult {
    pub mode: ConnectionMode,
    pub works: bool,
    pub at: String,
}

/// Conexión de un juego: la elegida para probar y el resultado de cada una ya probada.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GameConnection {
    #[serde(default)]
    pub chosen: Option<ConnectionMode>,
    #[serde(default)]
    pub results: Vec<ConnResult>,
}

impl GameConnection {
    pub fn result(&self, mode: ConnectionMode) -> Option<&ConnResult> {
        self.results.iter().find(|r| r.mode == mode)
    }

    /// La que funcionó (si hay varias, la marcada más recientemente).
    pub fn working(&self) -> Option<ConnectionMode> {
        self.results.iter().filter(|r| r.works).max_by(|a, b| when(&a.at).cmp(&when(&b.at))).map(|r| r.mode)
    }

    /// Con la que se calculan las comprobaciones de este juego: la elegida o la que funcionó.
    pub fn effective(&self) -> Option<ConnectionMode> {
        self.chosen.or_else(|| self.working())
    }

    /// Anota el resultado (`None` lo borra). Una que no funciona deja de ser la elegida.
    pub fn mark(&mut self, mode: ConnectionMode, works: Option<bool>, at: String) {
        self.results.retain(|r| r.mode != mode);
        match works {
            Some(works) => {
                self.results.push(ConnResult { mode, works, at });
                if works {
                    self.chosen = Some(mode);
                } else if self.chosen == Some(mode) {
                    self.chosen = None;
                }
            }
            None => {}
        }
    }
}

/// Instante de una fecha guardada (las cadenas no se comparan: el desfase horario cambia en verano).
fn when(at: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(at).ok()
}

/// Conexiones por juego; la clave es el nombre del exe en minúsculas.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(transparent)]
pub struct ConnBook(BTreeMap<String, GameConnection>);

impl ConnBook {
    pub fn game(&self, exe: &str) -> GameConnection {
        self.0.get(&exe.trim().to_lowercase()).cloned().unwrap_or_default()
    }

    pub fn game_mut(&mut self, exe: &str) -> &mut GameConnection {
        self.0.entry(exe.trim().to_lowercase()).or_default()
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ConnOption {
    pub mode: ConnectionMode,
    pub cost: Cost,
    pub price_key: Option<String>,
    /// ¿La admite el mod? `None` = no se sabe (nunca cuenta como "no la admite").
    pub supported: Option<bool>,
    pub installed: bool,
    pub result: Option<ConnResult>,
    /// La que conviene probar ahora.
    pub proposed: bool,
    pub checks: Vec<Check>,
}

/// Conexiones del visor en el orden en que conviene probarlas: la que funcionó, las no probadas y al
/// final las que fallaron; dentro de cada grupo, primero las que admite el mod, luego las gratuitas
/// y luego las que ya tienen su programa instalado. `refs` vacío = no se sabe qué admite el mod.
pub fn options(p: &HeadsetProfile, env: &VrEnv, refs: &[ConnectionMode], game: &GameConnection) -> Vec<ConnOption> {
    let mut out: Vec<ConnOption> = p
        .modes
        .iter()
        .map(|m| ConnOption {
            mode: m.mode,
            cost: m.cost,
            price_key: m.price_key.clone(),
            supported: (!refs.is_empty()).then(|| refs.contains(&m.mode)),
            installed: connection::software_installed(p, m.mode, env),
            result: game.result(m.mode).cloned(),
            proposed: false,
            checks: connection::checks(p, m.mode, env),
        })
        .collect();
    let working = game.working();
    out.sort_by_key(|o| {
        let tried = match &o.result {
            Some(r) if r.works => 0,
            None => 1,
            Some(_) => 2,
        };
        let cost = match o.cost {
            Cost::Free => 0,
            Cost::Unknown => 1,
            Cost::Paid => 2,
        };
        (tried, working != Some(o.mode), o.supported == Some(false), cost, !o.installed)
    });
    // No se propone nada cuando lo primero ya falló, ni algo que el mod no admite.
    if let Some(first) = out.first_mut() {
        let works = first.result.as_ref().map(|r| r.works);
        first.proposed = works == Some(true) || (works.is_none() && first.supported != Some(false));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headset;
    use ConnectionMode::{AirLink, LinkCable, SteamLink, VirtualDesktop};

    fn quest() -> HeadsetProfile {
        headset::find("quest2").unwrap()
    }

    fn env() -> VrEnv {
        VrEnv {
            virtual_desktop: true,
            meta_link: true,
            steamvr: true,
            openxr_active: None,
            openxr_available: vec![],
            network: None,
            running: vec![],
            connection: None,
        }
    }

    const D1: &str = "2026-12-10T10:00:00+01:00";
    const D2: &str = "2026-12-10T11:00:00+01:00";

    fn modes(o: &[ConnOption]) -> Vec<ConnectionMode> {
        o.iter().map(|x| x.mode).collect()
    }

    #[test]
    fn unknown_support_is_not_unsupported_and_free_goes_first() {
        let o = options(&quest(), &env(), &[], &GameConnection::default());
        assert!(o.iter().all(|x| x.supported.is_none()));
        assert_eq!(modes(&o), [LinkCable, AirLink, SteamLink, VirtualDesktop]);
        assert_eq!(o.iter().filter(|x| x.proposed).count(), 1);
        assert!(o[0].proposed);
    }

    #[test]
    fn supported_first_then_free() {
        let o = options(&quest(), &env(), &[LinkCable, AirLink, VirtualDesktop], &GameConnection::default());
        assert_eq!(modes(&o), [LinkCable, AirLink, VirtualDesktop, SteamLink]);
        assert_eq!(o[3].supported, Some(false));
    }

    #[test]
    fn missing_software_goes_after_installed_of_same_cost() {
        let mut e = env();
        e.meta_link = false;
        let o = options(&quest(), &e, &[], &GameConnection::default());
        assert_eq!(modes(&o), [SteamLink, LinkCable, AirLink, VirtualDesktop]);
        assert!(!o[1].installed);
    }

    #[test]
    fn working_first_even_if_unsupported_and_failed_last() {
        let mut g = GameConnection::default();
        g.mark(LinkCable, Some(false), D1.into());
        g.mark(SteamLink, Some(true), D2.into());
        let o = options(&quest(), &env(), &[LinkCable, AirLink], &g);
        assert_eq!(modes(&o), [SteamLink, AirLink, VirtualDesktop, LinkCable]);
        assert!(o[0].proposed);
    }

    #[test]
    fn nothing_proposed_when_only_failed_or_unsupported_remain() {
        let mut g = GameConnection::default();
        g.mark(LinkCable, Some(false), D1.into());
        g.mark(AirLink, Some(false), D1.into());
        assert!(options(&quest(), &env(), &[LinkCable, AirLink], &g).iter().all(|x| !x.proposed));
        g.mark(SteamLink, Some(false), D1.into());
        g.mark(VirtualDesktop, Some(false), D1.into());
        assert!(options(&quest(), &env(), &[], &g).iter().all(|x| !x.proposed));
    }

    #[test]
    fn mark_replaces_clears_and_moves_the_choice() {
        let mut g = GameConnection { chosen: Some(AirLink), results: vec![] };
        g.mark(AirLink, Some(false), D1.into());
        assert_eq!((g.chosen, g.effective()), (None, None));
        g.mark(AirLink, Some(true), D2.into());
        assert_eq!((g.chosen, g.results.len()), (Some(AirLink), 1));
        g.mark(AirLink, None, D2.into());
        assert!(g.results.is_empty());
    }

    #[test]
    fn last_working_wins_by_instant_not_by_text() {
        let mut g = GameConnection::default();
        g.mark(AirLink, Some(true), "2026-10-25T02:50:00+02:00".into());
        g.mark(SteamLink, Some(true), "2026-10-25T02:10:00+01:00".into()); // 20 min después
        assert_eq!(g.working(), Some(SteamLink));
    }

    #[test]
    fn book_ignores_case_and_roundtrips() {
        let mut b = ConnBook::default();
        b.game_mut("Stanley.EXE").chosen = Some(AirLink);
        assert_eq!(b.game("stanley.exe").chosen, Some(AirLink));
        assert_eq!(b.game("otro.exe"), GameConnection::default());
        let back: ConnBook = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back, b);
    }
}
