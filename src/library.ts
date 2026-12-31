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
