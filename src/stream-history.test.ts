import { describe, expect, it } from "vitest";
import { t } from "./i18n";
import type { StreamOutput, StreamReport } from "./ipc";
import { badStreak, measured, TIPS, tips } from "./stream-history";

const out = (over: Partial<StreamOutput> = {}): StreamOutput => ({ id: "stream", name: "", frames: 1000, lagged_pct: 0, dropped_pct: 0, cuts: 0, ...over });
const rep = (over: Partial<StreamReport> = {}): StreamReport => ({
  started: "2026-12-03T21:00:00",
  duration_s: 3600,
  end: "ok",
  outputs: [out(), out({ id: "multi", name: "YT" })],
  skipped_pct: 0,
  main: null,
  vertical: null,
  game: null,
  ...over,
});

describe("historial de directos", () => {
  it("no inventa fallos", () => {
    expect(tips(rep())).toEqual([]);
    expect(tips(rep({ outputs: [], skipped_pct: null }))).toEqual([]);
  });

  it("distingue tu red de la de una plataforma", () => {
    expect(tips(rep({ outputs: [out(), out({ dropped_pct: 4 })] }))).toEqual(["network_one"]);
    expect(tips(rep({ outputs: [out({ dropped_pct: 4 }), out({ dropped_pct: 4 })] }))).toEqual(["network_all"]);
    expect(tips(rep({ outputs: [out({ cuts: 1 }), out({ cuts: 1 })] }))).toEqual(["cuts_all"]);
    expect(tips(rep({ outputs: [out({ cuts: 1 })] }))).toEqual(["cuts_all"]);
  });

  it("señala cuelgues y frames", () => {
    const s = rep({ end: "hang", outputs: [out({ frames: 0 })], skipped_pct: null });
    expect(tips(s)).toEqual(["hang"]);
    expect(measured(s)).toBe(false);
    expect(measured(rep({ end: "lost" }))).toBe(false);
    expect(measured(rep())).toBe(true);
    expect(tips(rep({ outputs: [out({ lagged_pct: 1.7 })], skipped_pct: 1.3 }))).toEqual(["render", "encoder"]);
  });

  it("cuenta los últimos directos que acabaron mal", () => {
    const [ok, hang, live] = [rep(), rep({ end: "hang" }), rep({ end: "live" })];
    expect(badStreak([live, hang, hang, ok, hang])).toBe(2);
    expect(badStreak([ok, hang])).toBe(0);
    expect(badStreak([])).toBe(0);
  });

  it("tiene texto para todo", () => {
    const keys = TIPS.map((id) => "hist.tip_" + id).concat(
      ["gpu_errors", "obs_failures", "game_mode_x3d", "game_mode", "power_saver", "disk", "pcie", "vram", "ram", "hags"].map((id) => "pca." + id),
    );
    for (const k of keys) expect(t(k)).not.toBe(k);
  });
});
