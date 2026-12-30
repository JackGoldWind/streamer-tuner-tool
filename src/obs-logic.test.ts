import { describe, expect, it } from "vitest";
import type { Encode, Snapshot, SourceCost } from "./ipc";
import { costLevel, initialPreset, recommended, SceneCosts, sortCosts } from "./obs-logic";

const enc = (over: Partial<Encode> = {}): Encode => ({
  target: "main",
  name: "",
  encoder: "obs_nvenc_h264_tex",
  family: "nvenc",
  preset: "p4",
  bitrate_kbps: 8000,
  multipass: false,
  lookahead: false,
  sends: 1,
  editable: true,
  ...over,
});

describe("presets", () => {
  it("mantiene el actual si es válido y aconseja si no lo es", () => {
    expect(initialPreset(enc(), "nvenc")).toBe("p4");
    expect(initialPreset(enc({ target: "vertical", preset: "veryfast" }), "nvenc")).toBe("p2");
    expect(initialPreset(enc(), "x264")).toBe("veryfast");
  });
  it("el consejo no toca el bitrate del usuario", () => {
    expect(recommended(enc())).toEqual({ encoder: "nvenc", preset: "p3", bitrate: 8000 });
    expect(recommended(enc({ target: "vertical", bitrate_kbps: null })).bitrate).toBe(3000);
  });
});

describe("SceneCosts", () => {
  const snap = (scene: string | null, render_ms: number | null) => ({ obs: scene ? { scene, render_ms } : null }) as unknown as Snapshot;
  it("ordena por coste y descarta la lectura del cambio de escena", () => {
    const c = new SceneCosts();
    for (const v of [99, 2, 2]) c.push(snap("A", v));
    for (const v of [99, 5, 7]) c.push(snap("B", v));
    c.push(snap(null, null));
    expect(c.list(1)).toEqual([
      { scene: "B", avg: 6, max: 7, n: 2 },
      { scene: "A", avg: 2, max: 2, n: 2 },
    ]);
    expect(c.list(3)).toEqual([]);
  });
});

describe("coste de fuentes", () => {
  const row = (name: string, ms: number, gpu: number | null, ms_noise = 0, gpu_noise = 0): SourceCost => ({
    scene: "S",
    item_id: 1,
    name,
    kind: "browser",
    ms,
    ms_noise,
    gpu,
    gpu_noise,
    cpu: null,
  });
  it("clasifica y no cuenta lo que es variación de la medida", () => {
    expect(costLevel(row("a", 1.2, null))).toBe("high");
    expect(costLevel(row("a", 0, 1.5))).toBe("mid");
    expect(costLevel(row("a", 0.05, 0.2))).toBe("low");
    expect(costLevel(row("a", -0.4, -1))).toBe("low");
    expect(costLevel(row("a", 0.8, 0, 0.9))).toBe("low");
    expect(costLevel(row("a", 1.5, 0, 2))).toBe("unclear");
  });
  it("ordena de más a menos pesada", () => {
    expect(sortCosts([row("a", 0.4, 0), row("b", 0.1, 6), row("c", 1.1, 0)]).map((r) => r.name)).toEqual(["b", "c", "a"]);
  });
});
