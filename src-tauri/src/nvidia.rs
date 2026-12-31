//! Ajustes de NVIDIA de cada juego, los mismos del Panel de control, por su vía oficial (NVAPI DRS).
//! Solo se tocan los de `SETTINGS`. Antes de cambiar nada se guarda lo que había (`nvidia.json`)
//! y al deshacer se respeta lo que se haya cambiado después fuera de la app.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::commands::SessionState;
use crate::elevated::{launch_elevated, quote_arg, ElevError};
use crate::share::game_name;
use crate::store::write_json_atomic;

pub const ARG_SET: &str = "--set-nvidia-game";

struct Setting {
    key: &'static str,
    id: u32,
    default: u32,
    /// Vacío: el valor es un número.
    values: &'static [(&'static str, u32)],
}

/// Identificadores y valores de NvApiDriverSettings.h.
const SETTINGS: [Setting; 5] = [
    Setting { key: "limit", id: 0x1083_5002, default: 0, values: &[] },
    Setting { key: "vsync", id: 0x00A8_79CF, default: 0x6092_5292, values: &[("app", 0x6092_5292), ("off", 0x0841_6747), ("on", 0x4781_4940), ("fast", 0x1888_8888)] },
    // «Fotogramas pre-renderizados»: 1 es lo que el Panel llama latencia baja «Activado».
    Setting { key: "latency", id: 0x007B_A09E, default: 0, values: &[("app", 0), ("low", 1)] },
    Setting { key: "power", id: 0x1057_EB71, default: 5, values: &[("normal", 5), ("max", 1)] },
    Setting { key: "texture", id: 0x00CE_2691, default: 0, values: &[("high_quality", 0xffff_fff6), ("quality", 0), ("performance", 0xa), ("high_performance", 0x14)] },
];
const LIMIT: std::ops::RangeInclusive<u32> = 20..=1000;

fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// `None` en un ajuste = la app no conoce ese valor, y no lo toca.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct NvSetup {
    /// 0 = sin límite.
    pub limit: Option<u32>,
    pub vsync: Option<String>,
    pub latency: Option<String>,
    pub power: Option<String>,
    pub texture: Option<String>,
}

impl NvSetup {
    fn from_raw(get: impl Fn(&Setting) -> u32) -> Self {
        let name = |i: usize| {
            let s = &SETTINGS[i];
            let v = get(s);
            s.values.iter().find(|(_, x)| *x == v).map(|(n, _)| n.to_string())
        };
        let limit = get(&SETTINGS[0]);
        Self { limit: (limit == 0 || LIMIT.contains(&limit)).then_some(limit), vsync: name(1), latency: name(2), power: name(3), texture: name(4) }
    }

