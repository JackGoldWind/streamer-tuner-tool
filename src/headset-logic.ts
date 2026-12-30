import type { Check, ConnectionMode, Cost, ModeSpec } from "./ipc";

const ORDER = { Fail: 0, Manual: 1, Ok: 2 } as const;

/** Fail primero, luego Manual y luego Ok; dentro de cada grupo se conserva el orden (sort estable). */
export function sortChecks(checks: Check[]): Check[] {
  return [...checks].sort((a, b) => ORDER[a.status] - ORDER[b.status]);
}

/** Clave de es.json con el nombre de una comprobación. */
export function checkLabel(check: Check): string {
  if (check.id.startsWith("conflict:")) return "check.conflict";
  if (check.id.startsWith("step:")) return check.id.slice("step:".length);
  return "check." + check.id;
}

/** Comprobaciones que solo informan: si quedan en Manual no bloquean "listo para jugar" ni piden "Hecho". */
export function isInformational(check: Check): boolean {
  return check.id === "live_connection";
}

/** Listo para jugar: sin Fail y con todos los pasos manuales marcados como hechos. */
export function readyToPlay(checks: Check[], manualDone: Set<string>): boolean {
  return checks.every(
    (c) => c.status === "Ok" || (c.status === "Manual" && (isInformational(c) || manualDone.has(c.id))),
  );
}

/** ¿Estaba el vertical igual en la línea base y en la prueba? (única fuente de esta regla) */
export function verticalComparison(
  base: boolean | null | undefined,
  session: boolean | null | undefined,
): "same" | "different" | "unknown" {
  if (base === null || base === undefined || session === null || session === undefined) return "unknown";
  return base === session ? "same" : "different";
}

/** ¿Se ofrece "Deshacer"? Siempre que haya un runtime OpenXR anterior guardado, sea cual sea el estado del check. */
export function showUndo(openxrUndo: string | null | undefined): boolean {
  return typeof openxrUndo === "string" && openxrUndo !== "";
}

/** Clave de es.json con la etiqueta de coste de un modo. */
export function costLabelKey(c: Cost): "cost.free" | "cost.paid" | "cost.unknown" {
  if (c === "Free") return "cost.free";
  if (c === "Paid") return "cost.paid";
  return "cost.unknown";
}

/** Primer modo gratis del perfil, en el orden del perfil, distinto de `except`. */
export function firstFreeMode(modes: ModeSpec[], except: ConnectionMode | null): ConnectionMode | null {
  return modes.find((m) => m.cost === "Free" && m.mode !== except)?.mode ?? null;
}
