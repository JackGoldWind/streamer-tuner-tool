import assert from "node:assert/strict";
import test from "node:test";
import { database } from "./local.mjs";
import { clean, cleanPlay, handle, summarise } from "./receptor.js";

const NOW = Date.parse("2027-01-10T12:00:00Z");
const good = { rid: "0123456789abcdef", game: "RE4.exe", gpu: "RTX 3070 Ti", vram_gb: 8, cpu: "Ryzen 9 7950X3D", ram_gb: 32, headset: null, vr: false, height: 936, fps: 60, family: "nvenc", preset: "p3", bitrate: 6000, vertical: true, quality: "high", game_fps: 88.5, game_low: 70, lag: 0.1, skipped: 0, vram_pct: 80, gpu_pct: 90, minutes: 60 };
const play = { rid: "0123456789abcdef", game: "RE4.exe", gpu: "RTX 3070 Ti", vram_gb: 8, cpu: null, ram_gb: 32, headset: null, vr: false, width: 2560, height: 1440, quality: "high", upscale: "quality", framegen: false, mods: "none", game_fps: 90, game_low: 70, vram_pct: 80, gpu_pct: 97, minutes: 3 };
const PLAY_COMBO = "re4.exe|RTX 3070 Ti|0|2560|1440|high|quality|0|none";
const token = (n) => n.toString(16).padStart(32, "0");
const send = (env, n, body, method = "POST", now = NOW, to = "results") =>
  handle(new Request(`https://x/v1/${to}`, { method, headers: n === null ? {} : { authorization: `Bearer ${token(n)}` }, body: method === "POST" ? (typeof body === "string" ? body : JSON.stringify(body)) : undefined }), env, now);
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
  assert.equal((await send(env, 1, " ".repeat(17000))).status, 413);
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
  assert.deepEqual(s.rows, [{ game: "re4.exe", gpu: "RTX 3070 Ti", vr: false, height: 936, fps: 60, vertical: true, pcs: 3, stable: 2, game_fps: 90, bitrate: 6000, family: "nvenc", preset: "p3", quality: "high", modded: 0, up: 0, down: 0 }]);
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

test("solo jugar va aparte, con sus ajustes, y no se mezcla con los directos", async () => {
  for (const bad of [{ quality: null }, { upscale: null }, { mods: "gta" }, { width: 0 }, { game_fps: null }, { framegen: "no" }, { vr: true }]) assert.equal(cleanPlay({ ...play, ...bad }), null, JSON.stringify(bad));
  assert.equal(cleanPlay({ ...play, vr: true, width: 0, height: 0 }).vr, 1);
  assert.equal(cleanPlay(play).combo, PLAY_COMBO);
  const env = { DB: database() };
  for (const n of [1, 2, 3]) assert.equal((await send(env, n, { ...play, game_fps: 80 + n * 5 }, "POST", NOW, "plays")).status, 204);
  await send(env, 4, { ...play, mods: "textures", game_fps: 40 }, "POST", NOW, "plays");
  await send(env, 1, { ...good, mods: "textures" });
  await summarise(env, NOW);
  const s = await summary(env);
  assert.deepEqual([s.pcs, s.rows], [4, []]);
  assert.deepEqual(s.play, [{ game: "re4.exe", gpu: "RTX 3070 Ti", vr: false, width: 2560, height: 1440, quality: "high", upscale: "quality", framegen: false, mods: "none", pcs: 3, game_fps: 90, game_low: 70, gpu_pct: 97, up: 0, down: 0, settings: null }]);
  const { check } = await import("./publicar-datos.mjs");
  assert.deepEqual(check(s), s);
  assert.throws(() => check({ ...s, play: [{ ...s.play[0], mods: "<b>" }] }));
});

