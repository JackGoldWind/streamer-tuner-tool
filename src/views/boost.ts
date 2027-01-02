import { h, replace } from "../dom";
import { tf } from "../format";
import { locale, t } from "../i18n";
import { magpiePut, magpieRemove, magpieVersions, modsConfig, modsConfigSet, modsInstall, modsPage, modsRemove, modsSet, modsState, modsVersions, scalingConfig, scalingConfigSet, scalingForget, scalingOpen, scalingPage, scalingState, type GameMods, type ModCard, type ModField, type ModId, type ModVersion, type Scaling } from "../ipc";
import { changed, fits, readNumber, recommended } from "../mods";
import { optiRare, optiText } from "../modset";
import { modSettings } from "./modset";
import { failure, withProgress } from "./progress";

type Hooks = { game(): string | null; id(): string | null };
type Versions = { id: ModId; list: ModVersion[] | null }[];

const day = (s: string) => (/^\d{4}-\d\d-\d\d$/.test(s) ? new Date(s + "T12:00:00").toLocaleDateString(locale, { day: "numeric", month: "short", year: "numeric" }) : s);

/** Perfiles rápidos de Lossless Scaling. */
const FPS = { FrameGeneration: "LSFG3", LSFG3Mode1: "FIXED", LSFG3Multiplier: "2", AutoScale: "true" };
const SIZE = { ScalingType: "LS1", ScalingMode: "Auto", AutoScale: "true" };

