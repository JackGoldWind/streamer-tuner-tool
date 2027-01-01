import { describe, expect, it } from "vitest";
import en from "./i18n/en.json";
import es from "./i18n/es.json";
import type { NvSetup } from "./ipc";
import { ALL, changes, definition, EXTRA, meets, NONE, NV, NV_GROUPS, parseOwn, parseValue, preset, PRESETS, together, unusual, withOwn, type NvDef } from "./nvidia";
import rs from "../src-tauri/src/nvidia.rs?raw";
import { changeLines, plainValue, searchSettings, valueKey, valueText } from "./nvidia-text";

const normal: NvSetup = Object.fromEntries(ALL.map((d) => [d.key, d.normal]));

describe("ajustes de NVIDIA", () => {
  it("la lista es la misma que en Rust, con el mismo valor normal", () => {
    const found = [...rs.matchAll(/^ {4}pick\("(\w+)", 0x[\w]+, (\w+), (OFF_ON|&\[.*?\])\),$/gm)].map(([, key, def, vals]) => {
      const pairs = vals === "OFF_ON" ? [["off", "0"], ["on", "1"]] : [...vals.matchAll(/\("(\w+)", (\w+)\)/g)].map((m) => [m[1], m[2]]);
      return { key, values: pairs.map((p) => p[0]).sort(), normal: pairs.length ? pairs.find((p) => p[1] === def)?.[0] : Number(def) };
    });
    expect(found).toEqual(NV.map((d) => ({ key: d.key, values: [...d.values].sort(), normal: d.normal })));
  });
  it("todo tiene nombre y explicación en los dos idiomas", () => {
    const need = [
      ...ALL.flatMap((d) => [`nv.${d.key}`, `nv.help_${d.key}`, `nv.fps_${d.fps}`, ...(d.only ? [`nv.only_${d.only}`] : []), ...d.values.filter((v) => v !== NONE && !(d.extra && plainValue(v))).map((v) => valueKey(d.key, v))]),
      ...NV_GROUPS.map((g) => `nv.g_${g}`),
      ...PRESETS.flatMap((p) => [`nv.p_${p}`, `nv.pd_${p}`]),
    ];
    expect(need.filter((k) => !(k in es) || !(k in en))).toEqual([]);
  });
  it("cuenta solo lo que se aparta de lo normal", () => {
    expect(unusual(normal)).toEqual([]);
    expect(unusual({ ...normal, limit: 60, power: "max", texture: null })).toEqual(["limit", "power"]);
  });
  it("un perfil solo pide lo que guardó, y lo que falta en la prueba cuenta como normal", () => {
    const old: NvSetup = { limit: 60, vsync: "app", power: null };
    expect(meets(old, { ...normal, limit: 60, power: "max" })).toBe(true);
    expect(meets(old, normal)).toBe(false);
    expect(meets({ limit: 60, fxaa: "off" }, old)).toBe(true);
    expect(meets({ fxaa: "on" }, old)).toBe(false);
    expect(meets(old, null)).toBe(false);
  });
  it("lee números y códigos", () => {
    const read = (key: string, ...text: string[]) => text.map((x) => parseValue(definition(key) as NvDef, x));
    expect(read("limit", "", "0", " 60 ", "19", "1001", "60.5", "abc")).toEqual([0, 0, 60, undefined, undefined, undefined, undefined]);
    expect(read("x_limit_bg", "", "15", "4", "0x10")).toEqual([NONE, 15, undefined, undefined]);
    expect(read("x_aa_bits9", "", "0xC1", "193", "C1", "0x1FFFFFFFF")).toEqual([NONE, 193, 193, undefined, undefined]);
  });
  it("los ocultos: ninguno se repite y todos dicen cómo se llaman en Inspector", () => {
    expect(EXTRA.length).toBeGreaterThan(80);
    expect(new Set(ALL.map((d) => d.key)).size).toBe(ALL.length);
    expect(EXTRA.filter((d) => !d.known || !NV_GROUPS.includes(d.group) || (d.values.length === 0) !== !!d.range)).toEqual([]);
    expect(definition("x_rebar_size")).toMatchObject({ admin: true, hidden: true, normal: NONE });
  });
  it("un ajuste oculto del que no se dice nada está sin tocar", () => {
    const now: NvSetup = { limit: 0, x_hdr: "on" };
    expect(changes(now, { x_hdr: NONE, x_smooth: NONE, x_dlaa: "on" })).toEqual(["x_dlaa", "x_hdr"]);
    expect(changeLines(now, { x_hdr: NONE })[0]).toMatch(/^RTX HDR: .+ → .+/);
    expect(changes(now, { ...now, ...preset("normal", 60) })).toContain("x_hdr");
    expect(changes(now, { ...now, ...preset("fps", 60) })).not.toContain("x_hdr");
  });
  it("cambia a la vez lo que un ajuste necesita, salvo al quitarlo", () => {
    expect(together("x_dlss_scale", "p60")).toEqual({ dlss_mode: "custom" });
    expect([together("x_dlss_scale", NONE), together("x_dlss_scale", "off"), together("x_hdr", "on"), together("x_mfg_max", null)]).toEqual([{}, {}, {}, {}]);
  });
  it("el buscador encuentra lo que la propia app sugiere, y los nombres de Inspector", () => {
    const keys = (q: string) => searchSettings(q).map((d) => d.key);
    expect(keys("rebar").filter((k) => k.startsWith("x_rebar")).length).toBeGreaterThan(3);
    expect(keys("HDR")).toContain("x_hdr");
    expect(keys("resizable bar")).toContain("x_rebar");
    expect(keys("frame rate limiter v3")).toEqual(["limit"]);
    expect(keys("zzzz")).toEqual([]);
    expect(keys("distancia")).toContain("x_lod_dx");
  });
  it("Resizable BAR y la distancia de texturas están entre los básicos", () => {
    expect(ALL.filter((d) => d.easy && d.extra).map((d) => d.key)).toEqual(["x_lod_dx", "x_rebar2"]);
  });
  it("escribe los valores que se leen solos", () => {
    expect(["p40", "f144", "m512", "m16384", "b-12", "c1", "n2", "x4", "gl21", "k", "off"].map(plainValue).map((v) => v?.replace(",", "."))).toEqual(["40 %", "144 FPS", "512 MB", "16 GB", "-1.5", "+0.063", "2", "4×", "OpenGL 2.1", "K", undefined]);
    expect([valueText("x_aa_bits9", 193), valueText("x_limit_bg", 30), valueText("x_hdr_peak", 600)]).toEqual(["0x000000C1", "30 FPS", "600"]);
  });
  it("pasar de un preset a otro no deja restos, y DLSS solo lo toca «normal»", () => {
    for (const a of PRESETS) for (const b of PRESETS) {
      if (a === "normal") continue;
      expect({ ...normal, ...preset(b, 60), ...preset(a, 60) }).toEqual({ ...normal, ...preset(a, 60) });
    }
    const mine = { ...normal, dlss_model: "k" };
    expect(PRESETS.filter((p) => changes(mine, { ...mine, ...preset(p, 60) }).includes("dlss_model"))).toEqual(["normal"]);
    expect(changes(normal, { ...normal, ...preset("stream", 90) })).toEqual(["limit", "latency"]);
  });
  it("los presets propios se guardan por nombre y se limpian al leer", () => {
    const one = withOwn([], "Mío", { limit: 90, fxaa: null, raro: "x" }) ?? [];
    expect(one).toEqual([{ name: "Mío", setup: { limit: 90 } }]);
    expect(withOwn(one, "mío", { limit: 60 })).toEqual([{ name: "mío", setup: { limit: 60 } }]);
    expect(parseOwn('[{"name":" A ","setup":{"limit":5,"vsync":"off","power":7}},{"name":""},null,3]')).toEqual([{ name: "A", setup: { vsync: "off" } }]);
    expect([parseOwn(null), parseOwn("{"), parseOwn("{}")]).toEqual([[], [], []]);
    expect(withOwn(Array.from({ length: 30 }, (_, i) => ({ name: `p${i}`, setup: {} })), "otro", {})).toBeNull();
  });
});
