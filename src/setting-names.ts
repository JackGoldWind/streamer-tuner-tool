import type { Lang } from "./i18n";
import { SHORT, SKIP, VALUES, VERBS, WORDS, type Word } from "./setting-words";

export const GROUPS = ["image", "screen", "sound", "control", "hud", "other", "unknown"] as const;
export type Group = (typeof GROUPS)[number];
export interface Named {
  /** Cómo se enseña. */
  text: string;
  /** Cómo se llama en el archivo. */
  raw: string;
  group: Group;
  /** Palabras en inglés ya separadas, para buscar la explicación. */
  words: string;
}

const IN = " › ";
/** Ramas de un XML que dicen el nombre del ajuste; la hoja solo dice «valor». */
const LEAF = /^(graphicdetail|value|level|quality|setting)$/i;

const known = (w: string) => WORDS.has(w) || w in SHORT || w in VERBS || SKIP.has(w);
const vocabulary = new Set([...WORDS.keys()].flatMap((k) => k.split(" ")));
const piece = (w: string) => w.length > 1 && (vocabulary.has(w) || (w in SHORT && w.length > 2) || (w in VERBS && w.length > 2));

/** Parte una palabra pegada («lightshaftquality») en las menos piezas posibles; `null` si sobra algo. */
function unglue(w: string): string[] | null {
  const best: (string[] | null)[] = [[]];
  for (let end = 1; end <= w.length; end++) {
    best[end] = null;
    for (let from = Math.max(0, end - 16); from < end; from++) {
      const before = best[from];
      const part = w.slice(from, end);
      if (before && (piece(part) || /^\d+$/.test(part) || (end === w.length && from > 2 && /^[xy]$/.test(part))) && (!best[end] || before.length + 1 < best[end]!.length)) best[end] = [...before, part];
    }
  }
  return best[w.length];
}

