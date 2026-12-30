import type { Encode, ObsSetup } from "./ipc";
import { lang, locale, t } from "./i18n";

export type Unit = "%" | "MB" | "fps" | "ms";
export type AlertMetric = "vram" | "encoder" | "cpu" | "ram" | "obsDropped" | "obsRenderLag" | "reprojection";
export type AlertLevel = "ok" | "alert" | "na";

// "always": el español no agrupa los miles de 4 cifras por defecto (7600), y aquí se quiere 7.600.
const nf = new Intl.NumberFormat(locale, {
  maximumFractionDigits: 0,
  useGrouping: "always",
} as unknown as Intl.NumberFormatOptions);
const nf1 = new Intl.NumberFormat(locale, { maximumFractionDigits: 1, minimumFractionDigits: 1 });

/** En español el % va separado del número; en inglés, pegado. */
export const withPct = (n: string | number): string => (lang === "es" ? `${n} %` : `${n}%`);

/** Valor con unidad en el formato del idioma; sin dato devuelve el texto de "dato no disponible". */
export function formatMetric(v: number | null | undefined, unit: Unit): string {
  if (v === null || v === undefined || Number.isNaN(v)) return t("metric.na");
  return unit === "%" ? withPct(nf.format(v)) : `${nf.format(v)} ${unit}`;
}

/** Porcentaje con un decimal (para frames perdidos o reproyección, que suelen ser pequeños). */
export function formatPct1(v: number | null | undefined): string {
  if (v === null || v === undefined || Number.isNaN(v)) return t("metric.na");
  return withPct(nf1.format(v));
}

/** Milisegundos con un decimal. */
export function formatMs(v: number | null | undefined): string {
  if (v === null || v === undefined || Number.isNaN(v)) return t("metric.na");
  return `${nf1.format(v)} ms`;
}

/** Valor de evidencia del backend ("94.2") con los decimales del idioma ("94,2" en español). */
export function formatEvidence(raw: string): string {
  const v = Number(raw);
  return raw.trim() !== "" && Number.isFinite(v) ? nf1.format(v) : raw;
}

/** Umbrales estrictos: VRAM > 90 %, codificador > 85 %, perdidos o retraso de render de OBS > 1 %, reproyección > 10 %. */
export const THRESHOLDS: Record<AlertMetric, number> = {
  vram: 90,
  encoder: 85,
  cpu: 90,
  ram: 90,
  obsDropped: 1,
  obsRenderLag: 1,
  reprojection: 10,
};

export function alertLevel(metric: AlertMetric, v: number | null): AlertLevel {
  if (v === null || v === undefined || Number.isNaN(v)) return "na";
  return v > THRESHOLDS[metric] ? "alert" : "ok";
}

/** Duración en segundos como "45 s", "2 min 30 s" o "1 h 5 min". */
export function formatDuration(s: number): string {
  const total = Math.max(0, Math.round(s));
  const [hh, mm, ss] = [Math.floor(total / 3600), Math.floor(total / 60) % 60, total % 60];
  const parts = [hh ? `${hh} h` : "", mm ? `${mm} min` : "", ss ? `${ss} s` : ""].filter((p) => p !== "");
  return parts.length > 0 ? parts.join(" ") : "0 s";
}

/** Sustituye marcadores `{nombre}` del texto. */
export function tf(key: string, vars: Record<string, string | number>): string {
  return Object.entries(vars).reduce(
    (text, [k, v]) => text.split(`{${k}}`).join(String(v)),
    t(key),
  );
}

/** Fecha ISO al formato del idioma; si no se puede leer, "dato no disponible". */
export function formatDate(iso: string | null | undefined): string {
  if (!iso) return t("metric.na");
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? t("metric.na") : d.toLocaleString(locale);
}

const targetName = (e: Encode) => (e.target.startsWith("multi:") ? e.name : t("obsc.target." + e.target));

/** "1080p · 60 FPS; Directo principal: p4 · 8000 kbps; …" */
export function setupText(s: ObsSetup): string {
  const na = t("metric.na");
  const video = s.video ? [`${s.video.output[1]}p · ${s.video.fps ?? na} FPS`] : [];
  return [...video, ...s.encodes.map((e) => `${targetName(e)}: ${e.preset ?? na} · ${e.bitrate_kbps ?? na} kbps`)].join("; ");
}
