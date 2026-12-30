import { formatDate, tf } from "./format";
import { t } from "./i18n";
import type { ConnOption, ConnectionMode, GameConnection } from "./ipc";

/** Texto del botón que abre en el PC el programa de esa conexión. */
export function openProgramKey(m: ConnectionMode): string {
  if (m === "VirtualDesktop") return "conntest.open_vd";
  return m === "SteamLink" ? "conntest.open_steamvr" : "conntest.open_meta";
}

/** ¿SteamVR dice que se está jugando por otra conexión? Sin dato o sin certeza, no. */
export function connectionMismatch(o: Pick<ConnOption, "checks">): boolean {
  return o.checks.some((c) => c.id === "live_connection" && c.status === "Fail");
}

/** Resumen de lo ya probado en el juego; `null` si no se ha marcado nada. */
export function rememberedText(g: GameConnection): string | null {
  const byDate = [...g.results].sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  const ok = byDate.find((r) => r.works);
  if (ok) return tf("conntest.remember_ok", { modo: t("mode." + ok.mode), fecha: formatDate(ok.at) });
  if (byDate.length === 0) return null;
  return tf("conntest.remember_bad", { lista: byDate.map((r) => t("mode." + r.mode)).join(", ") });
}
