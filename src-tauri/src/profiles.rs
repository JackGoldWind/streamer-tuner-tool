//! Perfiles por juego (`perfiles.json`): cómo se juega y, si se transmite, con qué ajustes de OBS.
//! La app no cambia los ajustes del juego: solo recuerda cuáles eran, para poder comparar pruebas.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::SessionState;
use crate::nvidia::NvSetup;
use crate::obsapply::StreamPlan;
use crate::share::game_name;
use crate::store::{write_json_atomic, GameSession};

pub const QUALITIES: [&str; 4] = ["low", "medium", "high", "ultra"];
/// Escalado (DLSS, FSR, XeSS). `ultra` es «ultra rendimiento».
pub const UPSCALES: [&str; 5] = ["native", "quality", "balanced", "performance", "ultra"];
pub const MODS: [&str; 5] = ["none", "textures", "graphics", "performance", "other"];
const MAX_PROFILES: usize = 200;

/// Ajustes del juego que cambian los FPS. `None` = el usuario no lo dijo.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct GameSetup {
    pub quality: Option<String>,
    pub upscale: Option<String>,
    pub framegen: bool,
    pub mods: Option<String>,
}

impl GameSetup {
    pub(crate) fn valid(&self) -> bool {
        let known = |v: &Option<String>, list: &[&str]| v.as_deref().is_none_or(|v| list.contains(&v));
        known(&self.quality, &QUALITIES) && known(&self.upscale, &UPSCALES) && known(&self.mods, &MODS)
    }
}

/// Cómo se jugó una prueba. Se copia al hacerla: cambiar después el perfil no la altera.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Played {
    pub profile: Option<String>,
    pub setup: GameSetup,
    /// Tamaño de la ventana del juego, medido durante la prueba.
    pub screen: Option<(u32, u32)>,
    /// Ajustes de NVIDIA del juego al empezar. `None` sin NVIDIA o en pruebas antiguas.
    pub nvidia: Option<NvSetup>,
    /// Opciones del archivo del juego al terminar la prueba, solo las que se pueden publicar.
    pub settings: Option<std::collections::BTreeMap<String, String>>,
    /// El usuario pulsó «Publicar» en esta prueba.
    pub public: bool,
}

/// Fila de la comunidad de la que salió el perfil.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Origin {
    pub kind: String,
    pub combo: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    /// Vacío al crearlo: el identificador lo pone la app.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub game: String,
    /// `false`: solo jugar.
    pub stream: bool,
    pub vr: bool,
    #[serde(default)]
    pub setup: GameSetup,
    /// Apuntes del usuario. No salen de este PC.
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub obs: Option<StreamPlan>,
    #[serde(default)]
    pub nvidia: Option<NvSetup>,
    #[serde(default)]
    pub from: Option<Origin>,
    /// Opinión ya enviada.
    #[serde(default)]
    pub vote: Option<bool>,
}

impl Profile {
    fn valid(&self) -> bool {
        let origin = |o: &Origin| ["stream", "play"].contains(&o.kind.as_str()) && (10..=240).contains(&o.combo.chars().count());
        !self.name.is_empty()
            && self.name.chars().count() <= 60
            && self.note.chars().count() <= 600
            && self.setup.valid()
            && (self.stream || self.obs.is_none())
            && self.nvidia.as_ref().is_none_or(NvSetup::valid)
            && self.from.as_ref().is_none_or(origin)
    }
}

/// Un solo cambio a la vez en `perfiles.json`.
static LOCK: Mutex<()> = Mutex::new(());

pub struct Profiles {
    file: PathBuf,
}

impl Profiles {
    pub fn new(root: &Path) -> Self {
        Self { file: root.join("perfiles.json") }
    }

    /// `Err` si el archivo existe y no se entiende: así nunca se pisa con una lista vacía.
    fn read(&self) -> Result<Vec<Profile>, &'static str> {
        match std::fs::read_to_string(&self.file) {
            Ok(s) => serde_json::from_str(&s).map_err(|_| "profiles_unreadable"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(_) => Err("profiles_unreadable"),
        }
    }

    pub fn get(&self, id: &str) -> Option<Profile> {
        self.read().ok()?.into_iter().find(|p| p.id == id)
    }

    fn change<T>(&self, f: impl FnOnce(&mut Vec<Profile>) -> Result<T, &'static str>) -> Result<T, &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.read()?;
        let out = f(&mut all)?;
        write_json_atomic(&self.file, &all).map_err(|_| "failed")?;
        Ok(out)
    }

