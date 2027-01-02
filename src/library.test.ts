import { describe, expect, it } from "vitest";
import type { InstalledGame } from "./ipc";
import { byRecent, isProgram, lastPlayed, parsePicks, searchGames } from "./library";

const games: InstalledGame[] = ["Death Stranding", "Grand Theft Auto IV: The Complete Edition", "NieR:Automata™", "Okami HD", "Persona 3 Reload", "Pokémon Demo"].map((name) => ({ id: name, name, store: "steam", played: null, added: null }));
const names = (q: string) => searchGames(games, q).map((g) => g.name);

describe("buscador de juegos", () => {
  it("sin texto salen todos", () => expect(names("  ")).toHaveLength(6));
  it("no importan tildes, símbolos ni mayúsculas", () => {
    expect([names("POKEMON"), names("nier automata"), names("reload persona")]).toEqual([["Pokémon Demo"], ["NieR:Automata™"], ["Persona 3 Reload"]]);
  });
  it("también por iniciales", () => expect([names("p3r"), names("gta")]).toEqual([["Persona 3 Reload"], ["Grand Theft Auto IV: The Complete Edition"]]));
  it("primero los que empiezan así", () => expect(names("de")[0]).toBe("Death Stranding"));
  it("sin resultados", () => expect(names("zzz")).toEqual([]));
});

describe("últimos juegos", () => {
  const g = (name: string, played: number | null): InstalledGame => ({ id: name, name, store: "steam", played, added: null });
  const list = [g("A", null), g("B", 100), g("ShareX", 900), g("C", 300), g("D", null)];
  it("ordena por lo último jugado o elegido y no cuenta programas", () => {
    expect(byRecent(list, { D: { at: 200_000, exe: "d.exe" } }).map((x) => x.name)).toEqual(["C", "D", "B", "A", "ShareX"]);
    expect([lastPlayed(list)?.name, lastPlayed([g("A", null)]), lastPlayed([g("ShareX", 9)]), lastPlayed([])]).toEqual(["C", null, null, null]);
  });
  it("reconoce programas sin confundir juegos", () => {
    expect(["Wallpaper Engine", "OVR Advanced Settings", "Desktop+", "Desktopia", "Fencesitter"].map(isProgram)).toEqual([true, true, true, false, false]);
  });
  it("lo guardado que no vale se descarta", () => {
    expect([parsePicks("{"), parsePicks("null"), parsePicks('{"a":{"at":1,"exe":"x"},"b":{"at":"z"},"c":null}')]).toEqual([{}, {}, { a: { at: 1, exe: "x" } }]);
  });
});
