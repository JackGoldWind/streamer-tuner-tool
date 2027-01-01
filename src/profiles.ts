import type { CommunityRow, GameProfile, GameSession, GameSetup, Mode, ObsReport, PlayRow, StreamPlan } from "./ipc";
import { meets } from "./nvidia";

export const QUALITIES = ["low", "medium", "high", "ultra"] as const;
export const UPSCALES = ["native", "quality", "balanced", "performance", "ultra"] as const;
export const MODS = ["none", "textures", "graphics", "performance", "other"] as const;

export const modeOf = (p: Pick<GameProfile, "stream" | "vr">): Mode => (p.vr ? (p.stream ? "VrStream" : "VrOff") : p.stream ? "FlatStream" : "FlatOff");

/** Identifica una fila igual que el receptor (`combo` en servidor/receptor.js). */
export const playCombo = (r: PlayRow) => [r.game, r.gpu, Number(r.vr), r.width, r.height, r.quality, r.upscale, Number(r.framegen), r.mods].join("|");
export const streamCombo = (r: CommunityRow) => [r.game, r.gpu, Number(r.vr), r.height, r.fps, Number(r.vertical)].join("|");

/** Sin esto no se sabe con qué comparar los FPS, y la prueba no se comparte. */
export const described = (s: GameSetup) => s.quality !== null && s.upscale !== null && s.mods !== null;

export interface Result {
  fps: number;
  /** FPS que se superan el 95 % del tiempo. */
  low: number | null;
  screen: [number, number] | null;
  when: string;
  /** Solo al transmitir: ¿OBS dibujó y codificó a tiempo? `null` si no se midió. */
  streamOk: boolean | null;
}

/** Última prueba completa de ese perfil con los ajustes que tiene ahora. `sessions`: la más reciente primero. */
export function lastResult(p: GameProfile, sessions: GameSession[]): Result | null {
  for (const s of sessions) {
    const same = s.played?.profile === p.id && JSON.stringify(key(s.played.setup)) === JSON.stringify(key(p.setup)) && (!p.nvidia || meets(p.nvidia, s.played.nvidia));
    if (!same || s.incomplete || s.duration_s < 120) continue;
    const fps = p.vr ? s.summary.headset?.fps : s.summary.game_fps?.avg;
    if (!fps) continue;
    const frame = s.summary.detail?.game_frametime_ms?.p95;
    const [lag, skipped] = [s.summary.obs_render_lag_pct, s.summary.obs_skipped_pct];
    return {
      fps,
      low: !p.vr && frame ? 1000 / frame : null,
      screen: s.played?.screen ?? null,
      when: s.started_at,
      streamOk: p.stream && lag != null && skipped != null ? lag <= 1 && skipped <= 1 : null,
    };
  }
  return null;
}
const key = (s: GameSetup) => [s.quality, s.upscale, s.framegen, s.mods];

export type Sort = "fps" | "quality" | "votes";
export type ModFilter = "any" | "without" | "with";

/** Parte de opiniones buenas; con pocas pesa poco. */
/** Una prueba de solo jugar entera y con dos minutos o más, aún sin publicar. Lo demás lo mira la app por dentro. */
export const canShare = (s: GameSession) => s.mode.endsWith("Off") && !s.incomplete && s.duration_s >= 120 && !s.played?.public;
export const lastToShare = (all: GameSession[], skip: string[]) => {
  const last = [...all].sort((a, b) => b.started_at.localeCompare(a.started_at)).find((s) => s.mode.endsWith("Off") && !s.incomplete);
  return last && canShare(last) && !skip.includes(last.id) ? last : null;
};

const liked = (r: PlayRow) => (r.up + 1) / (r.up + r.down + 2);
/** Más detalle primero; a igualdad, menos escalado. */
const detail = (r: PlayRow) => QUALITIES.indexOf(r.quality) * 10 - UPSCALES.indexOf(r.upscale) + (r.width * r.height) / 1e8;

export function pickPlays(rows: PlayRow[], minFps: number, mods: ModFilter, sort: Sort): PlayRow[] {
  const by: Record<Sort, (r: PlayRow) => number> = { fps: (r) => r.game_fps, quality: detail, votes: liked };
  return rows
    .filter((r) => r.game_fps >= minFps && (mods === "any" || (r.mods === "none") === (mods === "without")))
    .sort((a, b) => by[sort](b) - by[sort](a) || b.game_fps - a.game_fps || b.pcs - a.pcs);
}

/** Los ajustes que OBS tiene ahora, para guardarlos en un perfil. `null` si la app no sabría volver a ponerlos. */
export function planNow(r: ObsReport): StreamPlan | null {
  const main = r.encodes.find((e) => e.target === "main");
  const fps = r.video?.fps;
  if (!main?.editable || !r.video || (fps !== 30 && fps !== 60) || !main.preset || !main.bitrate_kbps) return null;
  if (main.family !== "nvenc" && main.family !== "amf" && main.family !== "qsv") return null;
  return { encoder: main.family, height: r.video.output[1], fps, preset: main.preset, bitrate_kbps: main.bitrate_kbps, tune: /ll/.test(main.tune ?? "") ? "ll" : "hq", vertical: null };
}
