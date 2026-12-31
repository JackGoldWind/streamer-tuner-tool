import { describe, expect, it } from "vitest";
import type { FileState } from "./ipc";
import { fileFor, LOOKS, nvFor } from "./optimize";

const live = { goal: 90, stream: true, vr: false };
const file = { vram_gb: 8, fields: [...["textures", "shadows"].map((key) => ({ key, value: "3", options: ["0", "1", "2", "3"], min: 0, max: 0 })), { key: "limit", value: "0", options: [], min: 20, max: 500 }] } as unknown as FileState;

describe("optimizar", () => {
  it("solo limita los FPS si se transmite, y nunca en VR", () => {
    expect(LOOKS.map((l) => nvFor(l, live).limit)).toEqual([90, 90, 90]);
    expect([nvFor("fluid", { ...live, stream: false }).limit, nvFor("fluid", { ...live, vr: true }).limit]).toEqual([0, 0]);
  });
  it("cada opción gasta menos que la anterior", () => {
    const shadows = LOOKS.map((l) => Number(fileFor(l, file, live, true).shadows));
    expect(shadows[0]).toBeGreaterThan(shadows[1]);
    expect(shadows[1]).toBeGreaterThan(shadows[2]);
  });
  it("no pone dos límites a la vez", () => {
    expect([fileFor("balanced", file, live, true).limit, fileFor("balanced", file, live, false).limit, fileFor("balanced", file, { ...live, vr: true }, false).limit]).toEqual([undefined, "90", undefined]);
  });
});
