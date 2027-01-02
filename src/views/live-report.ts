import { h, replace } from "../dom";
import { formatDate, formatDuration, formatMetric, formatPct1, setupText, tf } from "../format";
import { currentProfile, parseStore, type Profile } from "../goals";
import { locale, t } from "../i18n";
import { obsHistory, streamReport, streamReportRemove, streamReports, type LiveReport, type StreamReport, type StreamReports } from "../ipc";
import { analyse, clock, compare, hitchCauses, pointFps, sameStream, type Analysis, type Episode, type TotalKey } from "../live-report";
import { toolName } from "../tools";
import { qualityPicker } from "./share";
import { outputsTable } from "./stream-history";

const NS = "http://www.w3.org/2000/svg";
const svg = (tag: string, attrs: Record<string, string | number>, text?: string): SVGElement => {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  if (text !== undefined) el.textContent = text;
  return el;
};

const fps = (v: number | null) => (v === null ? t("metric.na") : `${Math.round(v)} FPS`);
const total = (key: TotalKey, v: number) => (key === "fps" || key === "low" ? fps(v) : key === "hit" || key === "vram" ? formatMetric(v, "%") : formatPct1(v));

/** Qué hacer con un problema. */
function advice(e: Episode, cap: number): string {
  if (e.kind === "fps") return tf("rep.t_fps_" + e.cause, { goal: cap, program: e.program ? toolName(e.program) : "" });
  const text = tf("rep.t_" + e.kind, { scene: e.scene ?? t("metric.na") });
  // Si OBS sufre y hay una causa medida, se dice también.
  return e.kind === "network" || e.cause === "unknown" ? text : `${text} ${tf("rep.t_fps_" + e.cause, { goal: cap, program: e.program ? toolName(e.program) : "" })}`;
}

const W = 1000;
const TOP = 10;
const BOTTOM = 190;
const LEFT = 44;

