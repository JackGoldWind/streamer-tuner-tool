import type { ModItem, ModSheet } from "./ipc";
import { lang } from "./i18n";
import spanish from "./i18n/mod-es.json";
import opti from "./i18n/opti-es.json";

const WORDS = spanish as Record<string, string>;

/** El texto que escribió el autor del mod, traducido si se conoce. */
export function modText(s: string, to: string = lang): string {
  if (to !== "es") return s;
  const slot = /^Slot_(\d+)$/.exec(s);
  return slot ? `Hueco ${slot[1]}` : (WORDS[s] ?? s);
}

/** Los ajustes de OptiScaler que entiende cualquiera; los demás van plegados. */
const KNOWN = opti as Record<string, string[]>;
const split = (s: string) => s.replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2");

/** OptiScaler no pone nombre a sus ajustes, solo los explica en inglés. */
export function optiText(i: ModItem, to: string = lang): { name: string; help: string } {
  const k = KNOWN[i.key];
  return k && to === "es" ? { name: k[0]!, help: k[1]! } : { name: split(i.name), help: i.help };
}
export const optiRare = (i: ModItem): boolean => !(i.key in KNOWN);

/** Registros y volcados: solo le sirven a quien hace mods. */
export const technical = (i: ModItem): boolean => /[Dd]ebug|Dump|Log(?![a-z])|Logging|Print|Binder|HotReload|DevMode|Developer/.test(i.key);

export const valid = (i: ModItem, s: string): boolean => {
  if (s === "auto" && i.normal === "auto") return true;
  if (i.kind === "int" || i.kind === "float") {
    const n = Number(s);
    return s.trim() === s && s !== "" && /^-?\d+(\.\d+)?$/.test(s) && (i.kind === "float" || Number.isSafeInteger(n) && !s.includes(".")) && (i.min === null || n >= i.min) && (i.max === null || n <= i.max);
  }
  if (i.kind === "bool") return s === "true" || s === "false";
  return i.kind === "choice" ? i.options.some((o) => o.value === s) : s.length <= 2000;
};

/** Lo que cambió respecto a lo guardado. */
export const edits = (p: ModSheet, draft: Record<string, string>): Record<string, string> => Object.fromEntries(p.items.filter((i) => i.key in draft && draft[i.key] !== i.value).map((i) => [i.key, draft[i.key]!]));

const byte = (i: ModItem) => i.kind === "int" && i.min === 0 && i.max === 255 && /^\d+$/.test(i.value) && Number(i.value) < 256;

/** Un ajuste, o tres seguidos que son un color: rojo, verde y azul. */
export function rows(items: ModItem[]): ModItem[][] {
  const out: ModItem[][] = [];
  for (let n = 0; n < items.length; n++) {
    const three = items.slice(n, n + 3);
    const stem = (i: ModItem) => i.key.slice(0, -1);
    if (three.length === 3 && three.every((i, k) => byte(i) && i.key.endsWith("RGB"[k]!) && stem(i) === stem(three[0]!))) {
      out.push(three);
      n += 2;
    } else out.push([items[n]!]);
  }
  return out;
}

export const toHex = (v: string[]): string => "#" + v.map((n) => Number(n).toString(16).padStart(2, "0")).join("");
export const fromHex = (s: string): string[] => [1, 3, 5].map((n) => String(parseInt(s.slice(n, n + 2), 16)));

/** Por temas, en el orden en que los puso el autor. */
export function groups(items: ModItem[]): [string, ModItem[]][] {
  const all = new Map<string, ModItem[]>();
  for (const i of items) all.set(i.group, [...(all.get(i.group) ?? []), i]);
  return [...all];
}
