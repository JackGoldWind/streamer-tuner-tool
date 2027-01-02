import { h, replace } from "../dom";
import { formatDate, formatDuration, formatEvidence, formatMetric, formatMs, formatPct1, tf } from "../format";
import { verticalComparison } from "../headset-logic";
import { t } from "../i18n";
import {
  cancelSession,
  detectEnvironment,
  errorText,
  finishSession,
  getGame,
  getBaseline,
  listSessions,
  listWindowedProcesses,
  nvidiaState,
  MODES,
  obsState,
  sessionOwner,
  sessionProgress,
  setGame,
  startTest,
  stutterStart,
  stutterStatus,
  stutterStop,
  type Baseline,
  type GameProfile,
  type GameSession,
  type Mode,
  type ProcUsage,
  type SeriesStats,
  type Snapshot,
} from "../ipc";
import { createProgress } from "../progress";
import { keepSelection } from "../select";
import { missingObsData, obsOutputs, obsWasIdle, streamVerdict, warnObsBeforeTest, warnObsIdle } from "../session-checks";
import { onPrefs } from "../prefs";
import { modeOf } from "../profiles";
import { toolName } from "../tools";
import { meets } from "../nvidia";
import { mountPlayCommunity } from "./community-play";
import { mountGameFile } from "./gamefile";
import { mountBoost } from "./boost";
import { mountMods } from "./mods";
import { mountNvidia } from "./nvidia";
import { coverUrl } from "./covers";
import { mountOptimize } from "./optimize";
import { mountPicker, type Picked } from "./picker";
import { playButton } from "./play";
import { mountProfiles } from "./profiles";
import { mountShaders } from "./shaders";
import { mountShareNudge, shareResult } from "./share-result";
import { canShare } from "../profiles";
import { mountGameVrCard } from "./vrsearch";

const MANUAL = "__manual__";
/** Juego elegido en el buscador, que puede estar cerrado. */
const CLOSED = "exe:";
/** Sin límite: hasta que el usuario la pare. */
const NO_LIMIT = 0;
/** Duraciones de prueba ofrecidas, en segundos. */
const DURATIONS = [NO_LIMIT, 150, 300, 600, 1200, 1800, 3600];

const outputsText = (ids: string[]) => (ids.length > 0 ? ids.map((id) => t("obs.out." + id)).join(", ") : t("obs.out.none"));

function seriesText(s: SeriesStats | null | undefined, unit: "%" | "fps"): string {
  if (!s) return t("metric.na");
  return `${t("stat.avg")} ${formatMetric(s.avg, unit)} · ${t("stat.p95")} ${formatMetric(s.p95, unit)} · ${t("stat.max")} ${formatMetric(s.max, unit)}`;
}

function line(labelKey: string, value: string): HTMLElement {
  return h("li", null, h("span", { class: "label" }, `${t(labelKey)}: `), value);
}

export function recommendationText(r: GameSession["recommendations"][number]): string {
  return `${t(r.action_key)} ${tf("ev." + r.id, { valor: formatEvidence(r.evidence) })}`;
}

/** Línea de texto suelto (sin etiqueta) dentro de una lista. */
function plainLine(text: string): HTMLElement {
  return h("li", null, text);
}

/** Tabla del consumo medio por papel durante la prueba. */
function roleTable(rows: ProcUsage[]): HTMLElement {
  if (rows.length === 0) return h("p", { class: "sub" }, t("metric.na"));
  return h(
    "table",
    { class: "roles" },
    h(
      "thead",
      null,
      h(
        "tr",
        null,
        h("th", null, t("col.role")),
        h("th", null, t("col.gpu3d")),
        h("th", null, t("col.encoder")),
        h("th", null, t("col.vram")),
        h("th", null, t("col.cpu")),
        h("th", null, t("col.ram")),
      ),
    ),
    h(
      "tbody",
      null,
      ...rows.map((r) =>
        h(
          "tr",
          null,
          h("th", null, `${t("role." + r.role)} (${r.exe})`),
          h("td", null, formatMetric(r.gpu_3d_pct, "%")),
          h("td", null, formatMetric(r.gpu_encode_pct, "%")),
          h("td", null, formatMetric(r.vram_mb, "MB")),
          h("td", null, formatMetric(r.cpu_pct, "%")),
          h("td", null, formatMetric(r.ram_mb, "MB")),
        ),
      ),
    ),
  );
}

