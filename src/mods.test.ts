import { expect, test } from "vitest";
import type { ModCard, GameMods } from "./ipc";
import { changed, fits, gpuKind, readNumber, recommended } from "./mods";

const field = (key: string, value = "auto") => ({ key, value, options: [], min: 48, max: 4000 });
const card = (id: ModCard["id"], keys: string[]): ModCard => ({ id, state: "none", version: "", blocked: null, fields: keys.map((k) => field(k)), name: "", names: [], quality: "", general: false, extra: false });
const state = (o: Partial<GameMods>): GameMods => ({ folder: "", anticheat: null, tech: [], running: false, gpu: null, screen: null, mods: [], ...o });

test("recomienda según la tarjeta y la pantalla, y nada si no se saben", () => {
  const o = card("optiscaler", ["upscaler", "frames"]);
  expect(recommended(o, state({ gpu: "NVIDIA GeForce RTX 3070 Ti" }))).toEqual({ upscaler: "dlss" });
  expect(recommended(o, state({ gpu: "AMD Radeon RX 7800 XT" }))).toEqual({ upscaler: "fsr31" });
  expect(recommended(o, state({}))).toEqual({});
  const r = card("renodx", ["peak"]);
  expect(recommended(r, state({ screen: { hdr: true, peak: 330 } }))).toEqual({ peak: "330" });
  expect(recommended(r, state({ screen: { hdr: false, peak: 330 } }))).toEqual({});
  expect(gpuKind("NVIDIA GeForce GTX 1080")).toBe("nvidia");
});

test("dice si el mod encaja con el juego", () => {
  expect(fits(card("optiscaler", []), state({ tech: ["fsr"] }))).toBe("good");
  expect(fits(card("enabler", []), state({ tech: ["fsr"] }))).toBe("unsure");
  expect(fits(card("renodx", []), state({}))).toBe("no_hdr");
});

test("solo se envía lo cambiado y los números se comprueban", () => {
  expect(changed(card("optiscaler", ["a", "b"]), { a: "auto", b: "x", c: "y" })).toEqual({ b: "x" });
  expect([readNumber("", 48, 500), readNumber("203", 48, 500), readNumber("20", 48, 500), readNumber("2.5", 1, 500)]).toEqual(["auto", "203", undefined, undefined]);
});
