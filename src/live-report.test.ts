import { describe, expect, it } from "vitest";
import { BUILT_IN } from "./goals";
import type { LivePoint, LiveReport, StreamReport } from "./ipc";
import es from "./i18n/es.json";
import { hitchCauses, analyse, CAUSES, clock, compare, sameStream } from "./live-report";

const pt = (i: number, over: Partial<LivePoint> = {}): LivePoint => ({
  t: i * 10, fps: 62, fps_min: 58, vr_fps: null, gpu: 70, vram: 70, core: 60, temp: 65, encoder: 20, lag: 0, skipped: 0, dropped: 0, scene: "Juego", loads: [], ...over,
});
const rep = (n: number, change: (i: number) => Partial<LivePoint> = () => ({})): LiveReport => ({
  id: "1", started: "2026-12-30T20:00:00", duration_s: n * 10, game: "re4.exe", setup: null, hitches: null, points: Array.from({ length: n }, (_, i) => pt(i, change(i))),
});
const story = BUILT_IN[0];

describe("analyse", () => {
  it("un directo sin fallos no da episodios", () => {
    const a = analyse(rep(60), story);
    expect(a.verdict.state).toBe("ok");
    expect(a.episodes).toEqual([]);
    expect(a.first).toBeNull();
    expect(a.totals).toMatchObject({ fps: 62, hit: 100, lag: 0 });
  });
  it("junta los ratos cercanos y encuentra el programa que subió la gráfica", () => {
    const a = analyse(rep(60, (i) => (i >= 20 && i < 26 && i !== 22 ? { fps: 40, gpu: 99, loads: [{ exe: "dwm.exe", gpu: 50 }, { exe: "chrome.exe", gpu: 25 }] } : { loads: [{ exe: "chrome.exe", gpu: 4 }] })), story);
    expect(a.episodes).toHaveLength(1);
    expect(a.episodes[0]).toMatchObject({ kind: "fps", from: 200, to: 260, worst: 40, cause: "program", program: "chrome.exe" });
  });
  it("un programa que gasta lo mismo todo el rato no es la causa", () => {
    const a = analyse(rep(60, (i) => ({ loads: [{ exe: "wallpaper64.exe", gpu: 12 }], ...(i > 50 ? { fps: 30, gpu: 99 } : {}) })), story);
    expect(a.episodes[0]).toMatchObject({ cause: "gpu", program: null });
  });
  it("distingue VRAM, calor, procesador y sin causa", () => {
    const cause = (over: Partial<LivePoint>) => analyse(rep(60, (i) => (i > 50 ? { fps: 30, ...over } : {})), story).first?.cause;
    expect([cause({ vram: 98, gpu: 99 }), cause({ temp: 90, gpu: 99 }), cause({ core: 99 }), cause({})]).toEqual(["vram", "heat", "cpu", "unknown"]);
  });
  it("no llegar nunca a la meta no es un episodio: lo dice el resultado", () => {
    const a = analyse(rep(60, () => ({ fps: 85, gpu: 99 })), BUILT_IN[3]);
    expect(a.verdict).toMatchObject({ state: "below", tips: ["gpu"] });
    expect(a.episodes).toEqual([]);
  });
  it("lo que ve el público va primero", () => {
    const a = analyse(rep(60, (i) => (i < 6 ? { fps: 30 } : i >= 30 && i < 34 ? { lag: 8, scene: "Charla", gpu: 98 } : {})), story);
    expect(a.episodes.map((e) => e.kind)).toEqual(["fps", "obs_lag"]);
    expect(a.first).toMatchObject({ kind: "obs_lag", worst: 8, scene: "Charla", cause: "gpu" });
  });
  it("sin FPS sigue mirando OBS, y en VR usa el visor", () => {
    const a = analyse(rep(60, (i) => ({ fps: null, dropped: i === 9 ? 12 : 0 })), story);
    expect(a.verdict.state).toBe("no_fps");
    expect(a.totals.fps).toBeNull();
    expect(a.episodes.map((e) => e.kind)).toEqual(["network"]);
    expect(analyse(rep(60, () => ({ vr_fps: 72 })), BUILT_IN[4]).totals.fps).toBe(72);
  });
});

describe("compare", () => {
  const base = { fps: 60, low: 50, hit: 80, lag: 2, skipped: 0, dropped: null, vram: 90, gpu: 90 };
  it("dice si mejora y calla las diferencias pequeñas y lo que falta", () => {
    const c = compare({ ...base, fps: 61, hit: 95, lag: 0.1, vram: 96, dropped: 1 }, base);
    expect(Object.fromEntries(c.map((x) => [x.key, x.trend]))).toEqual({ fps: "same", low: "same", hit: "better", lag: "better", skipped: "same", vram: "worse" });
  });
});

describe("sameStream", () => {
  const s = (started: string, duration_s = 3600) => ({ started, duration_s }) as StreamReport;
  it("busca por hora, también si la app se abrió a medias", () => {
    const list = [s("2026-12-30T20:00:20"), s("2026-12-29T19:00:00")];
    expect(sameStream({ started: "2026-12-30T20:00:00", duration_s: 60 }, list)).toBe(list[0]);
    expect(sameStream({ started: "2026-12-29T19:30:00", duration_s: 60 }, list)).toBe(list[1]);
    expect(sameStream({ started: "2026-12-28T10:00:00", duration_s: 60 }, list)).toBeNull();
  });
});

it("clock", () => expect([clock(0), clock(65), clock(3750)]).toEqual(["0:00", "1:05", "1:02:30"]));

it("hay texto para cada causa y problema", () => {
  const keys = [...CAUSES.map((c) => "rep.c_" + c), ...["fps", "obs_lag", "obs_skipped", "network"].flatMap((k) => ["rep.k_" + k, "rep.w_" + k]), ...CAUSES.map((c) => "rep.t_fps_" + c), ...["obs_lag", "obs_skipped", "network"].map((k) => "rep.t_" + k), ...["fps", "low", "hit", "lag", "skipped", "dropped", "vram"].map((k) => "rep.m_" + k)];
  expect(keys.filter((k) => !(k in es))).toEqual([]);
});

it("causas de los tirones: la que más tiempo quitó, y la desconocida al final", () => {
  const h = (cause: string, ms: number, who: string | null = null) => ({ t: 1, kind: "stutter" as const, ms, cause, who, program: "j.exe" });
  const list = [h("insufficient_evidence", 900), h("disk_io_stall", 50), h("dpc_isr_spike", 40, "a.sys"), h("dpc_isr_spike", 40, "a.sys"), h("dpc_isr_spike", 10, "b.sys")];
  expect(hitchCauses(list).map((c) => [c.cause, c.who, c.n, c.worst])).toEqual([["dpc_isr_spike", "a.sys", 2, 40], ["disk_io_stall", null, 1, 50], ["dpc_isr_spike", "b.sys", 1, 10], ["insufficient_evidence", null, 1, 900]]);
});
