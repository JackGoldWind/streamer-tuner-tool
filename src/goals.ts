import type { Priority } from "./stream-plan";

/** Meta de juego: a cuántos FPS se quiere jugar mientras se emite. */
export interface Profile {
  id: string;
  /** Vacío en los que trae la app: su nombre sale de es.json. */
  name: string;
  fps: number;
  priority: Priority;
  vr: boolean;
}

export const BUILT_IN: Profile[] = [
  { id: "story", name: "", fps: 60, priority: "quality", vr: false },
  { id: "balanced", name: "", fps: 90, priority: "balanced", vr: false },
  { id: "smooth", name: "", fps: 120, priority: "fluid", vr: false },
  { id: "competitive", name: "", fps: 144, priority: "fluid", vr: false },
  { id: "vr72", name: "", fps: 72, priority: "fluid", vr: true },
  { id: "vr90", name: "", fps: 90, priority: "fluid", vr: true },
];
export const FPS_RANGE = [24, 500] as const;

export interface GoalStore {
  custom: Profile[];
  selected: string;
  /** Meta de cada juego, por su exe en minúsculas. */
  byGame: Record<string, string>;
}

const isProfile = (p: unknown): p is Profile => {
  const x = p as Profile;
  return !!x && typeof x.id === "string" && typeof x.name === "string" && validFps(x.fps) && typeof x.vr === "boolean" && ["fluid", "balanced", "quality"].includes(x.priority);
};
export const validFps = (v: number) => Number.isInteger(v) && v >= FPS_RANGE[0] && v <= FPS_RANGE[1];

/** Lee lo guardado; lo que no sirva se descarta. */
export function parseStore(raw: string | null): GoalStore {
  let v: Partial<GoalStore> = {};
  try {
    v = (JSON.parse(raw ?? "{}") as Partial<GoalStore> | null) ?? {};
  } catch {
    // Guardado roto: se empieza de cero.
  }
  const custom = Array.isArray(v.custom) ? v.custom.filter(isProfile) : [];
  const known = (id: unknown): id is string => typeof id === "string" && [...BUILT_IN, ...custom].some((p) => p.id === id);
  return {
    custom,
    selected: known(v.selected) ? v.selected : "story",
    byGame: Object.fromEntries(Object.entries(v.byGame ?? {}).filter(([, id]) => known(id))),
  };
}
export const allProfiles = (s: GoalStore) => [...BUILT_IN, ...s.custom];
/** Meta que toca: la del juego si tiene una propia; si no, la elegida. */
export const currentProfile = (s: GoalStore, game: string | null): Profile => {
  const id = (game && s.byGame[game.toLowerCase()]) || s.selected;
  return allProfiles(s).find((p) => p.id === id) ?? BUILT_IN[0];
};

/** Una lectura por segundo. `null` = dato no disponible. */
export interface Sample {
  fps: number | null;
  gpu: number | null;
  vram: number | null;
  /** El núcleo más ocupado. */
  core: number | null;
}
/** Problemas de OBS en la misma ventana de tiempo, en %. */
export interface StreamHealth {
  lag: number | null;
  skipped: number | null;
}
export interface Verdict {
  state: "no_fps" | "wait" | "ok" | "stream" | "below";
  avg: number;
  /** FPS que se superan el 95 % del tiempo. */
  low: number;
  /** % de segundos en los que se llega a la meta. */
  hit: number;
  /** Consejos, por orden de importancia. */
  tips: string[];
}

export const MIN_SAMPLES = 10;
/** Margen: 58 FPS cuentan como 60. */
const NEAR = 0.97;
const CAPS = [30, 40, 45, 50, 60, 72, 75, 80, 90, 100, 120, 144, 160, 165, 180, 240];

const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / v.length;
const avgOf = (s: Sample[], k: keyof Sample): number | null => {
  const v = s.map((x) => x[k]).filter((x): x is number => x !== null);
  return v.length ? mean(v) : null;
};

/** ¿Se cumple la meta, y si no, qué lo impide? */
export function judge(samples: Sample[], goal: number, obs: StreamHealth): Verdict {
  const fps = samples.map((s) => s.fps).filter((v): v is number => v !== null).sort((a, b) => a - b);
  if (fps.length < MIN_SAMPLES) return { state: fps.length ? "wait" : "no_fps", avg: 0, low: 0, hit: 0, tips: [] };
  const avg = mean(fps);
  const low = fps[Math.floor(fps.length * 0.05)];
  const hit = (fps.filter((v) => v >= goal * NEAR).length * 100) / fps.length;
  const [gpu, vram, core] = [avgOf(samples, "gpu") ?? 0, avgOf(samples, "vram") ?? 0, avgOf(samples, "core") ?? 0];
  const reached = hit >= 90;
  const suffers = (obs.lag ?? 0) > 1 || (obs.skipped ?? 0) > 1;
  const tips: string[] = [];
  if (!reached) {
    if (vram > 95) tips.push("vram");
    if (gpu >= 95) tips.push("gpu");
    else if (core >= 95) tips.push("cpu");
    // FPS clavados en una cifra típica y PC con margen: hay un límite puesto.
    else if (low >= avg * NEAR && CAPS.some((c) => Math.abs(avg - c) <= c * 0.02)) tips.push("cap");
    if (tips.length === 0) tips.push("unknown");
  }
  if ((obs.lag ?? 0) > 1) tips.push(reached && gpu >= 90 ? "limit" : "obs_lag");
  if ((obs.skipped ?? 0) > 1) tips.push("obs_skipped");
  if (reached && !suffers && gpu >= 90 && avg > goal * 1.15) tips.push("limit");
  return { state: !reached ? "below" : suffers ? "stream" : "ok", avg, low, hit, tips };
}

/** Un directo a 60 se ve más regular si los FPS del juego son múltiplo de los del directo. */
export const evenPacing = (goal: number, stream: number) => stream > 0 && goal % stream === 0;
