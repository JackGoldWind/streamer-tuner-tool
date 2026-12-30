import { h, replace, type Child } from "../dom";
import { formatDate, tf, withPct } from "../format";
import { costLabelKey } from "../headset-logic";
import { t } from "../i18n";
import {
  closeProgram,
  connectionReport,
  diagnoseGame,
  errorText,
  gameVrReport,
  openModPage,
  refreshVrDb,
  searchGames,
  vrDbStatus,
  type CrashFacts,
  type Diagnosis,
  type EngineInfo,
  type GameVrReport,
  type ModRef,
  type SetupStep,
  type Symptom,
  type UniversalTraits,
  type VrDbStatus,
  type VrSupport,
} from "../ipc";
import {
  bestPick,
  connectionText,
  connectionWarning,
  crashAgeText,
  createFresh,
  issueToStep,
  loadedLines,
  loadedUniversalName,
  logAgeText,
  supportLabelKey,
  SYMPTOMS,
  worseModText,
} from "../vr-logic";
import { mountConnTest } from "./conntest";
import { mountSetup } from "./setup";

const motionKey = (v: boolean | null) => "vr.motion_controls." + String(v);

function engineText(e: EngineInfo | null): string | null {
  if (!e) return null;
  return e.version
    ? tf("vr.engine_version", { motor: e.engine, version: e.version.join(".") })
    : tf("vr.engine", { motor: e.engine });
}

/** Datos de un mod (autor, mandos, coste) con su botón "Abrir página". */
function modBlock(
  mod: ModRef,
  motion: boolean | null,
  say: (text: string, error?: boolean) => void,
): HTMLElement {
  return h(
    "div",
    { class: "vr-mod" },
    h("div", { class: "vr-mod-title" }, mod.title, " ", h("span", { class: "sub" }, mod.author ? tf("vr.by", { autor: mod.author }) : t("vr.author_na"))),
    h(
      "ul",
      { class: "env" },
      h("li", null, t(motionKey(motion))),
      h("li", null, t(costLabelKey(mod.cost)), mod.price_key ? h("span", { class: "sub" }, ` · ${t(mod.price_key)}`) : null),
    ),
    mod.guide_steps.length > 0
      ? h("div", null, h("h3", null, t("vr.guide")), h("ol", { class: "steps" }, ...mod.guide_steps.map((k) => h("li", null, t(k)))))
      : null,
    mod.website
      ? h(
          "button",
          { class: "btn secondary", onclick: () => void openModPage(mod.website).catch(() => say(t("vr.page_failed"), true)) },
          t("vr.open_page"),
        )
      : null,
  );
}

/** La mejor opción para jugar en VR: nativo, mod específico, universal o nada. */
export function bestPickBlock(
  support: VrSupport,
  traits: UniversalTraits | null,
  say: (text: string, error?: boolean) => void,
): HTMLElement {
  const pick = bestPick(support);
  if (!pick) return h("p", { class: "sub" }, t("vr.none"));
  if (pick.kind === "native") return h("p", null, t("vr.native." + support.native));
  if (pick.kind === "mod") return h("div", null, h("h3", null, t("vr.best")), modBlock(pick.mod, pick.mod.motion_controls, say));
  const u = pick.pick;
  const mod = u.mods[0];
  return h(
    "div",
    null,
    h("h3", null, t("vr.best")),
    h("p", null, tf("vr.universal_is", { tipo: u.kind === "Uuvr" ? "UUVR" : "UEVR" })),
    h("p", { class: "sub" }, t(u.tested_config ? "vr.universal_tested" : "vr.universal_untested")),
    h("p", { class: "sub" }, t("vr.universal_better")),
    mod ? modBlock(mod, traits ? traits.motion_controls : null, say) : h("p", { class: "sub" }, t("vr.universal_no_mod")),
  );
}

function dbFooter(status: VrDbStatus | null): string {
  if (!status || status.age_hours === null) return t("search.db_unknown");
  return (
    tf("search.db_date", { n: status.mods, h: status.age_hours }) +
    (status.skipped > 0 ? tf("search.db_skipped", { n: status.skipped }) : "")
  );
}

