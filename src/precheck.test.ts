import { describe, expect, it } from "vitest";
import es from "./i18n/es.json";
import type { Encode, ObsReport, ObsStats, Precheck, Snapshot } from "./ipc";
import { ALERTS, LiveWatch, MODES, parseMode } from "./live-watch";
import { neededMbps, precheck, type Facts } from "./precheck";

const obs = (over: Partial<ObsStats> = {}): ObsStats =>
  ({ output_skipped_frames: 0, output_total_frames: 0, render_skipped_frames: 0, render_total_frames: 0, stream_dropped_frames: null, stream_total_frames: null, active_fps: 60, output_fps: 60, render_ms: 3, streaming: false, recording: false, encoder: null, scene: "Juego", ...over }) as ObsStats;
const enc = (bitrate_kbps: number | null, sends: number) => ({ bitrate_kbps, sends }) as Encode;
const report = (encodes: Encode[], warns = 0) => ({ encodes, findings: Array.from({ length: warns }, () => ({ id: "x", level: "warn", value: "" })) }) as unknown as ObsReport;
const audio = (...mics: Precheck["mics"]): Precheck => ({ mics, disk: { name: "D:", free_gb: 200 } });
const mic = (muted: boolean, peak_db: number | null, name = "Micro") => ({ name, muted, peak_db });
const good: Facts = { obs: "connected", stats: obs(), audio: audio(mic(false, -18)), report: report([enc(6000, 1)]), upload: 50, rtss: true, goal: { fps: 60, state: "ok" }, vram: 40, heavy: [], dvr: null, pc: null };
const ids = (over: Partial<Facts>) => precheck({ ...good, ...over }).filter((r) => r.level !== "ok").map((r) => r.id);

describe("precheck", () => {
  it("todo bien no deja nada pendiente", () => expect(ids({})).toEqual([]));
  it("sin OBS lo dice primero y no inventa lo demás", () => {
    const r = precheck({ ...good, obs: "not_running", stats: null, audio: null });
    expect(r[0]).toMatchObject({ id: "obs_off", level: "bad" });
    expect(r.some((x) => x.id.startsWith("mic") || x.id.startsWith("disk"))).toBe(false);
  });
  it("micrófono: silenciado, sin sonido, saturado, fuera de escena o ninguno", () => {
    const m = (...mics: Precheck["mics"]) => ids({ audio: audio(...mics) });
    expect(m(mic(true, -100))).toEqual(["mic_muted"]);
    expect(m(mic(false, -90))).toEqual(["mic_silent"]);
    expect(m(mic(false, -0.2))).toEqual(["mic_loud"]);
    expect(m(mic(false, null))).toEqual(["mic_off_scene"]);
    expect(m()).toEqual(["mic_none"]);
    // Basta con que uno funcione.
    expect(m(mic(true, -100, "Viejo"), mic(false, -20))).toEqual([]);
  });
  it("suma todas las plataformas y el vertical en la subida", () => {
    const r = report([enc(6000, 2), enc(3000, 1)]);
    expect(neededMbps(r)).toBeCloseTo(15.96);
    expect(neededMbps(report([enc(null, 1)]))).toBeNull();
    expect([ids({ report: r, upload: 10 }), ids({ report: r, upload: 20 }), ids({ report: r, upload: 30 }), ids({ report: r, upload: null })]).toEqual([["upload_over"], ["upload_tight"], [], ["upload_unknown"]]);
  });
  it("ordena por gravedad", () => {
    expect(ids({ heavy: ["Chrome"], audio: { ...audio(mic(true, -100)), disk: { name: "D:", free_gb: 5 } }, goal: { fps: 60, state: "no_fps" }, vram: 92, report: report([enc(6000, 1)], 2) })).toEqual(["mic_muted", "disk_low", "obs_findings", "vram", "programs", "goal_later"]);
    expect(ids({ stats: obs({ render_ms: 14 }), rtss: false })).toEqual(["obs_slow", "rtss"]);
  });
});

describe("LiveWatch", () => {
  const goal = { fps: 60, vr: false };
  /** Una muestra por segundo con `lag` % de frames con retraso. */
  const feeder = () => {
    let [late, total] = [0, 0];
    return (over: Partial<Snapshot> = {}, lag = 0, o: Partial<ObsStats> = {}): Snapshot => {
      total += 100;
      late += lag;
      return { t_ms: 0, procs: [], gpu: null, obs: obs({ streaming: true, render_skipped_frames: late, render_total_frames: total, ...o }), game_fps: 62, game_frametime_ms: null, headset: null, ...over };
    };
  };
  const run = (w: LiveWatch, n: number, make: () => Snapshot) => Array.from({ length: n }, () => w.push(make(), goal)).flat().map((a) => a.id);

  it("calla si va bien, si no se emite y en un tropiezo corto", () => {
    const [w, f] = [new LiveWatch(), feeder()];
    expect(run(w, 60, () => f({}, 20, { streaming: false }))).toEqual([]);
    expect(run(w, 60, () => f())).toEqual([]);
    expect(run(w, 1, () => f({}, 40))).toEqual([]);
    expect(run(w, 8, () => f())).toEqual([]);
  });
  it("avisa una vez, se quita al arreglarse y no repite enseguida", () => {
    const [w, f] = [new LiveWatch(), feeder()];
    run(w, 40, () => f());
    expect(run(w, 40, () => f({}, 10))).toEqual(["obs_lag"]);
    expect(w.active.map((a) => a.id)).toEqual(["obs_lag"]);
    run(w, 60, () => f());
    expect(w.active).toEqual([]);
    expect(run(w, 40, () => f({}, 10))).toEqual([]);
    expect(w.active).toHaveLength(1);
  });
  it("avisa si OBS deja de responder en directo, no al cerrar después de terminar", () => {
    const [w, f] = [new LiveWatch(), feeder()];
    run(w, 40, () => f());
    expect(run(w, 20, () => f({ obs: null }))).toEqual(["obs_lost"]);
    run(w, 1, () => f());
    expect(w.active).toEqual([]);
    run(w, 1, () => f({}, 0, { streaming: false }));
    expect(run(w, 40, () => f({ obs: null }))).toEqual([]);
  });
  it("FPS, calor y VRAM tienen que durar", () => {
    const [w, f] = [new LiveWatch(), feeder()];
    const gpu = { vram_used_mb: 8100, vram_total_mb: 8192, temp_c: 90, encoder_pct: 0, gpu_pct: 99 };
    run(w, 40, () => f());
    expect(run(w, 100, () => f({ gpu, game_fps: 30 }))).toEqual(["heat", "vram", "fps"]);
    expect(run(new LiveWatch(), 200, () => f({ game_fps: null }))).toEqual([]);
  });
});

it("hay texto para todo", () => {
  const pre = ["mic_none", "mic_off_scene", "mic_muted", "mic_silent", "mic_loud", "mic_ok", "upload_unknown", "upload_over", "upload_tight", "upload_ok", "obs_auth", "obs_off", "obs_slow", "obs_ok", "audio_unknown", "disk_low", "disk_ok", "obs_findings", "vram", "programs", "programs_ok", "dvr", "power", "rtss", "goal_ok", "goal_below", "goal_stream", "goal_later"].map((k) => "pre." + k);
  const keys = [...pre, ...ALERTS.flatMap((a) => ["lw." + a, "lw.do_" + a]), ...MODES.map((m) => "lw.m_" + m)];
  expect(keys.filter((k) => !(k in es))).toEqual([]);
  expect(parseMode("x")).toBe("app");
});