    /// Valores para el controlador; error si alguno no está en la lista.
    fn raw(&self) -> Result<Vec<(&'static Setting, u32)>, &'static str> {
        let mut out = Vec::new();
        if let Some(l) = self.limit {
            if l != 0 && !LIMIT.contains(&l) {
                return Err("invalid_value");
            }
            out.push((&SETTINGS[0], l));
        }
        for (s, v) in SETTINGS[1..].iter().zip([&self.vsync, &self.latency, &self.power, &self.texture]) {
            if let Some(v) = v {
                out.push((s, s.values.iter().find(|(n, _)| n == v).ok_or("invalid_value")?.1));
            }
        }
        Ok(out)
    }

    pub fn valid(&self) -> bool {
        self.raw().is_ok()
    }

    /// ¿Recorta los FPS? Entonces no dicen de qué es capaz el equipo.
    pub fn caps_fps(&self) -> bool {
        self.limit != Some(0) || !matches!(self.vsync.as_deref(), Some("app" | "off" | "fast"))
    }
}

/// Lo que el perfil del juego tenía antes de que la app lo tocara.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Before {
    /// No estaba en el perfil: vale el ajuste general.
    Inherited,
    /// Lo puso NVIDIA de fábrica.
    Predefined,
    User(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Set(u32),
    Clear,
    Factory,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Saved {
    before: Before,
    after: u32,
}

/// Por juego y ajuste: lo primero que había, aunque se cambie varias veces.
type Backups = BTreeMap<String, BTreeMap<String, Saved>>;
type Ops = Vec<(&'static Setting, Op)>;

/// Los ajustes que hay que escribir para llegar a `want`; los que ya valen eso no se tocan.
fn plan(now: &Current, want: &NvSetup) -> Result<Ops, &'static str> {
    Ok(want.raw()?.into_iter().filter(|(s, v)| now.value(s) != *v).map(|(s, v)| (s, Op::Set(v))).collect())
}

/// Cómo volver atrás, y cuántos ajustes se dejan porque alguien los cambió después.
fn undo(now: &Current, saved: &BTreeMap<String, Saved>) -> (Ops, usize) {
    let mut ops = Vec::new();
    let mut kept = 0;
    for (key, s) in saved {
        let Some(st) = setting(key) else { continue };
        match now.own.get(st.key) {
            Some((v, _)) if *v == s.after => ops.push((
                st,
                match s.before {
                    Before::Inherited => Op::Clear,
                    Before::Predefined => Op::Factory,
                    Before::User(v) => Op::Set(v),
                },
            )),
            _ => kept += 1,
        }
    }
    (ops, kept)
}

fn encode(ops: &Ops) -> String {
    let one = |(s, op): &(&Setting, Op)| match op {
        Op::Set(v) => format!("{}={v:x}", s.key),
        Op::Clear => format!("{}=clear", s.key),
        Op::Factory => format!("{}=factory", s.key),
    };
    ops.iter().map(one).collect::<Vec<_>>().join(",")
}

fn decode(text: &str) -> Option<Ops> {
    text.split(',')
        .map(|part| {
            let (k, v) = part.split_once('=')?;
            let op = match v {
                "clear" => Op::Clear,
                "factory" => Op::Factory,
                v => Op::Set(u32::from_str_radix(v, 16).ok()?),
            };
            Some((setting(k)?, op))
        })
        .collect()
}

/// Estado de un juego en el controlador.
#[derive(Default, Debug, Clone, PartialEq)]
struct Current {
    profile: Option<String>,
    programs: u32,
    /// Ajustes que están en el perfil del juego; `true` = de fábrica.
    own: BTreeMap<&'static str, (u32, bool)>,
    /// Ajustes generales (perfil base).
    base: BTreeMap<&'static str, u32>,
}

impl Current {
    fn value(&self, s: &Setting) -> u32 {
        self.own.get(s.key).map(|(v, _)| *v).or_else(|| self.base.get(s.key).copied()).unwrap_or(s.default)
    }

    fn setup(&self) -> NvSetup {
        NvSetup::from_raw(|s| self.value(s))
    }

    fn before(&self, s: &Setting) -> Before {
        match self.own.get(s.key) {
            None => Before::Inherited,
            Some((_, true)) => Before::Predefined,
            Some((v, false)) => Before::User(*v),
        }
    }

    /// ¿Quedó escrito lo que se pidió?
    fn matches(&self, ops: &Ops) -> bool {
        ops.iter().all(|(s, op)| match op {
            Op::Set(v) => self.own.get(s.key).is_some_and(|(x, _)| x == v),
            Op::Clear => !self.own.contains_key(s.key),
            Op::Factory => self.own.get(s.key).is_none_or(|(_, factory)| *factory),
        })
    }
}

// ---------- NVAPI ----------

type Handle = *mut c_void;
type Wide = [u16; 2048];
const OK: i32 = 0;
const SETTING_NOT_FOUND: i32 = -160;
const PROFILE_NAME_IN_USE: i32 = -164;
const EXECUTABLE_NOT_FOUND: i32 = -166;
const PATH_AMBIGUOUS: i32 = -182;
const NO_PRIVILEGE: [i32; 2] = [-137, -175];

/// `NVDRS_SETTING_V1`. Las uniones ocupan 4100 bytes; los DWORD van al principio.
#[repr(C, packed(4))]
struct RawSetting {
    version: u32,
    name: Wide,
    id: u32,
    kind: u32,
    location: u32,
    is_predefined: u32,
    predefined_valid: u32,
    predefined: [u32; 1025],
    current: [u32; 1025],
}

/// `NVDRS_APPLICATION_V1`
#[repr(C)]
struct RawApp {
    version: u32,
    predefined: u32,
    name: Wide,
    friendly: Wide,
    launcher: Wide,
}

/// `NVDRS_PROFILE_V1`
#[repr(C)]
struct RawProfile {
    version: u32,
    name: Wide,
    gpu_support: u32,
    predefined: u32,
    apps: u32,
    settings: u32,
}

fn version<T>() -> u32 {
    (1 << 16) | std::mem::size_of::<T>() as u32
}

/// Estructura a cero en el montón: son demasiado grandes para la pila.
fn zeroed<T>() -> Box<T> {
    // SAFETY: solo se usa con las tres estructuras de arriba, hechas de enteros.
    unsafe { Box::<T>::new_zeroed().assume_init() }
}

fn wide(s: &str) -> Box<Wide> {
    let mut out: Box<Wide> = zeroed();
    for (d, c) in out.iter_mut().take(2047).zip(s.encode_utf16()) {
        *d = c;
    }
    out
}

fn text(w: &Wide) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
}

/// Las funciones de nvapi64.dll que se usan.
struct Api {
    create: unsafe extern "C" fn(*mut Handle) -> i32,
    destroy: unsafe extern "C" fn(Handle) -> i32,
    load: unsafe extern "C" fn(Handle) -> i32,
    save: unsafe extern "C" fn(Handle) -> i32,
    load_file: unsafe extern "C" fn(Handle, *const u16) -> i32,
    save_file: unsafe extern "C" fn(Handle, *const u16) -> i32,
    base: unsafe extern "C" fn(Handle, *mut Handle) -> i32,
    find_app: unsafe extern "C" fn(Handle, *const u16, *mut Handle, *mut RawApp) -> i32,
    find_profile: unsafe extern "C" fn(Handle, *const u16, *mut Handle) -> i32,
    info: unsafe extern "C" fn(Handle, Handle, *mut RawProfile) -> i32,
    create_profile: unsafe extern "C" fn(Handle, *mut RawProfile, *mut Handle) -> i32,
    delete_profile: unsafe extern "C" fn(Handle, Handle) -> i32,
    create_app: unsafe extern "C" fn(Handle, Handle, *mut RawApp) -> i32,
    get: unsafe extern "C" fn(Handle, Handle, u32, *mut RawSetting) -> i32,
    set: unsafe extern "C" fn(Handle, Handle, *mut RawSetting) -> i32,
    clear: unsafe extern "C" fn(Handle, Handle, u32) -> i32,
    factory: unsafe extern "C" fn(Handle, Handle, u32) -> i32,
    _lib: libloading::os::windows::Library,
}

impl Api {
    fn open() -> Option<Self> {
        const SYSTEM32_ONLY: u32 = 0x800;
        // SAFETY: biblioteca del controlador, solo desde System32; firmas de nvapi.h e
        // identificadores de nvapi_interface.h. La biblioteca vive tanto como los punteros.
        unsafe {
            let lib = libloading::os::windows::Library::load_with_flags("nvapi64.dll", SYSTEM32_ONLY).ok()?;
            let query: unsafe extern "C" fn(u32) -> *const c_void = *lib.get(b"nvapi_QueryInterface\0").ok()?;
            macro_rules! f {
                ($id:expr) => {{
                    let p = query($id);
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute(p)
                }};
            }
            let init: unsafe extern "C" fn() -> i32 = f!(0x0150_e828);
            if init() != OK {
                return None;
            }
            Some(Self {
                create: f!(0x0694_d52e),
                destroy: f!(0xdad9_cff8),
                load: f!(0x375d_bd6b),
                save: f!(0xfcbc_7e14),
                load_file: f!(0xd3ed_e889),
                save_file: f!(0x2be2_5df8),
                base: f!(0xda84_66a0),
                find_app: f!(0xeee5_66b2),
                find_profile: f!(0x7e4a_9a0b),
                info: f!(0x61cd_6fd6),
                create_profile: f!(0xcc17_6068),
                delete_profile: f!(0x1709_3206),
                create_app: f!(0x4347_a9de),
                get: f!(0x73bf_8338),
                set: f!(0x577d_d202),
                clear: f!(0xe4a2_6362),
                factory: f!(0x53f0_381e),
                _lib: lib,
            })
        }
    }