export function mountVrSearch(root: HTMLElement): void {
  const message = h("div", { class: "msg", role: "status" });
  const results = h("div");
  const footer = h("div", { class: "card" });
  const input = h("input", { type: "text", id: "vr-term", placeholder: t("search.placeholder") });
  let searching = false;
  let updating = false;
  let status: VrDbStatus | null = null;

  const say = (text: string, error = false) =>
    replace(message, text ? h("div", { class: error ? "alert-text" : "sub", role: error ? "alert" : "status" }, text) : null);

  const searchBtn = h("button", { class: "btn", onclick: () => void search() }, t("search.button"));
  const sync = () => {
    searchBtn.disabled = searching;
    searchBtn.textContent = searching ? t("search.waiting") : t("search.button");
    input.disabled = searching;
  };

  const renderFooter = () =>
    replace(
      footer,
      h("p", { class: "sub" }, dbFooter(status)),
      h("p", { class: "sub" }, t("search.credit")),
      h("button", { class: "btn secondary", disabled: updating || searching, onclick: () => void update() }, updating ? t("search.updating") : t("search.update")),
    );

  const search = async () => {
    if (searching) return;
    searching = true;
    say("");
    sync();
    try {
      const r = await searchGames(input.value);
      replace(
        results,
        r.offline ? h("p", { class: "sub", role: "status" }, t("search.offline")) : null,
        r.hits.length === 0 ? h("p", { class: "sub" }, t("search.empty")) : null,
        ...r.hits.map((hit) =>
          h(
            "div",
            { class: "card" },
            h("h2", null, hit.name, hit.installed ? h("span", { class: "chip ok" }, t("vr.installed")) : null),
            h("p", null, t(supportLabelKey(hit.support.kind))),
            engineText(hit.support.engine) ? h("p", { class: "sub" }, engineText(hit.support.engine)) : null,
            bestPickBlock(hit.support, hit.universal_traits, say),
          ),
        ),
      );
    } catch (e) {
      replace(results);
      say(errorText(e), true);
    }
    searching = false;
    sync();
    renderFooter();
  };

  const update = async () => {
    if (updating || searching) return;
    updating = true;
    say("");
    renderFooter();
    try {
      status = await refreshVrDb();
      say(t("search.updated"));
    } catch (e) {
      say(errorText(e), true);
    }
    updating = false;
    renderFooter();
  };

  input.addEventListener("keydown", (e) => {
    if ((e as KeyboardEvent).key === "Enter") void search();
  });

  replace(
    root,
    h("div", { class: "card" }, h("h2", null, t("search.title")), h("div", { class: "form" }, input, searchBtn)),
    message,
    results,
    footer,
  );
  renderFooter();
  void vrDbStatus()
    .then((s) => {
      status = s;
      renderFooter();
    })
    .catch(() => undefined);
}

/** Datos del último informe de cierre; si es anterior al último arranque, se dice con su fecha. */
function crashFacts(c: CrashFacts | null): HTMLElement {
  if (!c) return h("div", null, h("h3", null, t("crash.title")), h("p", { class: "sub" }, t("crash.none")));
  const na = t("metric.na");
  return h(
    "div",
    { class: "crash" },
    h("h3", null, t("crash.title")),
    h(
      "ul",
      { class: "env" },
      h("li", null, tf("crash.module", { dato: c.module ?? na })),
      h("li", null, tf("crash.method", { dato: c.managed_frame ?? na })),
      h("li", null, tf("crash.memory", { dato: c.memory_used_pct === null ? na : withPct(c.memory_used_pct) })),
      h("li", null, tf("crash.date", { dato: formatDate(c.happened_at) })),
    ),
    c.newer_than_log
      ? h("p", { class: "sub" }, crashAgeText(c))
      : h("p", { class: "alert-text", role: "status" }, crashAgeText(c)),
  );
}

