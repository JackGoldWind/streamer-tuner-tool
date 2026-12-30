import type { ObsReport, TuneRung } from "./ipc";
import { PRESETS } from "./obs-logic";
import { HEIGHTS, minBitrate } from "./stream-plan";

/** Presets que se prueban: ligero, medio y de calidad. Los de en medio casi no se distinguen. */
const TRY = ["p2", "p4", "p6"];
/** Segundos por ajuste: cambiarlo, dejar que se asiente y medir. */
export const SECONDS_PER_RUNG = 55;

export interface Ladder {
  /** De menos a más calidad. */
  rungs: TuneRung[];
  /** El que hay ahora. */
  start: number;
}

/** Ajustes que se pueden probar sin tocar bitrate ni FPS. `null` si el directo no usa NVENC. */
export function ladder(r: ObsReport, resize: boolean): Ladder | null {
  const e = r.encodes.find((x) => x.target === "main");
  const v = r.video;
  if (!v || !e?.preset || !e.editable || e.family !== "nvenc" || !PRESETS.nvenc.includes(e.preset)) return null;
  const now: TuneRung = { height: v.output[1], preset: e.preset };
  const fps = v.fps === 30 ? 30 : 60;
  // Más resolución de la que admite el bitrate se vería peor, no mejor.
  const heights = resize ? HEIGHTS.filter((h) => h !== now.height && h <= v.base[1] && minBitrate(h, fps) <= (e.bitrate_kbps ?? 0)) : [];
  const rungs = [now.height, ...heights].flatMap((height) => TRY.map((preset) => ({ height, preset })));
  if (!TRY.includes(now.preset)) rungs.push(now);
  rungs.sort((a, b) => a.height - b.height || a.preset.localeCompare(b.preset));
  return { rungs, start: rungs.findIndex((x) => x.height === now.height && x.preset === now.preset) };
}

/** Minutos como mucho: hacia arriba o hacia abajo, nunca los dos. */
export const maxMinutes = (l: Ladder) => Math.ceil((Math.max(l.rungs.length - l.start, l.start + 1) * SECONDS_PER_RUNG) / 60);
