import tsv from "../src-tauri/data/nvidia.tsv?raw";
import type { NvSetup } from "./ipc";

export type NvValue = string | number | null;
export type NvGroup = "fps" | "sync" | "dlss" | "frames" | "image" | "edges" | "hdr" | "memory" | "other" | "marks";
export interface NvDef {
  key: string;
  group: NvGroup;
  /** Vacío: es un número. */
  values: string[];
  normal: string | number;
  /** Qué suele pasar con los FPS al subirlo o activarlo. */
  fps: "up" | "down" | "same" | "cap" | "depends";
  /** Solo sirve en algunos casos. */
  only?: string;
  easy?: boolean;
  /** De la lista de Inspector: sin tocar vale `none`, lo que decida NVIDIA. */
  extra?: boolean;
  /** NVIDIA no lo enseña ni lo documenta. */
  hidden?: boolean;
  admin?: boolean;
  /** Números admitidos, además del 0. */
  range?: readonly [number, number];
  /** Cómo se llama en NVIDIA Profile Inspector, para seguir guías. */
  known?: string;
  /** Es un código que se escribe en hexadecimal. */
  code?: boolean;
}

const def = (group: NvGroup, key: string, values: string, fps: NvDef["fps"], more: Partial<NvDef> = {}): NvDef => {
  const list = values.split(" ");
  return { key, group, values: list, normal: list[0], fps, ...more };
};
/** Mismas claves y valores que `SETTINGS` en nvidia.rs; el primero es el normal salvo que se diga. */
export const NV: NvDef[] = [
  { key: "limit", group: "fps", values: [], normal: 0, fps: "cap", easy: true, range: [20, 1000] },
  def("fps", "latency", "app low n2 n3 n4", "depends", { easy: true }),
  def("fps", "power", "normal max adaptive", "up", { easy: true }),
  def("fps", "threads", "auto on off", "depends", { only: "gl" }),
  def("sync", "vsync", "app off on fast half third quarter", "cap", { easy: true }),
  def("sync", "tear", "off on", "same"),
  def("sync", "gsync", "allow off fixed", "same", { easy: true }),
  def("sync", "refresh", "app max", "same"),
  def("sync", "triple", "off on", "same", { only: "gl" }),
  def("dlss", "dlss_model", "game latest a b c d e f j k l m n o", "down", { easy: true, only: "rtx" }),
  def("dlss", "dlss_mode", "game dlaa quality balanced performance ultra custom", "depends", { only: "rtx" }),
  def("dlss", "rr_model", "game latest a b c d e f", "down", { only: "rtx" }),
  def("dlss", "fg_dll", "off on", "depends", { only: "rtx40" }),
  def("image", "texture", "high_quality quality performance high_performance", "depends", { easy: true, normal: "quality" }),
  def("image", "aniso", "app x2 x4 x8 x16", "down", { easy: true }),
  def("image", "lod", "allow clamp", "same"),
  def("image", "aniso_opt", "off on", "up"),
  def("image", "trilinear", "on off", "up"),
  def("edges", "fxaa", "off on", "down"),
  def("edges", "mfaa", "off on", "up", { only: "some" }),
  def("edges", "aa", "app x2 x4 x8", "down", { only: "old" }),
  def("edges", "ao", "off performance quality high_quality", "down", { only: "old" }),
  def("other", "shader_cache", "on off", "depends"),
  def("other", "present", "auto native dxgi", "same", { only: "vk" }),
  def("other", "vr_frames", "n1 app n2 n3", "same", { only: "vr" }),
  def("other", "ansel", "on off", "same", { only: "some" }),
];

export const NONE = "none";
/** Los más pedidos de Inspector, a la vista desde el principio. */
const COMMON = new Set(["x_rebar2", "x_lod_dx"]);
/** Los de `nvidia.tsv`, la misma lista que usa Rust. */
export const EXTRA: NvDef[] = tsv.split(/\r?\n/).filter((l) => l && !l.startsWith("#")).map((l) => {
  const [key, , group, fps, only, flags, values, known] = l.split("\t");
  const number = /^#(?:(\d+)\.\.(\d+)|hex)$/.exec(values);
  return {
    key,
    group: group as NvGroup,
    values: number ? [] : [NONE, ...values.split(" ").map((v) => v.split("=")[0])],
    normal: NONE,
    fps: fps as NvDef["fps"],
    only: only === "-" ? undefined : only,
    extra: true,
    hidden: flags.includes("h"),
    admin: flags.includes("a"),
    easy: COMMON.has(key),
    range: number ? (number[1] ? [Number(number[1]), Number(number[2])] : [0, 0xffffffff]) : undefined,
    code: values === "#hex",
    known,
  };
});
const KNOWN: Record<string, string> = {
  limit: "Frame Rate Limiter V3",
  latency: "Maximum Pre-Rendered Frames",
  power: "Power Management - Mode",
  threads: "Threaded Optimization",
  vsync: "Vertical Sync",
  tear: "Vertical Sync - Tear Control",
  gsync: "GSYNC - Application State",
  refresh: "Prefered Refreshrate",
  triple: "Triple Buffering",
  dlss_model: "DLSS - Forced Preset Letter",
  dlss_mode: "DLSS - Forced Quality Level",
  rr_model: "DLSS-RR - Forced Preset Letter",
  fg_dll: "DLSS-FG - Enable DLL Override",
  texture: "Texture Filtering - Quality",
  aniso: "Anisotropic Filtering - Setting",
  lod: "Texture Filtering - Negative LOD bias",
  aniso_opt: "Anisotropic Filter - Sample Optimization",
  trilinear: "Texture Filtering - Trilinear Optimization",
  fxaa: "Antialiasing - FXAA Enabled",
  mfaa: "Antialiasing - MFAA Enabled",
  aa: "Antialiasing (MSAA) - Setting",
  ao: "Ambient Occlusion - Setting",
  shader_cache: "Shader Cache - Enabled",
  present: "Vulkan/OpenGL Present Method",
  ansel: "NVIDIA Ansel - Enabled",
};
export const ALL: NvDef[] = [...NV.map((d) => ({ ...d, known: KNOWN[d.key] })), ...EXTRA];
export const NV_GROUPS: NvGroup[] = ["fps", "sync", "dlss", "frames", "image", "edges", "hdr", "memory", "other", "marks"];

