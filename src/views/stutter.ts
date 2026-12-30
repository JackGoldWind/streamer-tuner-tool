import { h, replace } from "../dom";
import { formatDate, formatMs, tf, withPct } from "../format";
import { locale, t } from "../i18n";
import { errorText, stutterStart, stutterStatus, stutterStop, stutterWindow, type StutterFluency, type StutterHitch, type StutterOptions, type StutterReport } from "../ipc";

const EVERY_MS = 5000;
const FIRST_HITCHES = 8;
const PRESETS = ["conservative", "balanced", "competitive", "forensic"] as const;

const time = (iso: string) => new Date(iso).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
const cause = (id: string, who: string | null) => t("stut.c_" + id) + (who ? ` (${who})` : "");
const fps = (v: number | null) => (v == null ? t("metric.na") : `${Math.round(v)} FPS`);
const seconds = (ms: number) => `${(ms / 1000).toFixed(1).replace(".", ",")} s`;
const total = (r: StutterReport) => r.causes.reduce((s, c) => s + c.total_ms, 0);

const heading = (r: StutterReport, running: boolean) => {
  const what = r.general ? t("stut.whole_pc") : (r.game ?? t("stut.the_game"));
  return tf(running ? "stut.now" : "stut.last", { game: what, date: formatDate(r.started) });
};
const summary = (r: StutterReport) => tf("stut.summary", { n: r.stutters, worst: formatMs(r.worst_ms), judder: r.judder, audio: r.audio });
const fluencyLines = (f: StutterFluency) => [
  tf("stut.f_fps", { fps: fps(f.fps), low1: fps(f.low1), low01: fps(f.low01) }),
  tf("stut.f_lost", { lost: seconds(f.lost_ms), worst: formatMs(f.worst_ms), minor: f.minor }),
  ...(f.every_s == null ? [] : [tf("stut.f_every", { s: Math.round(f.every_s) })]),
];

/** Resumen en texto para pegarlo en un chat. */
function asText(r: StutterReport): string {
  return [
    `Stuttometer · ${heading(r, false)}`,
    summary(r),
    ...(r.fluency ? fluencyLines(r.fluency) : []),
    ...r.causes.map((c) => `- ${tf("stut.times", { n: c.count })} ${cause(c.id, c.who)}: ${seconds(c.total_ms)}`),
  ].join("\n");
}

