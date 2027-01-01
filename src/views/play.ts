import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, launch, launchWays } from "../ipc";

/** «Jugar», a la derecha de las pestañas de un juego. */
export function playButton(hooks: { id(): string | null; exe(): string | null; name(): string | null }): { el: HTMLElement; status: HTMLElement; refresh(): void } {
  let turn = 0;
  let timer = 0;
  const status = h("div", { class: "msg", role: "status" });
  const say = (text: string, error = false) => {
    clearTimeout(timer);
    replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
    if (text && !error) timer = window.setTimeout(() => replace(status), 20_000);
  };
  const go = async (mods: boolean) => {
    const id = hooks.id();
    if (!id) return;
    play.disabled = modded.disabled = true;
    say(tf("play.opening", { name: hooks.name() ?? "" }));
    await launch(id, hooks.exe(), mods).catch((e) => say(errorText(e), true));
    // Un doble clic no abre el juego dos veces.
    window.setTimeout(() => (play.disabled = modded.disabled = false), 4000);
  };
  const play = h("button", { class: "btn", onclick: () => void go(false) }, t("play.go"));
  const modded = h("button", { class: "btn secondary", onclick: () => void go(true) }, t("play.mods"));
  const el = h("div", { class: "play" }, play, modded);
  el.hidden = modded.hidden = true;
  let shown: string | null = null;
  return {
    el,
    status,
    refresh() {
      const mark = ++turn;
      const id = hooks.id();
      el.hidden = !id;
      if (id !== shown) say("");
      if (id !== shown || !id) modded.hidden = true;
      shown = id;
      if (!id) return;
      void launchWays(id, hooks.exe()).then((w) => {
        if (mark === turn) modded.hidden = !w.mods;
      }, () => undefined);
    },
  };
}