    fn shared() -> Option<&'static Self> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(Self::open).as_ref()
    }
}

fn check(code: i32) -> Result<(), &'static str> {
    match code {
        OK => Ok(()),
        c if NO_PRIVILEGE.contains(&c) => Err("needs_admin"),
        PATH_AMBIGUOUS => Err("nv_ambiguous"),
        _ => Err("nv_failed"),
    }
}

/// Dónde están los ajustes: el controlador o, en las pruebas, una copia en un archivo.
#[derive(Clone)]
enum Place {
    Driver,
    #[cfg_attr(not(test), allow(dead_code))]
    File(PathBuf),
}

/// Copia en memoria de los ajustes; nada cambia hasta `save`.
struct Session {
    api: &'static Api,
    h: Handle,
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: `h` se creó con `create` y no se usa después.
        unsafe { (self.api.destroy)(self.h) };
    }
}

// SAFETY (todo el bloque): los punteros apuntan a estructuras vivas con su versión puesta,
// y los identificadores de perfil salen de esta misma sesión.
impl Session {
    fn open(place: &Place) -> Result<Self, &'static str> {
        let api = Api::shared().ok_or("nv_missing")?;
        let mut h = std::ptr::null_mut();
        check(unsafe { (api.create)(&mut h) })?;
        let s = Self { api, h };
        check(match place {
            Place::Driver => unsafe { (api.load)(h) },
            Place::File(f) => unsafe { (api.load_file)(h, wide(&f.to_string_lossy()).as_ptr()) },
        })?;
        Ok(s)
    }

    fn save(&self, place: &Place) -> Result<(), &'static str> {
        check(match place {
            Place::Driver => unsafe { (self.api.save)(self.h) },
            Place::File(f) => unsafe { (self.api.save_file)(self.h, wide(&f.to_string_lossy()).as_ptr()) },
        })
    }

    fn find(&self, game: &str) -> Result<Option<Handle>, &'static str> {
        let mut app = zeroed::<RawApp>();
        app.version = version::<RawApp>();
        let mut p = std::ptr::null_mut();
        match unsafe { (self.api.find_app)(self.h, wide(game).as_ptr(), &mut p, &mut *app) } {
            EXECUTABLE_NOT_FOUND => Ok(None),
            code => check(code).map(|()| Some(p)),
        }
    }

    fn info(&self, p: Handle) -> Result<Box<RawProfile>, &'static str> {
        let mut i = zeroed::<RawProfile>();
        i.version = version::<RawProfile>();
        check(unsafe { (self.api.info)(self.h, p, &mut *i) })?;
        Ok(i)
    }

    /// Valor y si es de fábrica; `None` si no está en ese perfil.
    fn get(&self, p: Handle, s: &Setting) -> Result<Option<(u32, bool)>, &'static str> {
        let mut r = zeroed::<RawSetting>();
        r.version = version::<RawSetting>();
        match unsafe { (self.api.get)(self.h, p, s.id, &mut *r) } {
            SETTING_NOT_FOUND => Ok(None),
            // 0 = DWORD y 0 = en este perfil; lo heredado se lee del perfil base.
            code => check(code).map(|()| (r.kind == 0 && r.location == 0).then_some((r.current[0], r.is_predefined != 0))),
        }
    }

    fn read(&self, game: &str) -> Result<Current, &'static str> {
        let mut out = Current::default();
        let mut base = std::ptr::null_mut();
        check(unsafe { (self.api.base)(self.h, &mut base) })?;
        for s in &SETTINGS {
            if let Some((v, _)) = self.get(base, s)? {
                out.base.insert(s.key, v);
            }
        }
        if let Some(p) = self.find(game)? {
            let i = self.info(p)?;
            out.profile = Some(text(&i.name));
            out.programs = i.apps;
            for s in &SETTINGS {
                if let Some(v) = self.get(p, s)? {
                    out.own.insert(s.key, v);
                }
            }
        }
        Ok(out)
    }

    fn create(&self, game: &str) -> Result<Handle, &'static str> {
        let name = wide(&own_profile(game));
        let mut i = zeroed::<RawProfile>();
        i.version = version::<RawProfile>();
        i.name = *name;
        let mut p = std::ptr::null_mut();
        match unsafe { (self.api.create_profile)(self.h, &mut *i, &mut p) } {
            PROFILE_NAME_IN_USE => check(unsafe { (self.api.find_profile)(self.h, name.as_ptr(), &mut p) })?,
            code => check(code)?,
        }
        let mut app = zeroed::<RawApp>();
        app.version = version::<RawApp>();
        app.name = *wide(game);
        check(unsafe { (self.api.create_app)(self.h, p, &mut *app) })?;
        Ok(p)
    }

    fn apply(&self, p: Handle, ops: &Ops) -> Result<(), &'static str> {
        for (s, op) in ops {
            let code = match op {
                Op::Set(v) => {
                    let mut r = zeroed::<RawSetting>();
                    r.version = version::<RawSetting>();
                    r.id = s.id;
                    r.current[0] = *v;
                    unsafe { (self.api.set)(self.h, p, &mut *r) }
                }
                Op::Clear => unsafe { (self.api.clear)(self.h, p, s.id) },
                Op::Factory => unsafe { (self.api.factory)(self.h, p, s.id) },
            };
            if code != SETTING_NOT_FOUND {
                check(code)?;
            }
        }
        // Un perfil creado por la app y ya vacío no deja rastro.
        let i = self.info(p)?;
        if i.predefined == 0 && i.settings == 0 && text(&i.name).starts_with(OWN) {
            check(unsafe { (self.api.delete_profile)(self.h, p) })?;
        }
        Ok(())
    }
}