test("una opinión por equipo, solo sobre lo publicado, y se borra con lo demás", async () => {
  const env = { DB: database() };
  const vote = (n, ok, combo = PLAY_COMBO, kind = "play") => send(env, n, { kind, combo, ok }, "POST", NOW, "votes").then((r) => r.status);
  assert.equal(await vote(1, true), 400);
  for (const n of [1, 2, 3]) await send(env, n, play, "POST", NOW, "plays");
  assert.equal(await vote(1, true), 204);
  assert.equal(await vote(1, false), 204);
  assert.equal(await vote(9, true), 204);
  assert.equal(await vote(2, true, PLAY_COMBO, "stream"), 400);
  assert.equal(await vote(2, true, "x' OR 1=1 --|aaaaaa"), 400);
  const counts = async () => {
    await summarise(env, NOW);
    return (await summary(env)).play.map((r) => [r.up, r.down]);
  };
  assert.deepEqual(await counts(), [[1, 1]]);
  assert.equal((await send(env, 9, null, "DELETE")).status, 204);
  assert.deepEqual(await counts(), [[0, 1]]);
});

test("la base de datos de la 0.15 se puede ampliar sin perder nada", async () => {
  const { DatabaseSync } = await import("node:sqlite");
  const { readFileSync } = await import("node:fs");
  const read = (f) => readFileSync(new URL(f, import.meta.url), "utf8");
  const columns = (db, t) => db.prepare(`SELECT name FROM pragma_table_info('${t}')`).all().map((c) => c.name);
  const fresh = new DatabaseSync(":memory:");
  fresh.exec(read("./esquema.sql"));
  const old = new DatabaseSync(":memory:");
  old.exec(read("./esquema.sql").replace("  mods TEXT,\n  PRIMARY", "  PRIMARY").replace(/-- Pruebas de solo jugar[\s\S]*?(?=-- El último resumen)/, ""));
  assert.equal(columns(old, "results").includes("mods"), false);
  old.exec(read("./migracion-0.16.sql"));
  assert.equal(columns(old, "plays").includes("settings"), false);
  old.exec(read("./migracion-0.28.sql"));
  for (const t of ["results", "plays", "votes"]) assert.deepEqual(columns(old, t).sort(), columns(fresh, t).sort());
});

test("lo que se publica a propósito se ve con un solo equipo, y lo demás no", async () => {
  const { check, page } = await import("./publicar-datos.mjs");
  const env = { DB: database() };
  const settings = { vsync: "on", "raw:AppTextureQuality": "6" };
  const see = async () => {
    await summarise(env, NOW);
    return (await summary(env)).play.map((r) => [r.pcs, r.game_fps, r.settings]);
  };
  for (const bad of [{ settings: { a: "C:\\Users" } }, { settings: { "<b>": "1" } }, { settings: ["x"] }, { settings: { a: 1 } }, { public: "si" }]) assert.equal(cleanPlay({ ...play, ...bad }), null, JSON.stringify(bad));
  await send(env, 1, { ...play, game_fps: 50 }, "POST", NOW, "plays");
  assert.deepEqual(await see(), []);
  const mine = { ...play, game_fps: 203, public: true, settings };
  assert.equal((await send(env, 2, mine, "POST", NOW, "plays")).status, 204);
  assert.deepEqual(await see(), [[1, 203, settings]]);
  const s = await summary(env);
  assert.deepEqual(check(s), s);
  assert.match(page(check(s)), /## re4\.exe[\s\S]*\*\*203\*\*[\s\S]*AppTextureQuality \| 6/);
  assert.throws(() => check({ ...s, play: [{ ...s.play[0], settings: { a: "<script>" } }] }));
  assert.equal((await send(env, 1, { kind: "play", combo: PLAY_COMBO, ok: true }, "POST", NOW, "votes")).status, 204);
  await send(env, 3, play, "POST", NOW, "plays");
  assert.deepEqual(await see(), [[3, 90, settings]]);
  // Dejar de publicarlo lo quita.
  for (const n of [1, 3]) await send(env, n, null, "DELETE");
  await send(env, 2, { ...mine, public: false, settings: null }, "POST", NOW, "plays");
  assert.deepEqual(await see(), []);
});
