import type { Encode, EncoderFamily, Snapshot, SourceCost } from "./ipc";

/** Codificadores de la tarjeta gráfica: NVIDIA, AMD e Intel. */
export type Hardware = "nvenc" | "amf" | "qsv";
export type Editable = Hardware | "x264";

/** Del más ligero al más pesado. */
export const PRESETS: Record<Editable, string[]> = {
  nvenc: ["p1", "p2", "p3", "p4", "p5", "p6", "p7"],
  amf: ["speed", "balanced", "quality"],
  qsv: ["TU7", "TU6", "TU5", "TU4", "TU3", "TU2", "TU1"],
  x264: ["ultrafast", "superfast", "veryfast", "faster", "fast"],
};

/** Preset equivalente en otra marca: los consejos se calculan con los p1–p7 de NVIDIA. */
export function presetFor(hw: Hardware, nvenc: string): string {
  const i = PRESETS.nvenc.indexOf(nvenc);
  if (hw === "nvenc" || i < 0) return nvenc;
  return hw === "qsv" ? PRESETS.qsv[i] : PRESETS.amf[i < 2 ? 0 : i < 4 ? 1 : 2];
}

const isHardware = (f: EncoderFamily): f is Hardware => f === "nvenc" || f === "amf" || f === "qsv";
/** Codificadores H.264 de gráfica con los que la app sabe escribir los ajustes. */
const H264: [Hardware, RegExp][] = [
  ["nvenc", /nvenc.*h264|h264.*nvenc|^jim_nvenc$/],
  ["amf", /^h264_texture_amf$/],
  ["qsv", /^obs_qsv11(_v2)?$/],
];

/** Codificadores de gráfica que ofrece este OBS. Sin la lista (nunca se abrió), el que ya se usa o el de NVIDIA. */
export function hardwareOf(available: string[], current: EncoderFamily | undefined): Hardware[] {
  if (available.length === 0) return [current && isHardware(current) ? current : "nvenc"];
  return H264.filter(([, re]) => available.some((e) => re.test(e))).map(([hw]) => hw);
}

/** ¿La gráfica codifica en AV1? Los que lo hacen con la CPU no sirven para jugar a la vez. */
export const hasAv1 = (available: string[]): boolean => available.some((e) => /^(obs_nvenc_av1_tex|av1_texture_amf|obs_qsv11_av1)$/.test(e));

/**
 * Valores aconsejados para emitir mientras se juega en VR: la gráfica (deja la CPU libre) con un preset
 * ligero, porque las gafas usan el mismo codificador. El vertical se ve pequeño: aún más ligero.
 */
export function recommended(e: Encode, hw: Hardware = "nvenc"): { encoder: Hardware; preset: string; bitrate: number } {
  return { encoder: hw, preset: presetFor(hw, e.target === "main" ? "p3" : "p2"), bitrate: e.bitrate_kbps ?? (e.target === "main" ? 6000 : 3000) };
}

/** Preset que se muestra al abrir: el actual si es válido; si no, el aconsejado. */
export function initialPreset(e: Encode, family: Editable): string {
  if (e.family === family && e.preset && PRESETS[family].includes(e.preset)) return e.preset;
  return family === "x264" ? "veryfast" : recommended(e, family).preset;
}

/** Opciones del desplegable: lo que ofrece OBS, lo que ya se usa y la CPU. */
export function editableFamilies(e: Encode, available: string[]): Editable[] {
  const hw = hardwareOf(available, e.family);
  const own = isHardware(e.family) && !hw.includes(e.family) ? [e.family] : [];
  return [...own, ...hw, "x264"];
}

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
