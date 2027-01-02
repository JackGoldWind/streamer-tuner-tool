import { expect, it } from "vitest";
import type { VrTune } from "./ipc";
import es from "./i18n/es.json";
import { nearest, VR_PRESETS, vrChanges, vrPreset } from "./vr-tune";

const row = (id: string, value: number) => ({ id, value, original: value, switch: false, min: 0, max: 500, changed: false });
const s: VrTune = { running: false, settings: [row("steamvr.preferredRefreshRate", 72), row("steamvr.supersampleScale", 1)], games: [{ id: "game.7", name: "A", scale: 80, changed: false }], auto_scale: null, refresh: [72, 90], debug_tool: false };

it("elige hercios que las gafas admiten", () => {
  expect([nearest([72, 90], 80), nearest([72, 80, 90], 80), nearest([], 80)]).toEqual([72, 80, 80]);
  for (const p of VR_PRESETS) expect(s.refresh).toContain(vrPreset(p, s)["steamvr.preferredRefreshRate"]);
});

it("solo envía lo que cambia", () => {
  expect(vrChanges(s, { "steamvr.preferredRefreshRate": 72, "steamvr.supersampleScale": 1.3, "game.7": 100, "game.8": 50 })).toEqual({ "steamvr.supersampleScale": 1.3, "game.7": 100 });
});

it("cada ajuste tiene su nombre y su explicación", () => {
  const words = es as Record<string, string>;
  const ids = ["steamvr.preferredRefreshRate", "steamvr.supersampleScale", "steamvr.motionSmoothing", "steamvr.allowSupersampleFiltering", "steamvr.enableHomeApp", "steamvr.showMirrorView", "driver_vrlink.automaticBandwidth", "driver_vrlink.targetBandwidth", "driver_vrlink.10bit", "driver_vrlink.useSharpening", "driver_vrlink.sharpeningStrength"];
  for (const id of ids) expect([words["vrt." + id], words["vrt.h_" + id]].every(Boolean), id).toBe(true);
});
