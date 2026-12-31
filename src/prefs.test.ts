import { describe, expect, it } from "vitest";
import { DEFAULTS, onPrefs, parsePrefs, prefs, setPrefs } from "./prefs";

describe("preferencias", () => {
  it("sin nada guardado, o roto, usa lo normal", () => {
    expect([parsePrefs(null), parsePrefs("{"), parsePrefs("null"), parsePrefs('{"home":"x","accent":3,"vr":"no"}')]).toEqual([DEFAULTS, DEFAULTS, DEFAULTS, DEFAULTS]);
  });
  it("respeta lo que sí vale", () => {
    expect(parsePrefs('{"home":"guide","accent":"pink","stream":false,"met":true}')).toEqual({ home: "guide", accent: "pink", stream: false, vr: true, met: true });
  });
  it("avisa al apuntarse y en cada cambio", () => {
    const seen: string[] = [];
    onPrefs((p) => seen.push(p.home));
    setPrefs({ home: "cockpit" });
    expect([seen, prefs().home, prefs().accent]).toEqual([["library", "cockpit"], "cockpit", "blue"]);
  });
});
