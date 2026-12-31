import { h, replace } from "../dom";
import { formatDate, formatDuration, formatMetric, formatMs, formatPct1, setupText, tf } from "../format";
import { t } from "../i18n";
import {
  cancelSession,
  errorText,
  finishSession,
  listWindowedProcesses,
  obsReplay,
  onObsTune,
  recentSessions,
  sessionOwner,
  sessionProgress,
  startTest,
  type GameSession,
  type Mode,
  type ObsReport,
  type ObsSetup,
  type Snapshot,
  type WindowedProcess,
} from "../ipc";
import { compareTrials, lastTrial, outcome, pickComparison, problems, replayStarted, sameSetup, type CompareRow } from "../obs-trial";
import { sameLoad, working } from "../obs-groups";
import { createProgress } from "../progress";
import { keepSelection } from "../select";
import { obsOutputs, streamVerdict } from "../session-checks";

/** 0 = hasta que el usuario la termine. */
const DURATIONS = [150, 300, 600, 0];

const value = (v: number, unit: CompareRow["unit"]) => (unit === "%" ? formatPct1(v) : unit === "ms" ? formatMs(v) : formatMetric(v, "fps"));

/** Casilla que se recuerda; marcada si no hay nada guardado. */
function remembered(id: string): HTMLInputElement {
  let checked = true;
  try {
    checked = localStorage.getItem(id) !== "0";
  } catch {
    // Sin almacenamiento solo se olvida al cerrar.
  }
  const input = h("input", { type: "checkbox", id, checked });
  input.addEventListener("change", () => {
    try {
      localStorage.setItem(id, input.checked ? "1" : "0");
    } catch {
      // Igual que arriba.
    }
  });
  return input;
}