const OWN: &str = "Streamer Tuner Tool - ";
fn own_profile(game: &str) -> String {
    format!("{OWN}{game}")
}

/// Escribe de una vez y comprueba, leyendo de nuevo, que quedó guardado.
fn write(place: &Place, game: &str, ops: &Ops) -> Result<(), &'static str> {
    let s = Session::open(place)?;
    let p = match s.find(game)? {
        Some(p) => p,
        None if ops.iter().any(|(_, o)| matches!(o, Op::Set(_))) => s.create(game)?,
        None => return Ok(()),
    };
    s.apply(p, ops)?;
    s.save(place)?;
    drop(s);
    if Session::open(place)?.read(game)?.matches(ops) { Ok(()) } else { Err("needs_admin") }
}

/// Lado con permiso de administrador: `[exe, --set-nvidia-game, juego, cambios]`.
/// 0 = bien, 2 = no válido, 3 = fallo.
pub fn run_elevated_os(args: &[std::ffi::OsString]) -> Option<i32> {
    if args.get(1)?.to_str() != Some(ARG_SET) {
        return None;
    }
    let parsed = match args {
        [_, _, game, ops] => game.to_str().and_then(game_name).zip(ops.to_str().and_then(decode)),
        _ => None,
    };
    let Some((game, ops)) = parsed else { return Some(2) };
    Some(if write(&Place::Driver, &game, &ops).is_ok() { 0 } else { 3 })
}

