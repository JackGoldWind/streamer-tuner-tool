import type { Verdict } from "./goals";
import type { DvrState, ObsReport, ObsState, ObsStats, PcReport, Precheck } from "./ipc";

export type Level = "bad" | "warn" | "info" | "ok";
/** El texto sale de `pre.<id>`. */
export interface Row {
  id: string;
  level: Level;
  vars?: Record<string, string | number>;
  /** Pestaña donde se arregla. */
  go?: "obs" | "live";
}

export interface Facts {
  obs: ObsState;
  stats: ObsStats | null;
  /** `null` si OBS no respondió. */
  audio: Precheck | null;
  report: ObsReport | null;
  /** Subida en Mbps que puso el usuario; `null` si no la sabe. */
  upload: number | null;
  rtss: boolean | null;
  goal: { fps: number; state: Verdict["state"] };
  vram: number | null;
  /** Programas que conviene ajustar; `null` si aún no se sabe. */
  heavy: string[] | null;
  dvr: DvrState | null;
  pc: PcReport | null;
}

const SILENT_DB = -60;
const LOUD_DB = -1;
const LOW_DISK_GB = 20;
const VRAM_PCT = 85;
/** Parte del tiempo de cada frame que OBS puede gastar dibujando antes de ir justo. */
const RENDER_SHARE = 0.7;
/** Se usa como mucho esta parte de la subida. */
const USABLE = 0.75;
const AUDIO_KBPS = 320;

function microphone(a: Precheck): Row {
  if (a.mics.length === 0) return { id: "mic_none", level: "info" };
  const names = (m: Precheck["mics"]) => m.map((x) => x.name).join(", ");
  // Fuera de la escena actual no se oye, pero puede ser a propósito si hay otro que sí.
  const heard = a.mics.filter((m) => m.peak_db !== null);
  if (heard.length === 0) return { id: "mic_off_scene", level: "warn", vars: { mics: names(a.mics) } };
  const open = heard.filter((m) => !m.muted);
  if (open.length === 0) return { id: "mic_muted", level: "bad", vars: { mics: names(heard) } };
  const best = open.reduce((x, y) => ((y.peak_db ?? -100) > (x.peak_db ?? -100) ? y : x));
  const db = best.peak_db ?? -100;
  if (db < SILENT_DB) return { id: "mic_silent", level: "bad", vars: { mics: names(open) } };
  const vars = { mics: best.name, db: Math.round(db) };
  return db > LOUD_DB ? { id: "mic_loud", level: "warn", vars } : { id: "mic_ok", level: "ok", vars };
}

/** Subida que piden los ajustes de OBS, en Mbps, con audio. `null` si falta algún bitrate. */
export function neededMbps(r: ObsReport | null): number | null {
  const used = r?.encodes.filter((e) => e.sends > 0) ?? [];
  if (used.length === 0 || used.some((e) => e.bitrate_kbps === null)) return null;
  return used.reduce((s, e) => s + ((e.bitrate_kbps ?? 0) + AUDIO_KBPS) * e.sends, 0) / 1000;
}

function uploadRow(f: Facts): Row | null {
  const need = neededMbps(f.report);
  if (need === null) return null;
  const vars = { need: Math.ceil(need), want: Math.ceil(need / USABLE), have: f.upload ?? 0 };
  if (f.upload === null) return { id: "upload_unknown", level: "info", vars, go: "obs" };
  if (need > f.upload) return { id: "upload_over", level: "bad", vars, go: "obs" };
  return need > f.upload * USABLE ? { id: "upload_tight", level: "warn", vars, go: "obs" } : { id: "upload_ok", level: "ok", vars };
}

const ORDER: Level[] = ["bad", "warn", "info", "ok"];

/** Qué falta por arreglar antes de transmitir, primero lo más grave. */
export function precheck(f: Facts): Row[] {
  const rows: (Row | null)[] = [];
  if (f.obs !== "connected") {
    rows.push({ id: f.obs === "auth_failed" ? "obs_auth" : "obs_off", level: "bad", go: "live" });
  } else {
    const s = f.stats;
    const frame = s && s.output_fps > 0 ? 1000 / s.output_fps : null;
    const slow = s?.render_ms != null && frame !== null && s.render_ms > frame * RENDER_SHARE;
    rows.push(slow ? { id: "obs_slow", level: "warn", vars: { ms: Math.round(s?.render_ms ?? 0), max: Math.round(frame ?? 0) }, go: "obs" } : { id: "obs_ok", level: "ok", vars: { scene: s?.scene ?? "–" } });
    rows.push(f.audio ? microphone(f.audio) : { id: "audio_unknown", level: "info" });
    const d = f.audio?.disk;
    if (d) rows.push({ id: d.free_gb < LOW_DISK_GB ? "disk_low" : "disk_ok", level: d.free_gb < LOW_DISK_GB ? "warn" : "ok", vars: { disk: d.name, gb: Math.floor(d.free_gb) } });
  }
  const findings = f.report?.findings.filter((x) => x.level === "warn").length ?? 0;
  if (findings > 0) rows.push({ id: "obs_findings", level: "warn", vars: { n: findings }, go: "obs" });
  rows.push(uploadRow(f));

  if (f.vram !== null && f.vram > VRAM_PCT) rows.push({ id: "vram", level: "warn", vars: { v: Math.round(f.vram) } });
  if (f.heavy) rows.push(f.heavy.length > 0 ? { id: "programs", level: "warn", vars: { list: f.heavy.join(", ") } } : { id: "programs_ok", level: "ok" });
  if (f.dvr?.background) rows.push({ id: "dvr", level: "warn", go: "obs" });
  if (f.pc?.advice.some((a) => a.id === "power_saver")) rows.push({ id: "power", level: "warn" });

  const vars = { goal: f.goal.fps };
  if (f.rtss === false) rows.push({ id: "rtss", level: "warn" });
  else if (f.goal.state === "ok") rows.push({ id: "goal_ok", level: "ok", vars });
  else if (f.goal.state === "below") rows.push({ id: "goal_below", level: "warn", vars });
  else if (f.goal.state === "stream") rows.push({ id: "goal_stream", level: "warn", go: "obs" });
  else rows.push({ id: "goal_later", level: "info", vars });
  return rows.filter((r): r is Row => r !== null).sort((a, b) => ORDER.indexOf(a.level) - ORDER.indexOf(b.level));
}
