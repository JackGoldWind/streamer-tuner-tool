import { expect, test } from "vitest";
import type { ModCard, GameMods, ModNeed, Packs } from "./ipc";
import { freeName, changed, fits, gpuKind, needState, placeNotes, readNumber, recommended, stepsAfter } from "./mods";

const field = (key: string, value = "auto") => ({ key, value, options: [], min: 48, max: 4000 });
const card = (id: ModCard["id"], keys: string[]): ModCard => ({ id, state: "none", version: "", blocked: null, fields: keys.map((k) => field(k)), name: "", names: [], quality: "", general: false, extra: false });
const state = (o: Partial<GameMods>): GameMods => ({ craft: false, folder: "", anticheat: null, tech: [], running: false, gpu: null, screen: null, mods: [], ...o });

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

test("avisa si los enlaces van a un disco más lento o que puede faltar", () => {
  const w = { links: false, app: false, folder: "", game_disk: "nvme" as const, mods_disk: "hdd" as const, same: false, symlinks: true };
  expect(placeNotes(true, w)).toEqual(["slower", "unplug"]);
  expect(placeNotes(true, { ...w, game_disk: "hdd", mods_disk: "nvme" })).toEqual(["unplug"]);
  expect(placeNotes(true, { ...w, mods_disk: null, symlinks: false })).toEqual(["permission", "unknown", "unplug"]);
  expect(placeNotes(true, { ...w, mods_disk: "nvme", same: true, symlinks: false })).toEqual(["fixed"]);
  expect(placeNotes(false, w)).toEqual(["copies"]);
});

test("el nombre libre no repite ninguno", () => {
  expect(freeName("En blanco", [])).toBe("En blanco");
  expect(freeName("En blanco", ["en blanco", "en blanco 2"])).toBe("En blanco 3");
});

const need = (from: ModNeed["from"], id = 0, tool: string | null = null): ModNeed => ({ from, id, tool, name: "x", notes: "" });
const pack = (source: string, on = true, beaten_by: string[] = []) => ({ id: source, name: source, source, on, beaten_by }) as unknown as Packs["mods"][number];

test("dice qué falta de lo que pide un mod", () => {
  const p = { mods: [pack("nexus/1"), pack("nexus/2", false)], tools: [{ id: "reframework", state: "there" }] } as unknown as Packs;
  expect([need("nexus", 1), need("nexus", 2), need("nexus", 3), need("gamebanana", 1), need("store"), need("else")].map((n) => needState(n, p))).toEqual(["have", "off", "missing", "missing", "unknown", "unknown"]);
  expect([need("tool", 0, "reframework"), need("tool", 0, "ue4ss")].map((n) => needState(n, p))).toEqual(["have", "unknown"]);
  expect(needState(need("nexus", 1), null)).toBe("unknown");
});

test("un añadido tapado por su mod base tiene que bajar", () => {
  const mods = [pack("nexus/9", true, ["nexus/1"]), pack("nexus/5"), pack("nexus/1")];
  expect(stepsAfter(0, [need("nexus", 1)], mods)).toBe(2);
  expect(stepsAfter(0, [need("nexus", 5)], mods)).toBe(0);
  expect(stepsAfter(0, [need("nexus", 1)], [pack("nexus/9", false, ["nexus/1"]), pack("nexus/1")])).toBe(0);
});