/** FPS del juego a lo largo del directo, con la meta y los ratos con problemas debajo. */
function chart(r: LiveReport, a: Analysis, goal: Profile): HTMLElement | null {
  const pts = r.points.map((p) => ({ p, v: pointFps(p, goal.vr) }));
  const vals = pts.map((x) => x.v).filter((v): v is number => v !== null);
  if (vals.length < 2) return null;
  const max = Math.ceil((Math.max(goal.fps, ...vals) * 1.1) / 20) * 20;
  const x = (s: number) => LEFT + (s / Math.max(1, r.duration_s)) * (W - LEFT - 8);
  const y = (v: number) => BOTTOM - (v / max) * (BOTTOM - TOP);
  const root = svg("svg", { viewBox: `0 0 ${W} 250`, class: "timeline", role: "img", "aria-label": tf("rep.chart_alt", { goal: goal.fps }) });
  for (const v of [0, max / 2, max]) {
    root.append(svg("line", { x1: LEFT, x2: W - 8, y1: y(v), y2: y(v), class: "tl-grid" }), svg("text", { x: LEFT - 8, y: y(v) + 5, "text-anchor": "end" }, String(v)));
  }
  let d = "";
  let pen = false;
  for (const { p, v } of pts) {
    if (v === null) pen = false;
    else {
      d += `${pen ? "L" : "M"}${x(p.t + 5).toFixed(1)} ${y(v).toFixed(1)}`;
      pen = true;
    }
  }
  root.append(
    svg("path", { d, class: "tl-line" }),
    svg("line", { x1: LEFT, x2: W - 8, y1: y(goal.fps), y2: y(goal.fps), class: "tl-goal" }),
  );
  for (const e of a.episodes) root.append(svg("rect", { x: x(e.from), y: BOTTOM + 6, width: Math.max(4, x(e.to) - x(e.from)), height: 10, rx: 3, class: e.kind === "fps" ? "tl-warn" : "tl-bad" }));
  for (const [i, anchor] of [[0, "start"], [0.5, "middle"], [1, "end"]] as const) root.append(svg("text", { x: x(r.duration_s * i), y: 238, "text-anchor": anchor }, clock(r.duration_s * i)));
  for (const e of r.hitches?.list ?? []) root.append(svg("line", { x1: x(e.t), x2: x(e.t), y1: BOTTOM + 19, y2: BOTTOM + 29, class: "tl-hitch" }));
  const cursor = svg("line", { y1: TOP, y2: BOTTOM + 18, class: "tl-cursor", visibility: "hidden" });
  root.append(cursor);

  const readout = h("div", { class: "sub tl-readout" }, t("rep.hover"));
  root.addEventListener("pointermove", (ev) => {
    const box = root.getBoundingClientRect();
    const s = ((((ev as PointerEvent).clientX - box.left) / box.width) * W - LEFT) / (W - LEFT - 8) * r.duration_s;
    const near = pts.reduce((m, q) => (Math.abs(q.p.t + 5 - s) < Math.abs(m.p.t + 5 - s) ? q : m));
    const cx = x(near.p.t + 5);
    cursor.setAttribute("x1", String(cx));
    cursor.setAttribute("x2", String(cx));
    cursor.setAttribute("visibility", "visible");
    replace(readout, [clock(near.p.t), fps(near.v), `${t("rep.gpu")} ${formatMetric(near.p.gpu, "%")}`, `VRAM ${formatMetric(near.p.vram, "%")}`, near.p.scene].filter(Boolean).join(" · "));
  });
  root.addEventListener("pointerleave", () => {
    cursor.setAttribute("visibility", "hidden");
    replace(readout, t("rep.hover"));
  });
  const legend = h("div", { class: "sub tl-legend" }, h("span", null, h("i", { class: "tl-key goal-line" }), tf("rep.goal", { goal: goal.fps })), h("span", null, h("i", { class: "tl-key warn" }), t("rep.k_fps")), h("span", null, h("i", { class: "tl-key bad" }), t("rep.legend_stream")), r.hitches?.list.length ? h("span", null, h("i", { class: "tl-key hitch" }), t("rep.legend_hitch")) : null);
  return h("div", null, root as unknown as HTMLElement, legend, readout);
}

function verdict(a: Analysis, goal: Profile): HTMLElement {
  const e = a.first;
  const below = a.verdict.state === "below";
  const viewer = a.episodes.some((x) => x.kind !== "fps");
  const state = viewer ? "stream" : e ? "drops" : below ? "below" : a.verdict.state === "ok" ? "ok" : "no_fps";
  // Limitar a una meta a la que no se llega no libera la gráfica: se propone lo que sí alcanza.
  const cap = Math.min(goal.fps, Math.round(a.totals.fps ?? goal.fps));
  const todo = e ? advice(e, cap) : below && a.verdict.tips[0] ? tf("goal.t_" + a.verdict.tips[0], { goal: goal.fps }) : null;
  return h(
    "div",
    { class: `goal ${state === "ok" ? "ok" : state === "no_fps" ? "" : "alert"}` },
    h("div", { class: "goal-title" }, t("rep.s_" + state)),
    a.totals.fps === null ? null : h("div", { class: "sub" }, tf("goal.numbers", { goal: goal.fps, avg: fps(a.totals.fps), low: fps(a.totals.low), hit: Math.round(a.totals.hit ?? 0) })),
    todo ? h("p", null, h("strong", null, t("rep.first")), " ", todo) : null,
  );
}

