import type { NvSetup } from "./ipc";

export const NV_VALUES = {
  vsync: ["app", "off", "on", "fast"],
  latency: ["app", "low"],
  power: ["normal", "max"],
  texture: ["high_quality", "quality", "performance", "high_performance"],
} as const;
export type NvKey = keyof typeof NV_VALUES;
export const NV_KEYS = Object.keys(NV_VALUES) as NvKey[];
export const LIMIT_RANGE = [20, 1000] as const;

const NORMAL: Record<NvKey, string> = { vsync: "app", latency: "app", power: "normal", texture: "quality" };

/** Lo que se aparta de lo normal, en orden. */
export function unusual(s: NvSetup): ("limit" | NvKey)[] {
  return [...(s.limit ? (["limit"] as const) : []), ...NV_KEYS.filter((k) => s[k] !== null && s[k] !== NORMAL[k])];
}

export const sameNv = (a: NvSetup | null | undefined, b: NvSetup | null | undefined) => !!a && !!b && a.limit === b.limit && NV_KEYS.every((k) => a[k] === b[k]);

/** `undefined`: el número no vale. Vacío = sin límite. */
export function parseLimit(text: string): number | undefined {
  const v = text.trim();
  if (v === "" || v === "0") return 0;
  const n = Number(v);
  return Number.isInteger(n) && n >= LIMIT_RANGE[0] && n <= LIMIT_RANGE[1] ? n : undefined;
}

/** Punto de partida según para qué se juega. Lo que no se nombra se deja como está. */
export const suggestion = (kind: "stream" | "play", now: NvSetup, goal: number): NvSetup =>
  kind === "stream" ? { ...now, limit: goal, latency: "low", power: "normal" } : { ...now, limit: 0, latency: "low", power: "max" };
