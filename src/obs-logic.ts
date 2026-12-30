import type { Encode, EncoderFamily, Snapshot, SourceCost } from "./ipc";

export const PRESETS: Record<"nvenc" | "x264", string[]> = {
  nvenc: ["p1", "p2", "p3", "p4", "p5", "p6", "p7"],
  x264: ["ultrafast", "superfast", "veryfast", "faster", "fast"],
};

/**
 * Valores aconsejados para emitir mientras se juega en VR: NVENC (deja la CPU libre) con un preset
 * ligero, porque las gafas usan el mismo codificador. El vertical se ve pequeño: aún más ligero.
 */
export function recommended(e: Encode): { encoder: "nvenc"; preset: string; bitrate: number } {
  return { encoder: "nvenc", preset: e.target === "main" ? "p3" : "p2", bitrate: e.bitrate_kbps ?? (e.target === "main" ? 6000 : 3000) };
}

/** Preset que se muestra al abrir: el actual si es válido; si no, el aconsejado. */
export function initialPreset(e: Encode, family: "nvenc" | "x264"): string {
  if (e.family === family && e.preset && PRESETS[family].includes(e.preset)) return e.preset;
  return family === "nvenc" ? recommended(e).preset : "veryfast";
}

export const editableFamily = (f: EncoderFamily): "nvenc" | "x264" => (f === "x264" ? "x264" : "nvenc");

export interface SceneCost {
  scene: string;
  avg: number;
  max: number;
  n: number;
}

/** Tiempo de render de OBS por escena, medido mientras la app está abierta. */
export class SceneCosts {
  private byScene = new Map<string, { sum: number; max: number; n: number }>();
  private last: string | null = null;

  push(s: Snapshot): void {
    const scene = s.obs?.scene ?? null;
    const ms = s.obs?.render_ms;
    // OBS da una media reciente: la primera lectura tras cambiar de escena mezcla las dos.
    const settled = scene === this.last;
    this.last = scene;
    if (!scene || ms == null || !settled) return;
    const c = this.byScene.get(scene) ?? { sum: 0, max: 0, n: 0 };
    this.byScene.set(scene, { sum: c.sum + ms, max: Math.max(c.max, ms), n: c.n + 1 });
  }

  /** Escenas con al menos `min` segundos medidos, de más a menos costosa. */
  list(min = 5): SceneCost[] {
    return [...this.byScene]
      .filter(([, c]) => c.n >= min)
      .map(([scene, c]) => ({ scene, avg: c.sum / c.n, max: c.max, n: c.n }))
      .sort((a, b) => b.avg - a.avg);
  }
}

export type CostLevel = "high" | "mid" | "low" | "unclear";

/** Valor solo si supera lo que la medida varía por sí sola. */
const clear = (v: number | null, noise: number | null, floor: number) => (v != null && v > Math.max(floor, noise ?? 0) ? v : 0);

/** Cuánto pesa una fuente. A 60 FPS OBS tiene 16,7 ms por frame para dibujarlo todo. */
export function costLevel(r: SourceCost): CostLevel {
  const ms = clear(r.ms, r.ms_noise, 0.1);
  const gpu = clear(r.gpu, r.gpu_noise, 0.5);
  if (ms >= 1 || gpu >= 3) return "high";
  if (ms >= 0.3 || gpu >= 1) return "mid";
  // La medida varió tanto que podría esconder un coste apreciable.
  return r.ms_noise >= 1 || (r.gpu_noise ?? 0) >= 3 ? "unclear" : "low";
}

/** De más a menos pesada, juntando dibujo y GPU en una misma escala. */
export function sortCosts(rows: SourceCost[]): SourceCost[] {
  const score = (r: SourceCost) => Math.max(clear(r.ms, r.ms_noise, 0.1), clear(r.gpu, r.gpu_noise, 0.5) / 3);
  return [...rows].sort((a, b) => score(b) - score(a) || a.name.localeCompare(b.name));
}
