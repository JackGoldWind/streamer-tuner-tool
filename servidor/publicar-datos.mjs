// Descarga el resumen del receptor, comprueba su forma y lo deja listo para publicar en la rama `datos`.
// Uso: node servidor/publicar-datos.mjs <archivo de salida>
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const COUNTS = { modded: 0, up: 0, down: 0 };
const STREAM = ["game", "gpu", "vr", "height", "fps", "vertical", "pcs", "stable", "game_fps", "bitrate", "family", "preset", "quality", "modded", "up", "down"];
const PLAY = ["game", "gpu", "vr", "width", "height", "quality", "upscale", "framegen", "mods", "pcs", "game_fps", "game_low", "gpu_pct", "up", "down"];
const plain = (v) => v === null || typeof v === "number" || typeof v === "boolean" || (typeof v === "string" && v.length <= 80 && !/[<>\\/]/.test(v));

/** Ajustes del juego: pocos, cortos y sin nada raro. */
function settings(v) {
  if (v === null || v === undefined) return null;
  const all = typeof v === "object" && !Array.isArray(v) ? Object.entries(v) : [];
  if (!all.length || all.length > 120 || !all.every((x) => x.every((s) => typeof s === "string" && plain(s)))) throw new Error("ajustes con forma inesperada");
  return Object.fromEntries(all);
}

function table(rows, keys, min) {
  if (!Array.isArray(rows) || rows.length > 5000) throw new Error("resumen con forma inesperada");
  return rows.map((raw) => {
    const r = { ...COUNTS, ...raw };
    if (!keys.every((k) => k in r && plain(r[k])) || !(r.pcs >= min)) throw new Error("fila con forma inesperada");
    return Object.fromEntries(keys.map((k) => [k, r[k]]));
  });
}

/** Solo los campos esperados; lanza un error si el resumen no tiene la forma correcta. */
export function check(s) {
  if (s?.v !== 1 || !/^\d{4}-\d{2}-\d{2}$/.test(s.updated) || !Number.isInteger(s.pcs)) throw new Error("resumen con forma inesperada");
  return { v: 1, updated: s.updated, pcs: s.pcs, rows: table(s.rows, STREAM, 3), play: table(s.play ?? [], PLAY, 1).map((r, i) => ({ ...r, settings: settings(s.play[i].settings) })) };
}

const safe = (v) => String(v ?? "—").replace(/[|*_`[\]~#]/g, (c) => `\\${c}`);
const WORDS = {
  low: "bajos · low", medium: "medios · medium", high: "altos · high", ultra: "ultra",
  native: "nativo · native", quality: "calidad · quality", balanced: "equilibrado · balanced", performance: "rendimiento · performance",
  none: "no", textures: "texturas · textures", graphics: "gráficos · graphics", other: "otros · other",
};
const UP = { ...WORDS, ultra: "ultra rendimiento · ultra performance" };

/** La página que se ve en GitHub. */
export function page(s) {
  const by = new Map();
  for (const r of s.play) by.set(r.game, [...(by.get(r.game) ?? []), r]);
  const games = [...by].sort(([a], [b]) => a.localeCompare(b)).map(([game, rows]) => {
    const line = (r) => `| ${safe(r.gpu)} | ${r.vr ? "VR" : `${r.width}×${r.height}`} | ${WORDS[r.quality]} | ${UP[r.upscale]}${r.framegen ? " + FG" : ""} | ${WORDS[r.mods]} | **${Math.round(r.game_fps)}** | ${r.game_low === null ? "—" : Math.round(r.game_low)} | ${r.pcs} |`;
    const more = (r) => (r.settings ? `\n<details><summary>Ajustes · Settings: ${safe(r.gpu)}, ${Math.round(r.game_fps)} FPS</summary>\n\n| | |\n|---|---|\n${Object.entries(r.settings).map(([k, v]) => `| ${safe(k.replace(/^raw:/, ""))} | ${safe(v)} |`).join("\n")}\n\n</details>\n` : "");
    return `## ${safe(game)}\n\n| GPU | Pantalla · Screen | Gráficos · Graphics | Escalado · Upscaling | Mods | FPS | Mínimos · Lows | PC |\n|---|---|---|---|---|---|---|---|\n${rows.map(line).join("\n")}\n${rows.map(more).join("")}`;
  });
  return `# Resultados de la comunidad · Community results\n\nPruebas que comparten los usuarios de [Streamer Tuner Tool](https://github.com/JackGoldWind/streamer-tuner-tool). Actualizado: ${s.updated}.\n\nTests shared by Streamer Tuner Tool users. Updated: ${s.updated}.\n\n${games.join("\n") || "Todavía no hay · None yet.\n"}`;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const out = process.argv[2];
  const url = readFileSync(new URL("./direccion.txt", import.meta.url), "utf8").trim();
  if (!url) {
    console.log("Todavía no hay receptor.");
    process.exit(0);
  }
  const res = await fetch(`${url}/v1/summary`, { redirect: "error", signal: AbortSignal.timeout(20000) });
  if (!res.ok) throw new Error(`respuesta ${res.status}`);
  const next = check(await res.json());
  const lines = (rows) => `[\n${rows.map((r) => JSON.stringify(r)).join(",\n")}\n]`;
  const text = `{"v":1,"updated":"${next.updated}","pcs":${next.pcs},"rows":${lines(next.rows)},"play":${lines(next.play)}}\n`;
  const before = existsSync(out) ? readFileSync(out, "utf8") : "";
  // La fecha sola no justifica una publicación nueva.
  const same = before.replace(/"updated":"[^"]*"/, "") === text.replace(/"updated":"[^"]*"/, "");
  if (!same) writeFileSync(out, text);
  const readme = join(dirname(out), "README.md");
  if (!same || !existsSync(readme)) writeFileSync(readme, page(next));
  console.log(same ? "Sin cambios." : `${next.rows.length + next.play.length} combinaciones de ${next.pcs} equipos.`);
}