function problems(list: Episode[], started: string): HTMLElement | null {
  if (list.length === 0) return null;
  const hour = (s: number) => new Date(new Date(started).getTime() + s * 1000).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });
  const cause = (e: Episode) => (e.kind === "network" ? t("rep.c_network") : e.cause === "program" ? tf("rep.c_program", { program: toolName(e.program ?? "") }) : t("rep.c_" + e.cause));
  const row = (e: Episode) =>
    h(
      "tr",
      null,
      h("th", null, `${clock(e.from)} (${hour(e.from)})`),
      h("td", null, formatDuration(e.to - e.from)),
      h("td", null, t("rep.k_" + e.kind)),
      h("td", null, tf("rep.w_" + e.kind, { v: e.kind === "fps" ? fps(e.worst) : formatPct1(e.worst) })),
      h("td", null, cause(e)),
    );
  const table = (rows: Episode[]) => h("table", { class: "roles" }, h("thead", null, h("tr", null, ...["when", "long", "what", "worst", "why"].map((k) => h("th", null, t("rep.h_" + k))))), h("tbody", null, ...rows.map(row)));
  const MAX = 12;
  return h("div", null, h("h3", null, tf("rep.problems", { n: list.length })), table(list.slice(0, MAX)), list.length > MAX ? h("details", null, h("summary", null, tf("rep.more", { n: list.length - MAX })), table(list.slice(MAX))) : null);
}

/** Los tirones del directo con su minuto y su causa. */
function hitches(r: LiveReport): HTMLElement {
  const w = r.hitches;
  if (!w) return h("p", { class: "sub" }, t("rep.hitch_off"));
  const time = formatDuration(w.seconds);
  if (!w.list.length) return h("div", null, h("h3", null, tf("rep.hitches", { n: 0 })), h("p", { class: "sub" }, tf("rep.hitch_none", { time })));
  const ms = (v: number) => `${Math.round(v)} ms`;
  const name = (x: { cause: string; who: string | null }) => t("stut.c_" + x.cause) + (x.who ? ` (${toolName(x.who)})` : "");
  const table = (heads: string[], rows: (string | number | HTMLElement)[][]) => h("table", { class: "roles" }, h("thead", null, h("tr", null, ...heads.map((k) => h("th", null, t("rep.h_" + k))))), h("tbody", null, ...rows.map(([first, ...rest]) => h("tr", null, h("th", null, first instanceof HTMLElement ? first : String(first)), ...rest.map((x) => h("td", null, String(x)))))));
  const worst = [...w.list].sort((a, b) => b.ms - a.ms).slice(0, 10).sort((a, b) => a.t - b.t);
  return h(
    "div",
    null,
    h("h3", null, tf("rep.hitches", { n: w.total })),
    h("p", { class: "sub" }, tf("rep.hitch_sum", { time, ms: Math.round(Math.max(...w.list.map((x) => x.ms))) })),
    table(["why", "times", "worst"], hitchCauses(w.list).slice(0, 5).map((c) => [h("div", null, name(c), h("div", { class: "sub" }, t("stut.t_" + c.cause))), c.n, ms(c.worst)])),
    h("details", null, h("summary", null, t("rep.hitch_worst")), table(["when", "what", "long", "why"], worst.map((x) => [clock(x.t), `${t("stut.k_" + x.kind)}${x.program && x.kind !== "audio" ? ` · ${toolName(x.program)}` : ""}`, ms(x.ms), name(x)]))),
  );
}

function versus(now: Analysis, r: LiveReport, before: LiveReport, goal: Profile): HTMLElement {
  const changes = compare(now.totals, analyse(before, goal).totals);
  const [a, b] = [r.setup, before.setup].map((s) => (s ? setupText(s) : null));
  return h(
    "div",
    null,
    h("h3", null, tf("rep.versus", { date: formatDate(before.started) })),
    a && b ? h("p", { class: "sub" }, a === b ? t("rep.same_setup") : `${t("rep.before")}: ${b}. ${t("rep.now")}: ${a}.`) : null,
    h(
      "table",
      { class: "roles" },
      h("thead", null, h("tr", null, h("th"), h("th", null, t("rep.before")), h("th", null, t("rep.now")), h("th"))),
      h(
        "tbody",
        null,
        ...changes.map((c) =>
          h("tr", null, h("th", null, t("rep.m_" + c.key)), h("td", null, total(c.key, c.before)), h("td", null, total(c.key, c.now)), h("td", null, h("span", { class: `chip ${c.trend === "better" ? "ok" : c.trend === "worse" ? "warn" : ""}` }, t("rep.tr_" + c.trend)))),
        ),
      ),
    ),
  );
}

