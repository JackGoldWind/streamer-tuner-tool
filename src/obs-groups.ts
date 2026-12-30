import type { EncoderGroup, ObsStats, OutputRef } from "./ipc";

/** Salidas que suben vídeo a internet; las demás solo guardan en el disco o en memoria. */
const UPLOADS = ["stream", "multi", "v_stream"];

export interface LiveGroup extends EncoderGroup {
  /** Salidas en marcha; vacío = este codificador no trabaja. */
  on: OutputRef[];
}

function isOn(o: OutputRef, s: ObsStats): boolean {
  switch (o.id) {
    case "stream":
      return s.streaming;
    case "record":
      return s.recording;
    case "replay":
      return s.replay_buffer === true;
    case "multi":
      return !!s.multi?.includes(o.name);
    case "v_stream":
      return !!s.vertical_streams?.includes(o.name);
    case "v_record":
      return !!s.vertical?.recording;
    case "v_replay":
      return !!s.vertical?.backtrack;
    default:
      return false;
  }
}

/** Qué codificadores trabajan ahora y para qué salidas. */
export const liveGroups = (groups: EncoderGroup[], s: ObsStats | null): LiveGroup[] =>
  groups.map((g) => ({ ...g, on: s ? g.outputs.filter((o) => isOn(o, s)) : [] }));

/** kbps de vídeo que se suben ahora: cada plataforma gasta los suyos aunque compartan codificador. */
export const uploadKbps = (live: LiveGroup[]): number =>
  live.reduce((sum, g) => sum + (g.bitrate_kbps ?? 0) * g.on.filter((o) => UPLOADS.includes(o.id)).length, 0);

const isVertical = (id: string) => id === "vertical" || id.startsWith("v_");

/** ¿Trabaja el codificador principal? ¿Y el vertical? (`vertical`: pruebas anteriores a la 0.7.0) */
export const working = (ids: string[]) => ({ main: ids.some((i) => !isVertical(i)), vertical: ids.some(isVertical) });

/** Dos pruebas con codificadores distintos en marcha no se pueden comparar sin más. */
export function sameLoad(a: string[] | null | undefined, b: string[] | null | undefined): boolean {
  if (!a || !b) return true;
  const [x, y] = [working(a), working(b)];
  return x.main === y.main && x.vertical === y.vertical;
}
