import { h, replace, type Child } from "../dom";
import { formatDate, tf } from "../format";
import { costLabelKey } from "../headset-logic";
import { t } from "../i18n";
import {
  applyConnectionFix,
  chooseConnection,
  connectionOptions,
  errorText,
  gameConnection,
  markConnection,
  openConnectionProgram,
  type Check,
  type ConnOption,
  type ConnOptions,
  type ConnectionMode,
  type GameConnection,
} from "../ipc";
import { connectionMismatch, openProgramKey, rememberedText } from "../conn-logic";
import { connectionText } from "../vr-logic";

export interface ConnTestPanel {
  el: HTMLElement;
  load(exe: string | null): Promise<void>;
}

/** Panel "Probar conexiones" de la ficha de un juego. `onChanged`: cambió la conexión elegida o su
 * resultado, o se aplicó un arreglo, y el resto de la ficha debe volver a leerse. */
export function mountConnTest(onChanged: () => void): ConnTestPanel {
  const live = h("div", { class: "sr-status", role: "status" });
  const body = h("div");
  const el = h("div", { class: "conntest" }, live, body);
  let exe: string | null = null;
  let open = false;
  let busy = false;
  let loading = false;
  let waiting = false;
  let saved: GameConnection | null = null;
  let data: ConnOptions | null = null;
  let note: { text: string; error: boolean } | null = null;
  // Cada cambio de juego invalida lo que estuviera en vuelo.
  let seq = 0;
  let wantFocus = "";

  const modeName = (m: ConnectionMode) => t("mode." + m);

  const fetchOptions = async (): Promise<void> => {
    if (!exe) return;
    const mine = seq;
    loading = true;
    render();
    try {
      const next = await connectionOptions(exe);
      if (mine !== seq) return;
      data = next;
      saved = next.game;
    } catch (e) {
      if (mine !== seq) return;
      data = null;
      note = { text: errorText(e), error: true };
    }
    loading = false;
    render();
  };

  /** Ejecuta una acción con los botones bloqueados y vuelve a comprobar, salga bien o mal. */
  const run = async (fn: (exe: string) => Promise<void>, ok: string | null, uac = false): Promise<void> => {
    if (busy || loading || !exe) return;
    const mine = seq;
    const a = document.activeElement;
    wantFocus = a instanceof HTMLElement && el.contains(a) ? a.id : "";
    busy = true;
    waiting = uac;
    note = null;
    render();
    let error: unknown = null;
    try {
      await fn(exe);
    } catch (e) {
      error = e;
    }
    if (mine !== seq) return;
    busy = false;
    waiting = false;
    note = error !== null ? { text: errorText(error), error: true } : ok ? { text: ok, error: false } : null;
    onChanged();
    await fetchOptions();
  };

  const recheck = () => {
    if (busy || loading) return;
    note = null;
    wantFocus = "conn-recheck";
    void fetchOptions();
  };

  const button = (id: string, label: string, onclick: () => void, primary = false) =>
    h("button", { id: `conn-${id}`, class: primary ? "btn" : "btn secondary", disabled: busy || loading, onclick }, label);

  const problem = (o: ConnOption, c: Check): HTMLElement => {
    const fix = c.fix;
    const id = `fix-${o.mode}-${c.id}`;
    const conflict = c.id.startsWith("conflict:");
    const label = conflict ? tf("check.conflict", { programa: c.id.slice("conflict:".length) }) : t("conn.bad." + c.id);
    let action: HTMLElement | null = null;
    if (fix.type === "CloseProgram") {
      action = button(id, t("headset.close"), () => {
        if (!window.confirm(tf("headset.close_confirm", { programa: fix.value }))) return;
        void run((e) => applyConnectionFix(e, o.mode, c.id), t("headset.closed"));
      });
    } else if (fix.type === "SetOpenXr") {
      action = button(id, t("headset.apply"), () => {
        if (!window.confirm(tf("headset.apply_confirm", { ruta: fix.value }))) return;
        void run((e) => applyConnectionFix(e, o.mode, c.id), t("headset.applied"), true);
      });
    }
    return h(
      "li",
      { class: "check fail" },
      h("span", { class: "dot fail", "aria-hidden": "true" }),
      h(
        "div",
        { class: "check-main" },
        h("div", { class: "check-title" }, label),
        fix.type === "Guided" ? h("p", { class: "sub" }, t(fix.value)) : null,
        h("div", { class: "check-actions" }, action),
      ),
    );
  };

  const mark = (o: ConnOption, works: boolean | null) => {
    // Si SteamVR dice que se juega por otra conexión, se avisa antes de anotar nada.
    if (works !== null && data?.connection && connectionMismatch(o)) {
      const text = tf("conntest.mismatch", { detectada: connectionText(data.connection), modo: modeName(o.mode) });
      if (!window.confirm(text)) return;
    }
    const key = works === null ? "conntest.cleared" : works ? "conntest.saved_ok" : "conntest.saved_bad";
    void run((e) => markConnection(e, o.mode, works), tf(key, { modo: modeName(o.mode) }));
  };

  /** Lo que hay que hacer para probar la conexión elegida. */
  const details = (o: ConnOption): HTMLElement => {
    const fails = o.checks.filter((c) => c.status === "Fail" && c.id !== "live_connection");
    const steps = o.checks.filter((c) => c.id.startsWith("step:"));
    const detected = data?.connection ?? null;
    return h(
      "div",
      { class: "conn-details" },
      h("h4", null, t("conntest.step_pc")),
      fails.length > 0
        ? h("ul", { class: "checks" }, ...fails.map((c) => problem(o, c)))
        : h("p", { class: "sub" }, t("conntest.pc_ok")),
      waiting ? h("p", { class: "sub" }, t("headset.waiting_uac")) : null,
      o.installed
        ? h(
            "div",
            { class: "check-actions" },
            button(`open-${o.mode}`, t(openProgramKey(o.mode)), () => void run(() => openConnectionProgram(o.mode), t("conntest.opened"))),
          )
        : null,
      h("h4", null, t("conntest.step_headset")),
      h("p", { class: "sub" }, t("conntest.headset_note")),
      h("ol", { class: "steps" }, ...steps.map((c) => h("li", null, t(c.id.slice("step:".length))))),
      h("p", { class: "sub" }, detected ? tf("conntest.detected", { conexion: connectionText(detected) }) : t("conntest.not_detected")),
      h("h4", null, t("conntest.step_play")),
      h(
        "div",
        { class: "check-actions" },
        button(`ok-${o.mode}`, t("conntest.works"), () => mark(o, true), true),
        button(`bad-${o.mode}`, t("conntest.fails"), () => mark(o, false)),
        button("recheck", t("headset.recheck"), recheck),
      ),
    );
  };

  const row = (o: ConnOption, chosen: ConnectionMode | null): HTMLElement => {
    const isChosen = o.mode === chosen;
    const support = o.supported === null ? "unknown" : o.supported ? "yes" : "no";
    const r = o.result;
    return h(
      "li",
      { class: isChosen ? "conn-option chosen" : "conn-option" },
      h(
        "div",
        { class: "conn-head" },
        h("strong", null, modeName(o.mode)),
        h("span", { class: "chip" }, t(costLabelKey(o.cost))),
        r ? h("span", { class: r.works ? "chip ok" : "chip warn" }, tf(r.works ? "conntest.worked" : "conntest.failed", { fecha: formatDate(r.at) })) : null,
        o.proposed && !isChosen ? h("span", { class: "chip ok" }, t("conntest.proposed")) : null,
        o.installed ? null : h("span", { class: "chip warn" }, t("conntest.not_installed")),
      ),
      h("p", { class: o.supported === false ? "alert-text" : "sub" }, t("conntest.support_" + support)),
      o.price_key && o.cost === "Paid" ? h("p", { class: "sub" }, t(o.price_key)) : null,
      isChosen ? details(o) : null,
      h(
        "div",
        { class: "check-actions" },
        isChosen
          ? null
          : button(
              `try-${o.mode}`,
              t("conntest.try"),
              () => void run((e) => chooseConnection(e, o.mode), tf("conntest.chosen", { modo: modeName(o.mode) })),
              o.proposed,
            ),
        r ? button(`clear-${o.mode}`, t("conntest.clear"), () => mark(o, null)) : null,
      ),
    );
  };

  function render() {
    const remembered = saved ? rememberedText(saved) : null;
    const children: Child[] = [h("h3", null, t("conntest.title")), remembered ? h("p", null, remembered) : null];
    if (!open) {
      children.push(
        h(
          "button",
          {
            id: "conn-open",
            class: "btn secondary",
            onclick: () => {
              open = true;
              wantFocus = "conn-recheck";
              void fetchOptions();
            },
          },
          t("conntest.open"),
        ),
      );
    } else {
      children.push(h("p", { class: "sub" }, t("conntest.intro")));
      if (data) {
        const chosen = data.game.chosen;
        children.push(h("ul", { class: "conn-list" }, ...data.options.map((o) => row(o, chosen))));
      } else {
        children.push(loading ? h("p", { class: "sub" }, t("headset.checking")) : button("recheck", t("headset.recheck"), recheck));
      }
    }
    if (note?.error) children.push(h("p", { class: "alert-text", role: "alert" }, note.text));
    else if (note) children.push(h("p", { class: "sub" }, note.text));
    // Se repinta entero: el foco se conserva por id si estaba dentro.
    const a = document.activeElement;
    if (!wantFocus && a instanceof HTMLElement && a.id && body.contains(a)) wantFocus = a.id;
    const status = note && !note.error ? note.text : "";
    if (live.textContent !== status) live.textContent = status;
    replace(body, ...children);
    if (wantFocus && !busy && !loading) {
      const target = document.getElementById(wantFocus) ?? body.querySelector<HTMLElement>(".conn-option.chosen button, button");
      wantFocus = "";
      target?.focus();
    }
  }

  return {
    el,
    async load(next) {
      if (next === null || next !== exe) {
        seq += 1;
        exe = next;
        open = busy = loading = waiting = false;
        saved = null;
        data = null;
        note = null;
        wantFocus = "";
        render();
      }
      if (!exe) return;
      if (open) {
        if (!busy && !loading) await fetchOptions();
        return;
      }
      const mine = seq;
      try {
        const g = await gameConnection(exe);
        if (mine !== seq) return;
        saved = g;
        render();
      } catch {
        // Sin el resumen el panel funciona igual.
      }
    },
  };
}
