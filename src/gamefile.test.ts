import { expect, test } from "vitest";
import plain from "../src-tauri/src/plaincfg.rs?raw";
import rust from "../src-tauri/src/gamefiles.rs?raw";
import { atLevel, FILE_COST, fileChanges, filePreset, fromQuality, parseNumber, parseShelf, rawName, sorted, textureLevel, usable, valuesOf } from "./gamefile";
import es from "./i18n/es.json";
import type { FileField, FileState } from "./ipc";

const f = (key: string, value: string, options = "", min = 0, max = 0): FileField => ({ key, value, options: options ? options.split(" ") : [], suggest: [], min, max, zero: key === "limit" });
const state = (fields: FileField[], vram_gb: number | null = 8): FileState => ({ id: "x", name: "X", engine: "unreal", fields, changed: [], lost: [], locked: false, read_only: false, running: false, vram_gb });
const UE = state([f("textures", "3", "0 1 2 3"), f("shadows", "3", "0 1 2 3"), f("shading", "3", "0 1 2 3"), f("limit", "0", "", 20, 500), f("vsync", "off", "off on"), f("scale", "100", "", 50, 100)]);
const CP = state([f("textures", "High", "Low Medium High"), f("fog", "Ultra", "Low Medium High Ultra"), f("reflections", "Insane", "Off Low Medium High Ultra Insane"), f("clouds", "Off", "Off Medium High Ultra"), f("aniso", "1", "1 4 8 16"), f("rt", "on", "off on"), f("rt_light", "Psycho", "Off Medium Ultra Psycho"), f("blur", "High", "Off Low High"), f("limit", "0", "", 20, 240)]);

test("las claves son las de Rust y todas tienen textos", () => {
  const table = (name: string) => [...rust.split(`const ${name}`)[1].split("];")[0].matchAll(/^ {4}\("(\w+)", "/gm)].map((m) => m[1]);
  const keys = new Set([...table("UNREAL:"), ...table("CYBERPUNK:"), "limit", ...[...plain.split("const SWITCHES")[1].split("];")[0].matchAll(/^ {4}\("(\w+)", &/gm)].map((m) => m[1])]);
  expect([...keys].sort()).toEqual(Object.keys(FILE_COST).sort());
  const texts: Record<string, string> = es;
  for (const [k, cost] of Object.entries(FILE_COST)) for (const id of ["gf." + k, "gf.help_" + k, "gf.cost_" + cost]) expect(texts[id], id).toBeTruthy();
});

test("cada nivel elige lo más cercano sin pasarse", () => {
  const [, fog, reflections, clouds, aniso] = CP.fields;
  expect([1, 2, 3, 4].map((n) => atLevel(reflections, n))).toEqual(["Low", "Medium", "High", "Ultra"]);
  expect([1, 2].map((n) => atLevel(clouds, n))).toEqual(["Medium", "Medium"]);
  expect([1, 2, 3, 4].map((n) => atLevel(aniso, n))).toEqual(["4", "8", "16", "16"]);
  expect(atLevel(fog, 4)).toBe("Ultra");
  expect(atLevel(f("rt", "on", "off on"), 2)).toBeNull();
});

test("presets: texturas según la memoria, y los gustos no se tocan", () => {
  expect(filePreset("low", UE, 60)).toEqual({ textures: "1", shadows: "0", shading: "0" });
  expect(filePreset("high", UE, 60)).toEqual({ textures: "2", shadows: "2", shading: "2" });
  expect(filePreset("ultra", UE, 60)).toEqual({ textures: "3", shadows: "3", shading: "3" });
  expect(filePreset("stream", UE, 60)).toEqual({ textures: "2", shadows: "1", shading: "2", limit: "60" });
  expect(filePreset("stream", { ...UE, vram_gb: 4 }, 30)).toMatchObject({ textures: "0", limit: "30" });
  expect(filePreset("medium", CP, 60)).toMatchObject({ rt: "off", reflections: "Medium" });
  const high = filePreset("high", CP, 60);
  expect(["rt", "rt_light", "blur", "limit"].filter((k) => k in high)).toEqual([]);
  expect([null, 4, 6, 8, 12].map(textureLevel)).toEqual([2, 1, 2, 3, 4]);
});

test("la calidad de otro usuario se lleva a cada ajuste", () => {
  expect(fromQuality(UE, "medium")).toEqual({ textures: "1", shadows: "1", shading: "1" });
});

test("números, cambios y presets guardados", () => {
  const limit = UE.fields[3];
  expect([" ", "0", "60", "19", "501", "6.5", "x"].map((v) => parseNumber(limit, v))).toEqual(["0", "0", "60", undefined, undefined, undefined, undefined]);
  expect(parseNumber({ ...limit, value: "12" }, "12")).toBe("12");
  expect(fileChanges(valuesOf(UE), { shadows: "1", vsync: "off", otro: "1" })).toEqual(["shadows"]);
  expect(usable(UE, { shadows: "9", textures: "1", limit: "5", rt: "on" })).toEqual({ textures: "1" });
  expect(parseShelf('{"a":[{"name":"x","setup":{"rt":"on"}},{"name":1},null],"b":3}')).toEqual({ a: [{ name: "x", setup: { rt: "on" } }], b: [] });
  expect([parseShelf("["), parseShelf("[]"), parseShelf(null)]).toEqual([{}, {}, {}]);
});

test("las opciones sin traducir se enseñan al final y solo aceptan algo del mismo tipo", () => {
  const P = { ...state([f("raw:ShadowQuality", "2"), f("raw:AA", "TAA"), f("raw:Scale", "1.5"), f("vsync", "on", "off on")]), engine: "plain" as const };
  expect(sorted(P.fields).map((x) => x.key)).toEqual(["vsync", "raw:ShadowQuality", "raw:AA", "raw:Scale"]);
  const ok = (i: number, v: string) => parseNumber(P.fields[i], v) !== undefined;
  expect([parseNumber(P.fields[2], "2"), parseNumber(P.fields[2], "0,8"), parseNumber({ ...P.fields[2], min: 1, max: 2 }, "3")]).toEqual(["2.0", "0.8", undefined]);
  expect([ok(0, "3"), ok(0, "1.5"), ok(0, "alto"), ok(0, ""), ok(1, "FXAA"), ok(1, "2"), ok(1, 'a"b'), ok(2, "2")]).toEqual([true, false, false, false, true, false, false, true]);
  expect(fileChanges(valuesOf(P), { "raw:AA": "FXAA", vsync: "off" })).toEqual(["vsync", "raw:AA"]);
  expect([rawName("raw:AA"), rawName("vsync")]).toEqual(["AA", null]);
  expect(filePreset("high", P, 60)).toEqual({});
});
