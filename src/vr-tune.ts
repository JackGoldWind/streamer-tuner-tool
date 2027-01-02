import type { VrTune } from "./ipc";

export const VR_PRESETS = ["fluid", "balanced", "sharp"] as const;
export type VrPreset = (typeof VR_PRESETS)[number];
const HZ: Record<VrPreset, number> = { fluid: 72, balanced: 80, sharp: 90 };
const SCALE: Record<VrPreset, number> = { fluid: 0.8, balanced: 1, sharp: 1.3 };

/** Los hercios de las gafas más cercanos a los que se buscan. */
export const nearest = (list: number[], hz: number) => (list.length ? list.reduce((a, b) => (Math.abs(b - hz) < Math.abs(a - hz) ? b : a)) : hz);

export const vrPreset = (id: VrPreset, s: VrTune): Record<string, number> => ({
  "steamvr.preferredRefreshRate": nearest(s.refresh, HZ[id]),
  "steamvr.supersampleManualOverride": 1,
  "steamvr.supersampleScale": SCALE[id],
  "steamvr.motionSmoothing": id === "sharp" ? 0 : 1,
  "driver_vrlink.automaticBandwidth": 1,
});

/** Lo que se cambió de verdad respecto a como está ahora. */
export function vrChanges(s: VrTune, draft: Record<string, number>): Record<string, number> {
  const now = new Map([...s.settings.map((x) => [x.id, x.value] as const), ...s.games.map((g) => [g.id, g.scale] as const)]);
  return Object.fromEntries(Object.entries(draft).filter(([id, v]) => now.has(id) && Math.abs((now.get(id) ?? 0) - v) > 1e-6));
}
