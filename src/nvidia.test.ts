import { describe, expect, it } from "vitest";
import type { NvSetup } from "./ipc";
import { parseLimit, sameNv, suggestion, unusual } from "./nvidia";

const normal: NvSetup = { limit: 0, vsync: "app", latency: "app", power: "normal", texture: "quality" };

describe("ajustes de NVIDIA", () => {
  it("cuenta solo lo que se aparta de lo normal", () => {
    expect(unusual(normal)).toEqual([]);
    expect(unusual({ ...normal, limit: 60, power: "max", texture: null })).toEqual(["limit", "power"]);
  });
  it("compara valor a valor, sin depender del orden", () => {
    expect(sameNv(normal, { texture: "quality", power: "normal", latency: "app", vsync: "app", limit: 0 })).toBe(true);
    expect(sameNv(normal, { ...normal, limit: 60 })).toBe(false);
    expect(sameNv(null, null)).toBe(false);
  });
  it("lee el límite", () => {
    expect(["", "0", " 60 ", "19", "1001", "60.5", "abc"].map(parseLimit)).toEqual([0, 0, 60, undefined, undefined, undefined, undefined]);
  });
  it("las sugerencias no tocan lo que no nombran", () => {
    expect(suggestion("stream", { ...normal, vsync: "on" }, 90)).toEqual({ limit: 90, vsync: "on", latency: "low", power: "normal", texture: "quality" });
    expect(suggestion("play", { ...normal, limit: 60 }, 90)).toEqual({ ...normal, latency: "low", power: "max" });
  });
});
