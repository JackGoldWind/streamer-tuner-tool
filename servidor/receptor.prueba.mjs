import assert from "node:assert/strict";
import test from "node:test";
import { database } from "./local.mjs";
import { clean, handle, summarise } from "./receptor.js";

const NOW = Date.parse("2027-01-10T12:00:00Z");
const good = { rid: "0123456789abcdef", game: "RE4.exe", gpu: "RTX 3070 Ti", vram_gb: 8, cpu: "Ryzen 9 7950X3D", ram_gb: 32, headset: null, vr: false, height: 936, fps: 60, family: "nvenc", preset: "p3", bitrate: 6000, vertical: true, quality: "high", game_fps: 88.5, game_low: 70, lag: 0.1, skipped: 0, vram_pct: 80, gpu_pct: 90, minutes: 60 };
const token = (n) => n.toString(16).padStart(32, "0");
const send = (env, n, body, method = "POST", now = NOW) =>
  handle(new Request("https://x/v1/results", { method, headers: n === null ? {} : { authorization: `Bearer ${token(n)}` }, body: method === "POST" ? (typeof body === "string" ? body : JSON.stringify(body)) : undefined }), env, now);
const summary = async (env) => (await handle(new Request("https://x/v1/summary"), env, NOW)).json();

test("solo entran datos conocidos y razonables", () => {
  const r = clean({ ...good, nombre: "Ana", canal: "x" });
  assert.equal(r.game, "re4.exe");
  assert.equal("nombre" in r || "canal" in r, false);
  for (const bad of [{ game: "C:\\Users\\Ana\\re4.exe" }, { game: "<b>.exe" }, { game: "re4" }, { gpu: "http://x" }, { fps: 1e9 }, { lag: -1 }, { lag: null }, { lag: "0" }, { family: "otro" }, { preset: "p3; DROP" }, { quality: "god" }, { minutes: 0.5 }, { vr: 1 }, { rid: "x" }, { game_fps: 5000 }])
    assert.equal(clean({ ...good, ...bad }), null, JSON.stringify(bad));
  for (const bad of [null, [], "x", 3]) assert.equal(clean(bad), null);
});

test("sin clave, sin JSON o demasiado grande se rechaza", async () => {
  const env = { DB: database() };
  assert.equal((await send(env, null, good)).status, 401);
  assert.equal((await send(env, 1, "{")).status, 400);
  assert.equal((await send(env, 1, " ".repeat(5000))).status, 413);
  assert.equal((await send(env, 1, null, "PUT")).status, 405);
  assert.equal((await handle(new Request("https://x/otro"), env)).status, 404);
  const busy = { ...env, LIMIT: { limit: async () => ({ success: false }) } };
  assert.equal((await send(busy, 1, good)).status, 429);
});

test("se publica desde tres equipos, y cada uno cuenta una vez", async () => {
  const env = { DB: database() };
  for (let i = 0; i < 9; i++) await send(env, 1, { ...good, rid: i.toString(16).padStart(16, "0"), game_fps: 500 });
  await send(env, 2, { ...good, game_fps: 90, lag: 5, preset: "p5" });
  await summarise(env, NOW);
  assert.deepEqual((await summary(env)).rows, []);
  await send(env, 3, { ...good, game_fps: 80, bitrate: 8000 });
  await summarise(env, NOW);
  const s = await summary(env);
  assert.equal(s.pcs, 3);
  assert.deepEqual(s.rows, [{ game: "re4.exe", gpu: "RTX 3070 Ti", vr: false, height: 936, fps: 60, vertical: true, pcs: 3, stable: 2, game_fps: 90, bitrate: 6000, family: "nvenc", preset: "p3", quality: "high" }]);
  assert.equal(JSON.stringify(s).includes("owner"), false);
});

test("reenviar corrige, borrar quita solo lo propio y lo viejo caduca", async () => {
  const env = { DB: database() };
  const count = async () => (await env.DB.prepare("SELECT COUNT(*) AS n FROM results").first()).n;
  await send(env, 1, { ...good, quality: null });
  await send(env, 1, good);
  assert.equal(await count(), 1);
  await send(env, 2, good);
  assert.equal((await send(env, 1, null, "DELETE")).status, 204);
  assert.equal(await count(), 1);
  await summarise(env, NOW + 600 * 86400000);
  assert.equal(await count(), 0);
});

test("un equipo no puede llenar la base de datos", async () => {
  const env = { DB: database() };
  let last;
  for (let i = 0; i < 61; i++) last = await send(env, 1, { ...good, rid: i.toString(16).padStart(16, "0") });
  assert.equal(last.status, 429);
  assert.equal((await send(env, 1, good, "POST", NOW + 86400000)).status, 204);
});

test("lo que se publica en GitHub se comprueba antes", async () => {
  const { check } = await import("./publicar-datos.mjs");
  const env = { DB: database() };
  for (const n of [1, 2, 3]) await send(env, n, good);
  await summarise(env, NOW);
  const s = await summary(env);
  assert.deepEqual(check(s), s);
  assert.throws(() => check({ ...s, rows: [{ ...s.rows[0], game: "<script>" }] }));
  assert.throws(() => check({ ...s, rows: [{ ...s.rows[0], pcs: 1 }] }));
  assert.throws(() => check({ error: 1 }));
  assert.equal("extra" in check({ ...s, rows: [{ ...s.rows[0], extra: "x" }] }).rows[0], false);
});