/** "solo X → en la prueba Y" con las cifras por proceso de OBS. */
function obsCompare(labelKey: string, alone: number, during: number | undefined): HTMLElement {
  return line(
    labelKey,
    tf("result.obs_cmp", { solo: formatMetric(alone, "%"), prueba: formatMetric(during, "%") }),
  );
}

/** Pasos para encontrar y corregir el render lag (plegado). */
function lagGuide(): HTMLElement {
  return h(
    "details",
    { class: "card" },
    h("summary", null, t("lag.title")),
    h("p", { class: "sub" }, t("lag.what")),
    h("ol", null, ...[1, 2, 3, 4, 5, 6, 7].map((n) => h("li", null, t(`lag.step${n}`)))),
    h("p", { class: "sub" }, t("lag.note")),
  );
}

function resultCard(gs: GameSession, baseline: Baseline | null, goBaseline: () => void): HTMLElement {
  const s = gs.summary;
  const d = s.detail ?? {};
  const verdict = streamVerdict(gs);
  const obsDuring = (s.role_usage ?? []).find((r) => r.role === "Obs");
  const vertical = plainLine(t("cmp.vertical_" + verticalComparison(baseline?.vertical_active, s.vertical_active)));
  const margin = baseline
    ? h(
        "div",
        null,
        h("h3", null, t("result.margin")),
        h("p", { class: "sub" }, t("result.margin_note")),
        h(
          "ul",
          { class: "env" },
          obsCompare("result.obs_encoder_cmp", baseline.obs_usage.gpu_encode_pct, obsDuring?.gpu_encode_pct),
          obsCompare("result.obs_3d_cmp", baseline.obs_usage.gpu_3d_pct, obsDuring?.gpu_3d_pct),
          line("result.gpu_encoder_p95", formatMetric(s.encoder_pct?.p95, "%")),
          line("result.gpu_vram_p95", formatMetric(s.vram_pct?.p95, "%")),
          vertical,
        ),
      )
    : h(
        "div",
        null,
        h("h3", null, t("result.margin")),
        h("p", { class: "sub" }, t("result.no_baseline") + " "),
        h("button", { class: "btn secondary", onclick: goBaseline }, t("result.go_baseline")),
      );

  const recs = gs.recommendations.length
    ? gs.recommendations.map((r) =>
        h("div", { class: "rec" }, h("span", { class: "tag" }, t("rec.tag")), h("span", null, recommendationText(r))),
      )
    : [h("p", { class: "sub" }, t("result.no_recs"))];

  return h(
    "div",
    { class: "card result" },
    h(
      "h2",
      null,
      `${gs.game_exe} · ${t("mode." + gs.mode)}`,
      gs.incomplete ? h("span", { class: "chip warn" }, t("result.incomplete")) : null,
      missingObsData(gs) ? h("span", { class: "chip warn" }, t("result.no_obs_data")) : null,
      obsWasIdle(gs) ? h("span", { class: "chip warn" }, t("result.obs_idle")) : null,
    ),
    h("p", { class: "sub" }, `${formatDate(gs.started_at)} · ${tf("result.duration", { t: formatDuration(gs.duration_s) })}`),
    verdict
      ? h("p", null, h("span", { class: `chip ${verdict.startsWith("ok") ? "ok" : "warn"}` }, t("verdict." + verdict)))
      : null,
    h("h3", null, t("result.usage")),
    h(
      "ul",
      { class: "env" },
      line("result.vram", seriesText(s.vram_pct, "%")),
      line("result.encoder", seriesText(s.encoder_pct, "%")),
      line("result.gpu", seriesText(d.gpu_pct, "%")),
      line("result.cpu", seriesText(d.cpu_pct, "%")),
      line("result.cpu_core", seriesText(d.cpu_core_pct, "%")),
      line("result.ram", seriesText(d.ram_pct, "%")),
      line("result.frametime", formatMs(d.game_frametime_ms?.avg)),
      line("result.game_fps", seriesText(s.game_fps, "fps")),
      line("result.obs_outputs", s.obs_outputs ? outputsText(s.obs_outputs) : t("metric.na")),
      line("result.obs_dropped", formatPct1(s.obs_dropped_pct)),
      line("result.obs_skipped", formatPct1(s.obs_skipped_pct)),
      line("result.obs_render_lag", formatPct1(s.obs_render_lag_pct)),
      d.lag
        ? plainLine(
            tf("result.lag_where", {
              n: formatDuration(d.lag.seconds),
              t: formatDuration(d.lag.worst_at_s),
              pct: formatPct1(d.lag.worst_pct),
            }),
          )
        : null,
      line("result.obs_real_fps", d.obs_fps_avg == null ? t("metric.na") : tf("result.obs_real_fps_v", { avg: formatMetric(d.obs_fps_avg, "fps"), min: formatMetric(d.obs_fps_min, "fps") })),
      line("result.obs_render_ms", formatMs(d.obs_render_ms?.avg)),
      line("result.obs_fps", formatMetric(s.obs_output_fps, "fps")),
      line("result.vr_streamer", formatMetric(s.vr_streamer_encode_pct, "%")),
      line("result.headset_fps", formatMetric(s.headset?.fps, "fps")),
      line("result.reprojection", formatPct1(s.headset?.reprojected_pct)),
      vertical.cloneNode(true) as HTMLElement,
    ),
    h("h3", null, t("result.roles")),
    roleTable(s.role_usage ?? []),
    margin,
    h("h3", null, t("result.recs")),
    ...recs,
  );
}

