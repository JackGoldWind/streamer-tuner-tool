import { describe, expect, it } from "vitest";
import type { GameSession, Mode, ObsSetup } from "./ipc";
import { compareTrials, lastTrial, outcome, pickComparison, problems, replayStarted, sameSetup } from "./obs-trial";

const setup = (preset: string) => ({ video: null, encodes: [{ target: "main", preset }] }) as unknown as ObsSetup;
const trial = (id: string, preset: string | null, over: { lag?: number; fps?: number; mode?: Mode; exe?: string } = {}): GameSession =>
  ({
    id,
    game_exe: over.exe ?? "g.exe",
    mode: over.mode ?? "VrStream",
    obs_setup: preset ? setup(preset) : null,
    summary: {
      obs_render_lag_pct: over.lag ?? 0,
      obs_skipped_pct: 0,
      obs_dropped_pct: null,
      game_fps: { avg: over.fps ?? 72, p95: 0, max: 0, n: 1 },
    },
  }) as unknown as GameSession;

describe("pruebas de ajustes", () => {
  it("compara con la anterior del mismo juego y modo con otros ajustes", () => {
    const list = [
      trial("sin directo", "p2", { mode: "VrOff" }),
      trial("nueva", "p2"),
      trial("misma", "p2"),
      trial("otro juego", "p4", { exe: "otro.exe" }),
      trial("otro modo", "p4", { mode: "FlatStream" }),
      trial("antigua sin ajustes", null),
      trial("buena", "p4", { exe: "G.EXE" }),
    ];
    expect(lastTrial(list)?.id).toBe("nueva");
    expect(pickComparison(list)?.before.id).toBe("buena");
    expect(pickComparison(list.slice(0, 6))).toBeNull();
    expect(pickComparison([])).toBeNull();
  });

  it("sin dato no dice que los ajustes sean iguales", () => {
    expect(sameSetup(setup("p2"), setup("p2"))).toBe(true);
    expect(sameSetup(null, setup("p2"))).toBeNull();
  });

  it("nota cuándo se enciende el búfer, no cuándo se conecta OBS", () => {
    expect(replayStarted([], ["replay"])).toBe(true);
    expect(replayStarted(["stream"], ["stream", "replay"])).toBe(true);
    expect(replayStarted(["replay"], ["replay", "v_replay"])).toBe(true);
    expect(replayStarted(null, ["replay"])).toBe(false);
    expect(replayStarted(undefined, ["replay"])).toBe(false);
    expect(replayStarted(["replay"], ["replay", "stream"])).toBe(false);
    expect(replayStarted(["replay"], [])).toBe(false);
  });

  it("señala qué falló", () => {
    expect(problems(trial("a", "p4", { lag: 2 }))).toEqual(["render"]);
    expect(problems(trial("a", "p4"))).toEqual([]);
  });

  it("decide si el cambio ayudó", () => {
    const go = (b: GameSession, a: GameSession) => outcome(compareTrials(b, a));
    expect(go(trial("a", "p4", { lag: 3 }), trial("b", "p2"))).toBe("better");
    expect(go(trial("a", "p4"), trial("b", "p2", { fps: 60 }))).toBe("worse");
    expect(go(trial("a", "p4"), trial("b", "p2", { fps: 73 }))).toBe("same");
    expect(go(trial("a", "p4", { lag: 3 }), trial("b", "p2", { fps: 60 }))).toBe("mixed");
    expect(compareTrials(trial("a", "p4"), trial("b", "p2")).some((r) => r.id === "dropped")).toBe(false);
  });
});
