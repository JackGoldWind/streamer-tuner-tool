import { expect, it } from "vitest";
import { pending, slowMemory } from "./views/wintune";

it("solo propone lo que conviene y no está así", () => {
  const x = (value: string, best: string | null) => ({ id: "game_mode", value, best, changed: false });
  expect(pending([x("0", "1"), x("1", "1"), x("0", null)])).toEqual([x("0", "1")]);
});

it("avisa de la memoria que va a la velocidad básica", () => {
  expect([slowMemory({ ddr: 5, sticks: 2, speed: 4800 }), slowMemory({ ddr: 5, sticks: 2, speed: 6000 }), slowMemory({ ddr: 4, sticks: 2, speed: 3200 }), slowMemory(null)]).toEqual([true, false, false, false]);
});
