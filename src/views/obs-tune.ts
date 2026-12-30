import { h, replace } from "../dom";
import { formatMetric, formatPct1, tf } from "../format";
import { t } from "../i18n";
import {
  errorText,
  listWindowedProcesses,
  obsMeasureStop,
  obsSavedSet,
  obsTuneApply,
  obsTuneStart,
  onObsTune,
  type ObsReport,
  type Snapshot,
  type TuneProgress,
  type TuneRung,
  type WindowedProcess,
} from "../ipc";
import { ladder, maxMinutes, type Ladder } from "../obs-ladder";
import { keepSelection } from "../select";

const rungName = (r: TuneRung) => `${r.height}p · ${t("preset." + r.preset)}`;
const sameRung = (a: TuneRung, b: TuneRung) => a.height === b.height && a.preset === b.preset;

/** Búsqueda del ajuste con más calidad que va fluido. `run` hace un cambio y relee todo. */
export function mountTune(
  box: HTMLElement,
  run: (job: () => Promise<unknown>, done: string) => Promise<void>,
  reload: () => void,
): { onSnapshot(s: Snapshot): void; refresh(r: ObsReport | null): void } {
  const game = h("select", { id: "tune-game" });
  const resize = h("input", { type: "checkbox", id: "tune-resize", checked: true });
  const about = h("p", { class: "sub" });
  const warn = h("p", { class: "alert-text" });
  const message = h("div", { class: "msg", role: "status" });
  const progress = h("div");
  const result = h("div");
  const start = h("button", { class: "btn", onclick: () => void begin() }, t("tune.start"));
  const stop = h("button", { class: "btn secondary", onclick: () => void obsMeasureStop() }, t("tune.stop"));
  let report: ObsReport | null = null;
  let procs: WindowedProcess[] = [];
  let running = false;
  let connected = false;
  let emitting = false;
  let tested: { exe: string; l: Ladder } | null = null;

  const say = (text: string, error = false) => replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
  const plan = () => (report ? ladder(report, resize.checked) : null);

  const paint = () => {
    const l = plan();
    about.textContent = l ? tf("tune.about", { now: rungName(l.rungs[l.start]), min: maxMinutes(l) }) : "";
    warn.textContent = !report || running ? "" : !l ? t("tune.no_nvenc") : !connected ? t("trial.obs_off") : emitting ? t("obsm.busy") : procs.length === 0 ? t("saved.open_game") : "";
    start.disabled = running || !l || !connected || emitting || procs.length === 0;
    resize.disabled = running;
    stop.hidden = !running;
  };
  resize.addEventListener("change", paint);

  const loadGames = async () => {
    const prev = game.value;
    procs = await listWindowedProcesses().catch(() => []);
    replace(game, ...procs.map((p) => h("option", { value: String(p.pid) }, `${p.exe} — ${p.title}`)));
    game.value = keepSelection(prev, procs.map((p) => String(p.pid)), procs[0] ? String(procs[0].pid) : "");
    paint();
  };

  const begin = async () => {
    const l = plan();
    const p = procs.find((x) => String(x.pid) === game.value);
    if (!l || !p || !window.confirm(t("tune.confirm"))) return;
    tested = { exe: p.exe, l };
    running = true;
    say("");
    replace(result);
    replace(progress, h("p", null, t("tune.starting")));
    paint();
    try {
      await obsTuneStart(l.rungs, l.start, p.exe, p.pid);
    } catch (e) {
      running = false;
      replace(progress);
      say(errorText(e), true);
      paint();
    }
  };

  const renderResult = (p: TuneProgress) => {
    const now = tested?.l.rungs[tested.l.start];
    const best = p.best;
    const exe = tested?.exe ?? "";
    const apply = (save: boolean) =>
      void run(
        async () => {
          if (best) await obsTuneApply(best);
          if (save) await obsSavedSet(exe);
        },
        t(save ? "tune.applied_saved" : "tune.applied"),
      );
    const keep = !!best && !!now && sameRung(best, now);
    const done = p.state === "done";
    replace(
      result,
      done ? h("h3", null, t("tune.result")) : null,
      done && best ? h("p", { class: "found" }, tf(keep ? "tune.keep" : "tune.best", { v: rungName(best) })) : null,
      done && !best ? h("p", { class: "alert-text" }, t("tune.none")) : null,
      done && best
        ? h(
            "div",
            { class: "check-actions" },
            keep ? null : h("button", { class: "btn", onclick: () => apply(false) }, t("tune.use")),
            h("button", { class: "btn secondary", onclick: () => apply(true) }, tf(keep ? "tune.save" : "tune.use_save", { name: exe })),
          )
        : null,
      p.rows.length
        ? h(
            "table",
            { class: "roles" },
            h("thead", null, h("tr", null, ...["tune.c_setting", "tune.c_result", "cmpt.skipped", "cmpt.render_lag", "cmpt.encoder", "cmpt.game_fps"].map((k) => h("th", null, t(k))))),
            h(
              "tbody",
              null,
              ...p.rows.map((r) =>
                h(
                  "tr",
                  null,
                  h("th", null, rungName(r)),
                  h("td", { class: r.reason ? "missing" : "found" }, t(r.reason ? "tune.r_" + r.reason : "tune.ok")),
                  h("td", null, formatPct1(r.skipped)),
                  h("td", null, formatPct1(r.lag)),
                  h("td", null, formatPct1(r.encoder)),
                  h("td", null, formatMetric(r.game_fps, "fps")),
                ),
              ),
            ),
          )
        : null,
      done ? h("p", { class: "sub" }, t("tune.note")) : null,
    );
  };

  void onObsTune((p) => {
    const was = running;
    running = p.state === "running" || p.state === "restoring";
    if (p.state === "restoring") replace(progress, h("p", null, t("tune.restoring")));
    else if (running) {
      if (p.current) replace(progress, h("p", null, tf("tune.progress", { v: rungName(p.current), n: p.rows.length + 1 })));
    } else {
      replace(progress);
      if (!p.restored) say(t("tune.pending"), true);
      else if (p.state === "stopped") say(t("tune.stopped"));
      else if (p.state !== "done") say(errorText(p.state), true);
    }
    renderResult(p);
    paint();
    if (was && !running) reload();
  });

  replace(
    box,
    h("h2", null, t("tune.title")),
    h("p", null, t("tune.intro")),
    about,
    h(
      "div",
      { class: "form" },
      h("label", { for: "tune-game" }, t("games.game"), game),
      h("button", { class: "btn secondary", onclick: () => void loadGames() }, t("games.refresh")),
      h("label", { class: "inline", for: "tune-resize" }, resize, t("tune.resize")),
    ),
    warn,
    h("div", { class: "check-actions" }, start, stop),
    message,
    progress,
    result,
  );
  paint();

  return {
    onSnapshot(s) {
      const v = s.obs?.vertical;
      const busy = !!s.obs && (s.obs.streaming || s.obs.recording || !!v?.streaming || !!v?.recording);
      if (connected === (s.obs !== null) && emitting === busy) return;
      connected = s.obs !== null;
      emitting = busy;
      paint();
    },
    refresh(r) {
      report = r;
      paint();
      void loadGames();
    },
  };
}
