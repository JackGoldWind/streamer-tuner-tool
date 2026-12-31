import type { CommunityRow, ObsReport, StreamPlan } from "./ipc";
import { hardwareOf, PRESETS, presetFor } from "./obs-logic";
import { HEIGHTS, minBitrate } from "./stream-plan";

/** Parte de los equipos a los que les tiene que ir bien para aconsejarlo. */
const GOOD = 0.8;

export const stableShare = (r: CommunityRow) => r.stable / r.pcs;
export const isGood = (r: CommunityRow) => stableShare(r) >= GOOD;

/** "RTX 3070 Ti" y "RTX 3070" → "RTX 3070". Las de portátil rinden distinto y no se mezclan. */
function model(gpu: string): string | null {
  const m = /\b(RTX|GTX|RX|Arc)\s?([AB]?\d{3,4})/i.exec(gpu);
  return m && `${m[1]} ${m[2]}${/laptop/i.test(gpu) ? " Laptop" : ""}`.toUpperCase();
}

export interface Match<T = CommunityRow> {
  /** `same`: la misma gráfica; `near`: un modelo hermano. */
  kind: "same" | "near" | "none";
  rows: T[];
}

const better = (a: CommunityRow, b: CommunityRow) =>
  Number(isGood(b)) - Number(isGood(a)) || (isGood(a) ? b.height * b.fps - a.height * a.fps : stableShare(b) - stableShare(a)) || b.pcs - a.pcs;

/** Filas de ese juego con esa gráfica o, si no hay, con una hermana. */
export function nearest<T extends Pick<CommunityRow, "game" | "gpu" | "vr">>(rows: T[], game: string, gpu: string, vr: boolean): Match<T> {
  const here = rows.filter((r) => r.game === game.toLowerCase() && r.vr === vr);
  const same = here.filter((r) => r.gpu === gpu);
  if (same.length) return { kind: "same", rows: same };
  const mine = model(gpu);
  const near = mine ? here.filter((r) => model(r.gpu) === mine) : [];
  return near.length ? { kind: "near", rows: near } : { kind: "none", rows: [] };
}

/** Lo que usan otros equipos con esa gráfica en ese juego, lo aconsejable primero. */
export function matches(rows: CommunityRow[], game: string, gpu: string, vr: boolean): Match {
  const m = nearest(rows, game, gpu, vr);
  return { ...m, rows: m.rows.sort(better) };
}

/** Ajustes para aplicar esa fila en este OBS. `null` si no se puede. */
export function toPlan(row: CommunityRow, r: ObsReport): StreamPlan | null {
  const main = r.encodes.find((e) => e.target === "main");
  const hw = hardwareOf(r.available, main?.family);
  const encoder = hw.find((f) => f === row.family) ?? hw[0];
  const fps = row.fps;
  if (!main?.editable || !r.video || !encoder || row.height > r.video.base[1] || !HEIGHTS.includes(row.height) || (fps !== 30 && fps !== 60)) return null;
  const known = encoder === row.family && row.preset !== null && PRESETS[encoder].includes(row.preset);
  const least = minBitrate(row.height, fps);
  // El bitrate depende de la conexión de cada uno: no se sube más de lo que ya usa, salvo que no llegue al mínimo.
  const bitrate = Math.max(least, Math.min(row.bitrate ?? least, main.bitrate_kbps ?? least));
  return { encoder, height: row.height, fps, preset: known ? (row.preset as string) : presetFor(encoder, "p3"), bitrate_kbps: bitrate, tune: "hq", vertical: null };
}
