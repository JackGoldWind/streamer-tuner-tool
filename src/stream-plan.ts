export type Platform = "twitch" | "youtube" | "kick";
export type Priority = "fluid" | "balanced" | "quality";

/** Lo que el usuario responde sobre cómo quiere transmitir. */
export interface Answers {
  platforms: Platform[];
  /** "auto" o la altura de la imagen. */
  height: "auto" | number;
  fps: "auto" | 30 | 60;
  /** Subida real en Mbps; `null` si no la sabe. */
  upload: number | null;
  priority: Priority;
  vr: boolean;
  vertical: boolean;
}

/** Lo que ya hay en OBS. */
export interface Current {
  canvasHeight: number;
  bitrate: number | null;
  verticalSends: number;
  verticalBitrate: number | null;
}

export interface Note {
  id: string;
  vars?: Record<string, string | number>;
}

export interface Plan {
  height: number;
  fps: 30 | 60;
  preset: string;
  tune: "hq" | "ll";
  bitrate: number;
  vertical: { preset: string; bitrate: number } | null;
  /** Subida que se usa, con audio. */
  totalMbps: number;
  /** Subida recomendable para ir con margen. */
  needMbps: number;
  /** `false`: con esa subida no sale ninguna calidad aceptable. */
  fits: boolean;
  notes: Note[];
}

/** kbps por resolución y FPS: [mínimo aceptable, aconsejado]. */
const BITRATE: Record<number, Record<30 | 60, [number, number]>> = {
  1440: { 60: [10000, 16000], 30: [8000, 12000] },
  1080: { 60: [6000, 8000], 30: [4500, 6000] },
  936: { 60: [5000, 6000], 30: [3500, 4500] },
  720: { 60: [3500, 5000], 30: [2500, 3500] },
};
export const minBitrate = (height: number, fps: 30 | 60): number => BITRATE[height]?.[fps][0] ?? Infinity;
export const HEIGHTS = [1440, 1080, 936, 720];
/** Se usa como mucho esta parte de la subida. */
const USABLE = 0.75;
const AUDIO_KBPS = 320;
/** Máximo que aconseja Twitch, y máximo para Kick. */
const TWITCH_KBPS = 6000;
const SHARED_KBPS = 8000;
const YOUTUBE_1080P60 = 12000;

const round = (kbps: number) => Math.floor(kbps / 250) * 250;

function autoHeight(a: Answers): number {
  if (a.priority === "quality") return 1080;
  // 936p solo la entienden bien Twitch y Kick; YouTube trabaja con 720p y 1080p.
  const middle = a.platforms.includes("youtube") ? 1080 : 936;
  if (a.vr) return a.priority === "fluid" ? 720 : middle;
  return a.priority === "fluid" ? middle : 1080;
}

const PRESET: Record<"vr" | "flat", Record<Priority, string>> = {
  vr: { fluid: "p2", balanced: "p3", quality: "p4" },
  flat: { fluid: "p3", balanced: "p4", quality: "p5" },
};
const VERTICAL_PRESET: Record<Priority, string> = { fluid: "p1", balanced: "p2", quality: "p3" };

/** Calcula los ajustes a partir de las respuestas. */
export function makePlan(a: Answers, cur: Current): Plan {
  const notes: Note[] = [];
  const only = (p: Platform) => a.platforms.length === 1 && a.platforms[0] === p;
  let height = Math.min(a.height === "auto" ? autoHeight(a) : a.height, cur.canvasHeight);
  // 1440p solo tiene sentido en YouTube: las demás se quedan en 1080p.
  if (height > 1080 && !only("youtube")) {
    height = 1080;
    notes.push({ id: "only_1080" });
  }
  if (!BITRATE[height]) height = HEIGHTS.find((h) => h <= height) ?? 720;
  let fps: 30 | 60 = a.fps === "auto" ? 60 : a.fps;

  const keepsMore = a.platforms.includes("twitch") && a.priority === "quality" && (cur.bitrate ?? 0) > TWITCH_KBPS;
  const cap = only("youtube") ? Infinity : a.platforms.includes("twitch") && !keepsMore ? TWITCH_KBPS : SHARED_KBPS;
  const vertical = a.vertical ? { preset: VERTICAL_PRESET[a.priority], bitrate: cur.verticalBitrate ?? 3000 } : null;
  const sends = Math.max(1, a.platforms.length);
  const verticalKbps = vertical ? cur.verticalSends * (vertical.bitrate + AUDIO_KBPS) : 0;
  const room = a.upload == null ? Infinity : (a.upload * 1000 * USABLE - verticalKbps) / sends - AUDIO_KBPS;

  // Si la subida no da, primero baja la resolución y después los FPS.
  const asked = { height, fps };
  const options: [number, 30 | 60][] = [];
  for (const f of fps === 60 ? ([60, 30] as const) : ([30] as const))
    for (const h of HEIGHTS.filter((x) => x <= height && !(x === 936 && a.platforms.includes("youtube")))) options.push([h, f]);
  const found = options.find(([h, f]) => BITRATE[h][f][0] <= Math.min(room, cap));
  const fits = found !== undefined;
  [height, fps] = found ?? options[options.length - 1];
  if (fits && (height !== asked.height || fps !== asked.fps)) notes.push({ id: "lowered", vars: { from: `${asked.height}p${asked.fps}` } });

  const wanted = only("youtube") && height === 1080 && fps === 60 ? YOUTUBE_1080P60 : BITRATE[height][fps][1];
  const bitrate = fits ? round(Math.min(wanted, cap, room)) : BITRATE[height][fps][0];

  if (!fits) notes.push({ id: "no_room" });
  if (a.upload == null) notes.push({ id: "upload_unknown" });
  if (keepsMore && bitrate > TWITCH_KBPS) notes.push({ id: "twitch_over", vars: { v: bitrate } });
  if (height === 1080 && fps === 60 && bitrate <= TWITCH_KBPS) notes.push({ id: "blocky", vars: { alt: a.platforms.includes("youtube") ? "720p" : "936p" } });
  if (a.vr) notes.push({ id: "vr" });
  if (sends > 1) notes.push({ id: "shared", vars: { n: sends } });
  if (vertical && a.vr && a.priority === "fluid") notes.push({ id: "vertical_cost" });

  const totalKbps = sends * (bitrate + AUDIO_KBPS) + verticalKbps;
  return {
    height,
    fps,
    preset: PRESET[a.vr ? "vr" : "flat"][a.priority],
    tune: a.priority === "fluid" ? "ll" : "hq",
    bitrate,
    vertical,
    totalMbps: totalKbps / 1000,
    needMbps: Math.ceil(totalKbps / 1000 / USABLE),
    fits,
    notes,
  };
}
