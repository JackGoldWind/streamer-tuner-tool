import { describe, expect, it } from "vitest";
import en from "./i18n/en.json";
import es from "./i18n/es.json";
import type { NvSetup } from "./ipc";
import { changes, meets, NV, NV_GROUPS, parseLimit, parseOwn, preset, PRESETS, unusual, withOwn } from "./nvidia";
import rs from "../src-tauri/src/nvidia.rs?raw";
import { valueKey } from "./nvidia-text";

const normal: NvSetup = Object.fromEntries(NV.map((d) => [d.key, d.normal]));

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
      ...NV.flatMap((d) => [`nv.${d.key}`, `nv.help_${d.key}`, `nv.fps_${d.fps}`, ...(d.only ? [`nv.only_${d.only}`] : []), ...d.values.map((v) => valueKey(d.key, v))]),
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
  it("lee el límite", () => {
    expect(["", "0", " 60 ", "19", "1001", "60.5", "abc"].map(parseLimit)).toEqual([0, 0, 60, undefined, undefined, undefined, undefined]);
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
