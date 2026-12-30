import { describe, expect, it } from "vitest";
import type { GameSession, ObsStats, SessionSummary } from "./ipc";
import { missingObsData, obsOutputs, obsWasIdle, streamVerdict, warnObsBeforeTest, warnObsIdle } from "./session-checks";

describe("warnObsBeforeTest", () => {
  it("avisa en modos con directo si OBS no está conectado", () => {
    expect(warnObsBeforeTest("VrStream", "not_running")).toBe(true);
    expect(warnObsBeforeTest("FlatStream", "not_configured")).toBe(true);
    expect(warnObsBeforeTest("FlatStream", "auth_failed")).toBe(true);
  });
  it("no avisa si OBS está conectado o el modo no tiene directo", () => {
    expect(warnObsBeforeTest("VrStream", "connected")).toBe(false);
    expect(warnObsBeforeTest("VrOff", "not_running")).toBe(false);
    expect(warnObsBeforeTest("FlatOff", "not_configured")).toBe(false);
  });
});

function session(mode: GameSession["mode"], obsFps: number | null): GameSession {
  const summary: SessionSummary = {
    mode,
    vram_pct: null,
    encoder_pct: null,
    obs_dropped_pct: null,
    obs_skipped_pct: null,
    obs_render_lag_pct: null,
    obs_output_fps: obsFps,
    obs_encoder: null,
    vr_streamer_encode_pct: null,
    game_fps: null,
    headset: null,
    role_usage: [],
  };
  return {
    id: "x",
    game_exe: "g.exe",
    mode,
    started_at: "",
    duration_s: 150,
    incomplete: false,
    summary,
    recommendations: [],
  };
}

describe("missingObsData", () => {
  it("marca las pruebas con directo sin ninguna lectura de OBS", () => {
    expect(missingObsData(session("VrStream", null))).toBe(true);
    expect(missingObsData(session("VrStream", 60))).toBe(false);
    expect(missingObsData(session("VrOff", null))).toBe(false);
  });
});

describe("OBS emitiendo", () => {
  const base: ObsStats = {
    output_skipped_frames: 0, output_total_frames: 0, render_skipped_frames: 0, render_total_frames: 0,
    stream_dropped_frames: null, stream_total_frames: null, active_fps: 60, output_fps: 60,
    streaming: false, recording: false, encoder: null, scene: null,
  };
  it("cuenta el búfer de repetición y el del vertical, no la cámara virtual", () => {
    expect(obsOutputs(base)).toEqual([]);
    expect(obsOutputs({ ...base, replay_buffer: true })).toEqual(["replay"]);
    expect(obsOutputs({ ...base, replay_buffer: null, streaming: true })).toEqual(["stream"]);
    const v = { streaming: false, recording: false, backtrack: false, virtual_camera: true };
    expect(obsOutputs({ ...base, vertical: v })).toEqual([]);
    expect(obsOutputs({ ...base, vertical: { ...v, backtrack: true } })).toEqual(["v_replay"]);
    expect(obsOutputs({ ...base, streaming: true, multi: ["YT"], vertical: { ...v, streaming: true } })).toEqual(["stream", "multi", "v_stream"]);
  });
  it("avisa solo en modos con directo y con certeza", () => {
    expect(warnObsIdle("VrStream", [])).toBe(true);
    expect(warnObsIdle("VrStream", ["replay"])).toBe(false);
    expect(warnObsIdle("VrStream", null)).toBe(false);
    expect(warnObsIdle("VrOff", [])).toBe(false);
  });
  it("una prueba antigua sin el dato no se marca", () => {
    const gs = session("VrStream", 60);
    expect(obsWasIdle(gs)).toBe(false);
    gs.summary.obs_outputs = [];
    expect(obsWasIdle(gs)).toBe(true);
    gs.summary.obs_outputs = ["replay"];
    expect(obsWasIdle(gs)).toBe(false);
  });
});

describe("streamVerdict", () => {
  const run = (over: Partial<SessionSummary>, mode: GameSession["mode"] = "VrStream") => {
    const gs = session(mode, 60);
    Object.assign(gs.summary, { obs_outputs: ["replay"], obs_render_lag_pct: 0, obs_skipped_pct: 0 }, over);
    return streamVerdict(gs);
  };
  it("distingue fluido, sin probar la red y con fallos", () => {
    expect(run({ obs_dropped_pct: 0 })).toBe("ok");
    expect(run({})).toBe("ok_no_net");
    expect(run({ obs_render_lag_pct: 1.5 })).toBe("bad");
    expect(run({ obs_dropped_pct: 3 })).toBe("bad");
    expect(run({ detail: { obs_fps_avg: 50 } })).toBe("bad");
  });
  it("no afirma nada sin datos ni en pruebas sin directo", () => {
    expect(run({ obs_outputs: [] })).toBe("unknown");
    expect(run({ obs_outputs: null })).toBe("unknown");
    expect(run({ obs_render_lag_pct: null })).toBe("unknown");
    expect(run({}, "VrOff")).toBe(null);
  });
});
