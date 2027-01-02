import { rawName } from "./gamefile";
import type { FileField, FileSetup } from "./ipc";

/** Lo que se ve primero de un archivo de ajustes: tamaño de la imagen, modo de pantalla y escalado. */
export interface Screen {
  /** Ancho y alto en dos ajustes, o los dos en uno. */
  size: { w: string; h: string } | { one: string } | null;
  modes: string[];
  scales: string[];
}

const PAIRS = [
  ["resolutionsizex", "resolutionsizey"],
  ["screenmanagerresolutionwidth", "screenmanagerresolutionheight"],
  ["resolutionwidth", "resolutionheight"],
  ["resolutionx", "resolutiony"],
  ["resx", "resy"],
  ["renderingwidth", "renderingheight"],
  ["screenwidth", "screenheight"],
  ["fullscreenwidth", "fullscreenheight"],
  ["displaywidth", "displayheight"],
  ["isizew", "isizeh"],
  ["renderwidth", "renderheight"],
  ["windowwidth", "windowheight"],
  ["width", "height"],
];
const ONE = /^(screen|display|window|fullscreen)?resolution$/;
const TWO_NUMBERS = /^(\d{3,5})(\s?[x ]\s?)(\d{3,5})/i;
const MODE = /^(preferred)?(screenmanager)?(fullscreen(mode)?|screenmode|window(ed)?mode|displaymode|borderless|windowed)$/;
const SCALE = /dlss|fsr|xess|upscal|resolutionscal|renderscale|superresolution|^screenpercentage$|framegen|dynamicresolution/;
const NOT_SCALE = /mobile|shadow|reflect|drawtime|numframes|speed$|aggressive|upscalescreenpercentage|default/;
/** «Usar la resolución del escritorio»: encendido, el juego no hace caso a la elegida. */
const NATIVE = /^(screenmanagerresolutionusenative|busedesktopresolutionforfullscreen|usedesktopresolution|usenativeresolution)$/;
const MAX_SCALES = 14;

const COMMON = [[1280, 720], [1280, 800], [1366, 768], [1600, 900], [1920, 1080], [1920, 1200], [2560, 1080], [2560, 1440], [2560, 1600], [3440, 1440], [3840, 1600], [3840, 2160], [5120, 1440], [5120, 2160]];

const IN = " › ";
const split = (key: string) => {
  const raw = rawName(key) ?? key;
  const at = raw.lastIndexOf(IN);
  const leaf = raw.slice(at < 0 ? 0 : at + IN.length).toLowerCase();
  return { section: raw.slice(0, Math.max(at, 0)), leaf: leaf.replace(/^(r|v|g|cl)_/, "").replace(/[^a-z0-9]/g, "") };
};

export function screenOf(fields: FileField[]): Screen {
  const all = fields.map((f) => ({ f, ...split(f.key) }));
  const pixels = (v: string) => /^\d+(\.0+)?$/.test(v) && (Number(v) >= 200 || Number(v) === 0);
  let size: Screen["size"] = null;
  for (const [a, b] of PAIRS) {
    const w = all.find((x) => x.leaf === a && pixels(x.f.value));
    const h = w && all.find((x) => x.leaf === b && x.section === w.section && pixels(x.f.value));
    if (w && h) {
      size = { w: w.f.key, h: h.f.key };
      break;
    }
  }
  const one = size ? null : all.find((x) => ONE.test(x.leaf) && TWO_NUMBERS.test(x.f.value));
  if (one) size = { one: one.f.key };
  const raws = all.filter((x) => rawName(x.f.key) !== null);
  return {
    size,
    modes: raws.filter((x) => MODE.test(x.leaf)).map((x) => x.f.key),
    scales: [...all.filter((x) => x.f.key === "scale" || x.f.key === "dynres"), ...raws.filter((x) => SCALE.test(x.leaf) && !NOT_SCALE.test(x.leaf))].map((x) => x.f.key).slice(0, MAX_SCALES),
  };
}

/** `1920x1080`, o `null` si el juego usa la del escritorio. */
export function sizeNow(s: Screen, values: FileSetup): string | null {
  if (!s.size) return null;
  if ("one" in s.size) {
    const m = TWO_NUMBERS.exec(values[s.size.one]);
    return m && `${m[1]}x${m[3]}`;
  }
  const [w, h] = [Number(values[s.size.w]), Number(values[s.size.h])];
  return w > 0 && h > 0 ? `${w}x${h}` : null;
}

/** Los ajustes que hay que cambiar juntos para jugar a ese tamaño. */
export function withSize(s: Screen, fields: FileField[], values: FileSetup, size: string): FileSetup {
  const m = /^(\d+)x(\d+)$/.exec(size);
  if (!s.size || !m) return {};
  const out: FileSetup = {};
  if ("one" in s.size) out[s.size.one] = values[s.size.one].replace(TWO_NUMBERS, (_, _w, x) => m[1] + x + m[2]);
  else {
    const like = (old: string, n: string) => (old.includes(".") ? n + old.slice(old.indexOf(".")).replace(/\d/g, "0") : n);
    out[s.size.w] = like(values[s.size.w], m[1]);
    out[s.size.h] = like(values[s.size.h], m[2]);
  }
  for (const f of fields) if (NATIVE.test(split(f.key).leaf)) out[f.key] = f.options.includes("off") ? "off" : "0";
  return out;
}

/** De mayor a menor, sin pasarse de la pantalla. Primero la suya. */
export function sizes(monitor: { w: number; h: number }, now: string | null): string[] {
  const fit = COMMON.filter(([w, h]) => w <= monitor.w && h <= monitor.h && Math.abs(w / h - monitor.w / monitor.h) < 0.03);
  const list = [[monitor.w, monitor.h], ...fit.reverse()].map(([w, h]) => `${w}x${h}`);
  return [...new Set(now ? [...list, now] : list)];
}
