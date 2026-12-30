// Descarga el resumen del receptor, comprueba su forma y lo deja listo para publicar en la rama `datos`.
// Uso: node servidor/publicar-datos.mjs <archivo de salida>
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const KEYS = ["game", "gpu", "vr", "height", "fps", "vertical", "pcs", "stable", "game_fps", "bitrate", "family", "preset", "quality"];
const plain = (v) => v === null || typeof v === "number" || typeof v === "boolean" || (typeof v === "string" && v.length <= 80 && !/[<>\\/]/.test(v));

/** Solo los campos esperados; lanza un error si el resumen no tiene la forma correcta. */
export function check(s) {
  if (s?.v !== 1 || !/^\d{4}-\d{2}-\d{2}$/.test(s.updated) || !Number.isInteger(s.pcs) || !Array.isArray(s.rows) || s.rows.length > 5000) throw new Error("resumen con forma inesperada");
  const rows = s.rows.map((r) => {
    if (!KEYS.every((k) => k in r && plain(r[k])) || !(r.pcs >= 3)) throw new Error("fila con forma inesperada");
    return Object.fromEntries(KEYS.map((k) => [k, r[k]]));
  });
  return { v: 1, updated: s.updated, pcs: s.pcs, rows };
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
  const text = `{"v":1,"updated":"${next.updated}","pcs":${next.pcs},"rows":[\n${next.rows.map((r) => JSON.stringify(r)).join(",\n")}\n]}\n`;
  const before = existsSync(out) ? readFileSync(out, "utf8") : "";
  // La fecha sola no justifica una publicación nueva.
  const same = before.replace(/"updated":"[^"]*"/, "") === text.replace(/"updated":"[^"]*"/, "");
  if (!same) writeFileSync(out, text);
  console.log(same ? "Sin cambios." : `${next.rows.length} combinaciones de ${next.pcs} equipos.`);
}
