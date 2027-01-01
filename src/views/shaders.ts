import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, kitOpen, kitPut, modsCancel, modsProgress, modsState, packsTool, shadersByHand, shadersRecord, shadersState, shadersWarm, type Shaders } from "../ipc";

/** «Menos tirones»: prepara los shaders del juego con SCSKiller antes de jugar. */
export function mountShaders(box: HTMLElement, hooks: { game(): string | null; id(): string | null }): { refresh(): Promise<void> } {
  let state: Shaders | null = null;
  let busy = false;
  let turn = 0;
  let shown = "";
  let tried = "";
  const body = h("div");
  const status = h("div", { class: "msg", role: "status" });
  const who = () => ({ game: hooks.id() ?? "", exe: hooks.game() ?? "" });
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const run = async (work: () => Promise<unknown>, done: string, stopped = "", quiet = false) => {
    if (busy) return;
    busy = true;
    const mark = shown;
    const text = h("div", null, t("mod.phase_search"));
    const bar = h("progress", { max: "1" });
    const stop = h("button", { class: "link", onclick: () => void modsCancel() }, t("sh.stop"));
    replace(status, h("div", { class: "nv-pending" }, text, bar, stop));
    paint();
    const timer = setInterval(() => {
      void modsProgress().then((p) => {
        if (!p || !busy) return;
        const amount = !p.total ? "" : p.phase === "download" ? ` ${(p.done / 1e6).toFixed(0)} / ${(p.total / 1e6).toFixed(0)} MB` : ` ${p.done.toLocaleString()} / ${p.total.toLocaleString()}`;
        text.textContent = t("mod.phase_" + p.phase) + amount;
        if (p.total) bar.value = p.done / p.total;
        else bar.removeAttribute("value");
      }, () => undefined);
    }, 500);
    let end: [string, boolean] = [done, false];
    try {
      await work();
    } catch (e) {
      end = String(e) === "cancelled" ? [stopped || t("mod.cancelled"), false] : [quiet ? "" : errorText(e), true];
    }
    clearInterval(timer);
    busy = false;
    // Si ya se mira otro juego, ese aviso no es suyo.
    say(mark === shown ? end[0] : "", end[1]);
    await load();
  };

  const record = async (on: boolean) => {
    const s = on ? await modsState(who()).catch(() => null) : null;
    if (s?.anticheat && !window.confirm(t("sh.ac_ask"))) return;
    void run(() => shadersRecord(who(), on, !!s?.anticheat), t(on ? "sh.rec_on" : "sh.rec_off"));
  };

  const paint = () => {
    const s = state;
    box.hidden = !s || !hooks.game();
    if (!s) return;
    const btn = (text: string, go: () => void, main = false) => h("button", { class: main ? "btn" : "btn secondary", disabled: busy, onclick: go }, text);
    const link = (text: string, go: () => void) => h("button", { class: "link", onclick: go }, text);
    const page = link(t("mod.tool_open"), () => void packsTool("scskiller").catch((e) => say(errorText(e), true)));
    const open = link(tf("kit.open", { name: "SCSKiller" }), () => void kitOpen(who(), "scskiller").catch((e) => say(errorText(e), true)));
    const again = link(t("kit.again"), () => void load());
    const auto = s.auto
      ? h("div", { class: "nv-pending" }, h("p", null, tf("sh.auto", { n: s.recorders })), h("p", { class: "sub" }, t("sh.auto_help")), btn(t("sh.by_hand"), () => void run(() => shadersByHand(who()), t("sh.by_hand_done"), t("sh.by_hand_stopped")), true))
      : s.stray
        ? h("div", { class: "nv-pending" }, h("p", null, tf("sh.stray", { n: s.stray })), btn(t("sh.stray_go"), () => void run(() => shadersByHand(who()), t("sh.by_hand_done"), t("sh.by_hand_stopped"))))
        : null;
    if (!s.installed) {
      return replace(body, h("p", null, t("sh.missing")), h("p", { class: "sub" }, t("sh.welcome")), h("div", { class: "row" }, btn(t("kit.get_setup"), () => void run(() => kitPut(who(), "scskiller", false), t("kit.setup_open")), true), again, page));
    }
    if (!s.listed) return replace(body, auto, h("p", null, t("err.sh_unknown")), h("div", { class: "row" }, open, again));
    const time = s.seconds ? tf("sh.time", { n: Math.max(1, Math.round(s.seconds / 60)) }) : "";
    const size = s.bytes ? tf("sh.size", { gb: (s.bytes / 1e9).toFixed(1) }) : "";
    const can = s.status === "ready" || s.status === "stale" || s.status === "warmed";
    replace(
      body,
      auto,
      h("p", { class: s.status === "warmed" ? "found" : "" }, t("sh.st_" + s.status)),
      can ? h("p", { class: "sub" }, [s.count ? tf("sh.count", { n: s.count.toLocaleString() }) : "", time, size].filter(Boolean).join(" · ")) : null,
      can ? h("p", { class: "sub" }, t("sh.warm_help")) : null,
      h(
        "div",
        { class: "row" },
        can ? btn(t(s.status === "warmed" ? "sh.again" : "sh.warm"), () => void run(() => shadersWarm(who()), t("sh.done"), t("sh.stopped")), s.status !== "warmed") : null,
        s.recorder ? btn(t("sh.rec_stop"), () => void record(false)) : s.can_record ? btn(t("sh.rec_start"), () => void record(true), s.status === "needs_recording" && !s.auto) : null,
        open,
        page,
      ),
      s.recorder || s.can_record ? h("p", { class: "sub" }, t(s.recorder ? "sh.rec_now" : "sh.rec_help")) : null,
    );
  };

  const load = async () => {
    const mark = ++turn;
    const { game, exe } = who();
    const s = game && exe ? await shadersState(game).catch(() => null) : null;
    if (mark !== turn) return;
    state = s;
    paint();
    // De fábrica graba en todos los juegos: la primera vez se apaga sin que haya que pedirlo.
    if (s?.first && !busy && tried !== shown) {
      tried = shown;
      void run(() => shadersByHand(who()), t("sh.auto_off"), t("sh.by_hand_stopped"), true);
    }
  };
  replace(box, h("h2", null, t("sh.title")), h("p", { class: "sub" }, t("sh.intro")), body, status);
  box.hidden = true;
  return {
    async refresh() {
      const key = `${hooks.id()}|${hooks.game()}`;
      if (key !== shown) {
        shown = key;
        state = null;
        if (!busy) say("");
      }
      await load();
    },
  };
}