/** Informe de cada directo: qué falló, a qué hora y por qué. */
export function mountLiveReport(box: HTMLElement): { refresh(): Promise<void> } {
  let data: StreamReports | null = null;
  let picked: string | null = null;
  let logs: StreamReport[] = [];
  let turn = 0;
  const status = h("p", { role: "status" });
  const picker = h("div");
  const body = h("div");
  const goalFor = (game: string | null) => currentProfile(parseStore(localStorage.getItem("goals")), game);

  const renderBody = async () => {
    const mine = ++turn;
    const heads = data?.list ?? [];
    const i = heads.findIndex((x) => x.id === picked);
    if (i < 0) return replace(body);
    const head = heads[i];
    // Solo se compara con el mismo juego: otro gasta distinto.
    const prev = heads.slice(i + 1).find((x) => x.game === head.game);
    const [r, before, graphics] = await Promise.all([streamReport(head.id).catch(() => null), prev ? streamReport(prev.id).catch(() => null) : null, qualityPicker(head.game)]);
    if (mine !== turn) return;
    if (!r) return replace(body, h("p", { class: "alert-text" }, t("rep.unreadable")));
    const goal = goalFor(r.game);
    const a = analyse(r, goal);
    const log = sameStream(r, logs);
    const remove = async () => {
      if (!window.confirm(t("rep.remove_confirm"))) return;
      const ok = await streamReportRemove(r.id).then(() => true, () => false);
      if (!ok) return replace(status, t("rep.remove_failed"));
      picked = null;
      await refresh();
    };
    replace(
      body,
      h("p", { class: "sub" }, [toolName(r.game ?? t("rep.no_game")), formatDuration(r.duration_s), tf("rep.goal_now", { goal: goal.fps })].join(" · ")),
      verdict(a, goal),
      graphics,
      chart(r, a, goal) ?? h("p", { class: "sub" }, t("rep.no_fps_help")),
      problems(a.episodes, r.started),
      hitches(r),
      log && log.outputs.some((o) => o.frames > 0) ? h("div", null, h("h3", null, t("rep.platforms")), outputsTable(log)) : null,
      before ? versus(a, r, before, goal) : h("p", { class: "sub" }, t("rep.no_before")),
      h("div", { class: "check-actions" }, h("button", { class: "btn secondary", onclick: () => void remove() }, t("rep.remove"))),
    );
  };

  const refresh = async () => {
    const [d, l] = await Promise.all([streamReports().catch(() => null), obsHistory().catch(() => [])]);
    data = d;
    logs = l;
    if (!d) {
      replace(picker);
      replace(body);
      return replace(status, t("rep.unreadable"));
    }
    const on = d.recording_s;
    replace(status, on !== null ? tf("rep.recording", { time: formatDuration(on) }) : d.list.length === 0 ? t("rep.none") : null);
    if (!d.list.some((x) => x.id === picked)) picked = d.list[0]?.id ?? null;
    if (!picked) {
      replace(picker);
      return replace(body);
    }
    const select = h("select", { id: "report-pick" }, ...d.list.map((x) => h("option", { value: x.id }, [formatDate(x.started), x.game ? toolName(x.game) : null, formatDuration(x.duration_s)].filter(Boolean).join(" · "))));
    select.value = picked;
    select.addEventListener("change", () => {
      picked = select.value;
      void renderBody();
    });
    replace(picker, h("div", { class: "form" }, h("label", { for: "report-pick" }, t("rep.pick"), select), h("button", { class: "btn secondary", onclick: () => void refresh() }, t("obsc.refresh"))));
    await renderBody();
  };

  replace(box, h("h2", null, t("rep.title")), h("p", { class: "sub" }, t("rep.intro")), status, picker, body);
  return { refresh };
}
