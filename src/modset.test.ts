import { describe, expect, it } from "vitest";
import type { ModItem } from "./ipc";
import { edits, fromHex, groups, modText, rows, technical, toHex, valid } from "./modset";

const item = (key: string, x: Partial<ModItem> = {}): ModItem => ({ key, name: key, help: "", group: "", kind: "bool", value: "false", normal: "false", auto: "", options: [], min: null, max: null, ...x });
const byte = (key: string, value: string) => item(key, { kind: "int", value, min: 0, max: 255 });

describe("ajustes de los mods", () => {
  it("traduce lo que conoce y deja lo demás como lo escribió el autor", () => {
    expect(modText("Intro Skip", "es")).toBe("Saltar la intro");
    expect(modText("Slot_7", "es")).toBe("Hueco 7");
    expect(modText("Cosa rara", "es")).toBe("Cosa rara");
    expect(modText("Intro Skip", "en")).toBe("Intro Skip");
  });
  it("junta rojo, verde y azul en un color", () => {
    const l = rows([item("a"), byte("x_R", "255"), byte("x_G", "0"), byte("x_B", "16"), item("b")]);
    expect(l.map((r) => r.length)).toEqual([1, 3, 1]);
    expect(rows([byte("x_R", "1"), byte("y_G", "1"), byte("x_B", "1")])).toHaveLength(3);
    expect(toHex(["255", "0", "16"])).toBe("#ff0010");
    expect(fromHex("#ff0010")).toEqual(["255", "0", "16"]);
  });
  it("no acepta valores que el mod no entendería", () => {
    const n = byte("n", "1");
    expect(["0", "255"].every((s) => valid(n, s))).toBe(true);
    expect(["", "256", "-1", "1.5", "1e2", " 1", "x"].some((s) => valid(n, s))).toBe(false);
    expect(valid(item("f", { kind: "float" }), "0.25")).toBe(true);
    const c = item("c", { kind: "choice", options: [{ value: "A", name: "a" }] });
    expect([valid(c, "A"), valid(c, "B")]).toEqual([true, false]);
  });
  it("solo guarda lo cambiado", () => {
    const p = { file: "Config.json", title: "", unreadable: false, items: [item("a"), item("b")] };
    expect(edits(p, { a: "true", b: "false", otro: "1" })).toEqual({ a: "true" });
  });
  it("aparta lo que es para creadores de mods", () => {
    expect(["LogLevel", "DumpBf", "Debug", "DebugEnabled", "PrintFileRegister", "LogFileAccess"].every((k) => technical(item(k)))).toBe(true);
    expect(["IntroSkip", "ShowLogo", "Dialogue", "_mod_noPreRenders", "Catalog"].some((k) => technical(item(k)))).toBe(false);
  });
  it("agrupa por temas en su orden", () => {
    expect(groups([item("a", { group: "2" }), item("b", { group: "1" }), item("c", { group: "2" })]).map(([g, l]) => [g, l.length])).toEqual([["2", 2], ["1", 1]]);
  });
});