/** Ficha "VR de este juego" con el diagnóstico "Algo falla", para la pestaña Juegos. */
export function mountGameVrCard(): { el: HTMLElement; load(exe: string | null): Promise<void> } {
  const el = h("div", { class: "card" });
  const message = h("div", { class: "msg", role: "status" });
  const title = h("h2");
  const staleBox = h("div", { role: "status" });
  const infoBox = h("div");
  const connBox = h("div");
  const diagMain = h("div");
  const diagData = h("div");
  const diagBox = h("div", null, diagMain, diagData);
  let setupSteps: SetupStep[] | null = null;
  const setup = mountSetup(
    (s) => {
      setupSteps = s;
      renderConn();
    },
    () => void refresh(),
  );
  const connTest = mountConnTest(() => {
    void setup.load(exe);
    void refresh();
  });
  // Las partes de la ficha se montan una sola vez: repintarlas nunca desengancha el panel Configurar.
  replace(el, title, staleBox, infoBox, connBox, connTest.el, setup.el, message, diagBox);
  let exe: string | null = null;
  const fresh = createFresh<GameVrReport>();
  let checkedAt: string | null = null;
  let loading = false;
  let symptom: Symptom = SYMPTOMS[0];
  let diagnosis: Diagnosis | null = null;
  let conflicts: string[] = [];
  let noHeadset = false;
  let diagnosing = false;
  let closing = false;
  let seq = 0;

  const say = (text: string, error = false) =>
    replace(message, text ? h("div", { class: error ? "alert-text" : "sub", role: error ? "alert" : "status" }, text) : null);

  const painted = new Map<HTMLElement, string>();
  /** Repinta una parte solo si cambió lo que muestra, y conserva el foco si estaba dentro. */
  const paint = (box: HTMLElement, key: string, build: () => Child[]) => {
    if (painted.get(box) === key) return;
    painted.set(box, key);
    const focusable = () => [...box.querySelectorAll<HTMLElement>("button, select, input")];
    const at = focusable().indexOf(document.activeElement as HTMLElement);
    replace(box, ...build());
    if (at >= 0) focusable()[at]?.focus();
  };

  /** Vuelve a leer el juego sin vaciar la ficha; si falla, lo anterior queda marcado como tal. */
  const refresh = async (): Promise<void> => {
    if (!exe) return;
    const target = exe;
    const result = await fresh.fetch(() => gameVrReport(target));
    if (result === "superseded") return;
    if (result === "ok") checkedAt = new Date().toISOString();
    render();
  };

  const worseText = (r: GameVrReport, mod: ModRef): string => {
    // Con cargador solo cuentan sus carpetas; el registro habla solo si no hay cargador, y con su fecha.
    const inFolders = loadedUniversalName([], r.state.plugins, r.loaded_detect_names);
    if (r.state.loader || inFolders) return worseModText(inFolders, mod);
    const log = r.state.log;
    return `${worseModText(loadedUniversalName(log?.mods ?? [], [], r.loaded_detect_names), mod)} — ${logAgeText(log?.modified ?? null)}`;
  };

  const diagnose = async (keepMessage = false) => {
    if (!exe || diagnosing) return;
    const mine = seq;
    diagnosing = true;
    if (!keepMessage) say("");
    renderDiag();
    try {
      // La ficha y los pasos se vuelven a leer a la vez, para que todo hable del mismo momento.
      void setup.load(exe);
      const [d] = await Promise.all([diagnoseGame(exe, symptom), refresh()]);
      if (mine !== seq) return;
      diagnosis = d;
      conflicts = [];
      noHeadset = false;
      if (d.matches.some((m) => m.id === "several_streamers")) {
        try {
          // Solo se ofrecen los programas que la comprobación de las gafas marca como estorbo.
          const rep = await connectionReport(exe);
          conflicts = rep.checks.filter((c) => c.status === "Fail" && c.fix.type === "CloseProgram").map((c) => String(c.fix.value));
        } catch (e) {
          if (String(e) === "no_headset") noHeadset = true;
          else say(errorText(e), true);
        }
      }
    } catch (e) {
      if (mine !== seq) return;
      say(errorText(e), true);
    }
    if (mine === seq) diagnosing = false;
    renderDiag();
  };

  const close = async (program: string) => {
    if (closing || !window.confirm(tf("headset.close_confirm", { programa: program }))) return;
    closing = true;
    renderDiag();
    try {
      await closeProgram(program, exe);
      say(t("headset.closed"));
    } catch (e) {
      say(errorText(e), true);
    }
    closing = false;
    await diagnose(true);
  };

  function renderDiag() {
    const sel = h(
      "select",
      { id: "diag-symptom", disabled: diagnosing },
      ...SYMPTOMS.map((s) => h("option", { value: s }, t("symptom." + s))),
    );
    sel.value = symptom;
    sel.addEventListener("change", () => (symptom = sel.value as Symptom));
    const d = diagnosis;
    replace(
      diagMain,
      h("h3", null, t("diag.title")),
      h(
        "div",
        { class: "form" },
        h("label", { for: "diag-symptom" }, t("diag.pick"), sel),
        h("button", { class: "btn", disabled: diagnosing, onclick: () => void diagnose() }, diagnosing ? t("diag.running") : t("diag.button")),
      ),
      d && d.matches.length === 0
        ? h(
            "div",
            null,
            h("p", null, t("diag.none")),
            d.facts.length > 0 ? h("p", { class: "sub" }, t("diag.facts")) : null,
            h("ul", { class: "env" }, ...d.facts.map((f) => h("li", null, t("fact." + f)))),
          )
        : null,
      d && d.matches.length > 0
        ? h(
            "ol",
            { class: "issues" },
            ...d.matches.map((m) =>
              h(
                "li",
                null,
                h("p", null, t(m.explain_key)),
                h("p", { class: "sub" }, h("strong", null, `${t("diag.solution")}: `), t(m.solution_key)),
                m.id === "several_streamers"
                  ? h(
                      "div",
                      { class: "check-actions" },
                      ...conflicts.map((c) => h("button", { class: "btn secondary", disabled: closing, onclick: () => void close(c) }, tf("diag.close", { programa: c }))),
                      noHeadset ? h("p", { class: "sub" }, t("diag.no_headset")) : null,
                      !noHeadset && conflicts.length === 0 ? h("p", { class: "sub" }, t("diag.no_closable")) : null,
                    )
                  : null,
                issueToStep(m.id, setupSteps)
                  ? h(
                      "div",
                      { class: "check-actions" },
                      h("button", { class: "btn secondary", onclick: () => setup.open(issueToStep(m.id, setupSteps) ?? undefined) }, t("diag.go_setup")),
                    )
                  : null,
              ),
            ),
          )
        : null,
    );
    renderDiagData();
  }

  /** Lo que el diagnóstico enseña de la ficha: informe de cierre y fecha del registro. */
  function renderDiagData() {
    const d = diagnosis;
    const crash = fresh.data?.crash ?? null;
    const log = fresh.data?.state.log ?? null;
    const isCrash = d?.symptom === "Crash";
    paint(diagData, JSON.stringify([d !== null, isCrash, isCrash ? crash : null, log?.modified, log !== null, fresh.stale]), () =>
      d
        ? [
            fresh.stale ? h("p", { class: "alert-text" }, t("game.vr_stale_mark")) : null,
            isCrash ? crashFacts(crash) : null,
            h("p", { class: "sub" }, log ? logAgeText(log.modified) : t("diag.no_log")),
          ]
        : [],
    );
  }

  function renderConn() {
    const c = fresh.data?.connection ?? null;
    const warn = setupSteps ? connectionWarning(setupSteps) : null;
    const text = c ? connectionText(c) : t("game.vr_conn_none");
    paint(connBox, JSON.stringify([text, warn, fresh.stale]), () => [
      h(
        "p",
        null,
        h("strong", null, `${t("game.vr_conn_title")}: `),
        text,
        fresh.stale ? ` (${t("game.vr_stale_mark")})` : null,
      ),
      warn ? h("p", { class: "alert-text", role: "alert" }, t(warn)) : null,
    ]);
  }

  function renderInfo() {
    const r = fresh.data;
    const shown = r && [r.support, r.state, r.loaded_is_worse, r.universal_traits, r.loaded_detect_names];
    paint(infoBox, JSON.stringify([exe, loading, shown]), () => {
      if (!exe) return [h("p", { class: "sub" }, t("game.vr_pick"))];
      if (loading || !r) return [h("p", { class: "sub" }, loading ? t("game.vr_loading") : t("metric.na"))];
      const worse = r.support.specific[0];
      return [
        h("p", null, t(supportLabelKey(r.support.kind))),
        engineText(r.support.engine) ? h("p", { class: "sub" }, engineText(r.support.engine)) : null,
        r.loaded_is_worse && worse ? h("p", { class: "alert-text", role: "alert" }, worseText(r, worse)) : null,
        bestPickBlock(r.support, r.universal_traits, say),
        h("h3", null, t("game.vr_loaded")),
        ...loadedLines(r.state).map((line, i) => h("p", i > 0 ? { class: "sub" } : null, line)),
        r.state.loader ? h("p", { class: "sub" }, t(r.state.loader.rai_pal ? "game.vr_raipal_yes" : "game.vr_raipal_no")) : null,
        r.state.loader && !r.state.loader.enabled ? h("p", { class: "sub" }, t("game.vr_loader_off")) : null,
      ];
    });
  }

  function render() {
    title.textContent = exe ? `${t("game.vr_title")} · ${exe}` : t("game.vr_title");
    const ready = exe !== null && !loading && fresh.data !== null;
    for (const part of [connBox, connTest.el, setup.el, diagBox]) part.hidden = !ready;
    const stale = ready && fresh.stale ? tf("game.vr_stale", { error: errorText(fresh.error), hora: formatDate(checkedAt) }) : "";
    paint(staleBox, stale, () => [stale ? h("p", { class: "alert-text" }, stale) : null]);
    renderInfo();
    renderConn();
    renderDiagData();
  }

  render();

  return {
    el,
    async load(next) {
      if (next !== null && next === exe && fresh.data) {
        // Mismo juego: solo se actualizan los datos; el panel, los borradores y el diagnóstico siguen.
        void setup.load(exe);
        void connTest.load(exe);
        await refresh();
        return;
      }
      seq += 1;
      exe = next;
      fresh.reset();
      checkedAt = null;
      setupSteps = null;
      diagnosis = null;
      conflicts = [];
      noHeadset = false;
      diagnosing = false;
      say("");
      void setup.load(exe);
      void connTest.load(exe);
      loading = exe !== null;
      render();
      renderDiag();
      if (!exe) return;
      const target = exe;
      const result = await fresh.fetch(() => gameVrReport(target));
      if (result === "superseded") return;
      loading = false;
      if (result === "ok") checkedAt = new Date().toISOString();
      else say(errorText(fresh.error), true);
      render();
    },
  };
}