    /// Crea o cambia un perfil y lo devuelve como quedó.
    fn save(&self, mut p: Profile, new_id: &str) -> Result<Profile, &'static str> {
        p.name = p.name.trim().to_string();
        p.note = p.note.trim().to_string();
        p.game = game_name(&p.game).ok_or("invalid_value")?;
        if !p.valid() {
            return Err("invalid_value");
        }
        self.change(|all| {
            let room = all.len() < MAX_PROFILES;
            match all.iter_mut().find(|x| x.id == p.id) {
                Some(old) => {
                    // La opinión habla de los ajustes que se probaron: si cambian, deja de valer.
                    let same = old.setup == p.setup && old.obs == p.obs && old.game == p.game && old.vr == p.vr && old.stream == p.stream;
                    p.from = old.from.clone().filter(|_| same);
                    p.vote = old.vote.filter(|_| same);
                    *old = p.clone();
                }
                None if p.id.is_empty() && room => {
                    p.id = new_id.to_string();
                    p.vote = None;
                    all.push(p.clone());
                }
                None => return Err("invalid_value"),
            }
            Ok(p)
        })
    }

    fn remove(&self, id: &str) -> Result<(), &'static str> {
        self.change(|all| {
            all.retain(|p| p.id != id);
            Ok(())
        })
    }

    pub fn set_vote(&self, id: &str, ok: bool) -> Result<(), &'static str> {
        self.change(|all| {
            all.iter_mut().find(|p| p.id == id).ok_or("invalid_value")?.vote = Some(ok);
            Ok(())
        })
    }

    /// Las opiniones se borraron en el receptor.
    pub fn clear_votes(&self) -> Result<(), &'static str> {
        if !self.file.exists() {
            return Ok(());
        }
        self.change(|all| {
            all.iter_mut().for_each(|p| p.vote = None);
            Ok(())
        })
    }
}

/// ¿Hay una prueba completa de este perfil con sus ajustes de ahora?
pub fn tested(p: &Profile, sessions: &[GameSession]) -> bool {
    sessions.iter().any(|s| {
        !s.incomplete && s.duration_s >= 120 && s.played.as_ref().is_some_and(|x| x.profile.as_deref() == Some(&p.id) && x.setup == p.setup && p.nvidia.as_ref().is_none_or(|n| x.nvidia.as_ref().is_some_and(|now| n.met_by(now))))
    })
}

#[tauri::command]
pub fn profiles_list(state: State<'_, SessionState>) -> Result<Vec<Profile>, String> {
    Profiles::new(state.store.root()).read().map_err(String::from)
}

#[tauri::command]
pub fn profile_save(profile: Profile, state: State<'_, SessionState>) -> Result<Profile, String> {
    Profiles::new(state.store.root()).save(profile, &crate::share::random_hex(6)?).map_err(String::from)
}

#[tauri::command]
pub fn profile_remove(id: String, state: State<'_, SessionState>) -> Result<(), String> {
    Profiles::new(state.store.root()).remove(&id).map_err(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn profile(name: &str) -> Profile {
        Profile {
            id: String::new(),
            name: name.into(),
            game: r"C:\Juegos\RE4.exe".into(),
            stream: false,
            vr: false,
            setup: GameSetup { quality: Some("high".into()), upscale: Some("quality".into()), framegen: false, mods: Some("none".into()) },
            note: String::new(),
            obs: None,
            nvidia: None,
            from: Some(Origin { kind: "play".into(), combo: "re4.exe|RTX 3070 Ti|0|2560|1440|high|quality|0|none".into() }),
            vote: None,
        }
    }

    #[test]
    fn creates_changes_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let p = Profiles::new(dir.path());
        assert_eq!(p.read().unwrap(), []);
        let a = p.save(profile(" Para jugar "), "a1").unwrap();
        assert_eq!((a.id.as_str(), a.name.as_str(), a.game.as_str()), ("a1", "Para jugar", "re4.exe"));
        p.save(profile("Otro"), "b2").unwrap();
        p.set_vote("a1", true).unwrap();
        // Cambiar el nombre no toca la opinión; cambiar los ajustes, sí.
        let renamed = p.save(Profile { name: "Nuevo".into(), ..a.clone() }, "x").unwrap();
        assert_eq!((renamed.vote, renamed.from.is_some()), (Some(true), true));
        let mut other = a.clone();
        other.setup.quality = Some("low".into());
        let changed = p.save(other, "x").unwrap();
        assert_eq!((changed.vote, changed.from), (None, None));
        p.remove("a1").unwrap();
        assert_eq!(p.read().unwrap().iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b2"]);
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        let dir = tempfile::tempdir().unwrap();
        let p = Profiles::new(dir.path());
        let mut bad = vec![profile(""), profile(&"x".repeat(61)), Profile { game: "chrome.exe".into(), ..profile("a") }, Profile { id: "nadie".into(), ..profile("a") }];
        let mut q = profile("a");
        q.setup.mods = Some("virus".into());
        bad.push(q);
        for b in bad {
            assert_eq!(p.save(b.clone(), "id").err(), Some("invalid_value"), "{b:?}");
        }
    }

    #[test]
    fn a_broken_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("perfiles.json"), "{roto").unwrap();
        let p = Profiles::new(dir.path());
        assert!(p.save(profile("a"), "id").is_err());
        assert_eq!(std::fs::read_to_string(dir.path().join("perfiles.json")).unwrap(), "{roto");
    }
}