/** Tirones del juego o de todo el PC y qué los causó, con Stuttometer. */
export function mountStutter(box: HTMLElement): { refresh(): Promise<void> } {
  const message = h("div", { class: "msg", role: "status" });
  const result = h("div");
  let running = false;
  let report: StutterReport | null = null;
  let showAll = false;
  /** Tirones desplegados: se conservan al repintar. */
  const open = new Set<string>();

  const say = (text: string, error = false) => replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const scope = h("select", null, ...["game", "all"].map((v) => h("option", { value: v }, t("stut.scope_" + v))));
  const preset = h("select", null, ...PRESETS.map((v) => h("option", { value: v }, t("stut.p_" + v))));
  preset.value = "balanced";
  const hint = h("p", { class: "sub" });
  const hints = () => replace(hint, `${t("stut.ph_" + preset.value)} ${t("stut.sh_" + scope.value)}`);
  scope.addEventListener("change", hints);
  preset.addEventListener("change", hints);
  hints();
  const audio = h("input", { type: "checkbox", checked: true });
  const judder = h("input", { type: "checkbox", checked: true });
  const loading = h("input", { type: "checkbox" });
  const options = h(
    "div",
    null,
    h("div", { class: "form" }, h("label", null, t("stut.scope"), scope), h("label", null, t("stut.preset"), preset)),
    hint,
    ...([["audio", audio], ["judder", judder], ["loading", loading]] as const).map(([k, el]) => h("label", { class: "inline" }, el, t("stut.o_" + k))),
  );

  const start = h("button", { class: "btn", onclick: () => void begin() }, t("stut.start"));
  const stop = h("button", { class: "btn secondary", onclick: () => void end() }, t("stut.stop"));
  const original = h("button", { class: "btn secondary", onclick: () => void openWindow() }, t("stut.window"));
  stop.hidden = true;

  const elevated = async (job: () => Promise<void>, done: string) => {
    start.disabled = original.disabled = true;
    say(t("stut.asking"));
    try {
      await job();
      say(done);
    } catch (e) {
      say(errorText(e), true);
    }
    start.disabled = original.disabled = false;
  };
  const begin = async () => {
    const o: StutterOptions = {
      general: scope.value === "all",
      preset: preset.value as StutterOptions["preset"],
      audio: audio.checked,
      judder: judder.checked,
      loading: loading.checked,
    };
    await elevated(() => stutterStart(o), "");
    await refresh();
  };
  const openWindow = () => elevated(stutterWindow, t("stut.window_open"));
  const end = async () => {
    await stutterStop();
    say(t("stut.stopped"));
    await refresh();
  };

  const hitch = (x: StutterHitch) => {
    const key = `${x.at}|${x.kind}`;
    const title = [time(x.at), t("stut.k_" + x.kind), x.ms > 0 ? formatMs(x.ms) : "", report?.general ? x.program : "", cause(x.cause, x.who)].filter(Boolean).join(" · ");
    const el = h(
      "details",
      { class: "cfg-file" },
      h("summary", null, title),
      x.sure_pct > 0 ? h("p", null, tf("stut.sure", { pct: Math.round(x.sure_pct) })) : null,
      h("p", null, t("stut.t_" + x.cause)),
      x.others.length > 0 ? h("p", { class: "sub" }, tf("stut.others", { list: x.others.map(([id, pct]) => `${t("stut.c_" + id)} (${withPct(Math.round(pct))})`).join("; ") })) : null,
      x.evidence.length > 0 ? h("p", { class: "sub" }, t("stut.evidence")) : null,
      ...x.evidence.map((e) =>
        h("div", { class: "sub" }, [e.event, e.module, formatMs(e.ms), tf(e.at_ms <= 0 ? "stut.before" : "stut.after", { ms: formatMs(Math.abs(e.at_ms)) })].filter(Boolean).join(" · ")),
      ),
    );
    el.open = open.has(key);
    el.addEventListener("toggle", () => (el.open ? open.add(key) : open.delete(key)));
    return el;
  };

  const render = () => {
    const r = report;
    if (!r) return replace(result, running ? h("p", null, t("stut.none_yet")) : null);
    const lost = total(r);
    const copied = h("span", { class: "sub" });
    const shown = showAll ? r.recent : r.recent.slice(0, FIRST_HITCHES);
    replace(
      result,
      h("p", null, heading(r, running)),
      r.stutters + r.judder + r.audio === 0 ? h("p", null, t(running ? "stut.none_yet" : "stut.none")) : h("p", null, summary(r)),
      r.loading > 0 ? h("p", { class: "sub" }, tf("stut.loading", { n: r.loading })) : null,
      r.partial ? h("div", { class: "alert-text" }, t("stut.partial")) : null,
      r.fluency ? h("h3", null, t("stut.fluency")) : null,
      ...(r.fluency ? fluencyLines(r.fluency).map((l) => h("p", null, l)) : []),
      r.fluency?.every_s != null ? h("p", { class: "sub" }, t("stut.f_every_tip")) : null,
      r.causes.length > 0 ? h("h3", null, t("stut.causes")) : null,
      ...r.causes.map((c, i) =>
        h(
          "div",
          { class: "rec" },
          h("span", { class: `chip ${i === 0 && c.id !== "insufficient_evidence" ? "warn" : ""}` }, tf("stut.times", { n: c.count })),
          h(
            "span",
            null,
            cause(c.id, c.who),
            h("div", { class: "sub" }, tf("stut.share", { pct: lost > 0 ? Math.round((c.total_ms * 100) / lost) : 0, worst: formatMs(c.worst_ms) })),
            h("div", { class: "sub" }, t("stut.t_" + c.id)),
          ),
        ),
      ),
      r.general && r.programs.length > 0 ? h("h3", null, t("stut.programs")) : null,
      r.general && r.programs.length > 0
        ? h("ul", { class: "env" }, ...r.programs.slice(0, 8).map((p) => h("li", null, tf("stut.program", { name: p.name, n: p.count, lost: seconds(p.total_ms) }))))
        : null,
      r.background.length > 0
        ? h(
            "details",
            { class: "cfg-file" },
            h("summary", null, tf("stut.background", { n: r.background.reduce((s, p) => s + p.count, 0) })),
            h("p", { class: "sub" }, t("stut.background_tip")),
            h("ul", { class: "env" }, ...r.background.map((p) => h("li", null, `${p.name}: ${p.count}`))),
          )
        : null,
      r.recent.length > 0 ? h("h3", null, t("stut.recent")) : null,
      ...shown.map(hitch),
      r.recent.length > shown.length
        ? h("button", { class: "link", onclick: () => ((showAll = true), render()) }, tf("stut.more", { n: r.recent.length - shown.length }))
        : null,
      h(
        "div",
        { class: "check-actions" },
        h(
          "button",
          { class: "btn secondary", onclick: () => void navigator.clipboard.writeText(asText(r)).then(() => replace(copied, t("stut.copied")), () => replace(copied, t("stut.copy_failed"))) },
          t("stut.copy"),
        ),
        copied,
      ),
    );
  };

  const refresh = async () => {
    const s = await stutterStatus().catch(() => null);
    if (!s) return;
    if (running && s.failed) say(t("stut.died"), true);
    running = s.running;
    start.hidden = options.hidden = original.hidden = running;
    stop.hidden = !running;
    const changed = JSON.stringify(s.report) !== JSON.stringify(report);
    report = s.report;
    if (changed || !report || !running) render();
  };
  window.setInterval(() => {
    if (running && box.offsetParent !== null) void refresh();
  }, EVERY_MS);

  replace(
    box,
    h("h2", null, t("stut.title")),
    h("p", { class: "sub" }, t("stut.intro")),
    options,
    h("div", { class: "check-actions" }, start, stop, original),
    message,
    result,
    h("p", { class: "sub" }, t("stut.window_note")),
    h("p", { class: "sub" }, t("stut.credit")),
  );
  return { refresh };
}
