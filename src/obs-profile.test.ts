import { describe, expect, it } from "vitest";
import type { TimedSource } from "./ipc";
import { profileRows, profileTotal, shareLevel } from "./obs-profile";

const src = (uid: string, o: Partial<TimedSource> = {}): TimedSource => ({
  uid, name: uid, kind: "input", label: "other", parent: null, active: true, showing: true, tick: 0, cpu: 0, gpu: 0, times: 1, ...o,
});
const profile = (...sources: TimedSource[]) => ({ frame_ns: 16_666_666, sources });

describe("profileRows", () => {
  it("suma los filtros a su fuente y ordena por lo que más tarda", () => {
    const rows = profileRows(
      profile(
        src("camara", { gpu: 200_000, cpu: 100_000, tick: 50_000 }),
        src("croma", { kind: "filter", parent: "camara", gpu: 1_800_000 }),
        src("web", { cpu: 600_000 }),
        src("escena", { kind: "scene", gpu: 9_000_000 }),
      ),
      "input",
    );
    expect(rows.map((r) => r.name)).toEqual(["camara", "web"]);
    expect(rows[0].gpuMs).toBeCloseTo(2);
    expect(rows[0].cpuMs).toBeCloseTo(0.15);
    expect(rows[0].filters.map((f) => f.name)).toEqual(["croma"]);
    expect(rows.map((r) => shareLevel(r.share))).toEqual(["high", "mid"]);
    expect(profileTotal(rows).cpuMs).toBeCloseTo(0.75);
  });
  it("no cuenta lo que no está en pantalla", () => {
    expect(profileRows(profile(src("oculta", { showing: false, gpu: 1e6 }), src("micro", { label: "audio" })), "input")).toEqual([]);
  });
});