/// Lo intenta sin permisos y, si NVIDIA los exige, los pide a Windows.
fn write_driver(game: &str, ops: &Ops) -> Result<(), &'static str> {
    match write(&Place::Driver, game, ops) {
        Err("needs_admin") => {}
        r => return r,
    }
    let exe = std::env::current_exe().map_err(|_| "nv_failed")?;
    let process = launch_elevated(&exe, &format!("{ARG_SET} {} {}", quote_arg(game), encode(ops)), false).map_err(|e| match e {
        ElevError::Cancelled => "cancelled",
        _ => "nv_failed",
    })?;
    if process.wait() != Some(0) || !Session::open(&Place::Driver)?.read(game)?.matches(ops) {
        return Err("nv_failed");
    }
    Ok(())
}

// ---------- Copia y cambios ----------

/// Un solo cambio a la vez.
static LOCK: Mutex<()> = Mutex::new(());

pub struct Nvidia {
    file: PathBuf,
    place: Place,
}

impl Nvidia {
    pub fn new(root: &Path) -> Self {
        Self { file: root.join("nvidia.json"), place: Place::Driver }
    }

    fn backups(&self) -> Result<Backups, &'static str> {
        match std::fs::read(&self.file) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "nv_backup"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Backups::new()),
            Err(_) => Err("nv_backup"),
        }
    }

    fn read(&self, game: &str) -> Result<Current, &'static str> {
        Session::open(&self.place)?.read(game)
    }

    fn write(&self, game: &str, ops: &Ops) -> Result<(), &'static str> {
        match &self.place {
            Place::Driver => write_driver(game, ops),
            p => write(p, game, ops),
        }
    }

    /// Lo que vale ahora para ese juego; `None` sin NVIDIA.
    pub fn setup(&self, game: &str) -> Option<NvSetup> {
        self.read(&game_name(game)?).ok().map(|c| c.setup())
    }

    /// Número de ajustes cambiados.
    fn set(&self, game: &str, want: &NvSetup) -> Result<usize, &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let now = self.read(game)?;
        let ops = plan(&now, want)?;
        if ops.is_empty() {
            return Ok(0);
        }
        let old = self.backups()?;
        let mut next = old.clone();
        let saved = next.entry(game.to_string()).or_default();
        for (s, op) in &ops {
            let Op::Set(after) = *op else { continue };
            // Si lo de ahora no es lo que puso la app, alguien lo cambió: eso es lo que hay que recordar.
            let ours = saved.get(s.key).filter(|x| now.own.get(s.key).is_some_and(|(v, _)| *v == x.after));
            let before = ours.map_or_else(|| now.before(s), |x| x.before);
            saved.insert(s.key.to_string(), Saved { before, after });
        }
        // Primero la copia: sin ella no se cambia nada.
        self.keep(&next)?;
        self.write(game, &ops).inspect_err(|_| {
            // Si algo llegó a escribirse, la copia sigue haciendo falta.
            if self.read(game).is_ok_and(|c| c.own == now.own) {
                let _ = self.keep(&old);
            }
        })?;
        Ok(ops.len())
    }

    /// Número de ajustes que se dejaron porque se cambiaron fuera de la app.
    fn restore(&self, game: &str) -> Result<usize, &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.backups()?;
        let saved = all.remove(game).ok_or("nothing_to_undo")?;
        let (ops, kept) = undo(&self.read(game)?, &saved);
        if !ops.is_empty() {
            self.write(game, &ops)?;
        }
        self.keep(&all)?;
        Ok(kept)
    }

    fn keep(&self, all: &Backups) -> Result<(), &'static str> {
        write_json_atomic(&self.file, all).map_err(|_| "nv_backup")
    }

    fn state(&self, game: &str) -> Result<NvState, &'static str> {
        let now = self.read(game)?;
        Ok(NvState {
            setup: now.setup(),
            own: now.own.keys().copied().collect(),
            can_restore: self.backups()?.contains_key(game),
            shared: now.programs > 1,
            profile: now.profile,
            rebar: rebar(),
        })
    }
}

