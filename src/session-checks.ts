import type { GameSession, Mode, ObsState, ObsStats } from "./ipc";

const isStream = (m: Mode) => m === "FlatStream" || m === "VrStream";

/** Antes de una prueba con directo: avisar si OBS no está conectado (se puede seguir igualmente). */
export function warnObsBeforeTest(mode: Mode, obs: ObsState): boolean {
  return isStream(mode) && obs !== "connected";
}

/** Salidas de OBS que codifican ahora (mismos ids y orden que el backend). */
export function obsOutputs(o: ObsStats): string[] {
  const v = o.vertical;
  const on: [string, boolean][] = [
    ["stream", o.streaming],
    ["record", o.recording],
    ["replay", o.replay_buffer === true],
    ["multi", !!o.multi?.length],
    ["v_stream", !!v?.streaming],
    ["v_record", !!v?.recording],
    ["v_replay", !!v?.backtrack],
  ];
  return on.filter(([, active]) => active).map(([id]) => id);
}

/** Antes de una prueba con directo: OBS conectado pero sin codificar nada (la prueba no mediría su carga). */
export function warnObsIdle(mode: Mode, outputs: string[] | null): boolean {
  return isStream(mode) && outputs !== null && outputs.length === 0;
}

/** Prueba con directo en la que OBS estuvo parado todo el rato. */
export function obsWasIdle(gs: GameSession): boolean {
  return isStream(gs.mode) && Array.isArray(gs.summary.obs_outputs) && gs.summary.obs_outputs.length === 0;
}

/** Prueba con directo en la que no llegó ninguna lectura de OBS. */
export function missingObsData(gs: GameSession): boolean {
  return isStream(gs.mode) && gs.summary.obs_output_fps == null;
}

export type Verdict = "ok" | "ok_no_net" | "bad" | "unknown";

/**
 * ¿Habría ido fluido el directo? `null` si la prueba era sin directo. "ok_no_net": OBS aguantó,
 * pero sin transmitir (con el búfer o grabando) la conexión a internet no se prueba.
 */
export function streamVerdict(gs: GameSession): Verdict | null {
  if (!isStream(gs.mode)) return null;
  const s = gs.summary;
  if (!s.obs_outputs || s.obs_outputs.length === 0) return "unknown";
  if (s.obs_render_lag_pct == null || s.obs_skipped_pct == null) return "unknown";
  const slow =
    s.detail?.obs_fps_avg != null && s.obs_output_fps != null && s.detail.obs_fps_avg < s.obs_output_fps * 0.98;
  const over = [s.obs_render_lag_pct, s.obs_skipped_pct, s.obs_dropped_pct].some((v) => v != null && v > 1);
  if (slow || over) return "bad";
  return s.obs_dropped_pct == null ? "ok_no_net" : "ok";
}