export function mountGames(
  root: HTMLElement,
  goBaseline: () => void,
): { refresh(): void; open(id: string): void; onSnapshot(s: Snapshot): void; onDone(gs: GameSession): void; onError(code: string): void } {
  const procSelect = h("select", { id: "game-proc" });
  const manual = h("input", { type: "text", placeholder: t("games.manual_placeholder"), id: "game-manual" });
  const modeSelect = h(
    "select",
    { id: "game-mode" },
    ...MODES.map((m) => h("option", { value: m }, t("mode." + m))),
  );
  const durationSelect = h(
    "select",
    { id: "game-duration" },
    ...DURATIONS.map((s) => h("option", { value: String(s) }, s === NO_LIMIT ? t("games.no_limit") : formatDuration(s))),
  );
  const profileSelect = h("select", { id: "game-profile" });
  /** Muestra los perfiles del juego elegido y mantiene el que hubiera. */
  const paintProfiles = (wanted = profileSelect.value) => {
    const mine = profiles.of(chosen()?.exe ?? "");
    replace(profileSelect, h("option", { value: "" }, t("games.no_profile")), ...mine.map((p) => h("option", { value: p.id }, p.name)));
    profileSelect.value = mine.some((p) => p.id === wanted) ? wanted : "";
  };
  profileSelect.addEventListener("change", () => {
    const p = profiles.of(chosen()?.exe ?? "").find((x) => x.id === profileSelect.value);
    if (p) modeSelect.value = modeOf(p);
    paintObs();
  });
  modeSelect.addEventListener("change", () => {
    const p = profiles.of(chosen()?.exe ?? "").find((x) => x.id === profileSelect.value);
    // Un perfil de solo jugar no describe una prueba con directo, ni al revés.
    if (p && modeOf(p) !== modeSelect.value) profileSelect.value = "";
    paintObs();
  });
  const obsNow = h("p", { class: "sub" });
  const replayTip = h("p", { class: "sub" }, t("games.replay_tip"));
  /** Qué codifica OBS ahora; `null` sin lectura de OBS. */
  let outputs: string[] | null = null;
  const message = h("div", { class: "msg", role: "status" });
  const resultBox = h("div");
  const historyBox = h("div", { class: "card" });
  const vrCard = mountGameVrCard();
  let procs: Awaited<ReturnType<typeof listWindowedProcesses>> = [];
  let found: Picked | null = null;

  /** Sin RivaTuner, los FPS los da Stuttometer. */
  const noRtss = h("input", { type: "checkbox" });
  let rtssAsked = false;
  let ownStutter = false;
  const endStutter = () => {
    if (ownStutter) void stutterStop();
    ownStutter = false;
  };
  const startBtn = h("button", { class: "btn", onclick: () => void begin() }, t("games.start"));
  const finish = () => {
    void finishSession().catch((e) => say(errorText(e), true));
  };
  const progress = createProgress("test", "games.progress", () => {
    if (!window.confirm(t("games.discard_confirm"))) return;
    void cancelSession()
      .then(() => {
        endStutter();
        progress.stop();
        startBtn.disabled = false;
        say(t("games.cancelled"));
      })
      .catch((e) => say(errorText(e), true));
  }, finish);
  const say = (text: string, error = false) =>
    replace(message, text ? h("div", { class: error ? "alert-text" : "sub" }, text) : null);

  const heading = h("h1", null);
  const art = h("div", { class: "game-art" });
  /** Lo que depende del juego: se esconde mientras se busca su programa. */
  const panels = h("div");
  /** Nombre y fondo del juego elegido, arriba de todo. */
  const paintHead = () => {
    const exe = chosen()?.exe ?? null;
    const mine = current();
    panels.hidden = mine?.exe === null;
    replace(heading, mine?.name ?? (exe ? toolName(exe) : t("tab.games")));
    picker.mark(exe?.toLowerCase() ?? null);
    play.refresh();
    art.style.backgroundImage = "";
    head.classList.remove("with-art");
    if (!mine) return;
    void coverUrl(mine.id, true).then((url) => {
      if (!url || found !== mine) return;
      art.style.backgroundImage = `url("${url}")`;
      head.classList.add("with-art");
    });
  };

  /** Recarga la lista y mantiene el juego elegido si sigue en marcha. */
  const loadProcs = async () => {
    const [list, game] = await Promise.all([listWindowedProcesses().catch(() => []), getGame().catch(() => null)]);
    procs = list;
    paintProcs(procSelect.value, game);
    syncManual();
    void loadHistory();
    void loadVrCard();
    paintProfiles();
    others.select();
    paintHead();
    // Lo elegido puede haber cambiado solo, al abrir o cerrar un juego.
    const exe = chosen()?.exe ?? null;
    if (exe !== shownExe) {
      refreshGame();
      void nudge.refresh();
    }
  };
  /** Rehace la lista de programas y deja elegido `prev` si sigue ahí. */
  const paintProcs = (prev: string, game: string | null = null) => {
    // Una ventana cualquiera no es un juego: sin elegir nada, solo vale el que ya se vigila.
    const live = game?.toLowerCase();
    const watched = procs.find((p) => p.exe.toLowerCase() === live);
    // El del buscador pasa a la lista de abiertos en cuanto arranca.
    const open = found && procs.find((p) => p.exe.toLowerCase() === found?.exe);
    const closed = found && !open ? CLOSED + (found.exe ?? "") : null;
    const values = [...procs.map((p) => String(p.pid)), ...(closed ? [closed] : [])];
    replace(
      procSelect,
      closed && found ? h("option", { value: closed }, found.exe ? tf("games.closed", { name: found.name, exe: found.exe }) : found.name) : null,
      ...procs.map((p) => h("option", { value: String(p.pid) }, `${p.exe} — ${p.title}`)),
      h("option", { value: MANUAL }, t("games.manual")),
    );
    procSelect.value = keepSelection(prev.startsWith(CLOSED) && open ? String(open.pid) : prev, [...values, MANUAL], closed ?? (watched ? String(watched.pid) : MANUAL));
  };
  const syncManual = () => {
    manual.hidden = procSelect.value !== MANUAL;
  };
  const chosen = (): { exe: string; pid: number | null } | null => {
    if (procSelect.value === MANUAL) {
      const exe = manual.value.trim();
      return exe ? { exe, pid: null } : null;
    }
    if (procSelect.value === CLOSED) return null;
    if (procSelect.value.startsWith(CLOSED)) return { exe: procSelect.value.slice(CLOSED.length), pid: null };
    const p = procs.find((x) => String(x.pid) === procSelect.value);
    return p ? { exe: p.exe, pid: p.pid } : null;
  };

  const loadVrCard = () => vrCard.load(chosen()?.exe ?? null);

  /** `go`: el usuario la ha pedido, y su sitio puede estar fuera de la vista. */
  const showSession = async (gs: GameSession, go = false) => {
    let b: Baseline | null = null;
    try {
      b = await getBaseline();
    } catch {
      b = null;
    }
    replace(resultBox, gs.mode.endsWith("Off") ? shareResult(gs, gameId(), () => (void profiles.reload(), void loadHistory()), () => go && resultBox.scrollIntoView({ block: "start" })) : null, resultCard(gs, b, goBaseline));
    if (go) resultBox.scrollIntoView({ block: "start" });
  };

  const loadHistory = async () => {
    const c = chosen();
    if (!c) return replace(historyBox, h("h2", null, t("games.history")), h("p", { class: "sub" }, t("games.history_pick")));
    let list: GameSession[] = [];
    try {
      list = await listSessions(c.exe);
    } catch {
      list = [];
    }
    replace(
      historyBox,
      h("h2", null, `${t("games.history")} · ${c.exe}`),
      list.length === 0
        ? h("p", { class: "sub" }, t("games.history_empty"))
        : h(
            "ul",
            { class: "history" },
            ...list.map((gs) =>
              h(
                "li",
                null,
                h(
                  "button",
                  { class: "link", onclick: () => void showSession(gs, true) },
                  `${formatDate(gs.started_at)} · ${t("mode." + gs.mode)}`,
                ),
                gs.incomplete ? h("span", { class: "chip warn" }, t("result.incomplete")) : null,
                gs.played?.public ? h("span", { class: "chip" }, t("pub.chip")) : canShare(gs) ? h("button", { class: "link", onclick: () => void showSession(gs, true) }, t("pub.share")) : null,
              ),
            ),
          ),
    );
  };

  const paintObs = () => {
    const alone = modeSelect.value.endsWith("Off");
    replayTip.hidden = alone;
    // Solo jugar se compara con otros equipos: OBS tiene que estar parado.
    const inTheWay = alone && outputs !== null && outputs.length > 0;
    obsNow.className = inTheWay ? "alert-text" : "sub";
    obsNow.textContent = inTheWay ? tf("games.obs_in_the_way", { que: outputsText(outputs ?? []) }) : outputs ? tf("games.obs_now", { que: outputsText(outputs) }) : t("games.obs_none");
  };

  /** `force`: el usuario ya vio el aviso de OBS desconectado y quiere seguir. */
  const begin = async (force = false) => {
    const c = chosen();
    if (!c) return say(t("games.pick_first"), true);
    say("");
    const mode = modeSelect.value as Mode;
    const profile = profileSelect.value || null;
    if (!force) {
      const obs = await obsState().catch(() => "not_configured" as const);
      const warning = warnObsBeforeTest(mode, obs) ? "games.obs_warning" : warnObsIdle(mode, outputs) ? "games.obs_idle" : null;
      if (warning) {
        return replace(
          message,
          h("div", { class: "alert-text" }, t(warning)),
          h("button", { class: "btn secondary", onclick: () => void begin(true) }, t("games.start_anyway")),
        );
      }
    }
    try {
      if (noRtss.checked && !(await stutterStatus()).running) {
        await setGame(c.exe, c.pid);
        say(t("stut.asking"));
        await stutterStart({ general: false, preset: "balanced", audio: true, judder: true, loading: false });
        ownStutter = true;
        say("");
      }
      await startTest(c.exe, c.pid, mode, Number(durationSelect.value), profile);
      sessionOwner.kind = "test";
      startBtn.disabled = true;
      replace(resultBox);
      progress.start();
    } catch (e) {
      endStutter();
      say(errorText(e), true);
    }
  };

  const changed = () => {
    syncManual();
    void loadHistory();
    void nudge.refresh();
    void loadVrCard();
    paintProfiles();
    others.select();
    paintHead();
    refreshGame();
  };
  let shownExe: string | null = null;
  /** El de la biblioteca, si es el elegido. */
  const current = (): Picked | null => (found && (chosen()?.exe.toLowerCase() === found.exe || procSelect.value === CLOSED) ? found : null);
  const gameId = () => current()?.id ?? null;
  const refreshGame = () => {
    // Mirar sus carpetas lleva tiempo: solo si se está viendo.
    if (!modsBox.parentElement?.hidden) void mods.refresh();
    if (!boostBox.parentElement?.hidden) void boost.refresh();
    shownExe = chosen()?.exe ?? null;
    void optimize.refresh();
    void shaders.refresh();
    void gameFile.refresh();
    void nvidia.refresh();
  };
  const picker = mountPicker((p) => {
    found = p;
    const open = procs.find((x) => x.exe.toLowerCase() === p.exe);
    paintProcs(open ? String(open.pid) : CLOSED + (p.exe ?? ""));
    changed();
    // Puede haberse abierto o cerrado desde la última vez que se miró.
    if (p.exe) void loadProcs();
  });
  procSelect.addEventListener("change", changed);
  manual.addEventListener("change", changed);

  const testBox = h("div", { class: "card" });
  /** Deja la prueba lista para ese perfil; empezarla es cosa del usuario. */
  const prepare = (p: GameProfile) => {
    const running = procs.find((x) => x.exe.toLowerCase() === p.game);
    procSelect.value = running ? String(running.pid) : MANUAL;
    if (!running) manual.value = p.game;
    changed();
    paintProfiles(p.id);
    modeSelect.value = modeOf(p);
    paintObs();
    showTab("test");
    say(tf(running ? "games.ready" : "games.ready_closed", { name: p.name }));
    testBox.scrollIntoView({ behavior: "smooth", block: "center" });
    // Sin sus ajustes de NVIDIA puestos, la prueba no contaría para este perfil.
    if (p.nvidia) void nvidiaState(p.game).then((s) => !meets(p.nvidia ?? {}, s.setup) && say(tf("games.nv_missing", { name: p.name }), true), () => undefined);
  };
  const [profilesBox, othersBox] = [h("div", { class: "card" }), h("div", { class: "card" })];
  const profiles = mountProfiles(profilesBox, { game: () => chosen()?.exe ?? null, test: prepare, changed: () => paintProfiles(), nvidia: () => (void nvidia.refresh(true), void optimize.refresh()) });
  const nvidiaBox = h("div", { class: "card" });
  const nvidia = mountNvidia(nvidiaBox, { game: () => chosen()?.exe ?? null });
  const fileBox = h("div", { class: "card" });
  const gameFile = mountGameFile(fileBox, { game: () => chosen()?.exe ?? null, id: gameId, name: () => current()?.name ?? null });
  const optBox = h("div", { class: "card" });
  const optimize = mountOptimize(optBox, { game: () => chosen()?.exe ?? null, id: gameId, changed: () => (void nvidia.refresh(true), void gameFile.refresh()), advanced: () => showTab("more") });
  const others = mountPlayCommunity(othersBox, { game: () => chosen()?.exe ?? null, saved: () => void profiles.reload() });
  void others.refresh();

  replace(
    testBox,
      h("h2", null, t("games.title")),
      h(
        "div",
        { class: "form" },
        h("label", { for: "game-proc" }, t("games.game"), procSelect),
        manual,
        h("button", { class: "btn secondary", onclick: () => void loadProcs() }, t("games.refresh")),
        h("label", { for: "game-profile" }, t("games.profile"), profileSelect),
        h("label", { for: "game-mode" }, t("games.mode"), modeSelect),
        h("label", { for: "game-duration" }, t("games.duration"), durationSelect),
      ),
      h("p", { class: "sub" }, t("games.instructions")),
      replayTip,
      obsNow,
      h("label", { class: "inline" }, noRtss, t("games.no_rtss")),
      startBtn,
      message,
  );
  const modsBox = h("div");
  const mods = mountMods(modsBox, { game: () => chosen()?.exe ?? null, id: gameId, name: () => current()?.name ?? null });
  const boostBox = h("div");
  const boost = mountBoost(boostBox, { game: () => chosen()?.exe ?? null, id: gameId });
  const shadersBox = h("div", { class: "card" });
  const shaders = mountShaders(shadersBox, { game: () => chosen()?.exe ?? null, id: gameId });
  const play = playButton({ id: () => current()?.id ?? null, exe: () => current()?.exe ?? null, name: () => current()?.name ?? null });
  const GROUPS = { opt: [optBox, shadersBox], boost: [boostBox], more: [fileBox, nvidiaBox], mods: [modsBox], test: [testBox, resultBox, historyBox, lagGuide()], profiles: [profilesBox, othersBox], vr: [vrCard.el] };
  const nudgeBox = h("div", { class: "nv-pending" });
  const nudge = mountShareNudge(nudgeBox, {
    exe: () => chosen()?.exe ?? null,
    id: gameId,
    open(gs) {
      showTab("test");
      void showSession(gs, true);
    },
  });
  type Group = keyof typeof GROUPS;
  const tabs = {} as Record<Group, HTMLElement>;
  const groups = {} as Record<Group, HTMLElement>;
  const showTab = (id: Group) => {
    for (const g of Object.keys(GROUPS) as Group[]) {
      groups[g].hidden = g !== id;
      tabs[g].setAttribute("aria-selected", String(g === id));
    }
    // En los dos sitios se cambia lo mismo: al entrar se vuelve a leer.
    if (id === "test" && !rtssAsked) {
      rtssAsked = true;
      void detectEnvironment().then((e) => (noRtss.checked = !e.rtss_running), () => undefined);
    }
    if (id === "opt") {
      void optimize.refresh();
      void shaders.refresh();
    }
    if (id === "mods") void mods.refresh();
    if (id === "boost") void boost.refresh();
    if (id === "more") {
      void nvidia.refresh();
      void gameFile.refresh();
    }
  };
  for (const g of Object.keys(GROUPS) as Group[]) {
    tabs[g] = h("button", { role: "tab", class: "tab", onclick: () => showTab(g) }, t("gtab." + g));
    groups[g] = h("div", { role: "tabpanel" }, ...GROUPS[g]);
  }
  panels.append(...Object.values(groups));
  onPrefs((p) => (tabs.vr.hidden = !p.vr));
  const head = h("header", { class: "game-head" }, art, h("div", null, heading, picker.status));
  replace(root, h("div", { class: "games" }, picker.el, h("div", { class: "game-main" }, head, h("div", { class: "tabs-bar" }, h("nav", { class: "tabs", role: "tablist" }, ...Object.values(tabs)), play.el), play.status, progress.el, nudgeBox, panels)));
  showTab("opt");

  paintObs();
  void loadProcs();
  void sessionProgress()
    .then((p) => {
      if (p.kind === "test") {
        startBtn.disabled = true;
        progress.start();
      }
    })
    .catch(() => undefined);


  return {
    refresh() {
      void profiles.reload();
      void others.refresh();
      refreshGame();
    },
    open(id) {
      showTab("opt");
      void picker.choose(id);
    },
    onSnapshot(s) {
      const next = s.obs ? obsOutputs(s.obs) : null;
      if (JSON.stringify(next) === JSON.stringify(outputs)) return;
      outputs = next;
      paintObs();
    },
    onDone(gs) {
      endStutter();
      progress.stop();
      startBtn.disabled = false;
      say("");
      void showSession(gs);
      void nudge.refresh();
      void loadHistory();
      void profiles.reload();
    },
    onError(code) {
      endStutter();
      progress.stop();
      startBtn.disabled = false;
      say(errorText(code), true);
    },
  };
}
