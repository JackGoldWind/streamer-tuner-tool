import { h, replace } from "../dom";
import { tf } from "../format";
import { currentProfile, parseStore } from "../goals";
import { t } from "../i18n";
import { errorText, nvidiaRestore, nvidiaSet, nvidiaState, type NvSetup, type NvState } from "../ipc";
import { changes, LIMIT_RANGE, meets, NV, NV_GROUPS, parseLimit, parseOwn, preset, PRESETS, withOwn, type NvDef, type OwnPreset } from "../nvidia";
import { changeLines, nvLine, valueText } from "../nvidia-text";
import { toolName } from "../tools";

const OWN = "nv-presets";
const ADVANCED = "nv-advanced";

/** Pregunta enseñando cada cambio. `false` si no hay nada que cambiar o si dice que no. */
export function confirmNvidia(game: string, now: NvState, want: NvSetup): boolean {
  const lines = changeLines(now.setup, want).map((l) => "• " + l);
  const shared = now.shared ? "\n\n" + tf("nv.shared", { name: now.profile ?? "" }) : "";
  return lines.length > 0 && window.confirm(`${tf("nv.confirm", { game: toolName(game) })}\n\n${lines.join("\n")}${shared}\n\n${t("nv.confirm_end")}`);
}

/** Ajustes de NVIDIA del juego elegido: presets, cada ajuste explicado, y vuelta atrás. */
export function mountNvidia(box: HTMLElement, hooks: { game(): string | null }): { refresh(force?: boolean): Promise<void> } {
  let shown: { game: string; state: NvState } | null = null;
  let draft: NvSetup | null = null;
  let turn = 0;
  const own = () => parseOwn(localStorage.getItem(OWN));

  const render = (game: string, s: NvState, message = "", error = false) => {
    const values: NvSetup = { ...(draft ?? s.setup) };
    draft = values;
    const advanced = localStorage.getItem(ADVANCED) === "1";
    const status = h("div", { class: "msg", role: "status" }, message ? h("div", { class: error ? "alert-text" : "found" }, message) : null);
    const say = (text: string) => replace(status, text ? h("div", { class: "alert-text" }, text) : null);
    const redraw = (text = "") => render(game, s, text);
    const limit = h("input", { type: "text", id: "nv-limit", placeholder: t("nv.no_limit"), value: values.limit ? String(values.limit) : "" });
    limit.inputMode = "numeric";
    const pending = h("div");
    const apply = h("button", { class: "btn", onclick: () => void set() }, t("nv.apply"));
    const sync = () => {
      const lines = changeLines(s.setup, values);
      const bad = parseLimit(limit.value) === undefined;
      apply.disabled = lines.length === 0 && !bad;
      replace(pending, lines.length ? h("div", { class: "nv-pending" }, h("strong", null, t("nv.pending")), h("ul", null, ...lines.map((l) => h("li", null, l))), h("button", { class: "link", onclick: () => ((draft = null), redraw()) }, t("nv.discard"))) : null);
    };
    limit.addEventListener("input", () => {
      values.limit = parseLimit(limit.value) ?? values.limit;
      sync();
    });

    const control = (d: NvDef) => {
      if (d.key === "limit") return limit;
      const el = h("select", { id: "nv-" + d.key }, s.setup[d.key] === null ? h("option", { value: "" }, t("nv.other")) : null, ...d.values.map((v) => h("option", { value: v }, valueText(d.key, v))));
      el.value = String(values[d.key] ?? "");
      el.addEventListener("change", () => {
        values[d.key] = el.value || null;
        sync();
      });
      return el;
    };
    const row = (d: NvDef) => {
      const undo = h("button", { class: "link", onclick: () => void back(undo, d.key) }, t("nv.undo_one"));
      return h(
        "div",
        { class: "nv-row" },
        h("div", null, h("label", { for: "nv-" + d.key }, t("nv." + d.key)), control(d), s.changed.includes(d.key) ? undo : s.own.includes(d.key) ? h("div", { class: "sub" }, t("nv.own")) : null),
        h("div", null, h("div", { class: "sub" }, t("nv.help_" + d.key)), h("span", { class: "chip" }, t("nv.fps_" + d.fps)), d.only ? h("span", { class: "chip warn" }, t("nv.only_" + d.only)) : null),
      );
    };
    const rows = advanced
      ? NV_GROUPS.flatMap((g) => [h("h3", null, t("nv.g_" + g)), ...NV.filter((d) => d.group === g).map(row)])
      : NV.filter((d) => d.easy).map(row);

    const goal = currentProfile(parseStore(localStorage.getItem("goals")), game).fps;
    const use = (setup: NvSetup, text: string) => {
      draft = { ...values, ...setup };
      redraw(changes(s.setup, draft).length ? `${text} ${t("nv.preset_check")}` : `${text} ${t("nv.preset_same")}`);
    };
    const save = (list: OwnPreset[]) => localStorage.setItem(OWN, JSON.stringify(list));
    const mine = (p: OwnPreset) =>
      h(
        "span",
        { class: "nv-own" },
        h("button", { class: "btn secondary", title: nvLine(p.setup), onclick: () => use(p.setup, tf("nv.own_used", { name: p.name })) }, p.name),
        h("button", { class: "link", title: t("nv.own_remove"), "aria-label": `${t("nv.own_remove")}: ${p.name}`, onclick: () => window.confirm(tf("nv.own_remove_ask", { name: p.name })) && (save(own().filter((x) => x.name !== p.name)), redraw()) }, "✕"),
      );
    const name = h("input", { type: "text", id: "nv-name", placeholder: t("nv.own_name") });
    name.maxLength = 40;
    const keep = () => {
      const n = name.value.trim();
      if (!n) return say(t("nv.own_need_name"));
      if (parseLimit(limit.value) === undefined) return say(tf("nv.bad_limit", { min: LIMIT_RANGE[0], max: LIMIT_RANGE[1] }));
      if (own().some((p) => p.name.toLowerCase() === n.toLowerCase()) && !window.confirm(tf("nv.own_replace", { name: n }))) return;
      const next = withOwn(own(), n, values);
      if (!next) return say(t("nv.own_full"));
      save(next);
      redraw(tf("nv.own_saved", { name: n }));
    };

    const set = async () => {
      if (parseLimit(limit.value) === undefined) return say(tf("nv.bad_limit", { min: LIMIT_RANGE[0], max: LIMIT_RANGE[1] }));
      if (!confirmNvidia(game, s, values)) return;
      await change(game, apply, async () => {
        await nvidiaSet(game, values);
        return t("nv.done");
      });
    };
    const back = (button: HTMLButtonElement, key: string | null) =>
      change(game, button, async () => {
        const kept = await nvidiaRestore(game, key);
        return kept > 0 ? tf("nv.undone_kept", { n: kept }) : t(key ? "nv.undone_one" : "nv.undone");
      });
    const undoAll = h("button", { class: "btn secondary", onclick: () => void back(undoAll, null) }, t("nv.undo"));
    const mode = h("button", { class: "link", id: "nv-mode", onclick: () => (localStorage.setItem(ADVANCED, advanced ? "0" : "1"), redraw()) }, advanced ? t("nv.show_easy") : tf("nv.show_all", { n: NV.length }));
    replace(
      box,
      h("h2", null, `${t("nv.title")} · ${toolName(game)}`),
      h("p", { class: "sub" }, t("nv.intro")),
      h("p", null, h("strong", null, t("nv.now")), " ", nvLine(s.setup)),
      s.shared ? h("p", { class: "sub" }, tf("nv.shared", { name: s.profile ?? "" })) : null,
      h("h3", null, t("nv.presets")),
      h("div", { class: "check-actions" }, ...PRESETS.map((p) => h("button", { class: "btn secondary", title: tf("nv.pd_" + p, { n: goal }), onclick: () => use(preset(p, goal), tf("nv.pd_" + p, { n: goal })) }, tf("nv.p_" + p, { n: goal }))), ...own().map(mine)),
      status,
      h("h3", null, t(advanced ? "nv.all" : "nv.basic")),
      ...rows,
      mode,
      h("div", { class: "nv-bar" }, pending, h("div", { class: "check-actions" }, apply, s.changed.length > 0 ? undoAll : null)),
      h("details", null, h("summary", null, t("nv.own_title")), h("p", { class: "sub" }, t("nv.own_help")), h("div", { class: "check-actions" }, name, h("button", { class: "btn secondary", onclick: keep }, t("nv.own_save")))),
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
    else if (draft && !meets(draft, shown.state.setup)) return;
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
