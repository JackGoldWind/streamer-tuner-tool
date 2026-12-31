import { h, replace } from "../dom";
import { tf } from "../format";
import { currentProfile, parseStore } from "../goals";
import { t } from "../i18n";
import { errorText, nvidiaRestore, nvidiaSet, nvidiaState, type NvSetup, type NvState } from "../ipc";
import { LIMIT_RANGE, NV_KEYS, NV_VALUES, parseLimit, sameNv, suggestion, unusual, type NvKey } from "../nvidia";
import { toolName } from "../tools";

/** "Límite de 60 FPS · latencia baja", o que todo está normal. */
export function nvLine(s: NvSetup): string {
  const parts = unusual(s).map((k) => (k === "limit" ? tf("nv.line_limit", { n: s.limit ?? 0 }) : `${t("nv." + k)}: ${t(`nv.${k}_${s[k]}`)}`));
  return parts.join(" · ") || t("nv.line_normal");
}

/** Ajustes de NVIDIA del juego elegido: verlos, cambiarlos con copia y volver atrás. */
export function mountNvidia(box: HTMLElement, hooks: { game(): string | null }): { refresh(force?: boolean): Promise<void> } {
  let shown: { game: string; state: NvState } | null = null;
  let draft: NvSetup | null = null;
  let turn = 0;

  const render = (game: string, s: NvState, message = "", error = false) => {
    const values: NvSetup = { ...(draft ?? s.setup) };
    draft = values;
    const limit = h("input", { type: "text", id: "nv-limit", placeholder: t("nv.no_limit"), value: values.limit ? String(values.limit) : "" });
    limit.inputMode = "numeric";
    const status = h("div", { class: "msg", role: "status" }, message ? h("div", { class: error ? "alert-text" : "found" }, message) : null);
    const say = (text: string) => replace(status, text ? h("div", { class: "alert-text" }, text) : null);
    const apply = h("button", { class: "btn", onclick: () => void set() }, t("nv.apply"));
    const sync = () => (apply.disabled = parseLimit(limit.value) !== undefined && sameNv(values, s.setup));
    limit.addEventListener("input", () => {
      values.limit = parseLimit(limit.value) ?? values.limit;
      sync();
    });
    const own = (key: string) => (s.own.includes(key) ? " *" : "");
    const pick = (k: NvKey) => {
      const el = h(
        "select",
        { id: "nv-" + k },
        s.setup[k] === null ? h("option", { value: "" }, t("nv.other")) : null,
        ...NV_VALUES[k].map((v) => h("option", { value: v }, t(`nv.${k}_${v}`))),
      );
      el.value = values[k] ?? "";
      el.addEventListener("change", () => {
        values[k] = el.value || null;
        sync();
      });
      return h("label", { for: "nv-" + k }, t("nv." + k) + own(k), el);
    };
    const goal = currentProfile(parseStore(localStorage.getItem("goals")), game).fps;
    const suggest = (kind: "stream" | "play") => {
      draft = suggestion(kind, values, goal);
      render(game, s, t("nv.suggested_" + kind));
    };
    const set = async () => {
      if (parseLimit(limit.value) === undefined) return say(tf("nv.bad_limit", { min: LIMIT_RANGE[0], max: LIMIT_RANGE[1] }));
      if (!window.confirm(tf("nv.confirm", { game: toolName(game), line: nvLine(values) }) + (s.shared ? "\n\n" + tf("nv.shared", { name: s.profile ?? "" }) : ""))) return;
      await change(game, apply, async () => {
        await nvidiaSet(game, values);
        return t("nv.done");
      });
    };
    const undo = h("button", { class: "btn secondary", onclick: () => void back() }, t("nv.undo"));
    const back = () =>
      change(game, undo, async () => {
        const kept = await nvidiaRestore(game);
        return kept > 0 ? tf("nv.undone_kept", { n: kept }) : t("nv.undone");
      });
    replace(
      box,
      h("h2", null, `${t("nv.title")} · ${toolName(game)}`),
      h("p", { class: "sub" }, t("nv.intro")),
      h("div", { class: "check-actions" }, h("button", { class: "btn secondary", onclick: () => suggest("play") }, t("nv.suggest_play")), h("button", { class: "btn secondary", onclick: () => suggest("stream") }, tf("nv.suggest_stream", { n: goal }))),
      h("div", { class: "form" }, h("label", { for: "nv-limit" }, t("nv.limit") + own("limit"), limit), ...NV_KEYS.map(pick)),
      s.own.length > 0 ? h("p", { class: "sub" }, t("nv.own")) : null,
      s.shared ? h("p", { class: "sub" }, tf("nv.shared", { name: s.profile ?? "" })) : null,
      h("div", { class: "check-actions" }, apply, s.can_restore ? undo : null),
      status,
      h("details", null, h("summary", null, t("nv.help")), ...["limit", ...NV_KEYS].map((k) => h("p", null, h("strong", null, t("nv." + k)), ": ", t("nv.help_" + k)))),
      s.rebar === null ? null : h("p", { class: "sub" }, t(s.rebar ? "nv.rebar_on" : "nv.rebar_off")),
    );
    sync();
  };

  /** Hace el cambio y enseña cómo quedó; si falla, conserva lo que el usuario había elegido. */
  const change = async (game: string, button: HTMLButtonElement, work: () => Promise<string>) => {
    button.disabled = true;
    const mine = ++turn;
    let [message, error] = ["", false];
    try {
      message = await work();
      draft = null;
    } catch (e) {
      [message, error] = [errorText(e), true];
    }
    const state = await nvidiaState(game).catch(() => null);
    if (mine !== turn) return;
    if (state) shown = { game, state };
    if (shown) render(game, shown.state, message, error);
  };

  /** `force`: se cambió desde un perfil; lo que hubiera a medio elegir ya no vale. */
  const refresh = async (force = false) => {
    const game = hooks.game()?.toLowerCase() ?? null;
    const mine = ++turn;
    if (!game) {
      [shown, draft] = [null, null];
      return replace(box, h("h2", null, t("nv.title")), h("p", { class: "sub" }, t("nv.pick")));
    }
    // Al volver a la pestaña no se pierde lo que se estaba eligiendo.
    if (force || shown?.game !== game) draft = null;
    else if (draft && !sameNv(draft, shown.state.setup)) return;
    try {
      const state = await nvidiaState(game);
      if (mine !== turn) return;
      shown = { game, state };
      draft = null;
      box.hidden = false;
      render(game, state);
    } catch (e) {
      if (mine !== turn) return;
      shown = null;
      box.hidden = String(e) === "nv_missing";
      replace(box, h("h2", null, `${t("nv.title")} · ${toolName(game)}`), h("div", { class: "alert-text", role: "status" }, errorText(e)));
    }
  };
  return { refresh };
}
