import { tf } from "./format";
import { t } from "./i18n";
import type { NvSetup } from "./ipc";
import { changes, NV, unusual, type NvValue } from "./nvidia";

const PLAIN = new Set(NV.filter((d) => d.values.length === 2 && d.values.includes("on")).map((d) => d.key));
export const valueKey = (key: string, v: string) => (PLAIN.has(key) ? `nv.${v}` : `nv.${key}_${v}`);

export const valueText = (key: string, v: NvValue | undefined): string =>
  v == null ? t("nv.other") : typeof v === "number" ? (v === 0 ? t("nv.no_limit") : `${v} FPS`) : t(valueKey(key, v));

/** "Límite de 60 FPS · Latencia baja: Activada", o que todo está normal. */
export const nvLine = (s: NvSetup): string =>
  unusual(s).map((k) => (k === "limit" ? tf("nv.line_limit", { n: Number(s.limit) }) : `${t("nv." + k)}: ${valueText(k, s[k])}`)).join(" · ") || t("nv.line_normal");

/** Una línea por cambio: "Energía: Normal → Máximo rendimiento". */
export const changeLines = (now: NvSetup, want: NvSetup): string[] => changes(now, want).map((k) => `${t("nv." + k)}: ${valueText(k, now[k])} → ${valueText(k, want[k])}`);
