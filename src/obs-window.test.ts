import { describe, expect, it } from "vitest";
import type { ObsStats } from "./ipc";
import { droppedCounts, ObsWindow, renderCounts, skippedCounts } from "./obs-window";

function obs(dropped: number | null, total: number | null, skipped = 0, outTotal = 0, lag = 0, renderTotal = 0): ObsStats {
  return {
    output_skipped_frames: skipped,
    output_total_frames: outTotal,
    render_skipped_frames: lag,
    render_total_frames: renderTotal,
    stream_dropped_frames: dropped,
    stream_total_frames: total,
    active_fps: 60,
    output_fps: 60,
    streaming: dropped !== null,
    recording: false,
    encoder: null,
    scene: null,
  };
}

describe("ObsWindow", () => {
  it("usa el intervalo reciente, no el total desde que empezó OBS", () => {
    const w = new ObsWindow(10);
    // Hace horas se perdió mucho: 5000 de 10000.
    w.push(obs(5000, 10000));
    w.push(obs(5000, 10060));
    expect(w.pct(droppedCounts)).toBe(0);
    w.push(obs(5006, 10120));
    expect(w.pct(droppedCounts)).toBeCloseTo(5, 5); // 6 de 120
  });
  it("sin dos lecturas o sin avance no hay dato", () => {
    const w = new ObsWindow(10);
    expect(w.pct(droppedCounts)).toBeNull();
    w.push(obs(1, 100));
    expect(w.pct(droppedCounts)).toBeNull();
    w.push(obs(1, 100));
    expect(w.pct(droppedCounts)).toBeNull();
  });
  it("ignora los reinicios de contadores y los huecos sin OBS", () => {
    const w = new ObsWindow(10);
    w.push(obs(0, 0, 0, 0, 0, 100));
    w.push(obs(0, 0, 0, 0, 3, 200)); // 3 de 100
    w.push(obs(0, 0, 0, 0, 0, 10)); // reinicio
    w.push(null); // OBS desconectado
    w.push(obs(0, 0, 0, 0, 0, 20));
    w.push(obs(0, 0, 0, 0, 1, 120)); // 1 de 100
    expect(w.pct(renderCounts)).toBeCloseTo(2, 5);
    expect(w.pct(droppedCounts)).toBeNull(); // no transmite: total 0 sin avance
  });
  it("olvida las lecturas fuera de la ventana", () => {
    const w = new ObsWindow(2);
    w.push(obs(0, 0, 0, 100));
    w.push(obs(0, 0, 50, 200)); // 50 %
    w.push(obs(0, 0, 50, 300)); // 0 %
    w.push(obs(0, 0, 50, 400)); // 0 %
    expect(w.pct(skippedCounts)).toBe(0);
  });
});
