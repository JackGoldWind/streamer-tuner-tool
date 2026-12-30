import { h, replace } from "../dom";
import { t } from "../i18n";
import { errorText, gameDvrSet, gameDvrState, type DvrState } from "../ipc";

/** Capturas de Windows (Game DVR): estado, apagar y volver atrás. */
export function mountGameDvr(box: HTMLElement): { refresh(): void } {
  const render = (s: DvrState, message = "", error = false) =>
    replace(
      box,
      h("h2", null, t("dvr.title")),
      h("span", { class: `chip ${s.background ? "warn" : s.on ? "" : "ok"}` }, t(s.background ? "dvr.recording" : s.on ? "dvr.on" : "dvr.off")),
      h("p", null, t(s.background ? "dvr.recording_note" : s.on ? "dvr.on_note" : "dvr.off_note")),
      h("p", { class: "sub" }, t("dvr.lose")),
      h(
        "div",
        { class: "check-actions" },
        s.on ? h("button", { class: "btn", onclick: () => void set(true, s) }, t("dvr.turn_off")) : null,
        s.can_restore ? h("button", { class: "btn secondary", onclick: () => void set(false, s) }, t("dvr.restore")) : null,
      ),
      message ? h("div", { class: error ? "alert-text" : "found", role: "status" }, message) : null,
    );
  const set = async (off: boolean, before: DvrState) => {
    try {
      render(await gameDvrSet(off), t(off ? "dvr.done_off" : "dvr.done_restore"));
    } catch (e) {
      render(before, errorText(e), true);
    }
  };
  return {
    refresh: () =>
      void gameDvrState().then(
        (s) => render(s),
        () => (box.hidden = true),
      ),
  };
}
