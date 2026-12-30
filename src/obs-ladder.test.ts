import { describe, expect, it } from "vitest";
import type { ObsReport } from "./ipc";
import { ladder, maxMinutes } from "./obs-ladder";

const report = (preset: string, bitrate: number, height = 1080, family = "nvenc") =>
  ({
    video: { base: [1920, 1080], output: [0, height], fps: 60 },
    encodes: [{ target: "main", family, preset, bitrate_kbps: bitrate, editable: true }],
  }) as unknown as ObsReport;
const names = (l: ReturnType<typeof ladder>) => l?.rungs.map((r) => `${r.height}${r.preset}`);

describe("escalera de ajustes", () => {
  it("ordena de menos a más calidad y empieza en el actual", () => {
    const l = ladder(report("p3", 8000), true)!;
    expect(names(l)).toEqual(["720p2", "720p4", "720p6", "936p2", "936p4", "936p6", "1080p2", "1080p3", "1080p4", "1080p6"]);
    expect(l.start).toBe(7);
    expect(maxMinutes(l)).toBe(8);
  });

  it("no ofrece resoluciones que el bitrate no aguanta ni cambia la actual sin permiso", () => {
    expect(names(ladder(report("p4", 4000, 720), true))).toEqual(["720p2", "720p4", "720p6"]);
    expect(names(ladder(report("p4", 8000), false))).toEqual(["1080p2", "1080p4", "1080p6"]);
  });

  it("solo con NVENC", () => {
    expect(ladder(report("veryfast", 8000, 1080, "x264"), true)).toBeNull();
    expect(ladder(report("raro", 8000), true)).toBeNull();
  });
});
