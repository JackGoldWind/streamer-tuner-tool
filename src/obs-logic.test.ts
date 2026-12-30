import { describe, expect, it } from "vitest";
import type { Encode, Snapshot, SourceCost } from "./ipc";
import { costLevel, editableFamilies, hardwareOf, hasAv1, initialPreset, PRESETS, presetFor, recommended, SceneCosts, sortCosts } from "./obs-logic";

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

describe("AMD e Intel", () => {
  it("ofrece lo que tiene ese OBS", () => {
    expect(hardwareOf(["obs_x264", "h264_texture_amf", "h265_texture_amf"], "x264")).toEqual(["amf"]);
    expect(hardwareOf(["obs_x264", "obs_qsv11_v2", "obs_nvenc_h264_tex"], "nvenc")).toEqual(["nvenc", "qsv"]);
    // Solo software, o solo códecs que Twitch y Kick no aceptan.
    expect(hardwareOf(["obs_x264", "ffmpeg_svt_av1", "obs_nvenc_hevc_tex", "obs_qsv11_soft_v2"], "x264")).toEqual([]);
    expect(hardwareOf([], "amf")).toEqual(["amf"]);
    expect(hardwareOf([], "x264")).toEqual(["nvenc"]);
    expect(editableFamilies(enc({ family: "amf" }), ["obs_x264"])).toEqual(["amf", "x264"]);
  });
  it("traduce el preset a uno que esa marca entiende", () => {
    for (const p of PRESETS.nvenc) for (const hw of ["amf", "qsv"] as const) expect(PRESETS[hw]).toContain(presetFor(hw, p));
    expect([presetFor("amf", "p2"), presetFor("amf", "p3"), presetFor("amf", "p5"), presetFor("qsv", "p1"), presetFor("nvenc", "p3")]).toEqual(["speed", "balanced", "quality", "TU7", "p3"]);
    expect(recommended(enc({ target: "vertical" }), "qsv").preset).toBe("TU6");
    expect(initialPreset(enc({ family: "amf", preset: "quality" }), "amf")).toBe("quality");
  });
  it("AV1 solo si lo hace la gráfica", () => {
    expect(hasAv1(["ffmpeg_svt_av1", "obs_qsv11_av1_soft"])).toBe(false);
    expect(hasAv1(["av1_texture_amf"])).toBe(true);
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
