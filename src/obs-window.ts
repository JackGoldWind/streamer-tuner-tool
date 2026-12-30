import type { ObsStats } from "./ipc";

/** Par de contadores `[parte, total]` de una lectura de OBS; `null` si no hay dato. */
export type Counts = (o: ObsStats) => [number, number] | null;

export const droppedCounts: Counts = (o) =>
  o.stream_dropped_frames == null || o.stream_total_frames == null
    ? null
    : [o.stream_dropped_frames, o.stream_total_frames];
export const skippedCounts: Counts = (o) => [o.output_skipped_frames, o.output_total_frames];
export const renderCounts: Counts = (o) => [o.render_skipped_frames, o.render_total_frames];

/** `[delta_parte, delta_total]`; `null` si un contador baja (reinicio) o el total no avanza. */
function intervalDelta(prev: [number, number], cur: [number, number]): [number, number] | null {
  if (cur[0] < prev[0] || cur[1] < prev[1] || cur[1] === prev[1]) return null;
  return [cur[0] - prev[0], cur[1] - prev[1]];
}

/**
 * Últimas lecturas de OBS (una por muestra). Calcula los % de los últimos
 * `intervals` intervalos ponderados por frames, como las sesiones, en vez de
 * usar los totales acumulados desde que OBS empezó.
 */
export class ObsWindow {
  private readings: Array<ObsStats | null> = [];

  constructor(private readonly intervals = 10) {}

  push(o: ObsStats | null): void {
    this.readings.push(o);
    if (this.readings.length > this.intervals + 1) this.readings.shift();
  }

  pct(counts: Counts): number | null {
    let part = 0;
    let total = 0;
    for (let i = 1; i < this.readings.length; i++) {
      const a = this.readings[i - 1];
      const b = this.readings[i];
      const ca = a && counts(a);
      const cb = b && counts(b);
      const d = ca && cb ? intervalDelta(ca, cb) : null;
      if (d) {
        part += d[0];
        total += d[1];
      }
    }
    return total > 0 ? (part * 100) / total : null;
  }
}
