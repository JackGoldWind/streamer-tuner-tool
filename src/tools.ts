import { t } from "./i18n";
import type { ProcUsage, Tool } from "./ipc";

/** Programa conocido. El consejo sale de `tool.a_<tip>`. */
interface Known {
  name: string;
  tip: string;
}
const known = (name: string, tip: string): Known => ({ name, tip });
const BROWSER = "browser";
const CATALOG: Record<string, Known> = {
  "discord.exe": known("Discord", "chat"),
  "vesktop.exe": known("Vesktop", "chat"),
  "chrome.exe": known("Chrome", BROWSER),
  "msedge.exe": known("Edge", BROWSER),
  "firefox.exe": known("Firefox", BROWSER),
  "brave.exe": known("Brave", BROWSER),
  "opera.exe": known("Opera", BROWSER),
  "streamer.bot.exe": known("Streamer.bot", "bot"),
  "speaker.bot.exe": known("Speaker.bot", "bot"),
  "mixitup.exe": known("Mix It Up", "bot"),
  "tikfinity.exe": known("TikFinity", "alerts"),
  "socialstream.exe": known("Social Stream", "alerts"),
  "obs-browser-page.exe": known(t("tool.n_obs_web"), "browser_source"),
  "elgato.wavelink.exe": known("Wave Link", "audio"),
  "streamlabs obs.exe": known("Streamlabs", "second_obs"),
  "elgato wave link.exe": known("Wave Link", "audio"),
  "wavelink.exe": known("Wave Link", "audio"),
  "voicemod.exe": known("Voicemod", "audio"),
  "nvidia broadcast.exe": known("NVIDIA Broadcast", "broadcast"),
  "nvidia overlay.exe": known(t("tool.n_nv_rec"), "shadowplay"),
  "nvcontainer.exe": known(t("tool.n_nv_services"), "shadowplay"),
  "gamebar.exe": known("Xbox Game Bar", "gamebar"),
  "streamdeck.exe": known("Stream Deck", "deck"),
  "steamwebhelper.exe": known(t("tool.n_steam"), "steam"),
  "epicgameslauncher.exe": known("Epic Games", "launcher"),
  "epicwebhelper.exe": known(t("tool.n_epic"), "launcher"),
  "spotify.exe": known("Spotify", "spotify"),
  "wallpaper32.exe": known("Wallpaper Engine", "wallpaper"),
  "wallpaper64.exe": known("Wallpaper Engine", "wallpaper"),
  "icue.exe": known("iCUE", "rgb"),
  "armourycrate.exe": known("Armoury Crate", "rgb"),
  "lghub.exe": known("Logitech G HUB", "rgb"),
  "razer synapse 3.exe": known("Razer Synapse", "rgb"),
  "vtube studio.exe": known("VTube Studio", "avatar"),
  "cephtmlengine.exe": known(t("tool.n_adobe"), "adobe"),
  "adobe premiere pro.exe": known("Premiere Pro", "adobe"),
  "ollama.exe": known(t("tool.n_ollama"), "ai"),
  "ollama app.exe": known(t("tool.n_ollama"), "ai"),
  "llama-server.exe": known(t("tool.n_ai"), "ai"),
  "python.exe": known("Python", "ai"),
  "docker desktop.exe": known("Docker", "docker"),
  "vmmemwsl.exe": known("Docker / WSL", "docker"),
  "vmmem.exe": known("Docker / WSL", "docker"),
  "msmpeng.exe": known(t("tool.n_antivirus"), "antivirus"),
  "claude.exe": known("Claude", "generic"),
  "code.exe": known("VS Code", "generic"),
};
/** Piezas de Windows y la propia app: no se pueden ajustar. */
const HIDDEN = new Set([
  "", "system", "registry", "memory compression", "memcompression", "secure system", "idle", "system idle process", "svchost.exe", "csrss.exe", "dwm.exe",
  "explorer.exe", "services.exe", "lsass.exe", "wininit.exe", "winlogon.exe", "fontdrvhost.exe", "searchhost.exe", "sihost.exe",
  "runtimebroker.exe", "shellexperiencehost.exe", "startmenuexperiencehost.exe", "textinputhost.exe", "audiodg.exe",
  "streamer-tuner-tool.exe", "stuttometer.exe", "stuttometer_gui.exe",
]);

export const isHidden = (exe: string) => HIDDEN.has(exe.toLowerCase());
/** Nombre conocido, o el del archivo sin «.exe». */
export const toolName = (exe: string) => CATALOG[exe.toLowerCase()]?.name ?? exe.replace(/\.exe$/i, "");

/** Desde aquí un programa quita recursos que el juego o OBS notan. */
export const LIMITS = { gpu: 5, encoder: 1, vram: 700, cpu: 5, ram: 3000 } as const;
export type Resource = keyof typeof LIMITS;

export interface ToolRow {
  exe: string;
  name: string;
  tip: string;
  gpu: number;
  encoder: number;
  vram: number;
  cpu: number;
  ram: number;
  /** En qué se pasa; vacío = va bien. */
  over: Resource[];
}

/** Media de varias lecturas de la gráfica, por exe en minúsculas. Donde no aparece, cuenta 0. */
export function averageGpu(reads: ProcUsage[][]): Map<string, ProcUsage> {
  const out = new Map<string, ProcUsage>();
  for (const read of reads)
    for (const p of read) {
      const k = p.exe.toLowerCase();
      const a = out.get(k) ?? { ...p, gpu_3d_pct: 0, gpu_encode_pct: 0, vram_mb: 0 };
      a.gpu_3d_pct += p.gpu_3d_pct / reads.length;
      a.gpu_encode_pct += p.gpu_encode_pct / reads.length;
      a.vram_mb += p.vram_mb / reads.length;
      out.set(k, a);
    }
  return out;
}

/** Programas ajenos al juego y a OBS; primero los que conviene ajustar. */
export function review(tools: Tool[], gpu: Map<string, ProcUsage>, game: string | null): ToolRow[] {
  const byExe = new Map(tools.map((x) => [x.exe.toLowerCase(), x]));
  const rows: ToolRow[] = [];
  for (const k of new Set([...byExe.keys(), ...gpu.keys()])) {
    const g = gpu.get(k);
    if (HIDDEN.has(k) || k === game?.toLowerCase() || k === "obs64.exe" || (g && g.role !== "Other")) continue;
    const x = byExe.get(k);
    const exe = x?.exe ?? g?.exe ?? k;
    const row: ToolRow = {
      exe,
      name: CATALOG[k]?.name ?? exe,
      tip: CATALOG[k]?.tip ?? "generic",
      gpu: g?.gpu_3d_pct ?? 0,
      encoder: g?.gpu_encode_pct ?? 0,
      vram: g?.vram_mb ?? 0,
      cpu: x?.cpu_pct ?? g?.cpu_pct ?? 0,
      ram: x?.ram_mb ?? g?.ram_mb ?? 0,
      over: [],
    };
    row.over = (Object.keys(LIMITS) as Resource[]).filter((r) => row[r] >= LIMITS[r]);
    rows.push(row);
  }
  const weight = (r: ToolRow) => (Object.keys(LIMITS) as Resource[]).reduce((s, k) => s + r[k] / LIMITS[k], 0);
  return rows.sort((a, b) => Number(b.over.length > 0) - Number(a.over.length > 0) || weight(b) - weight(a));
}
export const tipsUsed = () => [...new Set(["generic", ...Object.values(CATALOG).map((k) => k.tip)])];
