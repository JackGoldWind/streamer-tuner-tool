import type { NvSetup } from "./ipc";

export type NvValue = string | number | null;
export type NvGroup = "fps" | "sync" | "dlss" | "image" | "edges" | "other";
export interface NvDef {
  key: string;
  group: NvGroup;
  /** Vacío: es un número. */
  values: string[];
  normal: string | number;
  /** Qué suele pasar con los FPS al subirlo o activarlo. */
  fps: "up" | "down" | "same" | "cap" | "depends";
  /** Solo sirve en algunos casos. */
  only?: "rtx" | "rtx40" | "gl" | "vk" | "old" | "vr" | "some";
  easy?: boolean;
}

const def = (group: NvGroup, key: string, values: string, fps: NvDef["fps"], more: Partial<NvDef> = {}): NvDef => {
  const list = values.split(" ");
  return { key, group, values: list, normal: list[0], fps, ...more };
};
/** Mismas claves y valores que `SETTINGS` en nvidia.rs; el primero es el normal salvo que se diga. */
export const NV: NvDef[] = [
  { key: "limit", group: "fps", values: [], normal: 0, fps: "cap", easy: true },
  def("fps", "latency", "app low", "depends", { easy: true }),
  def("fps", "power", "normal max adaptive", "up", { easy: true }),
  def("fps", "threads", "auto on off", "depends", { only: "gl" }),
  def("sync", "vsync", "app off on fast half", "cap", { easy: true }),
  def("sync", "tear", "off on", "same"),
  def("sync", "gsync", "allow off fixed", "same", { easy: true }),
  def("sync", "refresh", "app max", "same"),
  def("sync", "triple", "off on", "same", { only: "gl" }),
  def("dlss", "dlss_model", "game latest e j k l m", "down", { easy: true, only: "rtx" }),
  def("dlss", "dlss_mode", "game dlaa quality balanced performance ultra", "depends", { only: "rtx" }),
  def("dlss", "rr_model", "game latest", "down", { only: "rtx" }),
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
export const NV_GROUPS: NvGroup[] = ["fps", "sync", "dlss", "image", "edges", "other"];
export const LIMIT_RANGE = [20, 1000] as const;

const DEF = new Map(NV.map((d) => [d.key, d]));
const NORMAL: NvSetup = Object.fromEntries(NV.map((d) => [d.key, d.normal]));

/** Ajustes conocidos que se apartan de lo normal, en orden. */
export const unusual = (s: NvSetup): string[] => NV.filter((d) => s[d.key] != null && s[d.key] !== d.normal).map((d) => d.key);

/** Lo puesto ahora cumple todo lo que pide `want`. Lo que `now` no trae cuenta como normal (pruebas de la 0.17). */
export const meets = (want: NvSetup, now: NvSetup | null | undefined): boolean =>
  !!now && Object.keys(want).every((k) => want[k] === null || want[k] === (k in now ? now[k] : NORMAL[k]));

/** Lo que cambiaría al pasar de `now` a `want`. */
export const changes = (now: NvSetup, want: NvSetup): string[] => NV.map((d) => d.key).filter((k) => want[k] != null && want[k] !== now[k]);

/** `undefined`: el número no vale. Vacío = sin límite. */
export function parseLimit(text: string): number | undefined {
  const v = text.trim();
  if (v === "" || v === "0") return 0;
  const n = Number(v);
  return Number.isInteger(n) && n >= LIMIT_RANGE[0] && n <= LIMIT_RANGE[1] ? n : undefined;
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
  return !!d && (d.values.length ? typeof v === "string" && d.values.includes(v) : typeof v === "number" && parseLimit(String(v)) === v);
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
