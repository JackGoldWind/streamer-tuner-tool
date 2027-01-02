import { judge, type Profile, type Verdict } from "./goals";
import type { LiveHitch, LivePoint, LiveReport, StreamReport } from "./ipc";
import { isHidden } from "./tools";

/** `fps`: el juego baja. Los demás los ve quien mira el directo. */
export type Kind = "fps" | "obs_lag" | "obs_skipped" | "network";
export const CAUSES = ["vram", "heat", "program", "gpu", "cpu", "unknown"] as const;
export type Cause = (typeof CAUSES)[number];

/** Un rato seguido con el mismo problema. */
export interface Episode {
  kind: Kind;
  /** Segundos desde el comienzo del directo. */
  from: number;
  to: number;
  /** Lo peor: FPS en `fps`, % en los demás. */
  worst: number;
  cause: Cause;
  /** Programa que subió la gráfica en ese rato. */
  program: string | null;
  scene: string | null;
}

export interface Totals {
  fps: number | null;
  low: number | null;
  hit: number | null;
  lag: number | null;
  skipped: number | null;
  dropped: number | null;
  vram: number | null;
  gpu: number | null;
}

export interface Analysis {
  verdict: Verdict;
  totals: Totals;
  /** En orden de tiempo. */
  episodes: Episode[];
  /** Lo primero que hay que arreglar. */
  first: Episode | null;
}

const STEP_S = 10;
/** Dos ratos separados por menos de esto son el mismo. */
const JOIN_S = 30;
const LIMIT_PCT = 1;
/** Caída: un 15 % por debajo de lo normal en ese directo (o de la meta, si va por encima). */
const DROP = 0.85;
const HOT_C = 86;

const mean = (v: number[]): number | null => (v.length ? v.reduce((a, b) => a + b, 0) / v.length : null);
const known = (v: (number | null)[]) => v.filter((x): x is number => x !== null);
const avg = (p: LivePoint[], k: "gpu" | "vram" | "core" | "temp" | "lag" | "skipped" | "dropped") => mean(known(p.map((x) => x[k])));
const median = (v: number[]): number => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] ?? 0;

export const pointFps = (p: LivePoint, vr: boolean) => (vr ? p.vr_fps : p.fps);

/** Programa que en `during` usa bastante más gráfica que en el resto del directo. */
function culprit(all: LivePoint[], during: LivePoint[], game: string | null): string | null {
  const use = (pts: LivePoint[], exe: string) => pts.reduce((s, p) => s + (p.loads.find((l) => l.exe === exe)?.gpu ?? 0), 0) / Math.max(1, pts.length);
  const rest = all.filter((p) => !during.includes(p));
  const names = new Set(during.flatMap((p) => p.loads.map((l) => l.exe)).filter((e) => !isHidden(e) && e.toLowerCase() !== game?.toLowerCase()));
  return (
    [...names]
      .map((exe) => ({ exe, now: use(during, exe), usual: use(rest, exe) }))
      .filter((x) => x.now >= 8 && x.now >= x.usual * 2)
      .sort((a, b) => b.now - b.usual - (a.now - a.usual))[0]?.exe ?? null
  );
}

function why(during: LivePoint[], program: string | null): Cause {
  const at = (k: "gpu" | "vram" | "core" | "temp") => avg(during, k) ?? 0;
  if (at("vram") > 95) return "vram";
  if (at("temp") >= HOT_C) return "heat";
  if (program) return "program";
  if (at("gpu") >= 95) return "gpu";
  if (at("core") >= 95) return "cpu";
  return "unknown";
}

const mostly = (v: (string | null)[]): string | null => {
  const n = new Map<string, number>();
  for (const x of v) if (x) n.set(x, (n.get(x) ?? 0) + 1);
  return [...n].sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
};

function group(r: LiveReport, kind: Kind, value: (p: LivePoint) => number | null, bad: (v: number) => boolean): Episode[] {
  const runs: LivePoint[][] = [];
  for (const p of r.points) {
    const v = value(p);
    if (v === null || !bad(v)) continue;
    const last = runs[runs.length - 1];
    if (last && p.t - last[last.length - 1].t <= JOIN_S) last.push(p);
    else runs.push([p]);
  }
  return runs.map((run) => {
    const vals = known(run.map(value));
    const program = culprit(r.points, run, r.game);
    return {
      kind,
      from: run[0].t,
      to: Math.min(run[run.length - 1].t + STEP_S, r.duration_s),
      worst: kind === "fps" ? Math.min(...vals) : Math.max(...vals),
      cause: why(run, program),
      program,
      scene: mostly(run.map((p) => p.scene)),
    };
  });
}

