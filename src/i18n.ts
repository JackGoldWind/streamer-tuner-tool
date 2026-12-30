import es from "./i18n/es.json";

const strings: Record<string, string> = es;

/** Devuelve el texto en español para una clave; si falta, devuelve la propia clave. */
export function t(key: string): string {
  return strings[key] ?? key;
}
