import { describe, expect, it } from "vitest";
import { BUILT_IN, currentProfile, evenPacing, judge, parseStore, type Sample } from "./goals";
import es from "./i18n/es.json";

const run = (fps: number | null, over: Partial<Sample> = {}, n = 30): Sample[] => Array.from({ length: n }, () => ({ fps, gpu: 60, vram: 60, core: 50, ...over }));
const fine = { lag: 0, skipped: 0 };

describe("judge", () => {
  it("sin FPS o con pocas lecturas no opina", () => {
    expect(judge(run(null), 60, fine).state).toBe("no_fps");
    expect(judge(run(60, {}, 3), 60, fine).state).toBe("wait");
  });
  it("da por buena la meta con un margen pequeño", () => {
    expect(judge(run(59), 60, fine)).toMatchObject({ state: "ok", hit: 100, tips: [] });
  });
  it("dice qué lo frena", () => {
    expect(judge(run(80, { gpu: 99, vram: 97 }), 120, fine).tips).toEqual(["vram", "gpu"]);
    expect(judge(run(83, { core: 98 }), 120, fine).tips).toEqual(["cpu"]);
    expect(judge(run(60), 120, fine).tips).toEqual(["cap"]);
    expect(judge(run(84), 120, fine).tips).toEqual(["unknown"]);
  });
  it("avisa si el juego llega pero el directo sufre, o si sobran FPS", () => {
    expect(judge(run(144, { gpu: 98 }), 60, { lag: 4, skipped: 0 })).toMatchObject({ state: "stream", tips: ["limit"] });
    expect(judge(run(140, { gpu: 98 }), 60, fine)).toMatchObject({ state: "ok", tips: ["limit"] });
  });
  it("no exige datos de OBS ni del PC", () => {
    expect(judge(run(50.4, { gpu: null, vram: null, core: null }), 120, { lag: null, skipped: null }).state).toBe("below");
  });
});

describe("perfiles", () => {
  it("un guardado roto o viejo no rompe nada", () => {
    for (const raw of [null, "{", "null", "[]", '{"custom":[{"id":"x"}],"selected":"x","byGame":{"a.exe":"x"}}'])
      expect(parseStore(raw)).toEqual({ custom: [], selected: "story", byGame: {} });
  });
  it("cada juego puede tener su meta", () => {
    const s = parseStore('{"custom":[{"id":"c1","name":"Mía","fps":165,"priority":"fluid","vr":false}],"selected":"smooth","byGame":{"re4.exe":"c1"}}');
    expect(currentProfile(s, "RE4.exe").fps).toBe(165);
    expect(currentProfile(s, "otro.exe").id).toBe("smooth");
    expect(currentProfile(s, null).id).toBe("smooth");
  });
  it("todos tienen nombre", () => {
    for (const p of BUILT_IN) expect(es).toHaveProperty([`goal.n_${p.id}`]);
  });
});

it("120 encaja con un directo a 60; 144 no", () => {
  expect([evenPacing(120, 60), evenPacing(144, 60)]).toEqual([true, false]);
});
