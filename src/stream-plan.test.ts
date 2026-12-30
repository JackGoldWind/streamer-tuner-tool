import { describe, expect, it } from "vitest";
import { makePlan, type Answers, type Current } from "./stream-plan";

const ask = (over: Partial<Answers> = {}): Answers => ({
  platforms: ["twitch"],
  height: "auto",
  fps: "auto",
  upload: 100,
  priority: "balanced",
  vr: true,
  vertical: false,
  ...over,
});
const cur: Current = { canvasHeight: 1080, bitrate: 8000, verticalSends: 2, verticalBitrate: 3000 };
const ids = (p: { notes: { id: string }[] }) => p.notes.map((n) => n.id);

describe("makePlan", () => {
  it("solo Twitch en VR: 936p60 a 6000", () => {
    const p = makePlan(ask(), cur);
    expect([p.height, p.fps, p.bitrate, p.preset, p.tune]).toEqual([936, 60, 6000, "p3", "hq"]);
    expect(p.vertical).toBeNull();
    expect(p.totalMbps).toBeCloseTo(6.32);
  });

  it("no pone 936p si también va a YouTube", () => {
    for (const priority of ["fluid", "balanced", "quality"] as const)
      for (const upload of [null, 12, 20, 40, 100])
        expect(makePlan(ask({ platforms: ["twitch", "youtube"], priority, upload }), cur).height).not.toBe(936);
  });

  it("calidad respeta los 8000 que ya usa en Twitch y avisa", () => {
    const p = makePlan(ask({ priority: "quality" }), cur);
    expect([p.height, p.bitrate]).toEqual([1080, 8000]);
    expect(ids(p)).toContain("twitch_over");
    expect(makePlan(ask({ priority: "quality" }), { ...cur, bitrate: 6000 }).bitrate).toBe(6000);
  });

  it("la suma de todas las salidas cabe en la subida", () => {
    for (const upload of [20, 25, 30, 40, 60]) {
      const p = makePlan(ask({ platforms: ["twitch", "youtube", "kick"], vertical: true, priority: "quality", upload }), cur);
      if (p.fits) expect(p.totalMbps).toBeLessThanOrEqual(upload * 0.75);
      else expect(ids(p)).toContain("no_room");
    }
  });

  it("con poca subida baja la calidad y lo dice", () => {
    const p = makePlan(ask({ height: 1080, upload: 7 }), cur);
    expect(p.fits).toBe(true);
    expect([p.height, p.fps]).toEqual([720, 60]);
    expect(ids(p)).toContain("lowered");
    expect(makePlan(ask({ upload: 2 }), cur).fits).toBe(false);
  });

  it("1440p solo para YouTube y nunca por encima del lienzo", () => {
    const big = { ...cur, canvasHeight: 1440 };
    expect(makePlan(ask({ height: 1440, platforms: ["youtube"] }), big).height).toBe(1440);
    expect(makePlan(ask({ height: 1440 }), big).height).toBe(1080);
    expect(makePlan(ask({ height: 1440, platforms: ["youtube"] }), cur).height).toBe(1080);
  });
});