#[derive(Serialize, Debug)]
pub struct NvState {
    /// Nombre del perfil de NVIDIA de ese juego, si ya tiene.
    profile: Option<String>,
    /// El perfil vale para más programas además de ese.
    shared: bool,
    setup: NvSetup,
    /// Ajustes propios del juego; el resto sale de los generales.
    own: Vec<&'static str>,
    can_restore: bool,
    /// Resizable BAR activo en el equipo.
    rebar: Option<bool>,
}

/// Con Resizable BAR el procesador ve toda la VRAM, no una ventana de 256 MB.
fn rebar() -> Option<bool> {
    let nvml = nvml_wrapper::Nvml::init().ok()?;
    let d = nvml.device_by_index(0).ok()?;
    Some(d.bar1_memory_info().ok()?.total * 10 >= d.memory_info().ok()?.total * 9)
}

async fn job<T: Send + 'static>(app: &AppHandle, game: String, f: impl FnOnce(Nvidia, String) -> Result<T, &'static str> + Send + 'static) -> Result<T, String> {
    let game = game_name(&game).ok_or("invalid_value")?;
    let nv = Nvidia::new(app.state::<SessionState>().store.root());
    tauri::async_runtime::spawn_blocking(move || f(nv, game)).await.map_err(|_| "nv_failed")?.map_err(String::from)
}

