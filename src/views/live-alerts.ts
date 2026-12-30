import { h, replace } from "../dom";
import { tf } from "../format";
import type { Profile } from "../goals";
import { t } from "../i18n";
import { liveAlert, type Snapshot } from "../ipc";
import { LiveWatch, MODES, parseMode, type Alert, type AlertMode } from "../live-watch";

const KEY = "live-alerts";

const text = (a: Alert) => tf("lw." + a.id, { v: a.id === "heat" || a.id === "vram" || a.id === "fps" ? Math.round(a.v) : a.v.toFixed(1).replace(".", ",") });

/** Avisos durante el directo: una franja arriba, visible en todas las pestañas, y sus ajustes. */
export function mountLiveAlerts(banner: HTMLElement, settings: HTMLElement, goal: () => Profile): { onSnapshot(s: Snapshot): void } {
  const watch = new LiveWatch();
  let mode: AlertMode = parseMode(localStorage.getItem(KEY));
  let shown = "";
  /** Problemas que el usuario ya ha cerrado; vuelven a salir si reaparecen. */
  let closed = new Set<string>();

  const draw = () => {
    closed = new Set([...closed].filter((id) => watch.active.some((a) => a.id === id)));
    const list = mode === "off" ? [] : watch.active.filter((a) => !closed.has(a.id));
    const key = list.map(text).join("|");
    if (key === shown) return;
    shown = key;
    banner.hidden = list.length === 0;
    replace(
      banner,
      ...list.map((a) =>
        h(
          "div",
          { class: "live-alert" },
          h("span", null, h("strong", null, text(a)), " ", t("lw.do_" + a.id)),
          h(
            "button",
            {
              class: "link",
              onclick: () => {
                closed.add(a.id);
                draw();
              },
            },
            t("lw.close"),
          ),
        ),
      ),
    );
  };

  const select = h("select", { id: "alert-mode" }, ...MODES.map((m) => h("option", { value: m }, t("lw.m_" + m))));
  select.value = mode;
  const note = h("p", { class: "sub", role: "status" });
  const explain = () => replace(note, t("lw.n_" + mode));
  select.addEventListener("change", () => {
    mode = parseMode(select.value);
    try {
      localStorage.setItem(KEY, mode);
    } catch {
      // Sin almacenamiento la elección dura hasta cerrar.
    }
    explain();
    draw();
  });
  const send = (title: string, body: string) => liveAlert(title, body, mode === "toast");
  const test = () => void send(t("lw.test_title"), t("lw.test_body")).then(() => replace(note, t(mode === "toast" ? "lw.tested_toast" : "lw.tested_app")), () => replace(note, t("lw.test_failed")));
  replace(
    settings,
    h("h3", null, t("lw.title")),
    h("p", { class: "sub" }, t("lw.intro")),
    h("div", { class: "form" }, h("label", { for: "alert-mode" }, t("lw.how"), select), h("button", { class: "btn secondary", onclick: test }, t("lw.test"))),
    note,
  );
  explain();
  banner.hidden = true;

  return {
    onSnapshot(s) {
      const p = goal();
      const fresh = watch.push(s, p);
      if (mode !== "off" && fresh.length > 0) void send(text(fresh[0]), t("lw.do_" + fresh[0].id)).catch(() => undefined);
      draw();
    },
  };
}
