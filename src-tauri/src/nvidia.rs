//! Ajustes de NVIDIA de cada juego, los del Panel de control y los que no enseña, por NVAPI DRS.
//! Solo se tocan los de `BASIC` y los de `data/nvidia.tsv`, y nunca los generales. Antes de cambiar nada se guarda lo que había (`nvidia.json`)
//! y al deshacer se respeta lo que se haya cambiado después fuera de la app.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};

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
    default: u64,
    /// Vacío: el valor es un número.
    values: &'static [(&'static str, u64)],
    /// Interruptor de otro ajuste: se pone solo con él y no se enseña.
    owner: &'static str,
    /// Valor del interruptor encendido.
    on: u64,
    /// Números admitidos, además del 0.
    range: RangeInclusive<u64>,
    /// De `nvidia.tsv`: sin valor puesto por el usuario es `none`, lo que decida NVIDIA.
    extra: bool,
    /// Cambia los FPS de forma que la prueba ya no se compara con otros equipos.
    unfair: bool,
    /// Se guarda en 64 bits.
    wide: bool,
}

const fn pick(key: &'static str, id: u32, default: u64, values: &'static [(&'static str, u64)]) -> Setting {
    Setting { key, id, default, values, owner: "", on: 1, range: 20..=1000, extra: false, unfair: false, wide: false }
}
const fn switch(key: &'static str, id: u32, owner: &'static str) -> Setting {
    Setting { owner, ..pick(key, id, 0, &[]) }
}
const OFF_ON: &[(&str, u64)] = &[("off", 0), ("on", 1)];
const LATEST: u64 = 0x00ff_ffff;

/// Identificadores y valores de NvApiDriverSettings.h, con las mismas claves que `src/nvidia.ts`.
static BASIC: [Setting; 30] = [
    pick("limit", 0x1083_5002, 0, &[]),
    // «Fotogramas pre-renderizados»: 1 es lo que el Panel llama latencia baja «Activado».
    pick("latency", 0x007B_A09E, 0, &[("app", 0), ("low", 1), ("n2", 2), ("n3", 3), ("n4", 4)]),
    pick("power", 0x1057_EB71, 5, &[("normal", 5), ("max", 1), ("adaptive", 0)]),
    pick("threads", 0x20C1_221E, 0, &[("auto", 0), ("on", 1), ("off", 2)]),
    pick("vsync", 0x00A8_79CF, 0x6092_5292, &[("app", 0x6092_5292), ("off", 0x0841_6747), ("on", 0x4781_4940), ("fast", 0x1888_8888), ("half", 0x3261_0244), ("third", 0x7127_1021), ("quarter", 0x1324_5256)]),
    pick("tear", 0x005A_375C, 0x9686_1077, &[("off", 0x9686_1077), ("on", 0x9994_1284)]),
    pick("gsync", 0x10A8_79CF, 0, &[("allow", 0), ("off", 1), ("fixed", 4)]),
    pick("refresh", 0x0064_B541, 0, &[("app", 0), ("max", 1)]),
    pick("triple", 0x20FD_D1F9, 0, OFF_ON),
    pick("dlss_model", 0x10E4_1DF3, 0, &[("game", 0), ("latest", LATEST), ("a", 1), ("b", 2), ("c", 3), ("d", 4), ("e", 5), ("f", 6), ("j", 10), ("k", 11), ("l", 12), ("m", 13), ("n", 14), ("o", 15)]),
    switch("dlss_dll", 0x10E4_1E01, "dlss_model"),
    pick("dlss_mode", 0x10AF_B768, 3, &[("game", 3), ("dlaa", 4), ("quality", 2), ("balanced", 1), ("performance", 0), ("ultra", 5), ("custom", 6)]),
    pick("rr_model", 0x10E4_1DF7, 0, &[("game", 0), ("latest", LATEST), ("a", 1), ("b", 2), ("c", 3), ("d", 4), ("e", 5), ("f", 6)]),
    switch("rr_dll", 0x10E4_1E02, "rr_model"),
    pick("fg_dll", 0x10E4_1E03, 0, OFF_ON),
    pick("texture", 0x00CE_2691, 0, &[("high_quality", 0xffff_fff6), ("quality", 0), ("performance", 0xa), ("high_performance", 0x14)]),
    pick("aniso", 0x101E_61A9, 1, &[("app", 1), ("x2", 2), ("x4", 4), ("x8", 8), ("x16", 16)]),
    switch("aniso_mode", 0x10D2_BB16, "aniso"),
    pick("lod", 0x0019_BB68, 0, &[("allow", 0), ("clamp", 1)]),
    pick("aniso_opt", 0x00E7_3211, 0, OFF_ON),
    // El controlador lo guarda al revés: «desactivar la optimización».
    pick("trilinear", 0x002E_CAF2, 0, &[("on", 0), ("off", 1)]),
    pick("fxaa", 0x1074_C972, 0, OFF_ON),
    pick("mfaa", 0x0098_C1AC, 0, OFF_ON),
    pick("aa", 0x10D7_73D2, 0, &[("app", 0), ("x2", 0xe), ("x4", 0x10), ("x8", 0x25)]),
    switch("aa_mode", 0x107E_FC5B, "aa"),
    pick("ao", 0x0066_7329, 0, &[("off", 0), ("performance", 1), ("quality", 2), ("high_quality", 3)]),
    pick("shader_cache", 0x0019_8FFF, 1, &[("on", 1), ("off", 0)]),
    pick("present", 0x20D6_90F8, 2, &[("auto", 2), ("native", 0), ("dxgi", 1)]),
    pick("vr_frames", 0x1011_1133, 1, &[("n1", 1), ("app", 0), ("n2", 2), ("n3", 3)]),
    pick("ansel", 0x1075_D972, 1, &[("on", 1), ("off", 0)]),
];
const NONE: &str = "none";

/// Los de `BASIC` y, detrás, los de la lista reducida de NVIDIA Profile Inspector.
static SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let mut all: Vec<Setting> = BASIC.iter().map(|s| Setting { range: s.range.clone(), ..*s }).collect();
    all.extend(include_str!("../data/nvidia.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(extra));
    // La latencia ultrabaja son dos: el segundo es lo que enseña el Panel de control.
    all.push(Setting { on: 2, extra: true, ..switch("x_ull_cpl", 0x0005_F543, "x_ull") });
    all
});

/// Una fila: clave, id, grupo, fps, solo, marcas, valores (`nombre=hex`,
/// `#mínimo..máximo` o `#hex`) y nombre en Inspector.
fn extra(line: &'static str) -> Option<Setting> {
    let c: Vec<&'static str> = line.split('\t').collect();
    let [key, id, _, _, _, flags, values, _] = c[..] else { return None };
    let (mut list, mut range) = (Vec::new(), 0..=u64::from(u32::MAX));
    if let Some(number) = values.strip_prefix('#') {
        if let Some((a, b)) = number.split_once("..") {
            range = a.parse().ok()?..=b.parse().ok()?;
        }
    } else {
        for v in values.split(' ') {
            let (name, hex) = v.split_once('=')?;
            list.push((name, u64::from_str_radix(hex, 16).ok()?));
        }
    }
    let id = u32::from_str_radix(id, 16).ok()?;
    // Vive lo que la app: se construye una sola vez.
    Some(Setting { range, extra: true, unfair: flags.contains('u'), wide: flags.contains('q'), ..pick(key, id, 0, list.leak()) })
}

fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

fn shown() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(|s| s.owner.is_empty())
}

impl Setting {
    fn switch(&self) -> Option<&'static Setting> {
        SETTINGS.iter().find(|s| s.owner == self.key)
    }

    fn number(&self, v: u64) -> bool {
        self.values.is_empty() && (v == 0 || self.range.contains(&v))
    }

    fn name(&self, v: u64) -> Option<Value> {
        if self.values.is_empty() {
            return self.number(v).then_some(Value::Number(v));
        }
        self.values.iter().find(|(_, x)| *x == v).map(|(n, _)| Value::Name(n.to_string()))
    }

    /// Valor para el controlador; por dentro, `None` es quitar lo que puso el usuario.
    fn raw(&self, v: &Value) -> Option<Option<u64>> {
        match v {
            Value::Number(n) => self.number(*n).then_some(Some(*n)),
            Value::Name(n) if self.extra && n == NONE => Some(None),
            Value::Name(n) => self.values.iter().find(|(x, _)| x == n).map(|(_, v)| Some(*v)),
        }
    }

    /// Lo que vale un ajuste del que no se dice nada.
    fn usual(&self) -> Option<u64> {
        (!self.extra).then_some(self.default)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Value {
    Number(u64),
    Name(String),
}

/// Valor de cada ajuste. `None` = la app no conoce el que hay puesto, y no lo toca.
/// Los que faltan no dicen nada: los perfiles de la 0.17 solo guardaban cinco.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(transparent)]
pub struct NvSetup(BTreeMap<String, Option<Value>>);

impl NvSetup {
    /// Valores para el controlador; error si alguno no está en la lista.
    fn raw(&self) -> Result<Vec<(&'static Setting, Option<u64>)>, &'static str> {
        let known = self.0.iter().filter_map(|(k, v)| Some((k, v.as_ref()?)));
        known.map(|(k, v)| setting(k).filter(|s| s.owner.is_empty()).and_then(|s| Some((s, s.raw(v)?))).ok_or("invalid_value")).collect()
    }

    pub fn valid(&self) -> bool {
        self.0.len() <= SETTINGS.len() && self.raw().is_ok()
    }

    /// Lo puesto ahora cumple todo lo que pide este. Lo que `now` no trae cuenta como normal.
    pub fn met_by(&self, now: &NvSetup) -> bool {
        self.0.iter().all(|(k, v)| match (v, now.0.get(k)) {
            (None, _) => true,
            (want, Some(have)) => want == have,
            (Some(want), None) => setting(k).is_some_and(|s| s.raw(want) == Some(s.usual())),
        })
    }

    fn is(&self, key: &str, names: &[&str]) -> bool {
        matches!(self.0.get(key), Some(Some(Value::Name(n))) if names.contains(&n.as_str()))
    }

    /// ¿Dicen los FPS de qué es capaz el equipo con los ajustes que cuenta el jugador?
    /// No si hay un límite, ni si NVIDIA cambia por su cuenta el escalado o los bordes.
    pub fn fair(&self) -> bool {
        let same = |key, normal| !self.0.contains_key(key) || self.is(key, &[normal]);
        let changed = |s: &Setting| s.unfair && self.0.contains_key(s.key) && !self.is(s.key, &[NONE]);
        !SETTINGS.iter().any(changed) && self.0.get("limit") == Some(&Some(Value::Number(0))) && self.is("vsync", &["app", "off", "fast"]) && same("dlss_mode", "game") && same("aa", "app")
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
    User(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Set(u64),
    Clear,
    Factory,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Saved {
    before: Before,
    /// `None`: la app quitó lo que había puesto el usuario.
    after: Option<u64>,
}

/// Por juego y ajuste: lo primero que había, aunque se cambie varias veces.
type Backups = BTreeMap<String, BTreeMap<String, Saved>>;
type Ops = Vec<(&'static Setting, Op)>;

/// Los ajustes que hay que escribir para llegar a `want`; los que ya valen eso no se tocan.
fn plan(now: &Current, want: &NvSetup) -> Result<Ops, &'static str> {
    let mut ops = Vec::new();
    for (s, v) in want.raw()? {
        if s.extra {
            for (s, v) in [Some((s, v)), s.switch().map(|sw| (sw, v.map(|v| if v == 0 { 0 } else { sw.on })))].into_iter().flatten() {
                match v {
                    Some(v) if now.own.get(s.key).is_none_or(|o| o.value != v) => ops.push((s, Op::Set(v))),
                    None if now.user(s).is_some() => ops.push((s, now.without(s))),
                    _ => {}
                }
            }
            continue;
        }
        let v = v.unwrap_or(s.default);
        if now.effective(s) == v {
            continue;
        }
        if now.value(s) != v {
            ops.push((s, Op::Set(v)));
        }
        if let Some(sw) = s.switch() {
            let on = v != s.default;
            if on != (now.value(sw) != 0) {
                ops.push((sw, Op::Set(on.into())));
            }
        }
    }
    Ok(ops)
}

/// Cómo volver atrás, y cuántos ajustes se dejan porque alguien los cambió después.
fn undo(now: &Current, saved: &BTreeMap<String, Saved>) -> (Ops, usize) {
    let mut ops = Vec::new();
    let mut kept = 0;
    for (key, s) in saved {
        let Some(st) = setting(key) else { continue };
        if !now.is_ours(st, s) {
            kept += 1;
            continue;
        }
        ops.push((
            st,
            match s.before {
                Before::Inherited => Op::Clear,
                Before::Predefined => Op::Factory,
                Before::User(v) => Op::Set(v),
            },
        ));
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
                v => Op::Set(u64::from_str_radix(v, 16).ok()?),
            };
            let s = setting(k)?;
            let fits = !matches!(op, Op::Set(v) if !s.wide && v > u32::MAX.into());
            fits.then_some((s, op))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Own {
    value: u64,
    /// Es el valor que puso NVIDIA.
    factory: bool,
    /// NVIDIA trae un valor propio para este juego, aunque ahora haya otro.
    has_factory: bool,
}

/// Estado de un juego en el controlador.
#[derive(Default, Debug, Clone, PartialEq)]
struct Current {
    profile: Option<String>,
    programs: u32,
    /// Ajustes que están en el perfil del juego.
    own: BTreeMap<&'static str, Own>,
    /// Ajustes generales (perfil base).
    base: BTreeMap<&'static str, u64>,
}

impl Current {
    fn value(&self, s: &Setting) -> u64 {
        self.own.get(s.key).map(|o| o.value).or_else(|| self.base.get(s.key).copied()).unwrap_or(s.default)
    }

    /// Lo que de verdad hace: un nivel sin su modo activado no cuenta.
    fn effective(&self, s: &Setting) -> u64 {
        let idle = s.switch().is_some_and(|sw| sw.key.ends_with("_mode") && self.value(sw) == 0);
        if idle { s.default } else { self.value(s) }
    }

    fn setup(&self) -> NvSetup {
        let one = |s: &Setting| Some((s.key.to_string(), s.name(if s.extra { self.user(s)? } else { self.effective(s) })));
        NvSetup(shown().filter_map(one).collect())
    }

    /// Lo que vale por NVIDIA o por los ajustes generales en los que el usuario no ha tocado aquí.
    fn given(&self) -> BTreeMap<&'static str, Option<Value>> {
        let one = |s: &'static Setting| Some((s.key, s.name(self.own.get(s.key).map(|o| o.value).or_else(|| self.base.get(s.key).copied())?)));
        shown().filter(|s| s.extra && self.user(s).is_none()).filter_map(one).collect()
    }

    /// Valor puesto en este juego por alguien que no es NVIDIA.
    fn user(&self, s: &Setting) -> Option<u64> {
        self.own.get(s.key).filter(|o| !o.factory).map(|o| o.value)
    }

    fn without(&self, s: &Setting) -> Op {
        if self.own.get(s.key).is_some_and(|o| o.has_factory) { Op::Factory } else { Op::Clear }
    }

    /// ¿Sigue como lo dejó la app?
    fn is_ours(&self, s: &Setting, saved: &Saved) -> bool {
        match saved.after {
            Some(v) => self.own.get(s.key).is_some_and(|o| o.value == v),
            None => self.user(s).is_none(),
        }
    }

    fn before(&self, s: &Setting) -> Before {
        match self.own.get(s.key) {
            None => Before::Inherited,
            Some(o) if o.factory => Before::Predefined,
            Some(o) => Before::User(o.value),
        }
    }

    /// ¿Quedó escrito lo que se pidió?
    fn matches(&self, ops: &Ops) -> bool {
        ops.iter().all(|(s, op)| match op {
            Op::Set(v) => self.own.get(s.key).is_some_and(|o| o.value == *v),
            Op::Clear => !self.own.contains_key(s.key),
            Op::Factory => self.own.get(s.key).is_none_or(|o| o.factory),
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

/// Tipos de `NVDRS_SETTING_TYPE` que se manejan.
const DWORD: u32 = 0;
const QWORD: u32 = 4;

/// `NVDRS_SETTING_V1`. Las uniones ocupan 4100 bytes; los números van al principio.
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
    get: unsafe extern "C" fn(Handle, Handle, u32, *mut RawSetting, *mut u32) -> i32,
    set: unsafe extern "C" fn(Handle, Handle, *mut RawSetting, u32, u32) -> i32,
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
                // La función nueva, que también admite los ajustes ocultos, o la de siempre.
                // Las de siempre no leen los parámetros de más (convención de llamada x64).
                ($new:expr, $old:expr) => {{
                    let p = query($new);
                    let p = if p.is_null() { query($old) } else { p };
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
                get: f!(0xea99_498d, 0x73bf_8338),
                set: f!(0x8a2c_f5f5, 0x577d_d202),
                clear: f!(0xd20d_29df, 0xe4a2_6362),
                factory: f!(0x7dd5_b261, 0x53f0_381e),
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
    fn get(&self, p: Handle, s: &Setting) -> Result<Option<Own>, &'static str> {
        let mut r = zeroed::<RawSetting>();
        r.version = version::<RawSetting>();
        match unsafe { (self.api.get)(self.h, p, s.id, &mut *r, &mut 0) } {
            SETTING_NOT_FOUND => Ok(None),
            // 0 = en este perfil; lo heredado se lee del perfil base.
            code => check(code).map(|()| {
                let value = match r.kind {
                    DWORD => u64::from(r.current[0]),
                    QWORD => u64::from(r.current[0]) | u64::from(r.current[1]) << 32,
                    _ => return None,
                };
                (r.location == 0).then_some(Own { value, factory: r.is_predefined != 0, has_factory: r.predefined_valid != 0 })
            }),
        }
    }

    fn read(&self, game: &str) -> Result<Current, &'static str> {
        let mut out = Current::default();
        let mut base = std::ptr::null_mut();
        check(unsafe { (self.api.base)(self.h, &mut base) })?;
        for s in SETTINGS.iter() {
            if let Some(o) = self.get(base, s)? {
                out.base.insert(s.key, o.value);
            }
        }
        if let Some(p) = self.find(game)? {
            let i = self.info(p)?;
            out.profile = Some(text(&i.name));
            out.programs = i.apps;
            for s in SETTINGS.iter() {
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
                    r.kind = if s.wide { QWORD } else { DWORD };
                    r.current[0] = *v as u32;
                    r.current[1] = (*v >> 32) as u32;
                    match unsafe { (self.api.set)(self.h, p, &mut *r, 0, 0) } {
                        SETTING_NOT_FOUND => return Err("nv_unknown"),
                        code => code,
                    }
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
            let after = if let Op::Set(v) = *op { Some(v) } else { None };
            // Si lo de ahora no es lo que puso la app, alguien lo cambió: eso es lo que hay que recordar.
            let ours = saved.get(s.key).filter(|x| now.is_ours(s, x));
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
        // Lo que ha vuelto a como estaba ya no tiene nada que deshacer.
        if let Some(saved) = next.get_mut(game) {
            let pending = |x: &Saved| x.after.map_or(matches!(x.before, Before::User(_)), |v| x.before != Before::User(v));
            saved.retain(|_, x| pending(x));
            if saved.is_empty() {
                next.remove(game);
            }
            self.keep(&next)?;
        }
        Ok(ops.len())
    }

    /// Número de ajustes que se dejaron porque se cambiaron fuera de la app.
    /// Con `key`, solo ese ajuste.
    fn restore(&self, game: &str, key: Option<&str>) -> Result<usize, &'static str> {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.backups()?;
        let mut saved = all.remove(game).ok_or("nothing_to_undo")?;
        if let Some(key) = key {
            let mine = |k: &String| k == key || setting(k).is_some_and(|s| s.owner == key);
            let (these, rest): (BTreeMap<_, _>, BTreeMap<_, _>) = saved.into_iter().partition(|(k, _)| mine(k));
            if these.is_empty() {
                return Err("nothing_to_undo");
            }
            if !rest.is_empty() {
                all.insert(game.to_string(), rest);
            }
            saved = these;
        }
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
            own: shown().filter(|s| if s.extra { now.user(s).is_some() } else { now.own.contains_key(s.key) }).map(|s| s.key).collect(),
            given: now.given(),
            changed: self.backups()?.get(game).map(|b| b.keys().map(|k| setting(k).map_or(k.clone(), |s| if s.owner.is_empty() { k.clone() } else { s.owner.into() })).collect()).unwrap_or_default(),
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
    /// Ajustes ocultos que el usuario no ha tocado y ya traen valor.
    given: BTreeMap<&'static str, Option<Value>>,
    /// Los que cambió la app y puede devolver a como estaban.
    changed: std::collections::BTreeSet<String>,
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
pub(crate) fn quiet(live: &std::sync::mpsc::Receiver<crate::model::Snapshot>) -> Result<(), &'static str> {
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
pub async fn nvidia_restore(game: String, key: Option<String>, app: AppHandle, state: State<'_, SessionState>, sampler: State<'_, crate::sampler::Sampler>) -> Result<usize, String> {
    if state.busy() {
        return Err("session_running".into());
    }
    let live = sampler.subscribe();
    job(&app, game, move |nv, g| quiet(&live).and_then(|()| nv.restore(&g, key.as_deref()))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nv(pairs: &[(&str, &str)]) -> NvSetup {
        NvSetup(pairs.iter().map(|(k, v)| (k.to_string(), Some(v.parse().map_or_else(|_| Value::Name(v.to_string()), Value::Number)))).collect())
    }

    fn own(value: u64) -> Own {
        Own { value, factory: false, has_factory: false }
    }

    fn want(limit: u32, vsync: &str, power: &str) -> NvSetup {
        nv(&[("limit", &limit.to_string()), ("vsync", vsync), ("power", power)])
    }

    fn get(s: &NvSetup, key: &str) -> Option<Value> {
        s.0[key].clone()
    }

    #[test]
    fn structures_have_the_size_nvidia_expects() {
        assert_eq!((version::<RawSetting>(), version::<RawApp>(), version::<RawProfile>()), (0x13020, 0x13008, 0x11014));
        assert_eq!(std::mem::offset_of!(RawSetting, current), 8220);
    }

    #[test]
    fn inherited_values_come_from_the_general_settings() {
        let mut c = Current::default();
        assert_eq!(c.setup().0.len(), shown().filter(|s| !s.extra).count());
        assert!(shown().filter(|s| !s.extra).all(|s| get(&c.setup(), s.key) == s.name(s.default) && s.name(s.default).is_some()));
        c.base.insert("power", 1);
        c.own.insert("limit", own(60));
        c.own.insert("texture", own(0x1234));
        let s = c.setup();
        assert_eq!((get(&s, "power"), get(&s, "limit"), get(&s, "texture")), (Some(Value::Name("max".into())), Some(Value::Number(60)), None));
    }

    #[test]
    fn only_writes_what_changes() {
        let c = Current::default();
        assert_eq!(plan(&c, &want(0, "app", "normal")).unwrap().len(), 0);
        assert_eq!(encode(&plan(&c, &want(60, "off", "normal")).unwrap()), "limit=3c,vsync=8416747");
        for bad in [want(5, "app", "normal"), want(2000, "app", "normal"), want(60, "raro", "normal"), nv(&[("aniso_mode", "1")]), nv(&[("otro", "1")]), nv(&[("limit", "app")])] {
            assert!(plan(&c, &bad).is_err());
        }
    }

    #[test]
    fn undo_respects_changes_made_elsewhere() {
        let mut c = Current::default();
        c.own.insert("limit", own(60));
        c.own.insert("vsync", own(7));
        c.own.insert("power", own(1));
        let saved = BTreeMap::from([
            ("limit".to_string(), Saved { before: Before::Inherited, after: Some(60) }),
            ("power".to_string(), Saved { before: Before::Predefined, after: Some(1) }),
            ("texture".to_string(), Saved { before: Before::User(10), after: Some(0) }),
            ("vsync".to_string(), Saved { before: Before::Inherited, after: Some(0x0841_6747) }),
        ]);
        let (ops, kept) = undo(&c, &saved);
        assert_eq!((encode(&ops).as_str(), kept), ("limit=clear,power=factory", 2));
    }

    #[test]
    fn elevated_side_only_accepts_known_settings() {
        let ops: Ops = vec![(&SETTINGS[0], Op::Set(60)), (&SETTINGS[4], Op::Clear), (&SETTINGS[2], Op::Factory)];
        assert!(SETTINGS.iter().all(|s| std::ptr::eq(setting(s.key).unwrap(), s) && (s.owner.is_empty() || setting(s.owner).is_some())));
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
    fn switches_follow_their_setting() {
        let mut c = Current::default();
        let ops = plan(&c, &nv(&[("aniso", "x16"), ("dlss_model", "k")])).unwrap();
        assert_eq!(encode(&ops), "aniso=10,aniso_mode=1,dlss_model=b,dlss_dll=1");
        // Un nivel puesto sin su modo no hace nada: se enseña como «lo que diga el juego».
        c.own.insert("aniso", own(16));
        assert_eq!(get(&c.setup(), "aniso"), Some(Value::Name("app".into())));
        assert_eq!(encode(&plan(&c, &nv(&[("aniso", "x16")])).unwrap()), "aniso_mode=1");
        c.own.insert("aniso_mode", own(2));
        assert_eq!(encode(&plan(&c, &nv(&[("aniso", "x8")])).unwrap()), "aniso=8", "respeta un modo distinto ya activo");
        assert_eq!(encode(&plan(&c, &nv(&[("aniso", "app")])).unwrap()), "aniso=1,aniso_mode=0");
    }

    #[test]
    fn hidden_settings_are_left_to_nvidia_until_chosen() {
        let rows = include_str!("../data/nvidia.tsv").lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(SETTINGS.len(), BASIC.len() + rows + 1, "ninguna fila se pierde");
        assert_eq!(SETTINGS.iter().map(|s| s.id).collect::<std::collections::BTreeSet<_>>().len(), SETTINGS.len());
        // NVIDIA trae Resizable BAR puesto para este juego.
        let factory = Own { value: 2, factory: true, has_factory: true };
        let mut c = Current::default();
        c.own.insert("x_rebar2", factory);
        assert!(!c.setup().0.contains_key("x_rebar2"));
        assert_eq!(c.given()["x_rebar2"], Some(Value::Name("on".into())));
        assert_eq!(plan(&c, &nv(&[("x_rebar2", "none"), ("x_hdr", "none")])).unwrap().len(), 0);
        assert_eq!(encode(&plan(&c, &nv(&[("x_rebar2", "off")])).unwrap()), "x_rebar2=0");
        // Quitar lo del usuario devuelve lo de NVIDIA, si lo hay.
        c.own.insert("x_rebar2", Own { value: 0, factory: false, has_factory: true });
        c.own.insert("x_hdr", own(1));
        assert_eq!(get(&c.setup(), "x_rebar2"), Some(Value::Name("off".into())));
        assert_eq!(encode(&plan(&c, &nv(&[("x_rebar2", "none"), ("x_hdr", "none")])).unwrap()), "x_hdr=clear,x_rebar2=factory");
        // El segundo valor de la latencia ultrabaja va con el primero.
        assert_eq!(encode(&plan(&c, &nv(&[("x_ull", "on")])).unwrap()), "x_ull=1,x_ull_cpl=2");
        // Números, códigos y valores de 64 bits.
        assert_eq!(encode(&plan(&c, &nv(&[("x_rebar_size", "m16384"), ("x_aa_bits9", "193"), ("x_limit_bg", "15")])).unwrap()), "x_aa_bits9=c1,x_limit_bg=f,x_rebar_size=400000000");
        assert!(decode("x_rebar_size=400000000").is_some() && decode("x_hdr=400000000").is_none());
        for bad in [nv(&[("x_limit_bg", "4")]), nv(&[("x_aa_bits9", "4294967296")]), nv(&[("x_ull_cpl", "2")]), nv(&[("limit", "none")]), nv(&[("x_hdr", "si")])] {
            assert!(plan(&c, &bad).is_err());
        }
        let normal = Current::default().setup();
        assert!(nv(&[("x_hdr", "none")]).met_by(&normal) && !nv(&[("x_hdr", "off")]).met_by(&normal));
        assert!(!nv(&[("limit", "0"), ("vsync", "app"), ("x_smooth", "on")]).fair() && nv(&[("limit", "0"), ("vsync", "app"), ("x_hdr", "on")]).fair());
    }

    #[test]
    fn copies_from_older_versions_are_read() {
        let old: Backups = serde_json::from_str(r#"{"a.exe":{"limit":{"before":"inherited","after":60},"vsync":{"before":{"user":7},"after":1}}}"#).unwrap();
        assert_eq!(old["a.exe"]["limit"], Saved { before: Before::Inherited, after: Some(60) });
        assert_eq!(old["a.exe"]["vsync"].before, Before::User(7));
    }

    #[test]
    fn profiles_from_0_17_still_work() {
        let old: NvSetup = serde_json::from_str(r#"{"limit":60,"vsync":"app","latency":"low","power":null,"texture":"quality"}"#).unwrap();
        assert!(old.valid());
        let mut now = Current::default().setup();
        assert!(!old.met_by(&now));
        now.0.extend(nv(&[("limit", "60"), ("latency", "low"), ("power", "max")]).0);
        assert!(old.met_by(&now));
        assert!(!now.met_by(&old), "la prueba antigua no dice qué energía había");
        now.0.extend(nv(&[("power", "normal")]).0);
        assert!(nv(&[("limit", "60"), ("fxaa", "off")]).met_by(&old) && !nv(&[("fxaa", "on")]).met_by(&old));
    }

    #[test]
    fn unfair_tests_are_recognised() {
        let with = |k, v| {
            let mut s = Current::default().setup();
            s.0.extend(nv(&[(k, v)]).0);
            s.fair()
        };
        assert!(with("limit", "0") && with("power", "max"));
        assert!(!with("limit", "60") && !with("vsync", "on") && !with("dlss_mode", "ultra") && !with("aa", "x8"));
        assert!(nv(&[("limit", "0"), ("vsync", "app")]).fair(), "pruebas de la 0.17");
    }

    /// Recorrido completo sobre una copia de los ajustes de este PC. Nunca guarda en el controlador.
    #[test]
    #[ignore]
    fn live_on_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let copy = Place::File(dir.path().join("drs.bin"));
        Session::open(&Place::Driver).unwrap().save(&copy).unwrap();
        let nv = Nvidia { file: dir.path().join("nvidia.json"), place: copy };
        // Los marcados «a» en la lista piden permiso de administrador incluso en la copia.
        let admin: Vec<&str> = include_str!("../data/nvidia.tsv").lines().skip(1).filter(|l| l.split('\t').nth(5).is_some_and(|f| f.contains('a'))).map(|l| l.split('\t').next().unwrap()).collect();
        for game in ["zz-sin-perfil.exe", "re4.exe", "rainbowsix.exe"] {
            let start = nv.read(game).unwrap();
            println!("{game}: {start:?}\n{:?}", nv.state(game).unwrap());
            // Un valor distinto del normal en todos los ajustes a la vez.
            let full = NvSetup(shown().filter(|s| !admin.contains(&s.key)).map(|s| (s.key.to_string(), if s.values.is_empty() { Some(Value::Number(60)) } else { s.values.iter().rev().find(|(_, v)| *v != s.default && start.own.get(s.key).is_none_or(|o| o.value != *v)).map(|(n, _)| Value::Name(n.to_string())) })).collect());
            assert!(nv.set(game, &full).unwrap() > 0);
            assert_eq!((nv.setup(game).unwrap(), nv.set(game, &full).unwrap()), (full, 0));
            nv.set(game, &want(120, "off", "max")).unwrap();
            assert_eq!(nv.restore(game, None), Ok(0));
            assert_eq!(nv.read(game).unwrap(), start);
            assert_eq!(nv.restore(game, None), Err("nothing_to_undo"));
        }
        // Lo que puso otro programa se puede quitar, y vuelve al deshacer.
        let game = "zz-sin-perfil.exe";
        nv.write(game, &vec![(setting("x_hdr").unwrap(), Op::Set(1))]).unwrap();
        assert_eq!(nv.set(game, &super::tests::nv(&[("x_hdr", "none")])), Ok(1));
        assert_eq!(nv.read(game).unwrap().user(setting("x_hdr").unwrap()), None);
        assert_eq!(nv.restore(game, None), Ok(0));
        assert_eq!(nv.read(game).unwrap().user(setting("x_hdr").unwrap()), Some(1));
        nv.write(game, &vec![(setting("x_hdr").unwrap(), Op::Clear)]).unwrap();
        // Y uno que trae NVIDIA vuelve a lo suyo al quitar el del usuario.
        let (game, s) = ("re4.exe", setting("x_hdr").unwrap());
        let before = nv.read(game).unwrap().own.get(s.key).copied();
        assert_eq!(nv.set(game, &super::tests::nv(&[(s.key, "on")])), Ok(1));
        assert_eq!(nv.set(game, &super::tests::nv(&[(s.key, "none")])), Ok(1));
        assert_eq!((nv.read(game).unwrap().own.get(s.key).copied(), nv.state(game).unwrap().changed.len()), (before, 0));
        for key in &admin {
            let s = setting(key).unwrap();
            let v = s.values.last().map_or(1, |(_, v)| *v);
            println!("{key}: {:?}", nv.write("zz-sin-perfil.exe", &vec![(s, Op::Set(v))]));
        }
        let game = "re4.exe";
        nv.set(game, &NvSetup(BTreeMap::from([("aniso".into(), Some(Value::Name("x16".into()))), ("fxaa".into(), Some(Value::Name("on".into())))]))).unwrap();
        assert_eq!(nv.restore(game, Some("aniso")), Ok(0));
        let left = nv.state(game).unwrap();
        assert_eq!((left.own, left.changed.len()), (vec!["fxaa", "x_streamline"], 1));
        assert_eq!(nv.restore(game, None), Ok(0));
        // Alguien cambia el límite en el Panel de NVIDIA después de la app.
        let game = "zz-sin-perfil.exe";
        nv.set(game, &want(60, "off", "normal")).unwrap();
        nv.write(game, &vec![(&SETTINGS[0], Op::Set(90))]).unwrap();
        assert_eq!(nv.restore(game, None), Ok(1));
        assert_eq!(get(&nv.setup(game).unwrap(), "limit"), Some(Value::Number(90)));
        assert_eq!(Nvidia::new(dir.path()).read(game).unwrap().profile, None, "el controlador no cambió");
    }
}
