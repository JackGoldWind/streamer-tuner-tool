// El mismo receptor en este PC, con una base de datos de prueba: node servidor/local.mjs [puerto]
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { handle, summarise } from "./receptor.js";

/** Imita lo que se usa de D1. */
export function database(file = ":memory:") {
  const db = new DatabaseSync(file);
  db.exec(readFileSync(new URL("./esquema.sql", import.meta.url), "utf8"));
  const prepare = (sql, args = []) => ({
    bind: (...a) => prepare(sql, a),
    first: async () => db.prepare(sql).get(...args) ?? null,
    all: async () => ({ results: db.prepare(sql).all(...args) }),
    run: async () => db.prepare(sql).run(...args),
  });
  return { prepare };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = { DB: database() };
  const port = Number(process.argv[2] ?? 8787);
  createServer(async (req, res) => {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    const body = req.method === "POST" ? Buffer.concat(chunks) : undefined;
    const r = await handle(new Request(`http://127.0.0.1:${port}${req.url}`, { method: req.method, headers: req.headers, body }), env);
    if (req.method !== "GET") await summarise(env);
    res.writeHead(r.status, Object.fromEntries(r.headers));
    res.end(await r.text());
  }).listen(port, "127.0.0.1", () => console.log(`receptor de prueba en http://127.0.0.1:${port}`));
}
