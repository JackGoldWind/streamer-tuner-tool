import { h, replace } from "../dom";
import { t } from "../i18n";
import { errorText, modsCancel, modsProgress } from "../ipc";

/** Lo que se dice cuando algo no salió. Cancelar o tener ya lo último no es un fallo. */
export function failure(e: unknown): [string, boolean] {
  const code = String(e);
  const calm = code === "cancelled" || code === "mod_latest";
  return [code === "cancelled" ? t("mod.cancelled") : code === "mod_latest" ? t("err.mod_latest") : errorText(e), !calm];
}

/** Enseña en `status` el avance de verdad mientras dura el trabajo. */
export async function withProgress<T>(status: HTMLElement, work: () => Promise<T>): Promise<T> {
  const text = h("div", null, t("mod.phase_search"));
  const bar = h("progress", { max: "1" });
  const stop = h("button", { class: "link", onclick: () => void modsCancel() }, t("mod.cancel"));
  replace(status, h("div", { class: "nv-pending" }, text, bar, stop));
  let over = false;
  const timer = setInterval(() => {
    void modsProgress().then((p) => {
      if (!p || over) return;
      const mb = (n: number) => (n / 1e6).toFixed(n < 1e7 ? 1 : 0);
      const amount = p.total && (p.phase === "download" || p.phase === "unpack") ? ` ${mb(p.done)} / ${mb(p.total)} MB` : p.total ? ` ${p.done} / ${p.total}` : "";
      text.textContent = t("mod.phase_" + p.phase) + amount;
      if (p.total) bar.value = p.done / p.total;
      else bar.removeAttribute("value");
      stop.hidden = p.phase === "copy" || p.phase === "installer";
    }, () => undefined);
  }, 400);
  try {
    return await work();
  } finally {
    over = true;
    clearInterval(timer);
  }
}
