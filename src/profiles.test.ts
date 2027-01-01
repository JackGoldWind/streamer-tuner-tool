import { describe, expect, it } from "vitest";
import { canShare, lastToShare } from "./profiles";
import type { GameProfile, GameSession, ObsReport, PlayRow } from "./ipc";
import { described, lastResult, modeOf, pickPlays, planNow, playCombo } from "./profiles";

const row = (o: Partial<PlayRow> = {}): PlayRow => ({ game: "re4.exe", gpu: "RTX 3070 Ti", vr: false, width: 2560, height: 1440, quality: "high", upscale: "quality", framegen: false, mods: "none", pcs: 3, game_fps: 90, game_low: 70, gpu_pct: 97, up: 0, down: 0, ...o });
const setup = { quality: "high", upscale: "quality", framegen: false, mods: "none" } as const;
const profile: GameProfile = { id: "a", name: "Jugar", game: "re4.exe", stream: false, vr: false, setup, note: "", obs: null, from: null, vote: null };
const session = (o: object = {}) => ({ started_at: "x", duration_s: 150, incomplete: false, played: { profile: "a", setup, screen: [2560, 1440] }, summary: { game_fps: { avg: 92 }, detail: { game_frametime_ms: { p95: 12.5 } } }, ...o }) as unknown as GameSession;

describe("perfiles", () => {
  it("la clave es la misma que calcula el receptor", () => expect(playCombo(row())).toBe("re4.exe|RTX 3070 Ti|0|2560|1440|high|quality|0|none"));
  it("solo cuenta la última prueba completa con los mismos ajustes", () => {
    expect(lastResult(profile, [session({ incomplete: true }), session()])).toMatchObject({ fps: 92, low: 80, streamOk: null });
    expect(lastResult({ ...profile, setup: { ...setup, quality: "low" } }, [session()])).toBeNull();
    expect(lastResult({ ...profile, id: "b" }, [session()])).toBeNull();
    expect(lastResult(profile, [session({ played: null })])).toBeNull();
  });
  it("modo y descripción", () => {
    expect([modeOf(profile), modeOf({ stream: true, vr: true })]).toEqual(["FlatOff", "VrStream"]);
    expect([described(setup), described({ ...setup, mods: null })]).toEqual([true, false]);
  });
});

describe("elegir de la comunidad", () => {
  const rows = [row({ quality: "low", game_fps: 140, up: 1, down: 5 }), row({ quality: "ultra", game_fps: 60, up: 9 }), row({ mods: "textures", game_fps: 75 })];
  const fps = (r: PlayRow[]) => r.map((x) => x.game_fps);
  it("ordena por FPS, calidad u opiniones", () => {
    expect(fps(pickPlays(rows, 0, "any", "fps"))).toEqual([140, 75, 60]);
    expect(fps(pickPlays(rows, 0, "any", "quality"))).toEqual([60, 75, 140]);
    expect(fps(pickPlays(rows, 0, "any", "votes"))).toEqual([60, 75, 140]);
  });
  it("filtra por FPS y mods", () => {
    expect(fps(pickPlays(rows, 70, "without", "fps"))).toEqual([140]);
    expect(fps(pickPlays(rows, 0, "with", "fps"))).toEqual([75]);
  });
});

it("guarda de OBS solo lo que sabe volver a poner", () => {
  const r = { video: { base: [1920, 1080], output: [1664, 936], fps: 60 }, encodes: [{ target: "main", family: "nvenc", editable: true, preset: "p3", bitrate_kbps: 6000, tune: "hq" }] } as unknown as ObsReport;
  expect(planNow(r)).toEqual({ encoder: "nvenc", height: 936, fps: 60, preset: "p3", bitrate_kbps: 6000, tune: "hq", vertical: null });
  expect(planNow({ ...r, video: { ...r.video!, fps: 48 } })).toBeNull();
});

it("la prueba que se ofrece compartir es la última entera de solo jugar", () => {
  const s = (id: string, o: Partial<GameSession> = {}) => ({ id, mode: "FlatOff", started_at: `2027-01-0${id}`, duration_s: 722, incomplete: false, played: null, ...o }) as GameSession;
  expect(lastToShare([s("1"), s("2"), s("3", { incomplete: true }), s("4", { mode: "FlatStream" })], [])?.id).toBe("2");
  expect(lastToShare([s("2")], ["2"])).toBeNull();
  expect(lastToShare([s("1"), s("2", { played: { public: true } as GameSession["played"] })], [])).toBeNull();
  expect(canShare(s("1", { duration_s: 60 }))).toBe(false);
});