/** `bUseVSync` → use vertical sync. Quita lo que pone el programador delante: `b`, `f`, `r_`, `sg.`… */
export function split(name: string): string[] {
  const bare = name
    .replace(/^.*\./, "")
    .replace(/_?DX1[12]$/i, "")
    .replace(/^(r|v|g|cl|con|in|win|m|p)_(?=.)/, "")
    .replace(/^(b|f|i|u|ui|s|n|k)(?=[A-Z])/, "");
  const parts = bare.replace(/V[-_]?Sync/gi, " vsync ").replace(/XeSS/gi, " xess ").replace(/FoV/g, " fov ").replace(/RayTrac(ed|ing)/gi, " raytracing ").replace(/PathTrac(ed|ing)/gi, " path tracing ").replace(/PreP/g, " pre p").replace(/UltraWide/gi, " ultra wide ").match(/[A-Z]{2,}s(?![a-z])|[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+|\d+/g) ?? [];
  const out: string[] = [];
  for (const p of parts.map((x) => x.toLowerCase())) {
    const own = known(p) || vocabulary.has(p) || /^\d+$/.test(p) ? [p] : p.length > 3 ? (unglue(p) ?? [p]) : [p];
    for (const w of own) out.push(...(SHORT[w] ?? w).split(" "));
  }
  return out;
}

type Item = { es: string; kind: Word["kind"]; known: boolean };
const WIDEST = 7;

function agree(adjective: string, kind: Word["kind"]): string {
  if (/ |^(extra|siempre|solo)$/.test(adjective)) return adjective;
  const base = kind.startsWith("f") ? adjective.replace(/o$/, "a") : adjective;
  return kind.endsWith("p") ? base + (/[aeiouáéíóú]$/.test(base) ? "s" : "es") : base;
}

/** «de» con su artículo: «calidad de las sombras», pero «calidad de DLSS». */
function of(x: { es: string; kind: Word["kind"] }): string {
  if (/^(primera|tercera) persona/.test(x.es)) return " en " + x.es;
  if (/^[A-Z0-9]|^nits|^píxeles/.test(x.es)) return " de " + x.es;
  return (x.es.startsWith("agua") ? " del " : { m: " del ", f: " de la ", mp: " de los ", fp: " de las " }[x.kind as "m"]) + x.es;
}

/** En español el orden es el contrario: «shadow quality» → «calidad de sombras». */
function spanish(words: string[]): { text: string; unknown: number; total: number } {
  const items: Item[] = [];
  let verb = "";
  for (let i = 0; i < words.length; ) {
    let n = Math.min(WIDEST, words.length - i);
    while (n > 0 && !WORDS.has(words.slice(i, i + n).join(" "))) n--;
    const w = words[i];
    const last = items[items.length - 1];
    if (n > 0) {
      const found = WORDS.get(words.slice(i, i + n).join(" "))!;
      items.push({ ...found, known: true });
    } else if (/^\d+$/.test(w)) {
      if (last) last.es += (/\d$/.test(last.es) ? "." : " ") + w;
      else items.push({ es: w, kind: "m", known: false });
    } else if (w in VERBS) verb ||= VERBS[w];
    else if (!SKIP.has(w)) items.push({ es: w, kind: "m", known: false });
    i += Math.max(n, 1);
  }
  const unknown = items.filter((x) => !x.known).length;
  const nouns: { es: string; kind: Word["kind"] }[] = [];
  let waiting: string[] = [];
  let kind: Word["kind"] = "m";
  for (const x of items) {
    if (x.kind === "a") {
      waiting.push(x.es);
      continue;
    }
    kind = x.kind;
    const es = [x.es, ...waiting.map((a) => agree(a, kind))].join(" ");
    waiting = [];
    // «AA anti aliasing» o «display screen» dicen dos veces lo mismo.
    if (nouns[0]?.es === es || (nouns[0] && es.startsWith(nouns[0].es + " "))) nouns.shift();
    nouns.unshift({ es, kind });
  }
  // Un adjetivo al final acompaña a lo último dicho.
  if (waiting.length) nouns.length ? (nouns[0].es += " " + waiting.map((a) => agree(a, kind)).join(" ")) : nouns.push({ es: waiting.join(" "), kind });
  const text = (verb ? verb + " " : "") + nouns.map((n, i) => (i ? of(n) : n.es)).join("");
  return { text, unknown, total: items.length };
}

const upper = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const CAPS = /\b(hdr|fps|dlss|fsr|amd|nvidia|taa|fxaa|msaa|smaa|hud|ui|npc|sli|xess|dlaa|cas|mlaa|ssaa)\b/g;

const IMAGE = /shadow|texture|quality|anti aliasing|aa\b|anisotropic|filter|bloom|blur|reflection|occlusion|detail|particle|grass|foliage|tree|depth of field|shader|shading|lighting|light|volumetric|fog|cloud|mesh|geometry|ray tracing|path tracing|dlss|fsr|xess|upscal|resolution sca|render|scaling|lens|vignett|film grain|aberration|decal|terrain|tessellation|water|snow|sharp|effects|streaming|frame rate|fps|frame limit|frame generation|vertical sync|reflex|lag|latency|graphics|distance|physics|crowd|specular|transluc|refraction|skin|variable rate/;
const SCREEN = /resolution|screen|window|borderless|monitor|display|refresh|hdr|brightness|contrast|gamma|gamut|saturation|nits|luminance|paper white|aspect|color|field of view|tonemap|exposure|desktop|width|height/;
const SOUND = /volume|music|sound|audio|voice|dialogue|speaker|headphone|reverb|mute|narration/;
const CONTROL = /mouse|keyboard|gamepad|\bpad\b|controller|control|joystick|stick|trigger|sensitivity|aim|vibration|dead zone|invert|gyro|camera|steering|look|turn|crouch|sprint|acceleration|lock on|\binput|touch/;
const HUD = /hud|subtitle|text|language|culture|crosshair|map\b|compass|hint|tutorial|tips|marker|indicator|menu|cursor|healthbar|interface|\bui\b|font|notification|opacity|damage|title|names|nickname|accessib|blind/;

function groupOf(w: string, numeric: boolean): Group {
  // «Volume fog» es niebla y «effect volume: HIGH» es cantidad de efectos.
  if (SOUND.test(w) && !/fog|volumetric|volume rendering|volumes/.test(w) && (numeric || !/effect/.test(w))) return "sound";
  if (/\bsave\b|autosave/.test(w)) return "other";
  if (/motion blur|depth of field|latency/.test(w)) return "image";
  if (CONTROL.test(w) && !/light control/.test(w)) return "control";
  if (/safe zone|split screen/.test(w)) return "screen";
  if (HUD.test(w) && !/shadow map|texture/.test(w)) return "hud";
  if (/^(dynamic )?resolution (size )?(x|y|width|height)|screen mode|window|resolution$|screen$/.test(w)) return "screen";
  return IMAGE.test(w) && !/screenshot|screen shot/.test(w) ? "image" : SCREEN.test(w) ? "screen" : "other";
}

/** Lo que Unity guarda igual en todos sus juegos. */
const UNITY: Record<string, [es: string, en: string, group: Group]> = {
  "Screenmanager Resolution Width": ["Ancho de la imagen", "Picture width", "screen"],
  "Screenmanager Resolution Height": ["Alto de la imagen", "Picture height", "screen"],
  "Screenmanager Resolution Use Native": ["Usar la resolución del escritorio", "Use the desktop resolution", "screen"],
  "Screenmanager Fullscreen mode": ["Modo de pantalla", "Screen mode", "screen"],
  UnityGraphicsQuality: ["Calidad general de la imagen", "Overall picture quality", "image"],
  UnitySelectMonitor: ["Monitor donde se abre", "Monitor it opens on", "screen"],
};

/** Nombre legible de un ajuste. Si no se entiende más de la mitad, se deja en inglés y se avisa. */
export function readName(key: string, value: string, lang: Lang): Named {
  const unity = UNITY[key];
  if (unity) return { text: unity[lang === "es" ? 0 : 1], raw: key, group: unity[2], words: unity[1].toLowerCase() };
  const path = key.split(IN);
  const leaf = path[path.length - 1];
  const index = /\[(\d+)\]$/.exec(leaf)?.[1];
  const parent = path.length > 1 ? path[0] : "";
  const from = parent && LEAF.test(leaf) ? parent : leaf.replace(/\[\d+\]$/, "");
  // Los juegos del motor de Capcom ponen «App» delante de todo.
  const words = split(from.replace(/^App(?=[A-Z])/, ""));
  const joined = words.join(" ");
  const es = spanish(words);
  const lost = es.total === 0 || es.unknown > 1 || es.unknown * 2 >= es.total;
  const plain = upper(joined.replace(/^(?:use|enable|is) (?=.)/, "").replace(/(?<=.) (?:enabled?|setting|option)$/, "").replace(CAPS, (x) => x.toUpperCase()));
  const extra = [parent && from !== parent ? parent.replace(/^.*[./]/, "") : "", index ? `n.º ${Number(index) + 1}` : "", /_DX11$/i.test(from) ? "DirectX 11" : ""].filter(Boolean).join(", ");
  const text = (lang === "es" && !lost ? upper(es.text) : plain || from) + (extra ? ` (${lang === "es" ? extra : extra.replace("n.º", "no.")})` : "");
  return { text, raw: leaf, group: lost ? "unknown" : groupOf(joined, /^-?[\d.]+$/.test(value)), words: joined };
}

/** Un valor escrito con palabras, traducido. Lo que no se conoce se deja igual. */
export function readValue(v: string, lang: Lang): string {
  if (!/[a-z]/i.test(v)) return v;
  // Cyberpunk guarda la clave del texto, no el texto.
  if (v.startsWith("UI-Settings-")) return readValue(v.split("-").pop()!.replace(/(\D)(\d)/, "$1 $2"), lang);
  const aniso = /aniso(?:tropic)?_?x?(\d+)x?$/i.exec(v);
  if (aniso) return aniso[1] + "×";
  const clean = (x: string) => VALUES[x.toLowerCase().replace(/[^a-z0-9]/g, "")];
  const parts = v.split("_");
  if (lang !== "es") {
    const last = clean(v) ? v : parts.length > 1 && clean(parts[parts.length - 1]) ? parts[parts.length - 1] : "";
    return last ? upper((last === last.toUpperCase() ? last.toLowerCase() : last).replace(/_/g, " ")) : v;
  }
  // `SHADOW_QUALITY_HIGH`: lo de delante es el nombre de la opción.
  return clean(v) ?? (parts.length > 2 ? (clean(parts.slice(-2).join("")) ?? clean(parts[parts.length - 1])) : parts.length > 1 ? clean(parts[1]) : undefined) ?? v;
}

/** Explicación que ya tiene la app para algo parecido, de lo más concreto a lo más general. */
const HELP: [RegExp, string][] = [
  [/sharp/, "r_sharp"], [/vertical sync/, "vsync"], [/(frame rate|fps|frame) (limit|cap)|maximum (fps|frame rate)/, "limit"], [/frame generation/, "r_framegen"], [/dlss|fsr|xess|upscal|nvidia scaling|metal fx/, "r_upscale"], [/reflex|anti lag|low latency/, "r_latency"],
  [/ray tracing|path tracing/, "rt"], [/ambient occlusion|contact shadow/, "ao"], [/global illumination/, "gi"], [/reflection/, "reflections"], [/shadow/, "shadows"], [/anisotropic/, "aniso"], [/anti aliasing|taa|fxaa|msaa|smaa|multi sample/, "aa"],
  [/motion blur|radial blur/, "blur"], [/depth of field/, "dof"], [/bloom/, "bloom"], [/lens|vignett|film grain|aberration/, "r_lens"], [/fog|volumetric|light shaft|god ray/, "fog"], [/cloud/, "clouds"], [/subsurface/, "skin"], [/mirror/, "mirrors"], [/decal/, "decals"],
  [/dynamic resolution/, "dynres"], [/resolution scal|render scale|screen percentage|image quality rate/, "scale"], [/texture|sampler/, "textures"], [/grass|foliage|tree|plant/, "foliage"], [/terrain|landscape|tessellation/, "landscape"], [/particle|effects/, "effects"], [/post process/, "post"],
  [/distance|level of detail/, "view"], [/crowd|audience|zombie/, "crowd"], [/shader|shading|material|specular|normal mapping/, "shading"], [/field of view/, "r_fov"], [/hdr|nits|paper white/, "r_hdr"], [/gamma|brightness|contrast/, "r_gamma"], [/full screen|window mode|screen mode|borderless/, "r_window"],
];
export const helpFor = (n: Named): string | null => (n.group === "image" || n.group === "screen" ? (HELP.find(([r]) => r.test(n.words))?.[1] ?? null) : null);
export const HELP_KEYS = [...new Set(HELP.map((x) => x[1]))];
