import { describe, expect, it } from "vitest";
import { connectionMismatch, openProgramKey, rememberedText } from "./conn-logic";
import es from "./i18n/es.json";
import type { Check, ConnectionMode } from "./ipc";

const live = (status: Check["status"]): Check => ({ id: "live_connection", status, evidence: null, fix: { type: "None" } });

describe("connectionMismatch", () => {
  it("solo con certeza de que es otra conexión", () => {
    expect(connectionMismatch({ checks: [live("Fail")] })).toBe(true);
    expect(connectionMismatch({ checks: [live("Manual")] })).toBe(false);
    expect(connectionMismatch({ checks: [live("Ok")] })).toBe(false);
    expect(connectionMismatch({ checks: [] })).toBe(false);
  });
});

describe("rememberedText", () => {
  it("la que funcionó más recientemente, o las que fallaron, o nada", () => {
    expect(rememberedText({ chosen: null, results: [] })).toBeNull();
    const failed = { mode: "SteamLink" as const, works: false, at: "2026-12-10T12:00:00+01:00" };
    expect(rememberedText({ chosen: null, results: [failed] })).toContain("Steam Link");
    const text = rememberedText({
      chosen: null,
      results: [
        { mode: "LinkCable", works: true, at: "2026-12-10T10:00:00+01:00" },
        failed,
        { mode: "AirLink", works: true, at: "2026-12-10T11:00:00+01:00" },
      ],
    });
    expect(text).toContain("Meta Air Link");
  });
});

describe("textos", () => {
  it("existen los de cada programa, comprobación y salida de OBS", () => {
    const keys = Object.keys(es);
    const has = (k: string) => expect(keys).toContain(k);
    for (const m of ["VirtualDesktop", "LinkCable", "AirLink", "SteamLink"] as ConnectionMode[]) has(openProgramKey(m));
    for (const c of ["software", "pc_wired", "openxr"]) has("conn.bad." + c);
    for (const s of ["yes", "no", "unknown"]) has("conntest.support_" + s);
    for (const o of ["stream", "record", "replay", "vertical", "multi", "v_stream", "v_record", "v_replay"]) has("obs.out." + o);
  });
});
