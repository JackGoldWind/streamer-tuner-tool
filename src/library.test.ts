import { describe, expect, it } from "vitest";
import type { InstalledGame } from "./ipc";
import { searchGames } from "./library";

const games: InstalledGame[] = ["Death Stranding", "Grand Theft Auto IV: The Complete Edition", "NieR:Automata™", "Okami HD", "Persona 3 Reload", "Pokémon Demo"].map((name) => ({ id: name, name, store: "steam" }));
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
