/** Cómo quiere ver la app cada uno. Se guarda en este PC. */
export const HOMES = ["library", "guide", "cockpit"] as const;
export type HomeStyle = (typeof HOMES)[number];
export const ACCENTS = ["blue", "green", "violet", "orange", "pink"] as const;
export type Accent = (typeof ACCENTS)[number];

export interface Prefs {
  home: HomeStyle;
  accent: Accent;
  /** Transmite, usa gafas: deciden qué secciones se enseñan. */
  stream: boolean;
  vr: boolean;
  /** Ya pasó por la bienvenida. */
  met: boolean;
}
const KEY = "prefs";
export const DEFAULTS: Prefs = { home: "library", accent: "blue", stream: true, vr: true, met: false };

/** Lo que no se entienda vuelve a lo normal. */
export function parsePrefs(raw: string | null): Prefs {
  let v: Partial<Prefs> = {};
  try {
    v = (JSON.parse(raw ?? "{}") as Partial<Prefs> | null) ?? {};
  } catch {
    // Guardado roto: se empieza de cero.
  }
  const flag = (k: "stream" | "vr" | "met") => (typeof v[k] === "boolean" ? v[k] : DEFAULTS[k]);
  return {
    home: HOMES.find((x) => x === v.home) ?? DEFAULTS.home,
    accent: ACCENTS.find((x) => x === v.accent) ?? DEFAULTS.accent,
    stream: flag("stream"),
    vr: flag("vr"),
    met: flag("met"),
  };
}

const watchers: ((p: Prefs) => void)[] = [];
let now: Prefs = DEFAULTS;
try {
  now = parsePrefs(localStorage.getItem(KEY));
} catch {
  // Sin almacenamiento (o en las pruebas) se usa lo normal.
}
export const prefs = (): Prefs => now;
export function setPrefs(change: Partial<Prefs>): void {
  now = { ...now, ...change };
  try {
    localStorage.setItem(KEY, JSON.stringify(now));
  } catch {
    // Sin almacenamiento solo dura hasta cerrar.
  }
  for (const f of watchers) f(now);
}
/** Avisa ahora y con cada cambio. */
export function onPrefs(f: (p: Prefs) => void): void {
  watchers.push(f);
  f(now);
}
