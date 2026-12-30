/** Valor que debe quedar elegido al recargar las opciones: el anterior si sigue, si no `fallback`. */
export function keepSelection(prev: string, values: string[], fallback: string): string {
  return values.includes(prev) ? prev : fallback;
}
