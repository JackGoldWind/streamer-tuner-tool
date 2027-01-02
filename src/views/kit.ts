import { h } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { modSettings } from "./modset";
import { reloadedConfig, reloadedConfigSet, kitOpen, kitPut, packsTool, reloadedImage, reloadedSwitch, type KitTool, type ModGame, type Packs } from "../ipc";

type Hooks = {
  game(): ModGame;
  /** Con antitrampas, si el usuario aceptó el aviso. */
  accepted(): boolean;
  allowed(): boolean;
  still(): boolean;
  run(work: () => Promise<unknown>, done: string): Promise<void>;
  fail(e: unknown): void;
  reload(): void;
  render(): void;
  picture(load: () => Promise<ArrayBuffer>, name: string): HTMLElement;
};

const names: Record<string, string> = { reframework: "REFramework", ue4ss: "UE4SS", bepinex: "BepInEx", melon: "MelonLoader", asi: "Ultimate ASI Loader", ryu: "Shin Ryu Mod Manager", reloaded: "Reloaded-II", hedge: "HedgeModManager", samanager: "SA Mod Manager", scskiller: "SCSKiller" };

/** Herramientas que piden los mods de un juego, y los que ya lleva otro gestor. */
export function kitBox(hooks: Hooks) {
  const settings = modSettings(hooks, { read: reloadedConfig, write: reloadedConfigSet, help: "ms.help", normal: "ms.normal", reset: "ms.reset", rest: "ms.technical" });
  const pictures = new Map<string, Promise<ArrayBuffer>>();
  const put = (id: string, setup: boolean) => hooks.run(() => kitPut(hooks.game(), id, hooks.accepted()), setup ? t("kit.setup_open") : tf("kit.ready", { name: names[id] ?? id }));
  const page = (id: string) => h("button", { class: "link", onclick: () => void packsTool(id).catch(hooks.fail) }, t("mod.tool_open"));

  const row = (x: KitTool) => {
    const have = x.state !== "none";
    const version = x.version ? " " + x.version : "";
    const chip = h("span", { class: x.state === "put" || x.state === "there" ? "chip ok" : "chip" }, t("kit.st_" + x.state) + version);
    // Lo que va dentro del juego toca sus archivos; lo demás, no.
    const stop = x.how === "inside" ? !hooks.allowed() : hooks.still();
    const label = x.how === "setup" ? (have ? null : "kit.get_setup") : have ? "kit.update" : "kit.get";
    return h(
      "div",
      { class: "kit-row" },
      h("div", null, h("strong", null, x.name), " ", x.how === "page" ? null : chip, x.main && !have && x.how !== "page" ? h("span", { class: "chip warn" }, t("kit.needed")) : null),
      h("div", { class: "sub" }, t("kit.w_" + x.id), x.state === "off" ? " " + t("kit.off_help") : ""),
      h(
        "div",
        { class: "row" },
        x.how === "page" || !label ? null : h("button", { class: have ? "btn secondary" : "btn", disabled: stop, onclick: () => void put(x.id, x.how === "setup") }, t(label)),
        x.opens ? h("button", { class: "btn secondary", onclick: () => void kitOpen(hooks.game(), x.id).catch(hooks.fail) }, tf("kit.open", { name: x.name })) : null,
        x.how === "setup" && !have ? h("button", { class: "link", onclick: hooks.reload }, t("kit.again")) : null,
        page(x.id),
      ),
    );
  };

  /** Sigue desplegado al volver a dibujar. */
  const unfolded = new Set<string>();
  const keep = (id: string, d: HTMLDetailsElement) => {
    d.open = unfolded.has(id);
    d.addEventListener("toggle", () => (d.open ? unfolded.add(id) : unfolded.delete(id)));
    return d;
  };

  const reloaded = (p: Packs) => {
    const r = p.reloaded;
    if (!r?.installed) return null;
    const called = names[r.kind];
    const opens = p.tools.find((x) => x.id === r.kind)?.opens ?? r.kind === "reloaded";
    const openIt = opens ? h("button", { class: "btn secondary", onclick: () => void kitOpen(hooks.game(), r.kind).catch(hooks.fail) }, tf("kit.open", { name: called })) : null;
    const flip = (id: string | null, on: boolean) => void hooks.run(() => reloadedSwitch(hooks.game(), id, on, hooks.accepted()), on ? t("mod.turned_on") : id ? t("mod.turned_off") : tf("kit.rl_all_off", { name: called }));
    const item = (m: (typeof r.mods)[number]) => {
      const sw = h("input", { type: "checkbox", id: "rl-" + m.id, disabled: hooks.still() || (!m.on && !hooks.allowed()) });
      sw.checked = m.on;
      sw.addEventListener("change", () => flip(m.id, sw.checked));
      const ask = pictures.get(m.id) ?? reloadedImage(m.id);
      pictures.set(m.id, ask);
      return h(
        "li",
        { class: m.on || m.used_by.length ? "mod-row" : "mod-row off" },
        m.picture ? hooks.picture(() => ask, m.name) : null,
        !m.on && m.used_by.length ? h("strong", null, m.name) : h("label", { class: "inline" }, sw, h("strong", null, m.name)),
        h("div", { class: "sub" }, [m.version, m.author].filter(Boolean).join(" · ")),
        !m.on && m.used_by.length ? h("div", { class: "sub" }, tf("kit.rl_used", { names: m.used_by.join(", ") })) : null,
        m.on && m.codes ? h("div", { class: "alert-text" }, tf("kit.lm_codes", { name: called })) : null,
        m.on && m.missing.length ? h("div", { class: "alert-text" }, tf("kit.rl_missing", { names: m.missing.join(", ") })) : null,
        m.settings ? settings.of(m.id, m.name, !m.on && !m.used_by.length) : null,
      );
    };
    const on = r.mods.filter((m) => m.on);
    // Lo que piden otros mods se carga con ellos, aunque esté sin marcar.
    const along = r.mods.filter((m) => !m.on && m.used_by.length);
    const off = r.mods.filter((m) => !m.on && !m.used_by.length);
    return h(
      "div",
      null,
      h("h3", null, tf("kit.rl_title", { name: called })),
      r.mods.length ? h("p", { class: "found" }, tf("kit.lm_found", { name: called, on: on.length, n: r.mods.length })) : null,
      h("p", { class: r.loads === "no" ? "alert-text" : "sub" }, tf("kit.lm_" + r.loads, { name: called })),
      r.unreadable ? h("p", { class: "alert-text" }, t("err.lm_unreadable")) : null,
      r.unreadable ? null : on.length ? h("ul", { class: "mod-list" }, ...on.map(item)) : h("p", null, t(r.mods.length ? "kit.rl_none_on" : "kit.rl_empty")),
      h("div", { class: "row" }, on.length ? h("button", { class: "btn secondary", disabled: hooks.still(), onclick: () => flip(null, false) }, t("kit.rl_off")) : null, openIt),
      along.length ? h("h4", null, tf("kit.rl_along", { n: along.length })) : null,
      along.length ? h("p", { class: "sub" }, t("kit.rl_along_help")) : null,
      along.length ? h("ul", { class: "mod-list" }, ...along.map(item)) : null,
      off.length ? keep("off", h("details", null, h("summary", null, tf("kit.rl_more", { n: off.length })), h("ul", { class: "mod-list" }, ...off.map(item)))) : null,
      r.helpers.length
        ? keep("help", h("details", null, h("summary", null, tf("ms.helpers", { n: r.helpers.length })), h("p", { class: "sub" }, t("ms.helpers_help")), h("ul", { class: "mod-list" }, ...r.helpers.map((x) => h("li", { class: "mod-row" }, h("strong", null, x.name), settings.of(x.id, x.name))))))
        : null,
    );
  };

  return {
    /** Arriba lo que falta; lo que ya está o solo piden algunos mods, plegado. */
    tools(p: Packs) {
      const now = p.tools.filter((x) => x.main && x.state !== "put" && x.state !== "there");
      const rest = p.tools.filter((x) => !now.includes(x));
      return h(
        "div",
        null,
        now.length ? h("div", { class: "nv-pending" }, ...now.map(row)) : null,
        rest.length ? h("details", null, h("summary", null, tf("kit.title", { names: rest.map((x) => x.name).join(", ") })), ...rest.map(row)) : null,
      );
    },
    reloaded,
    /** Solo el botón de traerla. */
    get: (id: string) => h("button", { class: "btn secondary", disabled: id === "reloaded" ? hooks.still() : !hooks.allowed(), onclick: () => void put(id, id === "reloaded") }, t(id === "reloaded" ? "kit.get_setup" : "kit.get")),
    /** Aviso de un mod que pide una herramienta que falta. */
    needs(id: string, again: () => void) {
      const setup = id === "reloaded";
      return h(
        "div",
        { class: "kit-row" },
        h("p", { class: "alert-text" }, tf("kit.mod_needs", { name: names[id] ?? id })),
        h("div", { class: "row" }, h("button", { class: "btn", disabled: setup ? hooks.still() : !hooks.allowed(), onclick: () => void put(id, setup).then(again) }, t(setup ? "kit.get_setup" : "kit.get")), setup ? h("button", { class: "link", onclick: again }, t("kit.again")) : null, page(id)),
      );
    },
  };
}
