import { describe, expect, it } from "vitest";
import type { EncoderGroup, ObsStats } from "./ipc";
import { liveGroups, sameLoad, uploadKbps } from "./obs-groups";

const out = (id: string, name = "") => ({ id, name, enabled: true });
const groups: EncoderGroup[] = [
  { target: "main", encoder: "nvenc", preset: "p4", bitrate_kbps: 8000, outputs: [out("stream"), out("replay"), out("multi", "YT"), out("multi", "KICK")] },
  { target: "vertical", encoder: "nvenc", preset: "p2", bitrate_kbps: 3000, outputs: [out("v_stream", "TikTok"), out("v_replay")] },
];
const stats = (over: Partial<ObsStats>) => ({ streaming: false, recording: false, replay_buffer: null, ...over }) as ObsStats;
const on = (s: ObsStats | null) => liveGroups(groups, s).map((g) => g.on.map((o) => o.name || o.id));

describe("codificadores compartidos", () => {
  it("separa los dos búferes", () => {
    const v = { streaming: false, recording: false, backtrack: true, virtual_camera: false };
    expect(on(stats({ replay_buffer: true }))).toEqual([["replay"], []]);
    expect(on(stats({ vertical: v }))).toEqual([[], ["v_replay"]]);
    expect(on(stats({ replay_buffer: true, vertical: v }))).toEqual([["replay"], ["v_replay"]]);
    expect(on(null)).toEqual([[], []]);
  });

  it("junta las plataformas que comparten vídeo, y cada una gasta su subida", () => {
    const s = stats({ streaming: true, replay_buffer: true, multi: ["YT"], vertical_streams: ["TikTok"] });
    expect(on(s)).toEqual([["stream", "replay", "YT"], ["TikTok"]]);
    expect(uploadKbps(liveGroups(groups, s))).toBe(19000);
  });

  it("sabe si dos pruebas cargaban lo mismo", () => {
    expect(sameLoad(["replay"], ["stream", "multi"])).toBe(true);
    expect(sameLoad(["replay"], ["replay", "v_replay"])).toBe(false);
    expect(sameLoad(["replay", "vertical"], ["replay", "v_replay"])).toBe(true);
    expect(sameLoad(null, ["replay"])).toBe(true);
  });
});
