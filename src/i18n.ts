import en from "./i18n/en.json";
import es from "./i18n/es.json";

export type Lang = "es" | "en";
const KEY = "lang";
const STRINGS: Record<Lang, Record<string, string>> = { es, en };

/** El que eligió el usuario; si no eligió, español en un Windows en español e inglés en los demás. */
export function pickLang(saved: string | null, system: string): Lang {
  if (saved === "es" || saved === "en") return saved;
  return /^es\b/i.test(system) ? "es" : "en";
}

function current(): Lang {
  // Sin ventana (en las pruebas) se usa el español, que es el texto de referencia.
  if (typeof localStorage === "undefined") return "es";
  try {
    return pickLang(localStorage.getItem(KEY), navigator.language);
  } catch {
    return pickLang(null, navigator.language);
  }
}

/** Fijo mientras la ventana está cargada: cambiarlo la recarga. */
export const lang: Lang = current();
/** Formato de números y fechas. En inglés se respeta el del sistema si es otra variante del inglés. */
export const locale = lang === "es" ? "es-ES" : typeof navigator !== "undefined" && /^en-/i.test(navigator.language) ? navigator.language : "en-US";

export function setLang(next: Lang): void {
  localStorage.setItem(KEY, next);
  location.reload();
}

/** Idioma que hay que poner porque se eligió otro al instalar; lo cambiado después en la app se respeta. */
export function langFromInstaller(chosen: Lang | null, seen: string | null, now: Lang): Lang | null {
  return chosen && chosen !== seen && chosen !== now ? chosen : null;
}

/** Devuelve el texto de una clave en el idioma elegido; si falta, en español; si tampoco está, la propia clave. */
export function t(key: string): string {
  return STRINGS[lang][key] ?? STRINGS.es[key] ?? key;
}
