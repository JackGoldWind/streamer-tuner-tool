import type { CostLevel } from "./obs-logic";
import type { ObsProfile, TimedSource } from "./ipc";

export interface ProfileFilter {
  name: string;
  gpuMs: number;
  cpuMs: number;
}

export interface ProfileRow extends ProfileFilter {
  uid: string;
  label: string;
  /** Veces que OBS la dibuja en cada frame. */
  times: number;
  filters: ProfileFilter[];
  /** Parte del tiempo de un frame que ocupa, por lo que más tarde: GPU o CPU. */
  share: number;
}

const ms = (ns: number) => ns / 1e6;
const cost = (s: TimedSource): ProfileFilter => ({ name: s.name, gpuMs: ms(s.gpu), cpuMs: ms(s.cpu + s.tick) });
const heavy = (f: ProfileFilter) => Math.max(f.gpuMs, f.cpuMs);

/** Fuentes en pantalla con sus filtros sumados, o escenas (que ya incluyen lo que llevan dentro), de más a menos pesada. */
export function profileRows(p: ObsProfile, kind: "input" | "scene"): ProfileRow[] {
  return p.sources
    .filter((s) => s.kind === kind && s.showing && s.label !== "audio")
    .map((s) => {
      const filters = p.sources
        .filter((f) => f.kind === "filter" && f.parent === s.uid)
        .map(cost)
        .sort((a, b) => heavy(b) - heavy(a));
      const own = cost(s);
      const total = { gpuMs: own.gpuMs, cpuMs: own.cpuMs };
      for (const f of filters) {
        total.gpuMs += f.gpuMs;
        total.cpuMs += f.cpuMs;
      }
      const row = { name: s.name, uid: s.uid, label: s.label, times: Math.round(s.times), filters, ...total };
      return { ...row, share: (Math.max(row.gpuMs, row.cpuMs) * 1e6) / p.frame_ns };
    })
    .sort((a, b) => b.share - a.share || a.name.localeCompare(b.name));
}

/** A 60 FPS, «mucho» son 1,7 ms de los 16,7 que hay para dibujarlo todo. */
export function shareLevel(share: number): CostLevel {
  return share >= 0.1 ? "high" : share >= 0.03 ? "mid" : "low";
}

/** Suma de lo que se ve: GPU y CPU van por separado, y ninguna debería acercarse al tiempo de un frame. */
export function profileTotal(rows: ProfileRow[]): { gpuMs: number; cpuMs: number } {
  return rows.reduce((t, r) => ({ gpuMs: t.gpuMs + r.gpuMs, cpuMs: t.cpuMs + r.cpuMs }), { gpuMs: 0, cpuMs: 0 });
}
