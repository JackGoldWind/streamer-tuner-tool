import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, startupSet, windowsBack, windowsPage, windowsSet, windowsState, type Tweak, type WindowsState } from "../ipc";
import { mountGameDvr } from "./gamedvr";

/** Memoria que va a la velocidad básica: casi siempre falta encender el perfil rápido en la BIOS. */
export const slowMemory = (m: WindowsState["memory"]) => !!m && ((m.ddr === 5 && m.speed <= 4800) || (m.ddr === 4 && m.speed <= 2666));
/** Lo que conviene cambiar y aún no está así. */
export const pending = (list: Tweak[]) => list.filter((x) => x.best !== null && x.best !== x.value);

/** Ajustes de Windows para jugar y transmitir: cómo están, qué conviene y vuelta atrás. */
export function mountWinTune(root: HTMLElement): { refresh(): Promise<void> } {
  const status = h("div", { class: "msg", role: "status" });
  const [main, dvrBox, look, start] = Array.from({ length: 4 }, () => h("div", { class: "card" }));
  const dvr = mountGameDvr(dvrBox);
  let state: WindowsState | null = null;
  let busy = false;
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const run = async (job: () => Promise<WindowsState>, done: string) => {
    if (busy) return;
    busy = true;
    render();
    try {
      state = await job();
      say(done);
    } catch (e) {
      say(errorText(e), true);
      state = await windowsState().catch(() => state);
    }
    busy = false;
    render();
  };
  const name = (s: WindowsState, x: Tweak, v: string) => (x.id === "plan" ? (s.plans.find((p) => p[0] === v)?.[1] ?? v) : t(v === "" ? "win.auto" : v === "0" ? "win.off" : "win.on"));
  const open = (id: string) => h("button", { class: "btn secondary", onclick: () => void windowsPage(id).catch((e) => say(errorText(e), true)) }, t("win.open"));

  const row = (s: WindowsState, x: Tweak) => {
    const values = x.id === "plan" ? s.plans.map((p) => p[0]) : ["1", "0"];
    const sel = h("select", { id: "win-" + x.id, disabled: busy }, ...(values.includes(x.value) ? values : [x.value, ...values]).map((v) => h("option", { value: v }, name(s, x, v))));
    sel.value = x.value;
    sel.addEventListener("change", () => void run(() => windowsSet({ [x.id]: sel.value }), t("win.done")));
    return h(
      "div",
      { class: "tune-row" },
      h(
        "label",
        { for: "win-" + x.id },
        t("win." + x.id),
        x.best === null ? null : x.best === x.value ? h("span", { class: "chip ok" }, t("win.good")) : h("span", { class: "chip warn" }, tf("win.best", { v: name(s, x, x.best) })),
        h("div", { class: "sub" }, t("win.h_" + x.id)),
      ),
      h("div", { class: "tune-side" }, sel, x.changed ? h("button", { class: "link", disabled: busy, onclick: () => void run(() => windowsBack(x.id), t("win.back_done")) }, t("win.back")) : null),
    );
  };

  const check = (warn: boolean | null, text: string, page?: string) => h("div", { class: "rec" }, h("span", { class: `chip ${warn ? "warn" : warn === false ? "ok" : ""}` }, t(warn ? "win.look" : warn === false ? "win.good" : "win.info")), h("span", { class: "grow" }, text), page ? open(page) : null);

  const render = () => {
    const s = state;
    if (!s) return;
    const todo = pending(s.tweaks);
    replace(
      main,
      h("h2", null, t("win.title")),
      h("p", { class: "sub" }, t("win.intro")),
      todo.length
        ? h("div", { class: "nv-pending" }, h("div", null, tf("win.todo", { list: todo.map((x) => t("win." + x.id)).join(", ") })), h("button", { class: "btn", disabled: busy, onclick: () => void run(() => windowsSet(Object.fromEntries(todo.map((x) => [x.id, x.best as string]))), t("win.done")) }, tf("win.apply", { n: todo.length })))
        : h("p", { class: "found" }, t("win.all_good")),
      ...s.tweaks.map((x) => row(s, x)),
    );
    const m = s.memory;
    replace(
      look,
      h("h3", null, t("win.review")),
      ...s.screens.map((x) => check(x.hz + 1 < x.max_hz, tf(x.hz + 1 < x.max_hz ? "win.screen_low" : "win.screen_ok", { size: `${x.width}×${x.height}`, hz: x.hz, max: x.max_hz }), x.hz + 1 < x.max_hz ? "screen" : undefined)),
      m ? check(slowMemory(m) || m.sticks === 1, tf(m.sticks === 1 ? "win.ram_one" : slowMemory(m) ? "win.ram_slow" : "win.ram_ok", { kind: m.ddr ? `DDR${m.ddr}` : "RAM", n: m.sticks, speed: m.speed })) : null,
      check(null, t(s.hags === null ? "win.hags_unknown" : s.hags ? "win.hags_on" : "win.hags_off"), "graphics"),
      s.isolation ? check(null, t("win.isolation")) : null,
      check(null, t("win.quiet"), "quiet"),
      check(null, t("win.storage"), "storage"),
      h("h3", null, t("win.never")),
      h("p", { class: "sub" }, t("win.never_text")),
    );
    replace(
      start,
      h("h3", null, t("win.startup")),
      h("p", { class: "sub" }, tf("win.startup_note", { n: s.startup.filter((x) => x.on).length })),
      ...s.startup.map((x, i) => {
        const box = h("input", { type: "checkbox", id: "win-start-" + i, checked: x.on, disabled: busy || x.id === null });
        box.addEventListener("change", () => void run(() => startupSet(x.id ?? "", box.checked), tf(box.checked ? "win.start_on" : "win.start_off", { name: x.name })));
        return h("label", { class: "inline tune-start", for: box.id }, box, x.name, x.id === null ? h("span", { class: "sub" }, t("win.start_admin")) : null);
      }),
      h("div", { class: "check-actions" }, open("startup")),
    );
  };
  const refresh = async () => {
    dvr.refresh();
    try {
      state = await windowsState();
      render();
    } catch (e) {
      say(errorText(e), true);
    }
  };
  replace(main, h("h2", null, t("win.title")), h("p", { class: "sub" }, t("win.loading")));
  root.append(status, main, dvrBox, look, start);
  return { refresh };
}
