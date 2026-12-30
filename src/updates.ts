const DAY_MS = 24 * 3600 * 1000;

/** ¿Toca preguntar por una versión nueva? Solo si el usuario lo activó, y como mucho una vez al día. */
export function dueCheck(enabled: boolean, last: string | null, now: number): boolean {
  if (!enabled) return false;
  const at = Number(last);
  // Una hora futura (reloj cambiado) no debe dejarlo parado para siempre.
  return !last || !Number.isFinite(at) || at > now || now - at >= DAY_MS;
}
