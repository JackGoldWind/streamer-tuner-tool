import type { FileField, FileSetup, FileState, GameSetup } from "./ipc";

export type Cost = "high" | "mid" | "low" | "none" | "cap" | "up";
/** Lo que suele costar en FPS subir cada ajuste, y en qué orden se enseñan. */
export const FILE_COST: Record<string, Cost> = {
  limit: "cap",
  textures: "low",
  shadows: "high",
  shadows_local: "mid",
  shadows_res: "mid",
  shadows_range: "mid",
  shadows_far: "low",
  shadows_mesh: "low",
  gi: "high",
  reflections: "high",
  ao: "mid",
  fog: "high",
  clouds: "mid",
  effects: "mid",
  post: "mid",
  view: "mid",
  foliage: "mid",
  crowd: "mid",
  shading: "low",
  landscape: "low",
  decals: "low",
  skin: "low",
  mirrors: "low",
  aniso: "low",
  aa: "mid",
  scale: "high",
  dynres: "up",
  rt: "high",
  rt_reflections: "high",
  rt_sun: "mid",
  rt_local: "high",
  rt_light: "high",
  pt: "high",
  blur: "none",
  bloom: "low",
  dof: "low",
  vsync: "cap",
};
const ORDER = Object.keys(FILE_COST);
/** Opción que la app no sabe explicar: se enseña con el nombre que le da el juego. */
const RAW = "raw:";
export const rawName = (key: string) => (key.startsWith(RAW) ? key.slice(RAW.length) : null);
const place = (key: string) => (ORDER.includes(key) ? ORDER.indexOf(key) : ORDER.length);
export const sorted = (fields: FileField[]) => [...fields].sort((a, b) => place(a.key) - place(b.key));

export const valuesOf = (s: Pick<FileState, "fields">): FileSetup => Object.fromEntries(s.fields.map((f) => [f.key, f.value]));
export const fileChanges = (now: FileSetup, want: FileSetup) => Object.keys(now).sort((a, b) => place(a) - place(b)).filter((k) => want[k] !== undefined && want[k] !== now[k]);

const RANKS = ["off", "low", "medium", "high", "ultra"];
/** Escalón de una opción: 1 bajo … 4 ultra; más de 4, exagerado. `null` si no es un nivel. */
function rank(v: string): number | null {
  if (/^[0-4]$/.test(v)) return Number(v) + 1;
  const i = RANKS.indexOf(v.toLowerCase());
  return i >= 0 ? i : /^(psycho|insane)$/i.test(v) ? 5 : null;
}

/** Opción más cercana a ese nivel (1–4) sin pasarse ni apagar nada, si se puede. */
export function atLevel(f: FileField, level: number): string | null {
  if (f.key === "aniso") return ["4", "8", "16", "16"].slice(0, level).reverse().find((v) => f.options.includes(v)) ?? null;
  const known = f.options.map((v) => ({ v, n: rank(v) ?? 0 })).filter((o) => o.n > 0).sort((a, b) => a.n - b.n);
  return (known.filter((o) => o.n <= level).pop() ?? known[0])?.v ?? null;
}

/** Nivel de texturas que cabe bien en la memoria de la gráfica. */
export const textureLevel = (vram: number | null) => (vram === null ? 2 : vram < 5 ? 1 : vram < 7 ? 2 : vram < 11 ? 3 : 4);

export const FILE_PRESETS = ["low", "medium", "high", "ultra", "stream"] as const;
export type FilePreset = (typeof FILE_PRESETS)[number];
const RAYS = ["rt", "pt"];
/** Lo que se queda como lo tenga cada uno: gustos, y lo que cambia la nitidez. */
const TASTE = ["blur", "bloom", "dof", "scale", "dynres", "vsync", "limit"];

function levels(s: FileState, level: (f: FileField) => number): FileSetup {
  const out: FileSetup = {};
  for (const f of s.fields) {
    if (TASTE.includes(f.key) || f.key.startsWith("rt") || f.key === "pt") continue;
    const v = atLevel(f, level(f));
    if (v !== null) out[f.key] = v;
  }
  return out;
}

/** `goal`: meta de FPS del directo. El trazado de rayos solo se apaga, nunca se enciende solo. */
export function filePreset(id: FilePreset, s: FileState, goal: number): FileSetup {
  const n = FILE_PRESETS.indexOf(id) + 1;
  const fit = textureLevel(s.vram_gb);
  const base = levels(s, (f) => {
    if (id === "stream") return f.key === "textures" ? Math.min(fit, 3) : FILE_COST[f.key] === "low" ? 3 : 2;
    return f.key === "textures" && id !== "ultra" ? Math.min(fit, n + 1) : n;
  });
  const has = (k: string) => s.fields.some((f) => f.key === k);
  if (n <= 2 || id === "stream") for (const k of RAYS) if (has(k)) base[k] = "off";
  if (id === "stream" && has("limit")) base.limit = String(goal);
  return base;
}

/** El nivel general que dijo otro usuario, llevado a los ajustes de este archivo. */
export const fromQuality = (s: FileState, q: NonNullable<GameSetup["quality"]>): FileSetup => levels(s, () => ["low", "medium", "high", "ultra"].indexOf(q) + 1);

const NUMBER = /^-?\d*\.?\d+$/;
/** Un número por otro igual de entero, o una palabra por otra. Lo mismo que comprueba la app al guardar. */
function sameKind(f: FileField, text: string): string | undefined {
  if (!NUMBER.test(f.value)) return /^[A-Za-z0-9_ .-]{1,32}$/.test(text) && !NUMBER.test(text) ? text : undefined;
  let v = text.replace(",", ".");
  // Si llevaba decimales, el juego los espera.
  if (f.value.includes(".") && /^-?\d+$/.test(v)) v += ".0";
  const good = NUMBER.test(v) && v.length <= 24 && f.value.includes(".") === v.includes(".");
  return good && (f.min === f.max || (Number(v) >= f.min && Number(v) <= f.max)) ? v : undefined;
}

/** `undefined`: no vale. En el límite, vacío es sin límite. */
export function parseNumber(f: FileField, text: string): string | undefined {
  const v = text.trim();
  if (f.zero && (v === "" || v === "0")) return "0";
  // Lo que ya tenía el archivo se respeta aunque se salga de lo que se ofrece.
  if (v === f.value) return v;
  if (rawName(f.key) !== null) return sameKind(f, v);
  const n = Number(v);
  return Number.isInteger(n) && n >= f.min && n <= f.max ? String(n) : undefined;
}

export interface FileOwn {
  name: string;
  setup: FileSetup;
}
type Shelf = Record<string, FileOwn[]>;
export const MAX_FILE_OWN = 20;

export function parseShelf(raw: string | null): Shelf {
  try {
    const all: unknown = JSON.parse(raw ?? "{}");
    if (typeof all !== "object" || !all || Array.isArray(all)) return {};
    const good = (p: Partial<FileOwn> | null): p is FileOwn => typeof p?.name === "string" && !!p.setup && typeof p.setup === "object" && Object.values(p.setup).every((v) => typeof v === "string");
    return Object.fromEntries(Object.entries(all).map(([id, l]) => [id, Array.isArray(l) ? l.filter(good) : []]));
  } catch {
    return {};
  }
}

/** Solo lo que este archivo sigue aceptando. */
export const usable = (s: FileState, setup: FileSetup): FileSetup =>
  Object.fromEntries(s.fields.flatMap((f) => {
    const v = setup[f.key];
    return v !== undefined && (f.options.length ? f.options.includes(v) : parseNumber(f, v) !== undefined) ? [[f.key, v]] : [];
  }));