export function analyse(r: LiveReport, goal: Profile): Analysis {
  const fpsOf = (p: LivePoint) => pointFps(p, goal.vr);
  const all = known(r.points.map(fpsOf));
  const totals0 = { lag: avg(r.points, "lag"), skipped: avg(r.points, "skipped") };
  const verdict = judge(r.points.map((p) => ({ fps: fpsOf(p), gpu: p.gpu, vram: p.vram, core: p.core })), goal.fps, totals0);
  const measured = verdict.state !== "no_fps" && verdict.state !== "wait";
  const usual = Math.min(goal.fps, median(all));
  const over = (v: number) => v > LIMIT_PCT;
  const episodes = [
    ...group(r, "fps", fpsOf, (v) => v < usual * DROP),
    ...group(r, "obs_lag", (p) => p.lag, over),
    ...group(r, "obs_skipped", (p) => p.skipped, over),
    ...group(r, "network", (p) => p.dropped, over),
  ].sort((a, b) => a.from - b.from);

  // Pesa el tiempo total de cada problema con su causa; lo que ve el público cuenta el doble.
  const weight = new Map<string, number>();
  const key = (e: Episode) => (e.kind === "network" ? e.kind : `${e.kind}/${e.cause}`);
  for (const e of episodes) weight.set(key(e), (weight.get(key(e)) ?? 0) + (e.to - e.from) * (e.kind === "fps" ? 1 : 2));
  const top = [...weight].sort((a, b) => b[1] - a[1])[0]?.[0];
  const first = episodes.filter((e) => key(e) === top).sort((a, b) => b.to - b.from - (a.to - a.from))[0] ?? null;
  return {
    verdict,
    totals: {
      fps: measured ? verdict.avg : null,
      low: measured ? verdict.low : null,
      hit: measured ? verdict.hit : null,
      ...totals0,
      dropped: avg(r.points, "dropped"),
      vram: avg(r.points, "vram"),
      gpu: avg(r.points, "gpu"),
    },
    episodes,
    first,
  };
}

export type TotalKey = keyof Totals;
export interface Change {
  key: TotalKey;
  now: number;
  before: number;
  /** `same` si la diferencia es demasiado pequeña para decir algo. */
  trend: "better" | "worse" | "same";
}
/** Diferencia mínima que cuenta y hacia dónde es mejor. */
const COMPARE: Partial<Record<TotalKey, { min: number; up: boolean }>> = {
  fps: { min: 3, up: true },
  low: { min: 3, up: true },
  hit: { min: 5, up: true },
  lag: { min: 0.3, up: false },
  skipped: { min: 0.3, up: false },
  dropped: { min: 0.3, up: false },
  vram: { min: 3, up: false },
};

export function compare(now: Totals, before: Totals): Change[] {
  return (Object.keys(COMPARE) as TotalKey[]).flatMap((key) => {
    const [a, b, rule] = [now[key], before[key], COMPARE[key]];
    if (a === null || b === null || !rule) return [];
    const trend = Math.abs(a - b) < rule.min ? "same" : a > b === rule.up ? "better" : "worse";
    return [{ key, now: a, before: b, trend }];
  });
}

/** El mismo directo en los registros de OBS, por la hora de comienzo. */
export function sameStream(r: Pick<LiveReport, "started" | "duration_s">, list: StreamReport[]): StreamReport | null {
  const at = new Date(r.started).getTime();
  const near = list
    .map((s) => ({ s, gap: Math.abs(new Date(s.started).getTime() - at) }))
    // La app pudo abrirse con el directo ya en marcha.
    .filter(({ s, gap }) => gap < 120_000 || (new Date(s.started).getTime() <= at && at < new Date(s.started).getTime() + s.duration_s * 1000));
  return near.sort((a, b) => a.gap - b.gap)[0]?.s ?? null;
}

export interface HitchCause {
  cause: string;
  who: string | null;
  n: number;
  worst: number;
}
/** Causas de los tirones, de más a menos tiempo perdido. La que no se pudo aclarar va al final. */
export function hitchCauses(list: LiveHitch[]): HitchCause[] {
  const all = new Map<string, HitchCause & { lost: number }>();
  for (const h of list) {
    const key = `${h.cause}|${h.who ?? ""}`;
    const c = all.get(key) ?? { cause: h.cause, who: h.who, n: 0, worst: 0, lost: 0 };
    all.set(key, { ...c, n: c.n + 1, worst: Math.max(c.worst, h.ms), lost: c.lost + h.ms });
  }
  const unclear = (c: HitchCause) => Number(c.cause === "insufficient_evidence");
  return [...all.values()].sort((a, b) => unclear(a) - unclear(b) || b.lost - a.lost).map(({ lost: _, ...c }) => c);
}

/** "1:02:30" o "2:30", como en el reproductor. */
export function clock(s: number): string {
  const v = Math.max(0, Math.round(s));
  const [hh, mm, ss] = [Math.floor(v / 3600), Math.floor(v / 60) % 60, v % 60];
  const two = (n: number) => String(n).padStart(2, "0");
  return hh ? `${hh}:${two(mm)}:${two(ss)}` : `${mm}:${two(ss)}`;
}
