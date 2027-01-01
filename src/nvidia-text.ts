import { tf } from "./format";
import { t } from "./i18n";
import type { NvSetup, NvState } from "./ipc";
import { plain } from "./library";
import { ALL, changes, definition, NONE, NV, unusual, valueOf, type NvValue } from "./nvidia";

const PLAIN = new Set(NV.filter((d) => d.values.length === 2 && d.values.includes("on")).map((d) => d.key));
export const valueKey = (key: string, v: string) => (v === "on" || v === "off" ? (PLAIN.has(key) || key.startsWith("x_") ? `nv.${v}` : `nv.${key}_${v}`) : key.startsWith("x_") ? `nv.v_${v}` : `nv.${key}_${v}`);

const bias = (n: number) => (n > 0 ? "+" : "") + n.toLocaleString(undefined, { maximumFractionDigits: 3 });
/** Valores que se leen solos y no necesitan traducción: "p40" → "40 %". `null` si no es de esos. */
export function plainValue(v: string): string | null {
  const m = /^([pfmbcnx])(-?\d+)$/.exec(v);
  if (!m) return /^gl\d\d$/.test(v) ? `OpenGL ${v[2]}.${v[3]}` : /^[a-z]$/.test(v) ? v.toUpperCase() : null;
  const n = Number(m[2]);
  return { p: `${n} %`, f: `${n} FPS`, m: n >= 1024 ? `${(n / 1024).toLocaleString()} GB` : `${n} MB`, b: bias(n / 8), c: bias(n / 16), n: String(n), x: `${n}×` }[m[1]] ?? null;
}

export function valueText(key: string, v: NvValue | undefined): string {
  if (v == null) return t("nv.other");
  if (v === NONE) return t("nv.none");
  if (typeof v === "string") return (key.startsWith("x_") ? plainValue(v) : null) ?? t(valueKey(key, v));
  if (definition(key)?.code) return "0x" + v.toString(16).toUpperCase().padStart(8, "0");
  return !/limit/.test(key) ? String(v) : v === 0 ? t("nv.no_limit") : `${v} FPS`;
}

/** "Límite de 60 FPS · Latencia baja: Activada", o que todo está normal. */
export const nvLine = (s: NvSetup): string =>
  unusual(s).map((k) => (k === "limit" ? tf("nv.line_limit", { n: Number(s.limit) }) : `${t("nv." + k)}: ${valueText(k, s[k])}`)).join(" · ") || t("nv.line_normal");

/** Como `valueText`, pero dice qué vale hoy lo que decide NVIDIA. */
export const optionText = (s: NvState, key: string, v: NvValue): string => (v === NONE && key in s.given ? tf("nv.none_now", { v: valueText(key, s.given[key]) }) : valueText(key, v));

/** Una línea por cambio: "Energía: Normal → Máximo rendimiento". */
export const changeLines = (now: NvSetup, want: NvSetup): string[] => changes(now, want).map((k) => `${t("nv." + k)}: ${valueText(k, valueOf(now, k))} → ${valueText(k, want[k])}`);

/** Ajustes con todas las palabras en su nombre, explicación, tema, clave o nombre en Inspector. */
export function searchSettings(text: string) {
  const words = plain(text).split(" ");
  return ALL.filter((d) => {
    const all = plain([t("nv." + d.key), t("nv.help_" + d.key), d.known ?? "", t("nv.g_" + d.group), d.key].join(" "));
    return words.every((w) => all.includes(w));
  });
}
