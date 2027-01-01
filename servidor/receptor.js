// Receptor de resultados (Cloudflare Workers + D1). Guarda lo que la app envía con permiso del usuario
// y publica resúmenes de al menos MIN_PCS equipos, además de las pruebas que alguien publica a propósito.

const MIN_PCS = 3;
const MAX_BODY = 16384;
const MAX_PER_DAY = 60;
const MAX_SETTINGS = 120;
const MAX_COMBOS = 4000;
const KEEP_DAYS = 540;
const TABLES = ["results", "plays", "votes"];

const FAMILIES = ["nvenc", "amf", "qsv", "x264"];
const QUALITIES = ["low", "medium", "high", "ultra"];
const UPSCALES = ["native", "quality", "balanced", "performance", "ultra"];
const MODS = ["none", "textures", "graphics", "performance", "other"];
const COMBO = /^[\p{L}\p{N} _.+'()&!|-]{10,240}$/u;
const HEADSET = /^[a-z0-9_-]{1,24}$/;
const PRESET = /^[A-Za-z0-9]{1,16}$/;
// Letras, números y poca puntuación: ni rutas, ni enlaces, ni etiquetas.
const GAME = /^[\p{L}\p{N} _.+'()&!-]{1,60}\.exe$/u;
// Un ajuste del juego: nombre y valor cortos, sin rutas, enlaces ni etiquetas.
const SETTING = /^[\p{L}\p{N} _.:()+›-]{1,80}$/u;
const SETTING_VALUE = /^[\p{L}\p{N} _.:+%-]{1,32}$/u;
const HARDWARE = /^[\p{L}\p{N} .()+-]{2,48}$/u;

const text = (v, re) => (typeof v === "string" && re.test(v) ? v : undefined);
const number = (v, min, max) => (typeof v === "number" && Number.isFinite(v) && v >= min && v <= max ? v : undefined);
const whole = (v, min, max) => (Number.isInteger(v) ? number(v, min, max) : undefined);
const oneOf = (v, list) => (list.includes(v) ? v : undefined);
const flag = (v) => (typeof v === "boolean" ? Number(v) : undefined);
const optional = (v, check) => (v === null || v === undefined ? null : check(v));

const object = (b) => b !== null && typeof b === "object" && !Array.isArray(b);
const complete = (r) => !Object.values(r).includes(undefined);

/** Ajustes del juego, guardados como texto JSON. */
const settings = (v) => {
  if (!object(v)) return undefined;
  const all = Object.entries(v);
  const fine = all.length <= MAX_SETTINGS && all.every(([k, x]) => text(k, SETTING) && text(x, SETTING_VALUE));
  return fine ? JSON.stringify(v) : undefined;
};

/** Lo común a las dos clases de resultado. */
const machine = (b) => ({
  rid: text(b.rid, /^[0-9a-f]{16}$/),
  game: text(b.game, GAME)?.toLowerCase(),
  gpu: text(b.gpu, HARDWARE),
  vram_gb: optional(b.vram_gb, (v) => whole(v, 0, 256)),
  cpu: optional(b.cpu, (v) => text(v, HARDWARE)),
  ram_gb: optional(b.ram_gb, (v) => whole(v, 1, 2048)),
  headset: optional(b.headset, (v) => text(v, HEADSET)),
  vr: flag(b.vr),
  vram_pct: optional(b.vram_pct, (v) => number(v, 0, 100)),
  gpu_pct: optional(b.gpu_pct, (v) => number(v, 0, 100)),
  minutes: whole(b.minutes, 2, 1440),
});

/** Jugar y transmitir. Se copian solo los campos conocidos y válidos. `null` si algo no cuadra. */
export function clean(b) {
  if (!object(b)) return null;
  const r = {
    ...machine(b),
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
    // Lo envían las versiones desde la 0.16.
    mods: optional(b.mods, (v) => oneOf(v, MODS)),
  };
  if (!complete(r)) return null;
  // Estable: OBS dibujó y codificó a tiempo. La conexión no cuenta: no depende del equipo.
  r.stable = Number(r.lag <= 1 && r.skipped <= 1);
  r.combo = [r.game, r.gpu, r.vr, r.height, r.fps, r.vertical].join("|");
  return r;
}

/** Solo jugar. Sin gráficos, escalado y mods no se puede comparar, así que son obligatorios. */
export function cleanPlay(b) {
  if (!object(b)) return null;
  const r = {
    ...machine(b),
    // En VR no se sabe la resolución de las gafas: va como 0.
    width: whole(b.width, 0, 15360),
    height: whole(b.height, 0, 8640),
    quality: oneOf(b.quality, QUALITIES),
    upscale: oneOf(b.upscale, UPSCALES),
    framegen: flag(b.framegen),
    mods: oneOf(b.mods, MODS),
    game_fps: number(b.game_fps, 1, 1000),
    game_low: optional(b.game_low, (v) => number(v, 0, 1000)),
    // Desde la 0.28.3: el usuario pulsó «Publicar» en esta prueba.
    public: flag(b.public ?? false),
    settings: optional(b.settings, settings),
  };
  if (!complete(r) || (r.vr ? r.width + r.height > 0 : r.width < 320 || r.height < 240)) return null;
  r.combo = [r.game, r.gpu, r.vr, r.width, r.height, r.quality, r.upscale, r.framegen, r.mods].join("|");
  return r;
}

/** «Me funcionó» o «no me funcionó» sobre algo ya publicado. */
export function cleanVote(b) {
  if (!object(b)) return null;
  const r = { kind: oneOf(b.kind, ["stream", "play"]), combo: text(b.combo, COMBO), ok: flag(b.ok) };
  return complete(r) ? r : null;
}

async function ownerOf(request) {
  const token = /^Bearer ([0-9a-f]{32})$/.exec(request.headers.get("authorization") ?? "")?.[1];
  if (!token) return null;
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token));
  return [...new Uint8Array(hash)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

const reply = (status, body = null) => new Response(body, { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" } });
const dayOf = (now) => new Date(now).toISOString().slice(0, 10);

/** Cada dirección, con su tabla, su comprobación y lo que identifica una fila. */
const INBOX = {
  "/v1/results": { table: "results", check: clean, id: "rid" },
  "/v1/plays": { table: "plays", check: cleanPlay, id: "rid" },
  "/v1/votes": { table: "votes", check: cleanVote, id: "combo" },
};

async function save(request, env, owner, now, { table, check, id }) {
  const raw = await request.text();
  if (raw.length > MAX_BODY) return reply(413);
  let r = null;
  try {
    r = check(JSON.parse(raw));
  } catch {
    // No es JSON.
  }
  if (!r) return reply(400);
  if (table === "votes") {
    const about = r.kind === "play" ? "plays" : "results";
    const { n } = await env.DB.prepare(`SELECT COUNT(DISTINCT owner) AS n FROM ${about} WHERE combo = ?`).bind(r.combo).first();
    const open = about === "plays" && (await env.DB.prepare("SELECT COUNT(*) AS n FROM plays WHERE combo = ? AND public = 1").bind(r.combo).first()).n > 0;
    if (n < MIN_PCS && !open) return reply(400);
  }
  const day = dayOf(now);
  const { n } = await env.DB.prepare(`SELECT COUNT(*) AS n FROM ${table} WHERE owner = ? AND day = ? AND ${id} <> ?`).bind(owner, day, r[id]).first();
  if (n >= MAX_PER_DAY) return reply(429);
  const row = { owner, day, ...r };
  const keys = Object.keys(row);
  await env.DB.prepare(`INSERT OR REPLACE INTO ${table} (${keys.join(", ")}) VALUES (${keys.map(() => "?").join(", ")})`).bind(...Object.values(row)).run();
  return reply(204);
}

// De cada equipo y combinación cuenta solo lo último; medianas, para que un dato raro no pese.
const latest = (table) => `ranked AS (SELECT *, ROW_NUMBER() OVER (PARTITION BY combo, owner ORDER BY day DESC, rowid DESC) AS k FROM ${table}),
one AS (SELECT * FROM ranked WHERE k = 1)`;
const sorted = (col) => `${col}_s AS (SELECT combo, ${col} AS v, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY ${col}) AS i, COUNT(*) OVER (PARTITION BY combo) AS n FROM one WHERE ${col} IS NOT NULL)`;
const median = (col) => `(SELECT ROUND(AVG(v)) FROM ${col}_s WHERE ${col}_s.combo = base.combo AND i IN ((n + 1) / 2, (n + 2) / 2)) AS ${col}`;
const votes = (kind) => `(SELECT COUNT(*) FROM votes WHERE kind = '${kind}' AND votes.combo = base.combo AND ok = 1) AS up,
  (SELECT COUNT(*) FROM votes WHERE kind = '${kind}' AND votes.combo = base.combo AND ok = 0) AS down`;

const STREAMS = `
WITH ${latest("results")},
base AS (SELECT combo, game, gpu, vr, height, fps, vertical, COUNT(*) AS pcs, SUM(stable) AS stable, SUM(CASE WHEN mods <> 'none' THEN 1 ELSE 0 END) AS modded FROM one GROUP BY combo HAVING COUNT(*) >= ${MIN_PCS}),
${sorted("game_fps")},
${sorted("bitrate")},
p AS (SELECT combo, family, preset, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY SUM(stable) DESC, COUNT(*) DESC, family, preset) AS i FROM one WHERE preset IS NOT NULL GROUP BY combo, family, preset),
q AS (SELECT combo, quality, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY COUNT(*) DESC, quality) AS i FROM one WHERE quality IS NOT NULL GROUP BY combo, quality)
SELECT base.game, base.gpu, base.vr, base.height, base.fps, base.vertical, base.pcs, base.stable,
  ${median("game_fps")},
  ${median("bitrate")},
  (SELECT family FROM p WHERE p.combo = base.combo AND i = 1) AS family,
  (SELECT preset FROM p WHERE p.combo = base.combo AND i = 1) AS preset,
  (SELECT quality FROM q WHERE q.combo = base.combo AND i = 1) AS quality,
  base.modded,
  ${votes("stream")}
FROM base ORDER BY base.pcs DESC, base.combo LIMIT ${MAX_COMBOS}`;

// Con menos de MIN_PCS equipos solo cuenta, y solo se ve, lo que alguien publicó a propósito.
const PLAYS = `
WITH ranked AS (SELECT *, ROW_NUMBER() OVER (PARTITION BY combo, owner ORDER BY public DESC, day DESC, rowid DESC) AS k FROM plays),
last AS (SELECT * FROM ranked WHERE k = 1),
many AS (SELECT combo FROM last GROUP BY combo HAVING COUNT(*) >= ${MIN_PCS}),
one AS (SELECT * FROM last WHERE public = 1 OR combo IN (SELECT combo FROM many)),
shown AS (SELECT combo, settings, ROW_NUMBER() OVER (PARTITION BY combo ORDER BY day DESC, rid) AS i FROM one WHERE public = 1 AND settings IS NOT NULL),
base AS (SELECT combo, game, gpu, vr, width, height, quality, upscale, framegen, mods, COUNT(*) AS pcs FROM one GROUP BY combo),
${sorted("game_fps")},
${sorted("game_low")},
${sorted("gpu_pct")}
SELECT base.game, base.gpu, base.vr, base.width, base.height, base.quality, base.upscale, base.framegen, base.mods, base.pcs,
  ${median("game_fps")},
  ${median("game_low")},
  ${median("gpu_pct")},
  ${votes("play")},
  (SELECT settings FROM shown WHERE shown.combo = base.combo AND i = 1) AS settings
FROM base ORDER BY base.pcs DESC, base.combo LIMIT ${MAX_COMBOS}`;

/** Borra lo antiguo y guarda el resumen que se publica. */
export async function summarise(env, now = Date.now()) {
  for (const table of TABLES) await env.DB.prepare(`DELETE FROM ${table} WHERE day < ?`).bind(dayOf(now - KEEP_DAYS * 86400000)).run();
  const { results: streams } = await env.DB.prepare(STREAMS).all();
  const { results: plays } = await env.DB.prepare(PLAYS).all();
  const { n } = await env.DB.prepare("SELECT COUNT(*) AS n FROM (SELECT owner FROM results UNION SELECT owner FROM plays)").first();
  const rows = streams.map((r) => ({ ...r, vr: r.vr === 1, vertical: r.vertical === 1 }));
  const play = plays.map((r) => ({ ...r, vr: r.vr === 1, framegen: r.framegen === 1, settings: r.settings === null ? null : JSON.parse(r.settings) }));
  // La app 0.15 lee `rows` e ignora lo demás.
  const body = JSON.stringify({ v: 1, updated: dayOf(now), pcs: n, rows, play });
  await env.DB.prepare("INSERT OR REPLACE INTO summary (id, body) VALUES (1, ?)").bind(body).run();
}

export async function handle(request, env, now = Date.now()) {
  const { pathname } = new URL(request.url);
  if (pathname === "/v1/summary" && request.method === "GET") {
    const row = await env.DB.prepare("SELECT body FROM summary WHERE id = 1").first();
    return reply(200, row?.body ?? JSON.stringify({ v: 1, updated: dayOf(now), pcs: 0, rows: [], play: [] }));
  }
  const inbox = Object.hasOwn(INBOX, pathname) ? INBOX[pathname] : null;
  if (!inbox) return reply(404);
  if (env.LIMIT) {
    // La dirección solo se usa aquí para frenar abusos: no se guarda ni se escribe en ningún registro.
    const { success } = await env.LIMIT.limit({ key: request.headers.get("cf-connecting-ip") ?? "?" });
    if (!success) return reply(429);
  }
  const owner = await ownerOf(request);
  if (!owner) return reply(401);
  if (request.method === "POST") return save(request, env, owner, now, inbox);
  if (request.method === "DELETE" && inbox.table === "results") {
    // Borrar es siempre borrarlo todo: resultados, pruebas y opiniones.
    for (const table of TABLES) await env.DB.prepare(`DELETE FROM ${table} WHERE owner = ?`).bind(owner).run();
    return reply(204);
  }
  return reply(405);
}

export default {
  fetch: (request, env) => handle(request, env),
  scheduled: (_event, env, ctx) => ctx.waitUntil(summarise(env)),
};
