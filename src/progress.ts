import { h } from "./dom";
import { formatDuration, tf } from "./format";
import { t } from "./i18n";
import { sessionProgress } from "./ipc";

export interface ProgressBox {
  el: HTMLElement;
  /** Empieza a seguir la sesión en curso del tipo dado (también vale para retomarla). */
  start(): void;
  stop(): void;
}

/** Cuenta atrás de una sesión (o tiempo transcurrido, si no tiene límite): consulta
 * `session_progress` cada segundo. Los botones no se repintan, para no perder clics ni el foco. */
export function createProgress(
  kind: "baseline" | "test",
  labelKey: string,
  cancel?: () => void,
  finish?: () => void,
): ProgressBox {
  const time = h("div", { class: "big" });
  const fill = h("div", { class: "bar-fill" });
  const bar = h("div", { class: "bar" }, fill);
  const el = h(
    "div",
    { class: "card progress", hidden: true },
    h("div", { class: "label" }, t(labelKey)),
    time,
    bar,
    h(
      "div",
      { class: "check-actions" },
      finish ? h("button", { class: "btn", onclick: finish }, t("btn.finish_save")) : null,
      cancel ? h("button", { class: "btn secondary", onclick: cancel }, t(finish ? "btn.discard" : "btn.cancel")) : null,
    ),
  );
  let timer: number | undefined;

  const stop = () => {
    if (timer !== undefined) window.clearInterval(timer);
    timer = undefined;
    el.hidden = true;
  };
  const tick = async () => {
    let p;
    try {
      p = await sessionProgress();
    } catch {
      return;
    }
    if (timer === undefined) return; // se paró mientras se esperaba la respuesta
    if (p.kind !== kind) return stop();
    const unlimited = p.total_s === 0;
    time.textContent = unlimited
      ? tf("progress.elapsed", { t: formatDuration(p.elapsed_s) })
      : tf("progress.left", { t: formatDuration(Math.max(0, p.total_s - p.elapsed_s)) });
    bar.hidden = unlimited;
    fill.style.width = unlimited ? "0" : `${Math.min(100, (p.elapsed_s / p.total_s) * 100)}%`;
    el.hidden = false;
  };
  const start = () => {
    stop();
    timer = window.setInterval(() => void tick(), 1000);
    void tick();
  };
  return { el, start, stop };
}