#[tauri::command]
pub async fn nvidia_state(game: String, app: AppHandle) -> Result<NvState, String> {
    job(&app, game, |nv, g| nv.state(&g)).await
}

/// Nunca en directo: el permiso de Windows tapa la pantalla.
fn quiet(live: &std::sync::mpsc::Receiver<crate::model::Snapshot>) -> Result<(), &'static str> {
    if live.recv_timeout(std::time::Duration::from_secs(2)).ok().and_then(|s| s.obs).is_some_and(|o| crate::obsmeasure::busy(&o)) {
        return Err("obs_busy");
    }
    Ok(())
}

#[tauri::command]
pub async fn nvidia_set(game: String, setup: NvSetup, app: AppHandle, state: State<'_, SessionState>, sampler: State<'_, crate::sampler::Sampler>) -> Result<usize, String> {
    if state.busy() {
        return Err("session_running".into());
    }
    let live = sampler.subscribe();
    job(&app, game, move |nv, g| quiet(&live).and_then(|()| nv.set(&g, &setup))).await
}

#[tauri::command]
pub async fn nvidia_restore(game: String, app: AppHandle, state: State<'_, SessionState>, sampler: State<'_, crate::sampler::Sampler>) -> Result<usize, String> {
    if state.busy() {
        return Err("session_running".into());
    }
    let live = sampler.subscribe();
    job(&app, game, move |nv, g| quiet(&live).and_then(|()| nv.restore(&g))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want(limit: u32, vsync: &str, power: &str) -> NvSetup {
        NvSetup { limit: Some(limit), vsync: Some(vsync.into()), latency: None, power: Some(power.into()), texture: None }
    }

    #[test]
    fn structures_have_the_size_nvidia_expects() {
        assert_eq!((version::<RawSetting>(), version::<RawApp>(), version::<RawProfile>()), (0x13020, 0x13008, 0x11014));
        assert_eq!(std::mem::offset_of!(RawSetting, current), 8220);
    }

    #[test]
    fn inherited_values_come_from_the_general_settings() {
        let mut c = Current::default();
        let all_default = NvSetup { limit: Some(0), vsync: Some("app".into()), latency: Some("app".into()), power: Some("normal".into()), texture: Some("quality".into()) };
        assert_eq!(c.setup(), all_default);
        c.base.insert("power", 1);
        c.own.insert("limit", (60, false));
        c.own.insert("texture", (0x1234, false));
        let s = c.setup();
        assert_eq!((s.power.as_deref(), s.limit, s.texture), (Some("max"), Some(60), None));
    }

    #[test]
    fn only_writes_what_changes() {
        let c = Current::default();
        assert_eq!(plan(&c, &want(0, "app", "normal")).unwrap().len(), 0);
        assert_eq!(encode(&plan(&c, &want(60, "off", "normal")).unwrap()), "limit=3c,vsync=8416747");
        for bad in [want(5, "app", "normal"), want(2000, "app", "normal"), want(60, "raro", "normal")] {
            assert!(plan(&c, &bad).is_err());
        }
    }

    #[test]
    fn undo_respects_changes_made_elsewhere() {
        let mut c = Current::default();
        c.own.insert("limit", (60, false));
        c.own.insert("vsync", (7, false));
        c.own.insert("power", (1, false));
        let saved = BTreeMap::from([
            ("limit".to_string(), Saved { before: Before::Inherited, after: 60 }),
            ("power".to_string(), Saved { before: Before::Predefined, after: 1 }),
            ("texture".to_string(), Saved { before: Before::User(10), after: 0 }),
            ("vsync".to_string(), Saved { before: Before::Inherited, after: 0x0841_6747 }),
        ]);
        let (ops, kept) = undo(&c, &saved);
        assert_eq!((encode(&ops).as_str(), kept), ("limit=clear,power=factory", 2));
    }

    #[test]
    fn elevated_side_only_accepts_known_settings() {
        let ops: Ops = vec![(&SETTINGS[0], Op::Set(60)), (&SETTINGS[1], Op::Clear), (&SETTINGS[3], Op::Factory)];
        assert_eq!(encode(&decode(&encode(&ops)).unwrap()), encode(&ops));
        assert!(["", "otro=1", "limit", "limit=zz", "limit=3c,"].iter().all(|t| decode(t).is_none()));
        let os = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert_eq!(run_elevated_os(&os(&["app.exe"])), None);
        assert_eq!(run_elevated_os(&os(&["app.exe", "--set-openxr-runtime", "x"])), None);
        assert_eq!(run_elevated_os(&os(&["app.exe", ARG_SET])), Some(2));
        assert_eq!(run_elevated_os(&os(&["app.exe", ARG_SET, "juego.exe", "otro=1"])), Some(2));
        assert_eq!(run_elevated_os(&os(&["app.exe", ARG_SET, "juego.txt", "limit=3c"])), Some(2));
    }

    #[test]
    fn capped_tests_are_recognised() {
        let free = Current::default().setup();
        assert!(!free.caps_fps());
        assert!(NvSetup { limit: Some(60), ..free.clone() }.caps_fps());
        assert!(NvSetup { vsync: Some("on".into()), ..free }.caps_fps());
    }

    /// Recorrido completo sobre una copia de los ajustes de este PC. Nunca guarda en el controlador.
    #[test]
    #[ignore]
    fn live_on_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let copy = Place::File(dir.path().join("drs.bin"));
        Session::open(&Place::Driver).unwrap().save(&copy).unwrap();
        let nv = Nvidia { file: dir.path().join("nvidia.json"), place: copy };
        for game in ["zz-sin-perfil.exe", "re4.exe", "rainbowsix.exe"] {
            let start = nv.read(game).unwrap();
            println!("{game}: {start:?}\n{:?}", nv.state(game).unwrap());
            let full = NvSetup { latency: Some("low".into()), texture: Some("performance".into()), ..want(60, "off", "max") };
            assert!(nv.set(game, &full).unwrap() > 0);
            assert_eq!((nv.setup(game).unwrap(), nv.set(game, &full).unwrap()), (full, 0));
            nv.set(game, &want(120, "off", "max")).unwrap();
            assert_eq!(nv.restore(game), Ok(0));
            assert_eq!(nv.read(game).unwrap(), start);
            assert_eq!(nv.restore(game), Err("nothing_to_undo"));
        }
        // Alguien cambia el límite en el Panel de NVIDIA después de la app.
        let game = "zz-sin-perfil.exe";
        nv.set(game, &want(60, "off", "normal")).unwrap();
        nv.write(game, &vec![(&SETTINGS[0], Op::Set(90))]).unwrap();
        assert_eq!(nv.restore(game), Ok(1));
        assert_eq!(nv.setup(game).unwrap().limit, Some(90));
        assert_eq!(Nvidia::new(dir.path()).read(game).unwrap().profile, None, "el controlador no cambió");
    }
}
