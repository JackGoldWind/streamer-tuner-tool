import { filePreset } from "./gamefile";
import type { FileSetup, FileState, NvSetup } from "./ipc";
import { preset } from "./nvidia";

export const LOOKS = ["image", "balanced", "fluid"] as const;
export type Look = (typeof LOOKS)[number];
export interface Aim {
  /** Meta de FPS. */
  goal: number;
  /** Juega mientras transmite. */
  stream: boolean;
  vr: boolean;
}

/** Ajustes de NVIDIA recomendados. En VR no se pone límite: lo marcan las gafas. */
export function nvFor(look: Look, aim: Aim): NvSetup {
  const base = look === "image" ? preset("image", aim.goal) : look === "fluid" ? preset("fps", aim.goal) : preset("stream", aim.goal);
  return { ...base, limit: aim.stream && !aim.vr ? aim.goal : 0, ...(aim.vr ? { power: "max" } : {}) };
}

/** Ajustes del archivo del juego. `capped`: el límite ya lo pone NVIDIA y dos límites se estorban. */
export function fileFor(look: Look, s: FileState, aim: Aim, capped: boolean): FileSetup {
  const out = filePreset(look === "image" ? "high" : look === "fluid" ? "low" : aim.stream ? "stream" : "medium", s, aim.goal);
  if (capped || aim.vr) delete out.limit;
  return out;
}
