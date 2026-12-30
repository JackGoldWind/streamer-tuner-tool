import type { ObsStats, Snapshot } from "./ipc";
import { droppedCounts, ObsWindow, renderCounts, skippedCounts } from "./obs-window";

export const ALERTS = ["obs_lost", "network", "obs_lag", "obs_skipped", "heat", "vram", "fps"] as const;
export type AlertId = (typeof ALERTS)[number];
/** El texto sale de `lw.<id>`, con `{v}`. */
export interface Alert {
  id: AlertId;
  v: number;
}
export interface Goal {
  fps: number;
  vr: boolean;
}

export const isLive = (o: ObsStats | null): boolean => !!o && (o.streaming || (o.multi?.length ?? 0) > 0 || (o.vertical_streams?.length ?? 0) > 0 || !!o.vertical?.streaming);

const WINDOW_S = 30;
/** Al empezar siempre hay algún frame perdido: no se avisa. */
const WARMUP_S = 20;
/** Tiempo sin mandar otra notificación del mismo problema. */
const QUIET_S = 600;
/** Segundos bien antes de darlo por resuelto. */
const CLEAR_S = 20;
const LOST_S = 15;
const LIMIT_PCT = 2;
/** Segundos seguidos mal antes de avisar. */
const HOLD: Record<AlertId, number> = { obs_lost: LOST_S, network: 10, obs_lag: 10, obs_skipped: 10, heat: 30, vram: 30, fps: 60 };

/** Vigila el directo con una muestra por segundo y avisa solo de lo que dura. */
export class LiveWatch {
  private window = new ObsWindow(WINDOW_S);
  private fps: (number | null)[] = [];
  private liveFor = 0;
  private lostFor = 0;
  private bad = new Map<AlertId, number>();
  private good = new Map<AlertId, number>();
  private told = new Map<AlertId, number>();
  private clock = 0;
  /** Problemas de ahora mismo, del más grave al menos. */
  active: Alert[] = [];

  /** Devuelve los avisos nuevos. */
  push(s: Snapshot, goal: Goal): Alert[] {
    this.clock++;
    const live = isLive(s.obs);
    if (!live) {
      // Sin respuesta de OBS a mitad de un directo: puede haberse colgado.
      if (s.obs === null && this.liveFor > 0) {
        this.lostFor++;
        return this.update("obs_lost", true, 0) ? this.announce(["obs_lost"]) : [];
      }
      this.reset();
      return [];
    }
    if (this.lostFor > 0) {
      this.lostFor = 0;
      this.window = new ObsWindow(WINDOW_S);
      this.active = this.active.filter((a) => a.id !== "obs_lost");
      this.bad.delete("obs_lost");
    }
    this.liveFor++;
    this.window.push(s.obs);
    this.fps.push(goal.vr ? (s.headset?.fps ?? null) : s.game_fps);
    this.fps = this.fps.slice(-WINDOW_S);
    if (this.liveFor <= WARMUP_S) return [];

    const known = this.fps.filter((v): v is number => v !== null);
    const fps = known.length === WINDOW_S ? known.reduce((a, b) => a + b, 0) / WINDOW_S : null;
    const g = s.gpu;
    const checks: [AlertId, number | null, (v: number) => boolean][] = [
      ["network", this.window.pct(droppedCounts), (v) => v > LIMIT_PCT],
      ["obs_lag", this.window.pct(renderCounts), (v) => v > LIMIT_PCT],
      ["obs_skipped", this.window.pct(skippedCounts), (v) => v > LIMIT_PCT],
      ["heat", g?.temp_c ?? null, (v) => v >= 86],
      ["vram", g && g.vram_total_mb > 0 ? (g.vram_used_mb * 100) / g.vram_total_mb : null, (v) => v > 97],
      ["fps", fps, (v) => v < goal.fps * 0.8],
    ];
    return this.announce(checks.filter(([id, v, isBad]) => this.update(id, v !== null && isBad(v), v ?? 0)).map(([id]) => id));
  }

  /** Cuenta los segundos mal o bien. `true` si el problema acaba de aparecer. */
  private update(id: AlertId, bad: boolean, v: number): boolean {
    const on = this.active.find((a) => a.id === id);
    if (!bad) {
      this.bad.set(id, 0);
      const good = (this.good.get(id) ?? 0) + 1;
      this.good.set(id, good);
      if (on && good >= CLEAR_S) this.active = this.active.filter((a) => a !== on);
      return false;
    }
    this.good.set(id, 0);
    const n = (this.bad.get(id) ?? 0) + 1;
    this.bad.set(id, n);
    if (on) {
      on.v = v;
      return false;
    }
    if (n < HOLD[id]) return false;
    this.active = [...this.active, { id, v }].sort((a, b) => ALERTS.indexOf(a.id) - ALERTS.indexOf(b.id));
    return true;
  }

  private announce(ids: AlertId[]): Alert[] {
    return ids.flatMap((id) => {
      const last = this.told.get(id);
      const found = this.active.find((a) => a.id === id);
      if (!found || (last !== undefined && this.clock - last < QUIET_S)) return [];
      this.told.set(id, this.clock);
      return [{ ...found }];
    });
  }

  private reset(): void {
    if (this.liveFor === 0) return;
    this.window = new ObsWindow(WINDOW_S);
    this.fps = [];
    this.liveFor = 0;
    this.lostFor = 0;
    this.bad.clear();
    this.good.clear();
    this.told.clear();
    this.active = [];
  }
}

export const MODES = ["app", "toast", "off"] as const;
export type AlertMode = (typeof MODES)[number];
export const parseMode = (v: string | null): AlertMode => MODES.find((m) => m === v) ?? "app";
