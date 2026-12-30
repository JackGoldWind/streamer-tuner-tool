import type { GameSession, ObsSetup } from "./ipc";
import { streamVerdict } from "./session-checks";

/** ¿Son los mismos ajustes de OBS? Sin dato en alguno, no se puede decir. */
export function sameSetup(a: ObsSetup | null | undefined, b: ObsSetup | null | undefined): boolean | null {
  return a && b ? JSON.stringify(a) === JSON.stringify(b) : null;
}

const isTrial = (g: GameSession) => streamVerdict(g) !== null;

/** Última prueba con directo (la lista llega con la más reciente primero). */
export const lastTrial = (list: GameSession[]): GameSession | null => list.find(isTrial) ?? null;

/** La última prueba y la anterior del mismo juego y modo con otros ajustes. */
export function pickComparison(list: GameSession[]): { before: GameSession; after: GameSession } | null {
  const after = lastTrial(list);
  if (!after) return null;
  const before = list
    .slice(list.indexOf(after) + 1)
    .find(
      (g) =>
        g.mode === after.mode &&
        g.game_exe.toLowerCase() === after.game_exe.toLowerCase() &&
        sameSetup(g.obs_setup, after.obs_setup) === false,
    );
  return before ? { before, after } : null;
}

/** Qué tocar según lo que falló, de lo más importante a lo menos. Vacío = nada que corregir. */
export type Problem = "render" | "encoder" | "network" | "vram";
export function problems(gs: GameSession): Problem[] {
  const s = gs.summary;
  const over = (v: number | null | undefined, max: number) => v != null && v > max;
  const out: Problem[] = [];
  if (over(s.obs_render_lag_pct, 1)) out.push("render");
  if (over(s.obs_skipped_pct, 1)) out.push("encoder");
  if (over(s.obs_dropped_pct, 1)) out.push("network");
  if (over(s.vram_pct?.p95, 92)) out.push("vram");
  return out;
}

/** ¿Se acaba de encender alguno de los dos búferes? Solo cuenta si antes se sabía apagado, no al conectar con OBS. */
export const replayStarted = (before: string[] | null | undefined, now: string[] | null): boolean =>
  !!before && ["replay", "v_replay"].some((id) => !before.includes(id) && !!now?.includes(id));

export type Change = "better" | "worse" | "same";
export interface CompareRow {
  id: string;
  unit: "%" | "fps" | "ms";
  before: number;
  after: number;
  change: Change;
}

/** [id, unidad, ¿más es mejor?, diferencia mínima que cuenta, valor] */
const METRICS: [string, CompareRow["unit"], boolean, number, (g: GameSession) => number | null | undefined][] = [
  ["render_lag", "%", false, 0.5, (g) => g.summary.obs_render_lag_pct],
  ["skipped", "%", false, 0.5, (g) => g.summary.obs_skipped_pct],
  ["dropped", "%", false, 0.5, (g) => g.summary.obs_dropped_pct],
  ["obs_fps", "fps", true, 1, (g) => g.summary.detail?.obs_fps_avg],
  ["game_fps", "fps", true, 3, (g) => g.summary.game_fps?.avg],
  ["reprojection", "%", false, 3, (g) => g.summary.headset?.reprojected_pct],
  ["render_ms", "ms", false, 0.5, (g) => g.summary.detail?.obs_render_ms?.avg],
  ["encoder", "%", false, 4, (g) => g.summary.encoder_pct?.avg],
  ["gpu", "%", false, 4, (g) => g.summary.detail?.gpu_pct?.avg],
];

/** Solo las medidas que están en las dos pruebas. */
export function compareTrials(before: GameSession, after: GameSession): CompareRow[] {
  return METRICS.flatMap(([id, unit, moreIsBetter, min, get]) => {
    const [b, a] = [get(before), get(after)];
    if (b == null || a == null) return [];
    const gain = moreIsBetter ? a - b : b - a;
    return [{ id, unit, before: b, after: a, change: gain >= min ? "better" : gain <= -min ? "worse" : "same" } satisfies CompareRow];
  });
}

/** Lo que nota la gente: cortes en el directo y fluidez del juego. Lo demás es solo carga. */
const FELT = new Set(["render_lag", "skipped", "dropped", "obs_fps", "game_fps", "reprojection"]);

export type Outcome = "better" | "worse" | "same" | "mixed";
export function outcome(rows: CompareRow[]): Outcome {
  const judge = (list: CompareRow[]): Outcome => {
    const up = list.some((r) => r.change === "better");
    const down = list.some((r) => r.change === "worse");
    return up && down ? "mixed" : up ? "better" : down ? "worse" : "same";
  };
  return judge(rows.filter((r) => FELT.has(r.id)));
}
