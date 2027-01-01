import type { DiskKind, GameMods, ModCard, ModNeed, ModPlace, Packs } from "./ipc";

export type GpuKind = "rtx" | "nvidia" | "amd" | "intel" | "";

export function gpuKind(name: string | null): GpuKind {
  const n = (name ?? "").toLowerCase();
  if (/rtx/.test(n)) return "rtx";
  if (/nvidia|geforce|gtx/.test(n)) return "nvidia";
  if (/amd|radeon/.test(n)) return "amd";
  return /intel|arc/.test(n) ? "intel" : "";
}

/** Lo que mejor encaja con este PC. Solo se usa si el usuario pulsa el botón. */
export function recommended(card: ModCard, s: GameMods): Record<string, string> {
  const gpu = gpuKind(s.gpu);
  const out: Record<string, string> = {};
  for (const f of card.fields) {
    if (f.key === "upscaler" && gpu) out.upscaler = gpu === "rtx" ? "dlss" : gpu === "intel" ? "xess" : "fsr31";
    if (f.key === "peak" && s.screen?.hdr && s.screen.peak) out.peak = String(Math.min(Math.max(s.screen.peak, f.min), f.max));
  }
  return out;
}

/** Qué decir de un mod según lo que trae el juego. */
export function fits(card: ModCard, s: GameMods): "good" | "unsure" | "no_hdr" {
  if (card.id === "renodx") return s.screen?.hdr ? "good" : "no_hdr";
  if (card.id === "enabler") return s.tech.includes("dlss") ? "good" : "unsure";
  return s.tech.length ? "good" : "unsure";
}

/** Solo lo que el usuario cambió. */
export function changed(card: ModCard, values: Record<string, string>): Record<string, string> {
  return Object.fromEntries(Object.entries(values).filter(([k, v]) => card.fields.some((f) => f.key === k && f.value !== v)));
}

/** Número escrito a mano; vacío es «lo que trae el mod». */
export function readNumber(text: string, min: number, max: number): string | undefined {
  const t = text.trim();
  if (!t) return "auto";
  const n = Number(t);
  return Number.isInteger(n) && n >= min && n <= max ? String(n) : undefined;
}

const SPEED: DiskKind[] = ["network", "usb", "hdd", "ssd", "nvme"];

/** Qué avisar antes de guardar los mods ahí. */
export function placeNotes(links: boolean, w: ModPlace): string[] {
  if (!links) return ["copies"];
  const out: string[] = [];
  if (!w.symlinks) out.push(w.same ? "fixed" : "permission");
  if (w.same) return out;
  if (w.game_disk && w.mods_disk) {
    if (SPEED.indexOf(w.mods_disk) < SPEED.indexOf(w.game_disk)) out.push("slower");
  } else out.push("unknown");
  return [...out, "unplug"];
}

/** «En blanco», «En blanco 2»… el primero que no esté usado. `used`, en minúsculas. */
export function freeName(base: string, used: string[]): string {
  for (let n = 1; ; n++) {
    const name = n === 1 ? base : `${base} ${n}`;
    if (!used.includes(name.toLowerCase())) return name;
  }
}

/** ¿Está ya lo que pide un mod? `unknown`: la app no lo puede saber. */
export function needState(n: ModNeed, p: Pick<Packs, "mods" | "tools"> | null): "have" | "off" | "missing" | "unknown" {
  if (n.from === "store" || n.from === "else" || !p) return "unknown";
  if (n.from === "tool") {
    const s = p.tools.find((x) => x.id === n.tool)?.state;
    return s === "put" || s === "there" ? "have" : s === "off" ? "off" : s ? "missing" : "unknown";
  }
  const m = p.mods.filter((x) => x.source === `${n.from}/${n.id}`);
  return m.some((x) => x.on) ? "have" : m.length ? "off" : "missing";
}

/** Un añadido va después del mod que retoca: si no, el otro lo tapa. Cuántos puestos hay que bajarlo. */
export function stepsAfter(at: number, needs: ModNeed[], mods: Packs["mods"]): number {
  const me = mods[at];
  const over = mods.map((m, i) => (i > at && m.on && me.beaten_by.includes(m.name) && needs.some((n) => m.source === `${n.from}/${n.id}`) ? i - at : 0));
  return me.on ? Math.max(0, ...over) : 0;
}
