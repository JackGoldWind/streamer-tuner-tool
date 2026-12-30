// Receptor de resultados (Cloudflare Workers + D1). Guarda lo que la app envía con permiso del usuario
// y publica solo resúmenes de al menos MIN_PCS equipos.

const MIN_PCS = 3;
const MAX_BODY = 4096;
const MAX_PER_DAY = 60;
const MAX_COMBOS = 4000;
const KEEP_DAYS = 540;

const FAMILIES = ["nvenc", "amf", "qsv", "x264"];
const QUALITIES = ["low", "medium", "high", "ultra"];
const HEADSET = /^[a-z0-9_-]{1,24}$/;
const PRESET = /^[A-Za-z0-9]{1,16}$/;
// Letras, números y poca puntuación: ni rutas, ni enlaces, ni etiquetas.
const GAME = /^[\p{L}\p{N} _.+'()&!-]{1,60}\.exe$/u;
const HARDWARE = /^[\p{L}\p{N} .()+-]{2,48}$/u;

const text = (v, re) => (typeof v === "string" && re.test(v) ? v : undefined);
const number = (v, min, max) => (typeof v === "number" && Number.isFinite(v) && v >= min && v <= max ? v : undefined);
const whole = (v, min, max) => (Number.isInteger(v) ? number(v, min, max) : undefined);
const oneOf = (v, list) => (list.includes(v) ? v : undefined);
const flag = (v) => (typeof v === "boolean" ? Number(v) : undefined);
const optional = (v, check) => (v === null || v === undefined ? null : check(v));

/** Se copian solo los campos conocidos y válidos. `null` si algo no cuadra. */
export function clean(b) {
  if (!b || typeof b !== "object" || Array.isArray(b)) return null;
  const r = {
    rid: text(b.rid, /^[0-9a-f]{16}$/),
    game: text(b.game, GAME)?.toLowerCase(),
    gpu: text(b.gpu, HARDWARE),
    vram_gb: optional(b.vram_gb, (v) => whole(v, 0, 256)),
    cpu: optional(b.cpu, (v) => text(v, HARDWARE)),
    ram_gb: optional(b.ram_gb, (v) => whole(v, 1, 2048)),
    headset: optional(b.headset, (v) => text(v, HEADSET)),
    vr: flag(b.vr),
    height: whole(b.height, 240, 4320),
    fps: whole(b.fps, 10, 240),
    family: oneOf(b.family, FAMILIES),
    preset: optional(b.preset, (v) => text(v, PRESET)),
    bitrate: optional(b.bitrate, (v) => whole(v, 200, 100000)),
    vertical: flag(b.vertical),
    quality: optional(b.quality, (v) => oneOf(v, QUALITIES)),
    game_fps: optional(b.game_fps, (v) => number(v, 1, 1000)),
    game_low: optional(b.game_low, (v) => number(v, 0, 1000)),
    lag: number(b.lag, 0, 100),
    skipped: number(b.skipped, 0, 100),
    vram_pct: optional(b.vram_pct, (v) => number(v, 0, 100)),
    gpu_pct: optional(b.gpu_pct, (v) => number(v, 0, 100)),
    minutes: whole(b.minutes, 2, 1440),
  };
  if (Object.values(r).includes(undefined)) return null;
  // Estable: OBS dibujó y codificó a tiempo. La conexión no cuenta: no depende del equipo.
  r.stable = Number(r.lag <= 1 && r.skipped <= 1);
  r.combo = [r.game, r.gpu, r.vr, r.height, r.fps, r.vertical].join("|");
  return r;
}

async function ownerOf(request) {
  const token = /^Bearer ([0-9a-f]{32})$/.exec(request.headers.get("authorization") ?? "")?.[1];
  if (!token) return null;
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token));
  return [...new Uint8Array(hash)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

const reply = (status, body = null) => new Response(body, { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" } });
const dayOf = (now) => new Date(now).toISOString().slice(0, 10);

async function save(request, env, owner, now) {
  const raw = await request.text();
  if (raw.length > MAX_BODY) return reply(413);
  let r = null;
  try {
    r = clean(JSON.parse(raw));
  } catch {
    // No es JSON.
  }
  if (!r) return reply(400);
  const day = dayOf(now);
  const { n } = await env.DB.prepare("SELECT COUNT(*) AS n FROM results WHERE owner = ? AND day = ? AND rid <> ?").bind(owner, day, r.rid).first();
  if (n >= MAX_PER_DAY) return reply(429);
  const row = { owner, day, ...r };
  const keys = Object.keys(row);
  await env.DB.prepare(`INSERT OR REPLACE INTO results (${keys.join(", ")}) VALUES (${keys.map(() => "?").join(", ")})`).bind(...Object.values(row)).run();
  return reply(204);
}

// De cada equipo y combinación cuenta solo lo último; medianas, para que un dato raro no pese.
const SUMMARY = `
WITH ranked AS (SELECT *, ROW_NUMBER() OVER (PARTITION BY combo, owner ORDER BY day DESC, rowid DESC) AS k FROM results),
one AS (SELECT * FROM ranked WHERE k = 1),
base AS (SELECT combo, game, gpu, vr, height, fps, vertical, COUNT(*) AS pcs, SUM(stable) AS stable FROM one GROUP BY combo HAVING COUNT(*) >= ${MIN_PCS}),
f AS (SELECT combo, game_fps AS v, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY game_fps) AS i, COUNT(*) OVER (PARTITION BY combo) AS n FROM one WHERE game_fps IS NOT NULL),
b AS (SELECT combo, bitrate AS v, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY bitrate) AS i, COUNT(*) OVER (PARTITION BY combo) AS n FROM one WHERE bitrate IS NOT NULL),
p AS (SELECT combo, family, preset, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY SUM(stable) DESC, COUNT(*) DESC, family, preset) AS i FROM one WHERE preset IS NOT NULL GROUP BY combo, family, preset),
q AS (SELECT combo, quality, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY COUNT(*) DESC, quality) AS i FROM one WHERE quality IS NOT NULL GROUP BY combo, quality)
SELECT base.game, base.gpu, base.vr, base.height, base.fps, base.vertical, base.pcs, base.stable,
  (SELECT ROUND(AVG(v)) FROM f WHERE f.combo = base.combo AND i IN ((n + 1) / 2, (n + 2) / 2)) AS game_fps,
  (SELECT ROUND(AVG(v)) FROM b WHERE b.combo = base.combo AND i IN ((n + 1) / 2, (n + 2) / 2)) AS bitrate,
  (SELECT family FROM p WHERE p.combo = base.combo AND i = 1) AS family,
  (SELECT preset FROM p WHERE p.combo = base.combo AND i = 1) AS preset,
  (SELECT quality FROM q WHERE q.combo = base.combo AND i = 1) AS quality
FROM base ORDER BY base.pcs DESC, base.combo LIMIT ${MAX_COMBOS}`;

/** Borra lo antiguo y guarda el resumen que se publica. */
export async function summarise(env, now = Date.now()) {
  await env.DB.prepare("DELETE FROM results WHERE day < ?").bind(dayOf(now - KEEP_DAYS * 86400000)).run();
  const { results } = await env.DB.prepare(SUMMARY).all();
  const { n } = await env.DB.prepare("SELECT COUNT(DISTINCT owner) AS n FROM results").first();
  const rows = results.map((r) => ({ ...r, vr: r.vr === 1, vertical: r.vertical === 1 }));
  const body = JSON.stringify({ v: 1, updated: dayOf(now), pcs: n, rows });
  await env.DB.prepare("INSERT OR REPLACE INTO summary (id, body) VALUES (1, ?)").bind(body).run();
}

export async function handle(request, env, now = Date.now()) {
  const { pathname } = new URL(request.url);
  if (pathname === "/v1/summary" && request.method === "GET") {
    const row = await env.DB.prepare("SELECT body FROM summary WHERE id = 1").first();
    return reply(200, row?.body ?? JSON.stringify({ v: 1, updated: dayOf(now), pcs: 0, rows: [] }));
  }
  if (pathname !== "/v1/results") return reply(404);
  if (env.LIMIT) {
    // La dirección solo se usa aquí para frenar abusos: no se guarda ni se escribe en ningún registro.
    const { success } = await env.LIMIT.limit({ key: request.headers.get("cf-connecting-ip") ?? "?" });
    if (!success) return reply(429);
  }
  const owner = await ownerOf(request);
  if (!owner) return reply(401);
  if (request.method === "POST") return save(request, env, owner, now);
  if (request.method === "DELETE") {
    await env.DB.prepare("DELETE FROM results WHERE owner = ?").bind(owner).run();
    return reply(204);
  }
  return reply(405);
}

export default {
  fetch: (request, env) => handle(request, env),
  scheduled: (_event, env, ctx) => ctx.waitUntil(summarise(env)),
};
