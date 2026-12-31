import type { InstalledGame } from "./ipc";

export const MAX_FOUND = 60;
/** Sin tildes, símbolos ni mayúsculas: "Pokémon™: X" → "pokemon x". */
export const plain = (s: string) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();

/** Juegos que tienen todas las palabras, o cuyas iniciales son lo escrito; antes los que empiezan así. */
export function searchGames(games: InstalledGame[], text: string): InstalledGame[] {
  const q = plain(text);
  if (!q) return games;
  const words = q.split(" ");
  const rank = (g: InstalledGame) => {
    const name = plain(g.name);
    if (name.startsWith(q)) return 0;
    if (words.every((w) => ` ${name}`.includes(` ${w}`))) return 1;
    if (words.every((w) => name.includes(w))) return 2;
    return name.split(" ").map((w) => (/^\d+$/.test(w) ? w : w[0])).join("").startsWith(q.replaceAll(" ", "")) ? 3 : 9;
  };
  return games.map((g) => [rank(g), g] as const).filter(([r]) => r < 9).sort((a, b) => a[0] - b[0]).map(([, g]) => g);
}

/** Programas de Steam que no son juegos: siguen en la lista, pero no salen como «lo último que jugaste». */
const PROGRAMS = ["wallpaper engine", "lossless scaling", "sharex", "soundpad", "obs studio", "3dmark", "voicemod", "virtual desktop", "ovr", "xsoverlay", "fpsvr", "borderless gaming", "displayfusion", "vtube studio", "steam link", "desktop", "aseprite", "blender", "rpg maker", "driver booster", "cpucores", "fences", "rainmeter", "krita"];
export const isProgram = (name: string) => PROGRAMS.some((p) => `${plain(name)} `.startsWith(p + " "));

/** Juegos que se eligieron en la app: cuándo y con qué programa. Por identificador. */
export type Picks = Record<string, { at: number; exe: string }>;
export function parsePicks(raw: string | null): Picks {
  try {
    const all: unknown = JSON.parse(raw ?? "{}");
    if (typeof all !== "object" || !all) return {};
    return Object.fromEntries(Object.entries(all as Picks).filter(([, p]) => Number.isFinite(p?.at) && typeof p.exe === "string"));
  } catch {
    return {};
  }
}

/** Lo último jugado o elegido va primero; lo demás queda en su orden. */
export function byRecent(games: InstalledGame[], picks: Picks): InstalledGame[] {
  const when = (g: InstalledGame) => (isProgram(g.name) ? 0 : Math.max((g.played ?? 0) * 1000, picks[g.id]?.at ?? 0));
  return games.map((g) => [when(g), g] as const).sort((a, b) => b[0] - a[0]).map(([, g]) => g);
}

/** El último que se jugó, según Steam. */
export function lastPlayed(games: InstalledGame[]): InstalledGame | null {
  const g = byRecent(games, {})[0];
  return g?.played && !isProgram(g.name) ? g : null;
}
