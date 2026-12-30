import type { StreamReport } from "./ipc";

export type Tip = "hang" | "crash" | "lost" | "render" | "encoder" | "network_all" | "network_one" | "cuts_all" | "cuts_one";
export const TIPS: Tip[] = ["hang", "crash", "lost", "render", "encoder", "network_all", "network_one", "cuts_all", "cuts_one"];

const LIMIT = 1;

/** Qué falló en un directo, de lo más grave a lo menos. Vacío = fue bien, o no hay con qué saberlo. */
export function tips(s: StreamReport): Tip[] {
  const out: Tip[] = [];
  if (s.end === "hang" || s.end === "crash" || s.end === "lost") out.push(s.end);
  if (s.outputs.some((o) => o.lagged_pct > LIMIT)) out.push("render");
  if ((s.skipped_pct ?? 0) > LIMIT) out.push("encoder");
  // Si falla una sola plataforma entre varias, la conexión de casa no es la primera sospechosa.
  const where = (n: number, all: Tip, one: Tip) => {
    if (n > 0) out.push(n > 1 || s.outputs.length === 1 ? all : one);
  };
  where(s.outputs.filter((o) => o.dropped_pct > LIMIT).length, "network_all", "network_one");
  where(s.outputs.filter((o) => o.cuts > 0).length, "cuts_all", "cuts_one");
  return out;
}

/** Si OBS no terminó, lo poco que haya escrito es de un trozo: no vale como resultado. */
export const measured = (s: StreamReport): boolean => s.end === "ok" && s.outputs.some((o) => o.frames > 0);

/** Directos seguidos, desde el último, que acabaron sin que OBS cerrara bien. */
export function badStreak(list: StreamReport[]): number {
  const closed = list.filter((s) => s.end !== "live");
  const i = closed.findIndex((s) => s.end === "ok");
  return i < 0 ? closed.length : i;
}
