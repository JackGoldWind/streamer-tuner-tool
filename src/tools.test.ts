import { expect, it } from "vitest";
import es from "./i18n/es.json";
import type { ProcUsage, Role } from "./ipc";
import { averageGpu, LIMITS, review, tipsUsed } from "./tools";

const gpu = (exe: string, pct: number, vram: number, enc = 0, role: Role = "Other"): ProcUsage => ({ role, exe, gpu_3d_pct: pct, gpu_encode_pct: enc, vram_mb: vram, cpu_pct: 0, ram_mb: 0 });
const tool = (exe: string, cpu_pct: number, ram_mb: number) => ({ exe, count: 1, cpu_pct, ram_mb });

it("la media cuenta como 0 los segundos en que el programa no aparece", () => {
  const m = averageGpu([[gpu("Discord.exe", 10, 400)], []]);
  expect(m.get("discord.exe")).toMatchObject({ gpu_3d_pct: 5, vram_mb: 200 });
});

it("pone primero lo que conviene ajustar y deja fuera el juego, OBS y Windows", () => {
  const rows = review(
    [tool("Discord.exe", 1, 500), tool("wallpaper64.exe", 1, 200), tool("obs64.exe", 9, 900), tool("re4.exe", 40, 9000), tool("dwm.exe", 9, 90), tool("raro.exe", 12, 100)],
    averageGpu([[gpu("wallpaper64.exe", 8, 300), gpu("RE4.exe", 80, 6000), gpu("vrserver.exe", 9, 900, 0, "VrRuntime"), gpu("nvcontainer.exe", 0, 10, 3)]]),
    "re4.exe",
  );
  const over = Object.fromEntries(rows.map((r) => [r.name, r.over]));
  expect(over).toEqual({ "Wallpaper Engine": ["gpu"], "raro.exe": ["cpu"], "Servicios de NVIDIA": ["encoder"], Discord: [] });
  expect(rows[rows.length - 1].name).toBe("Discord");
});

it("todos los consejos y recursos tienen texto", () => {
  for (const x of tipsUsed()) expect(es).toHaveProperty([`tool.a_${x}`]);
  for (const x of Object.keys(LIMITS)) expect(es).toHaveProperty([`tool.o_${x}`]);
});