/** Probar lo que hay ahora, ver el resultado y comparar después de un cambio. */
export function mountTrial(
  testBox: HTMLElement,
  compareBox: HTMLElement,
  go: { measure(): void; plan(): void; backups(): void },
): { onSnapshot(s: Snapshot): void; setReport(r: ObsReport | null): void; refresh(): void; quiet(): void; onDone(): void; onError(code: string): void } {
  const current = h("p", { class: "sub" });
  const message = h("div", { class: "msg", role: "status" });
  const result = h("div");
  const obsNow = h("p", { class: "sub" });
  const game = h("select", { id: "trial-game" });
  const mode = h(
    "select",
    { id: "trial-mode" },
    ...(["VrStream", "FlatStream"] as Mode[]).map((m) => h("option", { value: m }, t(m === "VrStream" ? "trial.vr" : "trial.flat"))),
  );
  const duration = h(
    "select",
    { id: "trial-duration" },
    ...DURATIONS.map((s) => h("option", { value: String(s) }, s === 0 ? t("games.no_limit") : formatDuration(s))),
  );
  const start = h("button", { class: "btn", onclick: () => void begin() }, t("trial.start"));
  const auto = remembered("trial-auto");
  const vertical = remembered("trial-vertical");
  const verticalLabel = h("label", { class: "inline", for: "trial-vertical" }, vertical, t("trial.vertical"));
  vertical.addEventListener("change", () => paintObs());
  let hasVertical = false;
  let procs: WindowedProcess[] = [];
  /** El juego elegido lo ha puesto el usuario o ya se probó antes: no es una ventana cualquiera. */
  let gameSure = false;
  let starting = false;
  /** Búferes que encendió la app (¿el vertical?): los apaga al acabar. */
  let own: boolean[] = [];
  let searching = false;
  let quietUntil = 0;
  game.addEventListener("change", () => (gameSure = true));
  /** La app está moviendo el búfer: que no empiece una prueba por eso. */
  const quiet = () => (quietUntil = Date.now() + 6000);
  void onObsTune((p) => {
    searching = p.state === "running" || p.state === "restoring";
    quiet();
  });
  const release = () => {
    const mine = own;
    own = [];
    void (async () => {
      for (const v of mine) await obsReplay(v, false).catch(() => undefined);
    })();
  };
  /** Búferes que faltan para medir la carga de un directo: [¿el vertical?] */
  const missing = (): boolean[] => {
    if (!outputs) return [];
    const on = working(outputs);
    return [...(on.main ? [] : [false]), ...(hasVertical && vertical.checked && !on.vertical ? [true] : [])];
  };
  const bufferNames = (list: boolean[]) => list.map((v) => t(v ? "grp.out.v_replay" : "grp.out.replay")).join(" + ");
  let sessions: GameSession[] = [];
  let setup: ObsSetup | null = null;
  let running = false;
  /** Qué codifica OBS ahora; `null` sin conexión; `undefined` hasta la primera lectura. */
  let outputs: string[] | null | undefined;

  const say = (text: string, error = false) => replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
  const buttons = () => {
    start.disabled = running || starting || !outputs || procs.length === 0;
    start.textContent = t(missing().length > 0 ? "trial.start_replay" : "trial.start");
  };
  const setRunning = (on: boolean) => {
    running = on;
    if (on) progress.start();
    else progress.stop();
    buttons();
  };
  const progress = createProgress(
    "test",
    "games.progress",
    () => {
      if (!window.confirm(t("games.discard_confirm"))) return;
      void cancelSession()
        .then(() => {
          setRunning(false);
          release();
          say(t("games.cancelled"));
        })
        .catch((e) => say(errorText(e), true));
    },
    () => void finishSession().catch((e) => say(errorText(e), true)),
  );

  const begin = async () => {
    const p = procs.find((x) => String(x.pid) === game.value);
    if (!p || starting || running) return;
    starting = true;
    buttons();
    say("");
    try {
      for (const v of missing()) {
        say(tf("trial.replay_starting", { v: bufferNames([v]) }));
        await obsReplay(v, true);
        own.push(v);
      }
      say("");
      await startTest(p.exe, p.pid, mode.value as Mode, Number(duration.value), null);
      sessionOwner.kind = "test";
      starting = false;
      setRunning(true);
    } catch (e) {
      starting = false;
      quiet();
      release();
      buttons();
      say(errorText(e), true);
    }
  };

  /** El usuario ha encendido el búfer en OBS con esta pantalla abierta. */
  const autoBegin = async () => {
    if (!auto.checked || running || starting || searching || Date.now() < quietUntil || testBox.offsetParent === null) return;
    await loadGames();
    if (!gameSure || !game.value) return say(t("trial.auto_pick"));
    await begin();
    if (running) say(t("trial.auto_started"));
  };

  const loadGames = async () => {
    const prev = game.value;
    procs = await listWindowedProcesses().catch(() => []);
    const known = new Set(sessions.map((s) => s.game_exe.toLowerCase()));
    // El juego de una prueba anterior es la mejor apuesta.
    const guess = procs.find((p) => known.has(p.exe.toLowerCase())) ?? procs[0];
    replace(game, ...procs.map((p) => h("option", { value: String(p.pid) }, `${p.exe} — ${p.title}`)));
    game.value = keepSelection(prev, procs.map((p) => String(p.pid)), guess ? String(guess.pid) : "");
    const chosen = procs.find((p) => String(p.pid) === game.value);
    gameSure = (gameSure && prev !== "" && game.value === prev) || (!!chosen && known.has(chosen.exe.toLowerCase()));
    buttons();
  };

  const goButton = (key: string, action: () => void) => h("button", { class: "btn secondary", onclick: action }, t(key));

  const renderResult = () => {
    const gs = lastTrial(sessions);
    if (!gs) return replace(result, h("p", null, t("trial.none")));
    const verdict = streamVerdict(gs);
    const bad = problems(gs);
    const s = gs.summary;
    const same = sameSetup(gs.obs_setup, setup);
    const fine = same !== false && (verdict === "ok" || verdict === "ok_no_net") && bad.length === 0;
    const line = (key: string, v: string) => h("li", null, `${t(key)}: ${v}`);
    replace(
      result,
      h("h3", null, t("trial.last")),
      h("p", { class: "sub" }, `${gs.game_exe} · ${t("mode." + gs.mode)} · ${formatDate(gs.started_at)} · ${formatDuration(gs.duration_s)}`),
      gs.obs_setup ? h("p", { class: "sub" }, tf("trial.with", { v: setupText(gs.obs_setup) })) : null,
      same === false ? h("p", { class: "alert-text" }, t("trial.changed")) : null,
      h("p", null, h("span", { class: `chip ${verdict?.startsWith("ok") ? "ok" : "warn"}` }, t("verdict." + verdict))),
      h(
        "ul",
        { class: "env" },
        line("trial.encoding", (s.obs_outputs ?? []).map((o) => t("obs.out." + o)).join(", ") || t("metric.na")),
        line("cmpt.game_fps", formatMetric(s.game_fps?.avg, "fps")),
        line("cmpt.render_lag", formatPct1(s.obs_render_lag_pct)),
        line("cmpt.skipped", formatPct1(s.obs_skipped_pct)),
        line("cmpt.dropped", formatPct1(s.obs_dropped_pct)),
      ),
      ...bad.map((p) => h("div", { class: "rec" }, h("span", { class: "chip warn" }, t("obsc.level_warn")), h("span", null, t("trial.p_" + p)))),
      fine ? h("p", { class: "found" }, t("trial.keep")) : null,
      h(
        "div",
        { class: "check-actions" },
        bad.includes("render") || bad.includes("vram") ? goButton("trial.go_measure", go.measure) : null,
        bad.includes("encoder") || bad.includes("network") ? goButton("trial.go_plan", go.plan) : null,
      ),
    );
  };

  const renderCompare = () => {
    const pair = pickComparison(sessions);
    const title = h("h2", null, t("cmpt.title"));
    if (!pair) return replace(compareBox, title, h("p", null, t("cmpt.none")));
    const rows = compareTrials(pair.before, pair.after);
    const end = outcome(rows);
    const head = (key: string, g: GameSession) => h("li", null, `${t(key)} (${formatDate(g.started_at)}): ${g.obs_setup ? setupText(g.obs_setup) : t("metric.na")}`);
    replace(
      compareBox,
      title,
      h("p", { class: "sub" }, `${pair.after.game_exe} · ${t("mode." + pair.after.mode)}`),
      sameLoad(pair.before.summary.obs_outputs, pair.after.summary.obs_outputs) ? null : h("p", { class: "alert-text" }, t("cmpt.unfair")),
      h("ul", { class: "env" }, head("cmpt.before", pair.before), head("cmpt.after", pair.after)),
      h("p", null, h("span", { class: `chip ${end === "better" ? "ok" : end === "same" ? "" : "warn"}` }, t("cmpt.o_" + end))),
      h(
        "table",
        { class: "roles" },
        h("thead", null, h("tr", null, ...["", t("cmpt.before"), t("cmpt.after"), t("cmpt.change")].map((x) => h("th", null, x)))),
        h(
          "tbody",
          null,
          ...rows.map((r) =>
            h(
              "tr",
              null,
              h("th", null, t("cmpt." + r.id)),
              h("td", null, value(r.before, r.unit)),
              h("td", null, value(r.after, r.unit)),
              h("td", { class: r.change === "better" ? "found" : r.change === "worse" ? "missing" : "" }, t("cmpt.c_" + r.change)),
            ),
          ),
        ),
      ),
      h("p", { class: "sub" }, t("cmpt.note")),
      h("div", { class: "check-actions" }, goButton("cmpt.go_back", go.backups)),
    );
  };

  const load = async () => {
    sessions = await recentSessions().catch(() => []);
    renderResult();
    renderCompare();
    await loadGames();
  };

  const paintObs = () => {
    obsNow.textContent = !outputs
      ? t("trial.obs_off")
      : outputs.length === 0
        ? tf("trial.obs_idle", { v: bufferNames(missing()) })
        : tf("games.obs_now", { que: outputs.map((o) => t("obs.out." + o)).join(", ") }) + (missing().length ? ` ${tf("trial.will_add", { v: bufferNames(missing()) })}` : "");
    verticalLabel.hidden = !hasVertical;
    buttons();
  };

  replace(
    testBox,
    h("h2", null, t("trial.title")),
    h("p", null, t("trial.intro")),
    current,
    h(
      "div",
      { class: "form" },
      h("label", { for: "trial-game" }, t("games.game"), game),
      h("button", { class: "btn secondary", onclick: () => void loadGames() }, t("games.refresh")),
      h("label", { for: "trial-mode" }, t("games.mode"), mode),
      h("label", { for: "trial-duration" }, t("games.duration"), duration),
    ),
    obsNow,
    verticalLabel,
    h("label", { class: "inline", for: "trial-auto" }, auto, t("trial.auto")),
    h("div", { class: "check-actions" }, start),
    message,
    progress.el,
    result,
  );
  paintObs();

  return {
    onSnapshot(s) {
      const next = s.obs ? obsOutputs(s.obs) : null;
      if (JSON.stringify(next) === JSON.stringify(outputs)) return;
      const on = replayStarted(outputs, next);
      outputs = next;
      paintObs();
      if (on) void autoBegin();
    },
    setReport(r) {
      hasVertical = !!r?.groups.some((g) => g.target === "vertical");
      paintObs();
      setup = r && { video: r.video, encodes: r.encodes };
      current.textContent = setup ? tf("trial.now", { v: setupText(setup) }) : "";
      renderResult();
    },
    refresh() {
      void load();
      // La prueba también se puede empezar en Juegos.
      void sessionProgress()
        .then((p) => setRunning(p.kind === "test"))
        .catch(() => undefined);
    },
    quiet,
    onDone() {
      setRunning(false);
      release();
      say(t("trial.done"));
      void load();
    },
    onError(code) {
      setRunning(false);
      release();
      say(errorText(code), true);
    },
  };
}
