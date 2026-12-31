import { describe, expect, it } from "vitest";
import { matches, toPlan } from "./community";
import type { CommunityRow, ObsReport } from "./ipc";

const row = (o: Partial<CommunityRow> = {}): CommunityRow => ({ game: "re4.exe", gpu: "RTX 3070 Ti", vr: false, height: 936, fps: 60, vertical: false, pcs: 10, stable: 9, game_fps: 90, bitrate: 6000, family: "nvenc", preset: "p4", quality: "high", modded: 0, up: 0, down: 0, ...o });
const report = (o: Partial<ObsReport> = {}): ObsReport =>
  ({ video: { base: [1920, 1080], output: [1280, 720], fps: 60 }, available: ["obs_nvenc_h264_tex", "obs_x264"], encodes: [{ target: "main", family: "nvenc", editable: true, bitrate_kbps: 5500 }], ...o }) as unknown as ObsReport;

describe("matches", () => {
  it("pone primero la mejor calidad que va bien", () => {
    const rows = [row({ height: 1080, stable: 5 }), row({ height: 720 }), row(), row({ game: "otro.exe" }), row({ vr: true })];
    const m = matches(rows, "RE4.exe", "RTX 3070 Ti", false);
    expect([m.kind, m.rows.map((r) => r.height)]).toEqual(["same", [936, 720, 1080]]);
  });
  it("sin la misma gráfica usa un modelo hermano, nunca una de portátil", () => {
    expect(matches([row({ gpu: "RTX 3070" })], "re4.exe", "RTX 3070 Ti", false).kind).toBe("near");
    for (const gpu of ["RTX 3070 Laptop GPU", "RX 3070", "RTX 4070"]) expect(matches([row({ gpu })], "re4.exe", "RTX 3070 Ti", false).kind).toBe("none");
    expect(matches([row()], "re4.exe", "Radeon Graphics", false).kind).toBe("none");
  });
});

describe("toPlan", () => {
  it("no sube el bitrate por encima del que ya se usa", () => {
    expect(toPlan(row(), report())).toEqual({ encoder: "nvenc", height: 936, fps: 60, preset: "p4", bitrate_kbps: 5500, tune: "hq", vertical: null });
    expect(toPlan(row({ height: 1080, bitrate: 8000 }), report())?.bitrate_kbps).toBe(6000);
  });
  it("traduce el preset si aquí hay otra marca", () => {
    const amd = report({ available: ["h264_texture_amf"], encodes: [{ target: "main", family: "amf", editable: true, bitrate_kbps: 6000 }] as ObsReport["encodes"] });
    expect(toPlan(row(), amd)).toMatchObject({ encoder: "amf", preset: "balanced" });
  });
  it("no ofrece lo que este OBS no puede", () => {
    for (const r of [row({ height: 1440 }), row({ fps: 120 }), row({ height: 864 })]) expect(toPlan(r, report())).toBeNull();
    expect(toPlan(row(), report({ available: ["obs_x264"] }))).toBeNull();
  });
});