const DEF = new Map(ALL.map((d) => [d.key, d]));
const NORMAL: NvSetup = Object.fromEntries(ALL.map((d) => [d.key, d.normal]));
export const definition = (key: string) => DEF.get(key);
/** Lo que hay puesto. Un ajuste del que no se dice nada está sin tocar. */
export const valueOf = (s: NvSetup, key: string): NvValue => (key in s ? s[key] : NORMAL[key]);

/** Lo que hace falta cambiar a la vez para que un ajuste haga algo. */
const TOGETHER: Record<string, NvSetup> = {
  x_dlss_scale: { dlss_mode: "custom" },
  x_rr_scale: { x_rr_mode: "custom" },
  x_sharpen_value: { x_sharpen: "on" },
  x_vibrance_force: { x_vibrance: "on" },
  x_vibrance_sat: { x_vibrance: "on" },
  x_mfg_count: { x_fg_mode: "fixed_count" },
  x_mfg_target: { x_fg_mode: "dynamic" },
  x_mfg_max: { x_fg_mode: "dynamic" },
};
export const together = (key: string, v: NvValue): NvSetup => (v === null || [NONE, "off", "game"].includes(String(v)) ? {} : (TOGETHER[key] ?? {}));

/** Ajustes conocidos que se apartan de lo normal, en orden. */
export const unusual = (s: NvSetup): string[] => ALL.filter((d) => s[d.key] != null && s[d.key] !== d.normal).map((d) => d.key);

/** Lo puesto ahora cumple todo lo que pide `want`. Lo que `now` no trae cuenta como normal (pruebas de la 0.17). */
export const meets = (want: NvSetup, now: NvSetup | null | undefined): boolean =>
  !!now && Object.keys(want).every((k) => want[k] === null || want[k] === valueOf(now, k));

/** Lo que cambiaría al pasar de `now` a `want`. */
export const changes = (now: NvSetup, want: NvSetup): string[] => ALL.map((d) => d.key).filter((k) => want[k] != null && want[k] !== valueOf(now, k));

/** `undefined`: el número no vale. Vacío = lo normal. Los códigos admiten `0x…`. */
export function parseValue(d: NvDef, text: string): NvValue | undefined {
  const v = text.trim();
  if (v === "") return d.normal;
  if (!(d.code ? /^(0x[\da-f]{1,8}|\d+)$/i : /^\d+$/).test(v)) return undefined;
  const [n, [min, max]] = [Number(v), d.range ?? [0, 0]];
  return n === 0 || (n >= min && n <= max) ? n : undefined;
}

export const PRESETS = ["normal", "fps", "latency", "image", "stream", "vr"] as const;
export type PresetId = (typeof PRESETS)[number];

/** Todos parten de lo normal en las mismas cosas, para que pasar de uno a otro no deje restos. */
const BASE: NvSetup = Object.fromEntries(["limit", "latency", "power", "vsync", "tear", "texture", "aniso", "lod", "aniso_opt", "trilinear", "vr_frames"].map((k) => [k, NORMAL[k]]));

/** `goal`: meta de FPS del directo. DLSS y G-SYNC se dejan como estén, salvo en «normal». */
export function preset(id: PresetId, goal: number): NvSetup {
  const own: Record<PresetId, NvSetup> = {
    normal: NORMAL,
    fps: { latency: "low", power: "max", vsync: "off", texture: "high_performance", aniso_opt: "on" },
    latency: { latency: "low", power: "max", vsync: "off" },
    image: { texture: "high_quality", aniso: "x16", lod: "clamp", trilinear: "off" },
    stream: { limit: goal, latency: "low" },
    vr: { power: "max" },
  };
  return { ...BASE, ...own[id] };
}

export interface OwnPreset {
  name: string;
  setup: NvSetup;
}
const MAX_OWN = 30;
const known = (k: string, v: unknown): v is NvValue => {
  const d = DEF.get(k);
  return !!d && (d.values.length ? typeof v === "string" && d.values.includes(v) : v === d.normal || (typeof v === "number" && parseValue(d, String(v)) === v));
};

/** Lee los presets guardados quitando lo que no se entienda. */
export function parseOwn(raw: string | null): OwnPreset[] {
  try {
    const list: unknown = JSON.parse(raw ?? "[]");
    if (!Array.isArray(list)) return [];
    return list.flatMap((p: Partial<OwnPreset> | null) => {
      if (typeof p?.name !== "string" || !p.name.trim() || typeof p.setup !== "object" || !p.setup) return [];
      return [{ name: p.name.trim().slice(0, 40), setup: Object.fromEntries(Object.entries(p.setup).filter(([k, v]) => known(k, v))) }];
    }).slice(0, MAX_OWN);
  } catch {
    return [];
  }
}

/** Guarda o sustituye el de ese nombre. `null` si ya no caben más. */
export function withOwn(list: OwnPreset[], name: string, setup: NvSetup): OwnPreset[] | null {
  const next = list.filter((p) => p.name.toLowerCase() !== name.toLowerCase());
  return next.length >= MAX_OWN ? null : [...next, { name, setup: Object.fromEntries(Object.entries(setup).filter(([k, v]) => known(k, v))) }];
}