/** Mejorar la imagen y los FPS de un juego: mods de DLSS, FSR y HDR, y programas que escalan desde fuera. */
export function mountBoost(box: HTMLElement, hooks: Hooks): { refresh(): Promise<void> } {
  let state: GameMods | null = null;
  let scaling: Scaling | null = null;
  /** `null`: todavía no se sabe. */
  let versions: Versions | null = null;
  let magpies: ModVersion[] | null = null;
  let asking = false;
  let turn = 0;
  let busy = false;
  let shown = "";
  let accepted = false;
  const drafts: Record<string, Record<string, string>> = {};
  const proxies: Record<string, string> = {};
  const picks: Record<string, string> = {};
  const open = new Set<string>();

  const status = h("div", { class: "msg", role: "status" });
  const warning = h("div");
  const body = h("div");
  const names = (l: string[]) => l.join(", ");
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
  const fail = (e: unknown) => say(...failure(e));
  const who = () => ({ game: hooks.id() ?? "", exe: hooks.game() ?? "" });
  const mark = () => JSON.stringify(who());
  const allowed = () => !busy && !state?.running && (!state?.anticheat || accepted);

  /** Un cambio cada vez, con el avance de verdad. */
  const run = async (work: () => Promise<unknown>, done: string | ((r: unknown) => string)) => {
    if (busy) return;
    busy = true;
    const at = mark();
    render();
    try {
      const r = await withProgress(status, work);
      say(typeof done === "string" ? done : done(r));
    } catch (e) {
      fail(e);
    }
    busy = false;
    if (at === mark()) await load();
    else render();
  };

  const common = { game: who, run: (w: () => Promise<unknown>, d: string) => run(w, d), fail, render: () => render() };
  const still = () => busy || !!state?.running;
  const modSource = { read: (id: string) => modsConfig(who(), id as ModId), write: (g: ReturnType<typeof who>, id: string, _: string, v: Record<string, string>) => modsConfigSet(g, id as ModId, v), help: "bo.help", normal: "ms.normal", reset: "ms.reset", open: "bo.all" };
  const sheets = {
    opti: modSettings({ ...common, still }, { ...modSource, rest: "bo.rest", text: optiText, rare: optiRare }),
    reno: modSettings({ ...common, still }, { ...modSource, rest: "bo.rest", none: "bo.none", rare: () => false }),
    scale: modSettings({ ...common, still: () => busy || !!scaling?.lossless_on }, { read: () => scalingConfig(who()), write: (g, _, __, v) => scalingConfigSet(g, v), help: "sc.ls_help", normal: "sc.ls_normal", reset: "sc.ls_reset", open: "sc.ls_all", rest: "ms.technical", rare: () => false }),
  };

  // ---------- Versiones ----------

  /** La que se pondría. Con el mod puesto sale primero la que hay. */
  const versionPicker = (id: string, list: ModVersion[] | null, have: string, change: () => void): { el: HTMLElement; chosen: ModVersion | null } => {
    if (!list?.length) return { el: h("p", { class: asking ? "sub" : "alert-text" }, t(asking ? "bo.asking" : "bo.offline")), chosen: null };
    const mine = list.find((v) => v.name === have);
    const chosen = list.find((v) => v.id === picks[id]) ?? (have ? (mine ?? null) : list[0]!);
    const label = (v: ModVersion, n: number) => [day(v.name), v.name === v.date ? "" : day(v.date), v.name === have ? t("bo.yours") : "", n === 0 ? t("bo.newest") : "", v.daily ? t("bo.daily") : ""].filter(Boolean).join(" · ");
    const el = h("select", { id: `bo-${id}-version`, disabled: busy }, have && !mine ? h("option", { value: "" }, `${day(have)} · ${t("bo.yours")}`) : null, ...list.map((v, n) => h("option", { value: v.id }, label(v, n))));
    el.value = chosen?.id ?? "";
    el.addEventListener("change", () => {
      if (el.value) picks[id] = el.value;
      else delete picks[id];
      change();
    });
    return { el: h("div", { class: "nv-row" }, h("div", { class: "bo-version" }, h("label", { for: el.id }, t("bo.version")), el), list.some((v) => v.daily) ? h("div", { class: "sub" }, t("bo.daily_help")) : null), chosen };
  };

  // ---------- OptiScaler, DLSS Enabler y RenoDX ----------

  const control = (c: ModCard, f: ModField, values: Record<string, string>, bad: Set<string>, sync: () => void) => {
    const id = `mod-${c.id}-${f.key}`;
    const value = values[f.key] ?? f.value;
    if (!f.options.length) {
      const el = h("input", { type: "text", id, value: value === "auto" ? "" : value, placeholder: t("mod.v_auto") });
      el.inputMode = "numeric";
      el.addEventListener("input", () => {
        const v = readNumber(el.value, f.min, f.max);
        el.setAttribute("aria-invalid", String(v === undefined));
        if (v === undefined) bad.add(f.key);
        else {
          bad.delete(f.key);
          values[f.key] = v;
        }
        say(v === undefined ? tf("mod.bad_number", { name: t("mod.f_" + f.key), min: f.min, max: f.max }) : "", true);
        sync();
      });
      return el;
    }
    const auto = f.key === "menu_key" ? t(c.id === "renodx" ? "mod.v_key_home" : "mod.v_key_insert") : t("mod.v_auto");
    const el = h("select", { id }, ...(f.value === "custom" ? [h("option", { value: "custom" }, t("mod.v_custom"))] : []), ...f.options.map((o) => h("option", { value: o }, o === "auto" ? auto : t(`mod.v_${f.key}_${o}`))));
    el.value = value;
    el.addEventListener("change", () => {
      values[f.key] = el.value;
      sync();
    });
    return el;
  };

  const modCard = (c: ModCard, s: GameMods) => {
    const on = c.state === "installed";
    const values = (drafts[c.id] ??= {});
    const bad = new Set<string>();
    const apply = h("button", { class: "btn", onclick: () => void run(() => modsSet(who(), c.id, changed(c, values)), () => ((drafts[c.id] = {}), t("mod.applied"))) }, t("mod.apply"));
    const list = versions?.find((v) => v.id === c.id)?.list ?? null;
    const have = on ? c.version : "";
    const newest = list?.[0]?.name ?? "";
    const pick = versionPicker(c.id, list, have, () => render());
    const going = pick.chosen;
    const install = h("button", { class: "btn", onclick: () => put(going?.id ?? null) }, c.state === "broken" ? t("mod.repair") : going ? tf("bo.install", { v: day(going.name) }) : t("bo.install_any"));
    const sync = () => {
      apply.disabled = busy || !!s.running || bad.size > 0 || !Object.keys(changed(c, values)).length;
      install.disabled = !allowed() || bad.size > 0;
    };
    const put = (version: string | null) => {
      const d = changed(c, values);
      void run(() => modsInstall(who(), c.id, { values: d, name: proxies[c.id] ?? null, accept: accepted, version }), () => ((drafts[c.id] = {}), delete picks[c.id], on ? tf("bo.changed", { v: day(list?.find((v) => v.id === version)?.name ?? newest) }) : t("mod.installed_" + c.id)));
    };
    const best = recommended(c, s);
    const suggest = Object.keys(best).length
      ? h("button", { class: "btn secondary", onclick: () => (Object.assign(values, best), say(t("mod.suggested")), render()) }, t("mod.suggest"))
      : null;
    const proxy = h("select", { id: `mod-${c.id}-name` }, ...c.names.map((n) => h("option", { value: n }, n)));
    proxy.value = proxies[c.id] ?? c.name;
    proxy.addEventListener("change", () => (proxies[c.id] = proxy.value));
    const row = (id: string, name: string, el: HTMLElement, help: string) => h("div", { class: "nv-row" }, h("div", null, h("label", { for: id }, name), el), h("div", { class: "sub" }, help));
    const fields = c.fields.map((f) => row(`mod-${c.id}-${f.key}`, t("mod.f_" + f.key), control(c, f, values, bad, sync), t("mod.h_" + f.key)));
    const fit = fits(c, s);
    const note = c.blocked ? t("mod.blocked_" + c.blocked) : c.state === "by_hand" ? t("mod.by_hand") : c.state === "broken" ? t("mod.broken") : "";
    const remove = h("button", { class: "btn secondary", disabled: busy || s.running, onclick: () => window.confirm(tf("mod.remove_ask", { name: t("mod.n_" + c.id) })) && void run(() => modsRemove(who(), c.id), (left) => (left ? tf("mod.removed_left", { n: Number(left) }) : t("mod.removed"))) }, t("mod.remove"));
    sync();
    const el = h(
      "details",
      { class: "mod" },
      h(
        "summary",
        null,
        h("strong", null, t("mod.n_" + c.id)),
        h("span", { class: "sub" }, t("mod.short_" + c.id)),
        h("span", { class: on ? "chip ok" : c.state === "broken" ? "chip bad" : "chip" }, on ? tf("mod.on", { v: day(c.version) }) : t(c.blocked ? "mod.not_here" : "mod.st_" + c.state)),
        c.blocked || !newest || newest === have ? null : h("span", { class: on ? "chip warn" : "chip" }, tf("bo.last", { v: day(newest) })),
      ),
      h("p", null, t("mod.what_" + c.id)),
      c.blocked ? null : h("p", { class: fit === "good" ? "found" : "sub" }, t(`mod.fit_${c.id}_${fit}`)),
      c.id === "renodx" && !c.blocked ? h("p", { class: "sub" }, t(c.general ? "mod.reno_general" : c.quality === "stable" ? "mod.reno_stable" : "mod.reno_other"), c.extra ? " " + t("mod.reno_extra") : "") : null,
      note ? h("p", { class: "alert-text" }, note) : null,
      c.blocked || c.state === "by_hand"
        ? null
        : h(
            "div",
            null,
            pick.el,
            on && newest ? h("p", { class: newest === have ? "found" : "sub" }, newest === have ? t("bo.latest") : tf("bo.there_is", { v: day(newest) })) : null,
            on ? h("div", { class: "row" }, newest && newest !== have ? h("button", { class: "btn", disabled: !allowed(), onclick: () => put(list![0]!.id) }, tf("bo.update", { v: day(newest) })) : null, going && going.name !== have && going.name !== newest ? h("button", { class: "btn secondary", disabled: !allowed(), onclick: () => put(going.id) }, tf("bo.change", { v: day(going.name) })) : null) : null,
            h("h3", null, t(on ? "mod.settings" : "mod.settings_before")),
            suggest,
            ...fields,
            c.state === "none" && c.names.length ? h("details", null, h("summary", null, t("mod.more")), row(`mod-${c.id}-name`, t("mod.f_name"), proxy, t("mod.h_name"))) : null,
            h("p", { class: "sub" }, t("mod.size_" + c.id)),
            h("div", { class: "row" }, on ? apply : install, c.state === "none" ? null : remove),
            on ? sheets[c.id === "renodx" ? "reno" : "opti"].of(c.id, t("mod.n_" + c.id)) : null,
          ),
      h("button", { class: "link", onclick: () => void modsPage(c.id).catch(fail) }, t("mod.page")),
    );
    el.open = open.has(c.id);
    el.addEventListener("toggle", () => (el.open ? open.add(c.id) : open.delete(c.id)));
    return el;
  };

  // ---------- Para cualquier juego ----------

  const fold = (id: string, name: string, short: string, chip: HTMLElement | null, ...inside: (HTMLElement | null)[]) => {
    const el = h("details", { class: "mod" }, h("summary", null, h("strong", null, name), h("span", { class: "sub" }, short), chip), ...inside);
    el.open = open.has(id);
    el.addEventListener("toggle", () => (el.open ? open.add(id) : open.delete(id)));
    return el;
  };
  const start = (what: "lossless" | "magpie") => void scalingOpen(what).then(() => window.setTimeout(() => void load(), 2500), fail);

  const losslessCard = (s: Scaling) => {
    const none = s.lossless === "none";
    const launch = h("button", { class: "btn secondary", onclick: () => start("lossless") }, t("sc.ls_open"));
    const quick = (key: string, values: Record<string, string>) => h("button", { class: "btn secondary", disabled: busy || s.lossless_on, onclick: () => void run(() => scalingConfigSet(who(), values), t("sc.ls_done")) }, t(key));
    return fold(
      "lossless",
      t("sc.ls"),
      t("sc.ls_short"),
      h("span", { class: none ? "chip" : "chip ok" }, t(none ? "sc.ls_none" : s.profile ? "sc.ls_profile" : "sc.ls_ready")),
      h("p", null, t("sc.ls_what")),
      none ? h("button", { class: "btn", onclick: () => void scalingPage("lossless").catch(fail) }, t("sc.ls_store")) : null,
      s.lossless === "odd" ? h("p", { class: "alert-text" }, t("err.ls_format")) : null,
      s.lossless === "new" ? h("p", null, t("sc.ls_first")) : null,
      s.lossless === "new" || s.lossless === "odd" ? launch : null,
      s.lossless === "ready"
        ? h(
            "div",
            null,
            s.lossless_on ? h("p", { class: "alert-text" }, t("sc.ls_close")) : null,
            h("h3", null, t(s.profile ? "sc.ls_quick_on" : "sc.ls_quick")),
            h("div", { class: "row" }, quick("sc.q_fps", FPS), quick("sc.q_size", SIZE), quick("sc.q_both", { ...FPS, ...SIZE })),
            h("p", { class: "sub" }, t("sc.q_help")),
            sheets.scale.of("lossless", t("sc.ls")),
            h("div", { class: "row" }, launch, s.profile ? h("button", { class: "btn secondary", disabled: busy || s.lossless_on, onclick: () => void run(() => scalingForget(who()), t("sc.ls_forgotten")) }, t("sc.ls_forget")) : null),
          )
        : null,
    );
  };

  const magpieCard = (s: Scaling) => {
    const have = s.magpie ?? "";
    const on = s.magpie !== null;
    const newest = magpies?.[0] ?? null;
    const pick = versionPicker("magpie", magpies, have, () => render());
    const going = pick.chosen;
    const put = (v: ModVersion) => h("button", { class: "btn", disabled: busy, onclick: () => void run(() => magpiePut(v.id), () => (delete picks.magpie, t("sc.mg_done"))) }, tf(!on ? "bo.install" : v === newest ? "bo.update" : "bo.change", { v: v.name }));
    return fold(
      "magpie",
      t("sc.mg"),
      t("sc.mg_short"),
      h("span", { class: on ? "chip ok" : "chip" }, on ? tf("mod.on", { v: have }) : t("mod.st_none")),
      h("p", null, t("sc.mg_what")),
      h("p", { class: "sub" }, t(on ? "sc.mg_how" : "sc.mg_size")),
      pick.el,
      on && newest ? h("p", { class: newest.name === have ? "found" : "sub" }, newest.name === have ? t("bo.latest") : tf("bo.there_is", { v: newest.name })) : null,
      h(
        "div",
        { class: "row" },
        on ? h("button", { class: "btn", onclick: () => start("magpie") }, t("sc.mg_open")) : null,
        going && going.name !== have ? put(going) : on && newest && newest.name !== have ? put(newest) : null,
        on ? h("button", { class: "btn secondary", disabled: busy, onclick: () => window.confirm(t("sc.mg_remove_ask")) && void run(magpieRemove, t("sc.mg_removed")) }, t("sc.mg_remove")) : null,
      ),
      h("button", { class: "link", onclick: () => void scalingPage("magpie").catch(fail) }, t("mod.page")),
    );
  };

  // ---------- Pantalla ----------

  const renderWarning = (s: GameMods) => {
    const a = s.craft ? null : s.anticheat;
    const check = h("input", { type: "checkbox", id: "bo-accept" });
    check.checked = accepted;
    check.addEventListener("change", () => {
      accepted = check.checked;
      render();
    });
    replace(
      warning,
      a ? h("div", { class: "card mod-danger" }, h("strong", null, tf(a.seen ? "mod.ac_seen" : "mod.ac_listed", { name: a.names === "?" ? t("mod.ac_unknown") : a.names })), h("p", null, t("mod.ac_help")), h("label", { class: "inline" }, check, t("mod.ac_accept"))) : s.craft ? null : h("p", { class: "sub" }, t("mod.ac_none")),
      s.running ? h("div", { class: "alert-text" }, t("mod.running")) : null,
    );
  };
  const render = () => {
    const s = state;
    if (!s) return replace(body);
    renderWarning(s);
    const x = scaling;
    replace(
      body,
      h(
        "div",
        { class: "card" },
        h("h2", null, t("mod.image_title")),
        s.craft ? h("p", { class: "sub" }, t("bo.craft")) : h("p", { class: "sub" }, t("mod.image_intro"), " ", s.tech.length ? tf("mod.tech", { list: names(s.tech.map((k) => t("mod.t_" + k))) }) : t("mod.tech_none")),
        ...(s.craft ? [] : s.mods.map((c) => modCard(c, s))),
      ),
      x ? h("div", { class: "card" }, h("h2", null, t("sc.title")), h("p", { class: "sub" }, t("sc.intro")), h("p", { class: "sub" }, t("sc.obs")), s.craft ? null : losslessCard(x), magpieCard(x)) : null,
    );
  };

  /** Las versiones llegan después: la pantalla no espera por ellas. */
  const ask = async (id: number) => {
    asking = true;
    render();
    const [v, m] = await Promise.all([state?.craft ? [] : modsVersions(who()).catch(() => null), magpieVersions().catch(() => null)]);
    if (id !== turn) return;
    [versions, magpies, asking] = [v, m, false];
    render();
  };
  const load = async () => {
    if (busy) return;
    const id = ++turn;
    const at = mark();
    if (shown !== at) {
      shown = at;
      [state, scaling, versions, accepted] = [null, null, null, false];
      for (const o of [drafts, proxies, picks]) for (const k of Object.keys(o)) delete o[k];
      say("");
      replace(warning);
      render();
    }
    if (!hooks.game() || !hooks.id()) return say(t("mod.no_game"));
    try {
      const [s, x] = await Promise.all([modsState(who()), scalingState(who()).catch(() => null)]);
      if (id !== turn) return;
      [state, scaling] = [s, x];
      render();
      await ask(id);
    } catch (e) {
      if (id === turn) fail(e);
    }
  };

  replace(box, status, warning, body);
  return { refresh: load };
}
