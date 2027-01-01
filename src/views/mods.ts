import { h, replace } from "../dom";
import { formatDate, tf } from "../format";
import { t } from "../i18n";
import { errorText, modsCancel, modsearch, modsearchClear, modsearchImage, modsearchOpen, bananaFiles, downloadsLook, downloadsWatch, onModDrag, packsDropped, packsBanana, packsTake, modsFolder, modsInstall, modsitesAdd, modsites, modsitesRemove, modsPage, modsProgress, modsRemove, modsSet, modsState, packsAdd, packsConfig, packsDo, packsDrop, packsImage, packsImagePick, packsList, packsPick, packsPreview, packsProfileDrop, packsProfileNew, packsTool, packsVanilla, packsWear, modrinthGet, modrinthPlan, modNeeds, type ModAbout, type ModNeed, type CraftItem, type CraftWhat, type ModCard, type ModField, type Arrived, type BananaFile, type ModFound, type ModShop, type OwnSite, type ModPage, type GameMods, type PackPreview, type Packs } from "../ipc";
import { kitBox } from "./kit";
import { placeChooser } from "./modplace";
import { changed, fits, freeName, needState, readNumber, recommended, stepsAfter } from "../mods";

const CLEAR = "modsClear";
const ADULT = "mods-adult";
const REMEMBER = "modsRemember";
const SHOP = "modsShop";
type Hooks = { game(): string | null; id(): string | null; name(): string | null };
type Tab = "mine" | "search" | "image";

/** Imagen de un mod; un clic la agranda. */
function picture(load: () => Promise<ArrayBuffer>, name: string): HTMLElement {
  const box = h("button", { class: "mod-pic", type: "button", "aria-label": tf("mod.pic_big", { name }), "aria-expanded": "false" });
  box.addEventListener("click", () => box.setAttribute("aria-expanded", String(box.classList.toggle("big"))));
  const gone = () => (box.hidden = true);
  void load().then((b) => {
    if (!b.byteLength) return gone();
    const url = URL.createObjectURL(new Blob([b]));
    const img = h("img", { src: url, alt: "" });
    img.addEventListener("load", () => URL.revokeObjectURL(url));
    img.addEventListener("error", gone);
    box.append(img);
  }, gone);
  return box;
}
const names = (l: string[]) => l.join(", ");
/** Los puestos por la app y los que ya lleva otro gestor. */
const hasMods = (p: Packs | null) => !!p && (p.mods.length > 0 || p.reloaded?.unreadable === true || !!p.reloaded?.mods.length);

/** Mods de un juego: los de imagen, los que el usuario trae y el buscador. */
export function mountMods(box: HTMLElement, hooks: Hooks): { refresh(): Promise<void> } {
  let state: GameMods | null = null;
  let packs: Packs | null = null;
  let preview: PackPreview | null = null;
  let found: ModPage | null = null;
  let page = 0;
  let turn = 0;
  let busy = false;
  let shown = "";
  let accepted = false;
  const drafts: Record<string, Record<string, string>> = {};
  const proxies: Record<string, string> = {};
  const open = new Set<string>();

  const status = h("div", { class: "msg", role: "status" });
  const warning = h("div");
  const image = h("div");
  const waitBox = h("div");
  let tab: Tab = "mine";
  const tabs = h("div", { class: "mod-tabs" });
  const go_to = (to: Tab) => {
    tab = to;
    renderTabs();
    if (to === "search") preload();
  };
  const craft = () => packs?.craft ?? null;
  const java = () => craft()?.kind === "java";
  /** Los más valorados salen sin pulsar «Buscar». */
  const preload = () => {
    if (!found && !go.disabled && (!craft() || java())) find(0);
  };
  const renderTabs = () => {
    const ready = !!state;
    replace(
      tabs,
      ...(["mine", "search", "image"] as const).filter((x) => !craft() || (x !== "image" && (x !== "search" || craft()?.kind !== "unopened"))).map((x) => {
        const label = x === "mine" ? tf("mod.tab_mine", { n: (packs?.mods.length ?? 0) + (packs?.reloaded?.mods.length ?? 0) }) : t("mod.tab_" + x);
        return h("button", { class: x === tab ? "btn" : "btn secondary", "aria-pressed": String(x === tab), disabled: !ready, onclick: () => go_to(x) }, label);
      }),
    );
    mine.hidden = tab !== "mine";
    search.hidden = tab !== "search" || !ready;
    image.hidden = tab !== "image";
  };
  const mine = h("div");
  const search = h("div");
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
  const fail = (e: unknown) => {
    const code = String(e);
    say(code === "cancelled" ? t("mod.cancelled") : code === "mod_latest" ? t("err.mod_latest") : errorText(e), code !== "cancelled" && code !== "mod_latest");
  };
  const pictures = new Map<string, Promise<ArrayBuffer>>();
  const packPicture = (id: string, name: string) => {
    const key = `${hooks.id()}|${id}`;
    const ask = pictures.get(key) ?? packsImage(who(), id);
    pictures.set(key, ask);
    return picture(() => ask, name);
  };
  const who = () => ({ game: hooks.id() ?? "", exe: hooks.game() ?? "" });
  const anticheat = () => state?.anticheat ?? packs?.anticheat ?? null;

  /** Un cambio cada vez, con el avance de verdad. */
  const run = async (work: () => Promise<unknown>, done: string | ((r: unknown) => string)) => {
    if (busy) return;
    busy = true;
    const mark = hooks.id();
    const text = h("div");
    const bar = h("progress", { max: "1" });
    const stop = h("button", { class: "link", onclick: () => void modsCancel() }, t("mod.cancel"));
    replace(status, h("div", { class: "nv-pending" }, text, bar, stop));
    text.textContent = t("mod.phase_search");
    const timer = setInterval(() => {
      void modsProgress().then((p) => {
        if (!p || !busy) return;
        const mb = (n: number) => (n / 1e6).toFixed(n < 1e7 ? 1 : 0);
        const amount = p.total && (p.phase === "download" || p.phase === "unpack") ? ` ${mb(p.done)} / ${mb(p.total)} MB` : p.total ? ` ${p.done} / ${p.total}` : "";
        text.textContent = t("mod.phase_" + p.phase) + amount;
        if (p.total) bar.value = p.done / p.total;
        else bar.removeAttribute("value");
        stop.hidden = p.phase === "copy" || p.phase === "installer";
      }, () => undefined);
    }, 400);
    render();
    try {
      const r = await work();
      clearInterval(timer);
      say(typeof done === "string" ? done : done(r));
    } catch (e) {
      clearInterval(timer);
      fail(e);
    }
    busy = false;
    if (mark === hooks.id()) await load();
  };

  // ---------- Aviso ----------

  const renderWarning = () => {
    const a = anticheat();
    const s = state;
    const check = h("input", { type: "checkbox", id: "mod-accept" });
    check.checked = accepted;
    check.addEventListener("change", () => {
      accepted = check.checked;
      render();
    });
    replace(
      warning,
      a
        ? h("div", { class: "card mod-danger" }, h("strong", null, tf(a.seen ? "mod.ac_seen" : "mod.ac_listed", { name: a.names === "?" ? t("mod.ac_unknown") : a.names })), h("p", null, t("mod.ac_help")), h("label", { class: "inline" }, check, t("mod.ac_accept")))
        : s
          ? h("p", { class: "sub" }, craft() ? craftText() : t("mod.ac_none"))
          : null,
      s?.running ? h("div", { class: "alert-text" }, t("mod.running")) : null,
    );
  };
  /** Qué versión es y qué le falta para usar mods. */
  const craftText = () => {
    const c = craft();
    if (!c || c.kind === "unopened") return "";
    if (c.kind === "bedrock") return t("mc.is_bedrock");
    if (!c.version) return t("err.mc_no_version");
    return c.loader ? tf("mc.is_java", { version: c.version, loader: t("mc.l_" + c.loader) }) : tf("mc.is_plain", { version: c.version });
  };
  const allowed = () => !busy && !state?.running && (!anticheat() || accepted);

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
    const install = h("button", { class: "btn", onclick: () => put() }, t(c.state === "broken" ? "mod.repair" : "mod.install"));
    const sync = () => {
      apply.disabled = busy || !!s.running || bad.size > 0 || !Object.keys(changed(c, values)).length;
      install.disabled = !allowed() || bad.size > 0;
    };
    const put = () => {
      const d = changed(c, values);
      void run(() => modsInstall(who(), c.id, { values: d, name: proxies[c.id] ?? null, accept: accepted }), () => ((drafts[c.id] = {}), t("mod.installed_" + c.id)));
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
        h("span", { class: on ? "chip ok" : c.state === "broken" ? "chip bad" : "chip" }, on ? tf("mod.on", { v: c.version }) : t(c.blocked ? "mod.not_here" : "mod.st_" + c.state)),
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
            h("h3", null, t(on ? "mod.settings" : "mod.settings_before")),
            suggest,
            ...fields,
            c.state === "none" && c.names.length ? h("details", null, h("summary", null, t("mod.more")), row(`mod-${c.id}-name`, t("mod.f_name"), proxy, t("mod.h_name"))) : null,
            h("p", { class: "sub" }, t("mod.size_" + c.id)),
            h("div", { class: "row" }, on ? apply : install, on ? h("button", { class: "btn secondary", disabled: !allowed(), onclick: () => put() }, t("mod.update")) : null, c.state === "none" ? null : remove),
          ),
      h("button", { class: "link", onclick: () => void modsPage(c.id).catch(fail) }, t("mod.page")),
    );
    el.open = open.has(c.id);
    el.addEventListener("toggle", () => (el.open ? open.add(c.id) : open.delete(c.id)));
    return el;
  };

  const renderImage = () => {
    const s = state;
    replace(image, s ? h("div", { class: "card" }, h("h2", null, t("mod.image_title")), h("p", { class: "sub" }, t("mod.image_intro"), " ", s.tech.length ? tf("mod.tech", { list: names(s.tech.map((x) => t("mod.t_" + x))) }) : t("mod.tech_none")), ...s.mods.map((c) => modCard(c, s))) : null);
  };

  const place = placeChooser({ game: () => who(), still: () => busy || !!state?.running, run: (w, d) => void run(w, d), fail, render: () => renderMine() });

  const kit = kitBox({ game: () => who(), accepted: () => accepted, allowed: () => allowed(), still: () => busy || !!state?.running, run: (w, d) => run(w, d), fail, reload: () => void load(), render: () => renderMine(), picture });

  // ---------- Lo que pide cada mod ----------

  const about = new Map<string, ModAbout | null>();
  let aboutSite = "";
  /** Pregunta a las páginas de donde salieron. Sin conexión, no se dice nada. */
  const learn = () => {
    const all = [...(packs?.mods ?? []).map((m) => m.source), preview?.source ?? ""].filter((s) => /^(nexus|gamebanana)\/\d+$/.test(s) && !about.has(s));
    const id = hooks.id();
    if (!all.length || !id) return;
    for (const s of all) about.set(s, null);
    const key = shown;
    void modNeeds(id, picked("nexus").called, picked("nexus").site, all).then(
      (r) => {
        if (key !== shown) return;
        if (r.site) aboutSite = r.site;
        for (const [s, a] of Object.entries(r.mods)) about.set(s, a);
        renderMine();
      },
      () => {
        // Se vuelve a intentar la próxima vez.
        if (key === shown) for (const s of all) about.delete(s);
      },
    );
  };
  /** `get`: se puede traer desde aquí. */
  const needsBox = (needs: ModNeed[], site: string, get: boolean, skip: string | null = null) => {
    const rows = needs.filter((n) => !n.tool || n.tool !== skip).map((n) => {
      const s = needState(n, packs);
      const where = h("div");
      const mine = packs?.mods.find((m) => m.source === (n.tool ? `tool/${n.tool}` : `${n.from}/${n.id}`));
      const fetchIt = () => (n.from === "gamebanana" ? bananaDownload(n, where) : void nexusDownload(n, site));
      const text = s === "unknown" ? t(n.from === "store" ? "need.store" : "need.else") : t("need." + s);
      return h(
        "li",
        null,
        h("span", { class: s === "have" ? "chip ok" : s === "unknown" ? "chip" : "chip warn" }, text),
        " ",
        h("strong", null, n.name),
        n.notes ? h("span", { class: "sub" }, " · " + n.notes) : null,
        get && s === "missing" && n.tool ? kit.get(n.tool) : null,
        get && s === "missing" && !n.tool && (n.from === "gamebanana" || site) ? h("button", { class: "btn secondary", disabled: busy, "aria-label": tf("mod.d_get_name", { name: n.name }), onclick: fetchIt }, t("need.get")) : null,
        get && s === "off" && mine ? h("button", { class: "btn secondary", disabled: !allowed(), onclick: () => void run(() => packsDo(who(), mine.id, "on", accepted), t("mod.turned_on")) }, t("need.turn_on")) : null,
        where,
      );
    });
    return rows.length ? h("div", { class: "mod-needs" }, h("div", null, t("need.title")), h("ul", null, ...rows)) : null;
  };
  const says = (a: ModAbout | null | undefined) => (a?.summary ? h("div", null, h("span", { class: "sub" }, t("need.changes"), " "), a.summary) : null);
  /** ¿Cargó el juego sus archivos la última vez? */
  const usedLine = (m: Packs["mods"][number]) => {
    const u = m.used;
    if (!u) return null;
    if (u.state === "off") return h("div", { class: "sub" }, t("used.off"), " ", h("button", { class: "link", disabled: busy || !!state?.running, onclick: () => void run(() => packsDo(who(), m.id, "watch", accepted), t("used.on")) }, t("used.turn_on")));
    if (u.state === "wait") return h("div", { class: "sub" }, t("used.wait"));
    const when = formatDate(u.when.replace(" ", "T"));
    return h("div", { class: u.state === "yes" ? "found" : "alert-text" }, tf("used." + u.state, { n: u.count, of: u.of, date: when }));
  };

  // ---------- Los que trae el usuario ----------

  const previewBox = (p: PackPreview) => {
    const close = () => {
      preview = null;
      say("");
      render();
      void packsDrop().then(nextDropped);
    };
    const again = (part: string, label: string) => void packsPreview(who(), part).then((n) => ((preview = { ...n, name: `${p.name} (${label})` }), render()), fail);
    const check = () => void packsPreview(who(), p.part).then((n) => ((preview = { ...n, name: p.name }), render()), fail);
    const called = (x: string, i: number) => p.labels[i] || x.split("\\").pop() || x;
    const title = h("h3", null, tf("mod.pv_title", { name: p.name }));
    const tool = p.guided ? toolTip("mo2") : p.needs ? kit.needs(p.needs, check) : null;
    if (p.parts.length) {
      return h("div", { class: "nv-pending" }, title, h("p", null, t("mod.pv_parts")), h("div", { class: "row" }, ...p.parts.map((x, i) => h("button", { class: "btn secondary", onclick: () => again(x, called(x, i)) }, p.labels[i] || x))), tool, h("button", { class: "link", onclick: close }, t("mod.pv_drop")));
    }
    const name = h("input", { type: "text", id: "mod-pv-name", value: p.name });
    name.maxLength = 80;
    const where = h("select", { id: "mod-pv-place" }, ...p.places.map((c, i) => h("option", { value: String(i) }, `${c.folder || t("mod.pv_root")}${c.sure ? " · " + t("mod.pv_sure") : ""}`)));
    const detail = h("div");
    const add = h("button", { class: "btn", onclick: () => void put() }, t("mod.pv_add"));
    const pick = () => p.places[Number(where.value)];
    const put = () =>
      run(
        async () => {
          await packsAdd(who(), name.value, p.part, pick().folder, accepted);
          pictures.clear();
          preview = null;
          if (!p.part) return;
          // Un paquete con varias carpetas: quedan las demás por si también se quieren.
          const rest = await packsPreview(who(), null).catch(() => null);
          if (rest && (rest.parts.length || rest.places.length)) preview = rest;
          else await packsDrop();
        },
        () => t(preview ? "mod.pv_more" : "mod.pv_added"),
      ).then(() => (preview ? undefined : nextDropped()));
    const paint = () => {
      const c = pick();
      add.disabled = !c || c.blocked || (p.reloaded && !!p.needs) || !allowed() || !name.value.trim();
      replace(
        detail,
        p.reloaded ? h("p", null, t("kit.rl_preview")) : c ? h("p", null, tf("mod.pv_count", { n: c.count }), " ", c.replaced ? tf("mod.pv_replaces", { n: c.replaced }) : t("mod.pv_new")) : h("p", { class: "alert-text" }, t("mod.pv_empty")),
        c?.replaces.length ? h("details", null, h("summary", null, t("mod.pv_see")), h("ul", { class: "mod-files" }, ...c.replaces.map((f) => h("li", null, f)))) : null,
        c?.clashes.length ? h("p", { class: "sub" }, tf("mod.pv_clash", { names: names(c.clashes) })) : null,
        c?.blocked ? h("p", { class: "alert-text" }, t("err.mod_clash")) : null,
        c && !c.sure ? h("p", { class: "alert-text" }, t("mod.pv_unsure")) : null,
      );
    };
    where.addEventListener("change", paint);
    name.addEventListener("input", paint);
    paint();
    return h(
      "div",
      { class: "nv-pending" },
      title,
      p.picture ? packPicture("", p.name) : null,
      p.reloaded ? null : h("div", { class: "nv-row" }, h("div", null, h("label", { for: "mod-pv-name" }, t("mod.pv_name")), name), null),
      craft() || p.reloaded ? null : h("div", { class: "nv-row" }, h("div", null, h("label", { for: "mod-pv-place" }, t("mod.pv_place")), where), h("div", { class: "sub" }, t("mod.pv_place_help"))),
      detail,
      p.programs ? h("p", { class: "sub" }, tf("mod.pv_programs", { n: p.programs })) : null,
      p.guided ? h("p", { class: "alert-text" }, t("mod.pv_guided")) : null,
      tool,
      says(about.get(p.source)),
      about.get(p.source)?.needs.length ? needsBox(about.get(p.source)!.needs, aboutSite, false, p.needs) : null,
      about.get(p.source)?.needs.some((n) => needState(n, packs) === "missing" && n.tool !== p.needs) ? h("p", { class: "sub" }, t("need.later")) : null,
      about.get(p.source) ? h("p", { class: "sub" }, t("need.photos")) : null,
      h("div", { class: "row" }, add, h("button", { class: "btn secondary", onclick: close }, t("mod.pv_drop"))),
    );
  };

  const toolTip = (id: string) => h("p", { class: "sub" }, t("mod.tool_" + id), " ", h("button", { class: "link", onclick: () => void packsTool(id).catch(fail) }, t("mod.tool_open")));

  const renderMine = () => {
    const p = packs;
    if (!p) return replace(mine);
    if (craft()?.kind === "unopened") return replace(mine, h("div", { class: "card" }, h("h2", null, t("mc.unopened_title")), h("p", null, t("mc.unopened")), h("p", { class: "sub" }, t("mc.unopened_else"))));
    const act = (id: string, a: Parameters<typeof packsDo>[2], text: string) => void run(() => packsDo(who(), id, a, accepted), text);
    const still = busy || !!state?.running;
    const rows = p.mods.map((m, i) => {
      const sw = h("input", { type: "checkbox", id: "pack-" + m.id, disabled: still || (!m.on && !allowed()) });
      sw.checked = m.on;
      sw.addEventListener("change", () => act(m.id, m.on ? "off" : "on", t(m.on ? "mod.turned_off" : "mod.turned_on")));
      const a = about.get(m.source);
      const down = a ? stepsAfter(i, a.needs, p.mods) : 0;
      const lower = async () => {
        for (let n = 0; n < down; n++) await packsDo(who(), m.id, "later", accepted);
      };
      return h(
        "li",
        { class: m.on ? "mod-row" : "mod-row off" },
        m.picture ? packPicture(m.id, m.name) : null,
        h("label", { class: "inline" }, sw, h("strong", null, m.name)),
        h("div", { class: "sub" }, tf("mod.row", { n: m.count, date: formatDate(m.added.replace(" ", "T")) }), m.replaced ? " · " + tf("mod.row_kept", { n: m.replaced }) : ""),
        says(a),
        a?.needs.length ? needsBox(a.needs, aboutSite, true) : null,
        down ? h("div", { class: "alert-text" }, t("need.order"), " ", h("button", { class: "btn secondary", disabled: still, onclick: () => void run(lower, t("mod.moved")) }, t("need.order_fix"))) : null,
        usedLine(m),
        m.beaten_by.length && !down ? h("div", { class: "sub" }, tf("mod.row_beaten", { names: names(m.beaten_by) })) : null,
        m.broken ? h("div", { class: "alert-text" }, t("mod.row_broken")) : null,
        h(
          "div",
          { class: "row" },
          i > 0 ? h("button", { class: "link", disabled: still, onclick: () => act(m.id, "earlier", t("mod.moved")) }, t("mod.earlier")) : null,
          i < p.mods.length - 1 ? h("button", { class: "link", disabled: still, onclick: () => act(m.id, "later", t("mod.moved")) }, t("mod.later")) : null,
          h("button", { class: "link", disabled: still, onclick: () => window.confirm(tf("mod.remove_ask", { name: m.name })) && act(m.id, "remove", t("mod.removed")) }, t("mod.remove")),
          h("button", { class: "link", onclick: () => void packsImagePick(who(), m.id).then((ok) => (ok ? (pictures.clear(), load()) : undefined), fail) }, t(m.picture ? "mod.pic_change" : "mod.pic_add")),
        ),
        m.configs.length ? h("details", null, h("summary", null, t("mod.configs")), h("p", { class: "sub" }, t("mod.configs_help")), ...m.configs.map((f) => h("div", null, h("button", { class: "link", onclick: () => void packsConfig(who(), m.id, f).catch(fail) }, f)))) : null,
      );
    });
    const pick = () => {
      if (busy) return;
      say("");
      void run(
        async () => {
          const n = await packsPick(who());
          if (n) {
            preview = n;
            pictures.delete(`${hooks.id()}|`);
          }
          return n;
        },
        (n) => (n ? t("mod.pv_ready") : ""),
      );
    };
    replace(
      mine,
      h(
        "div",
        { class: "card" },
        h("h2", null, t("mod.mine_title")),
        h("p", { class: "sub" }, t(craft()?.kind === "bedrock" ? "mc.mine_bedrock" : craft() ? "mc.mine_java" : "mod.mine_intro")),
        h(
          "div",
          { class: "row" },
          h("button", { class: "btn", disabled: still, onclick: pick }, t("mod.add")),
          h("button", { class: "btn secondary", onclick: () => void modsFolder(who()).catch(fail) }, t("mod.folder")),
          h("button", { class: "btn secondary", disabled: still || !p.changed, onclick: () => window.confirm(tf("mod.vanilla_ask", { name: hooks.name() ?? "" })) && void run(() => packsVanilla(who()), (left) => (left ? tf("mod.removed_left", { n: Number(left) }) : t("mod.vanilla_done"))) }, t("mod.vanilla")),
        ),
        preview ? previewBox(preview) : null,
        kit.tools(p),
        kit.reloaded(p),
        profiles(p, still),
        rows.length ? h("ul", { class: "mod-list" }, ...rows) : p.reloaded?.mods.length ? null : h("div", null, h("p", null, t("mod.mine_empty")), h("button", { class: "btn", onclick: () => go_to("search") }, t("mod.tab_search"))),
        place.view(p.place),
      ),
    );
  };

  /** Grupos de mods que se usan juntos. */
  const profiles = (p: Packs, still: boolean) => {
    const pick = h("select", { id: "mod-profile", disabled: still }, h("option", { value: "" }, t("mod.p_none")), ...p.profiles.map((x) => h("option", { value: x.id }, tf("mod.p_row", { name: x.name, n: x.count }))));
    pick.value = p.active ?? "";
    const now = p.profiles.find((x) => x.id === p.active);
    pick.addEventListener("change", () => {
      const to = p.profiles.find((x) => x.id === pick.value);
      if (!to) return void (pick.value = p.active ?? "");
      if (to.count && !allowed()) {
        pick.value = p.active ?? "";
        return say(t("err.mod_anticheat"), true);
      }
      void run(() => packsWear(who(), to.id, accepted), tf("mod.p_worn", { name: to.name }));
    });
    const name = h("input", { type: "text", id: "mod-profile-name", placeholder: t("mod.p_name"), "aria-label": t("mod.p_name") });
    name.maxLength = 40;
    const form = h("form", { class: "row" }, name, h("button", { class: "btn secondary", type: "submit", disabled: still || !(p.mods.length || p.reloaded?.mods.length) }, t("mod.p_save")), h("button", { class: "btn secondary", type: "button", disabled: still, onclick: () => void blank() }, t("mod.p_blank")));
    /** Todos apagados, para empezar de cero. Sin nombre escrito, se le pone uno. */
    const blank = () => {
      const all = p.profiles.map((x) => x.name.toLowerCase());
      const called = name.value.trim() || freeName(t("mod.p_blank_name"), all);
      return run(() => packsProfileNew(who(), called, true), tf("mod.p_blanked", { name: called }));
    };
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      if (name.value.trim()) void run(() => packsProfileNew(who(), name.value, false), tf("mod.p_saved", { name: name.value.trim() }));
    });
    return h(
      "div",
      { class: "mod-profiles" },
      h("label", { for: "mod-profile" }, t("mod.p_title")),
      h("div", { class: "row" }, pick, now ? h("button", { class: "link", disabled: still, onclick: () => window.confirm(tf("mod.p_drop_ask", { name: now.name })) && void run(() => packsProfileDrop(who(), now.id), t("mod.p_dropped")) }, t("mod.p_drop")) : null),
      h("div", { class: "sub" }, t(now ? "mod.p_help_on" : "mod.p_help")),
      form,
    );
  };

  // ---------- Buscador ----------

  const words = h("input", { type: "search", id: "mod-words", placeholder: t("mod.s_words"), "aria-label": t("mod.s_words") });
  words.maxLength = 60;
  const order = h("select", { id: "mod-order", "aria-label": t("mod.s_order") }, ...["likes", "downloads", "updated"].map((o) => h("option", { value: o }, t("mod.s_" + o))));
  const adult = h("input", { type: "checkbox", id: "mod-adult" });
  /** Las casillas +18 solo duran hasta cerrar la app, salvo que el usuario pida recordarlas. */
  const remember = h("input", { type: "checkbox", id: "mod-remember" });
  remember.checked = (localStorage.getItem(REMEMBER) ?? localStorage.getItem(ADULT)) === "1";
  const keepAdult = () => {
    localStorage.setItem(REMEMBER, remember.checked ? "1" : "0");
    for (const [key, el] of [[ADULT, adult], [CLEAR, clear]] as const) {
      if (remember.checked) localStorage.setItem(key, el.checked ? "1" : "0");
      else localStorage.removeItem(key);
    }
  };
  remember.addEventListener("change", () => keepAdult());
  adult.checked = remember.checked && localStorage.getItem(ADULT) === "1";
  adult.addEventListener("change", () => {
    if (adult.checked && !window.confirm(t("mod.s_adult_ask"))) adult.checked = false;
    keepAdult();
    void syncClear();
    if (found) find(0);
  });
  const clear = h("input", { type: "checkbox", id: "mod-clear" });
  clear.checked = remember.checked && localStorage.getItem(CLEAR) === "1";
  const clearRow = h("label", { class: "inline" }, clear, t("mod.s_clear"));
  const rememberRow = h("label", { class: "inline" }, remember, t("mod.s_remember"));
  const syncClear = () => {
    clearRow.hidden = rememberRow.hidden = !adult.checked;
    return modsearchClear(adult.checked && clear.checked);
  };
  void syncClear();
  clear.addEventListener("change", () => {
    keepAdult();
    void syncClear().then(() => found && find(0));
  });
  const shop = h("select", { id: "mod-shop", "aria-label": t("mod.s_shop") }, h("option", { value: "nexus" }, "Nexus Mods"), h("option", { value: "gamebanana" }, "GameBanana"));
  if (localStorage.getItem(SHOP) === "gamebanana") shop.value = "gamebanana";
  shop.addEventListener("change", () => {
    localStorage.setItem(SHOP, shop.value);
    found = null;
    what.hidden = banana();
    if (banana()) what.value = "mods";
    find(0);
  });
  const shopNow = (): ModShop => (java() ? "modrinth" : (shop.value as ModShop));
  const banana = () => shopNow() === "gamebanana";
  const craftWhat = h("select", { id: "mod-craft", "aria-label": t("mc.what") }, ...(["mod", "resourcepack", "shader"] as const).map((x) => h("option", { value: x }, t("mc.w_" + x))));
  craftWhat.addEventListener("change", () => find(0));
  const results = h("div");
  const what = h("select", { id: "mod-what", "aria-label": t("mod.s_what") }, h("option", { value: "mods" }, t("mod.s_mods")), h("option", { value: "packs" }, t("mod.s_packs")));
  what.hidden = banana();
  what.addEventListener("change", () => found && find(0));
  const site = h("select", { id: "mod-site", "aria-label": t("mod.s_site") });
  /** El juego que eligió el usuario en cada página, para no preguntarlo otra vez. */
  type Chosen = { called: string | null; site: string | null };
  const pickKey = (at = shop.value) => `modsGame|${at}|${hooks.id()}`;
  const picked = (at?: string): Chosen => {
    try {
      const p = JSON.parse(localStorage.getItem(pickKey(at)) ?? "{}") as Partial<Chosen>;
      return { called: p.called ?? null, site: p.site ?? null };
    } catch {
      return { called: null, site: null };
    }
  };
  const choose = (p: Chosen) => {
    if (p.called || p.site) localStorage.setItem(pickKey(), JSON.stringify(p));
    else localStorage.removeItem(pickKey());
    find(0);
  };
  site.addEventListener("change", () => choose({ ...picked(), site: site.value }));
  /** «¿No es tu juego?»: se busca con otro nombre. */
  const otherGame = (open: boolean) => {
    const name = h("input", { type: "text", id: "mod-called", placeholder: t("mod.g_name"), "aria-label": t("mod.g_name"), value: picked().called ?? "" });
    name.maxLength = 60;
    const form = h("form", { class: "row" }, name, h("button", { class: "btn secondary", type: "submit" }, t("mod.g_find")), picked().called || picked().site ? h("button", { class: "link", type: "button", onclick: () => choose({ called: null, site: null }) }, t("mod.g_auto")) : null);
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      choose({ called: name.value.trim() || null, site: null });
    });
    const el = h("details", null, h("summary", null, t("mod.g_wrong")), h("p", { class: "sub" }, t("mod.g_help")), form);
    el.open = open;
    return el;
  };
  const go = h("button", { class: "btn", type: "submit" }, t("mod.s_go"));
  const form = h("form", { class: "row" }, shop, words, what, craftWhat, order, go);
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    find(0);
  });
  order.addEventListener("change", () => found && find(0));
  const foundPictures = new Map<string, Promise<ArrayBuffer>>();
  const foundPicture = (key: string) => {
    const ask = foundPictures.get(key) ?? modsearchImage(key);
    foundPictures.set(key, ask);
    return ask;
  };
  const find = (p: number) => {
    const id = hooks.id();
    if (!id) return;
    const mark = ++turn;
    foundPictures.clear();
    page = p;
    go.disabled = true;
    replace(results, h("p", { class: "sub" }, t("mod.s_wait")));
    void modsearch(shopNow(), id, picked().called, picked().site, words.value, order.value, p, adult.checked, !java() && what.value === "packs", java() ? (craftWhat.value as CraftWhat) : null).then(
      (r) => {
        if (mark !== turn) return;
        found = r;
        go.disabled = false;
        paintFound();
      },
      (e) => {
        if (mark !== turn) return;
        go.disabled = false;
        replace(results, h("p", { class: "alert-text" }, errorText(e)), String(e) === "mc_no_loader" ? h("button", { class: "btn secondary", onclick: () => visit("fabric") }, t("mc.fabric")) : null);
      },
    );
  };
  // ---------- Descargar ----------

  const showPreview = (p: PackPreview) => {
    preview = p;
    pictures.delete(`${hooks.id()}|`);
    tab = "mine";
    box.scrollIntoView({ block: "start" });
  };
  /** Trae un mod y enseña qué va a cambiar antes de ponerlo. */
  const receive = (work: () => Promise<PackPreview>) => run(async () => showPreview(await work()), t("mod.pv_ready"));

  // ---------- Arrastrar y soltar ----------

  const dropText = h("strong");
  const veil = h("div", { class: "mod-drop" }, dropText);
  veil.hidden = true;
  /** Los que aún esperan: se revisan de uno en uno. */
  let dropped: { at: number; name: string }[] = [];
  const nextDropped = async () => {
    if (busy || !dropped.length) return;
    const bad: string[] = [];
    await run(
      async () => {
        while (dropped.length) {
          const d = dropped.shift()!;
          try {
            return showPreview(await packsDropped(who(), d.at));
          } catch (e) {
            if (String(e) === "cancelled") {
              dropped = [];
              throw e;
            }
            bad.push(`${d.name}: ${errorText(e)}`);
          }
        }
      },
      () => (preview ? t("mod.pv_ready") + (dropped.length ? " " + tf("mod.drop_left", { n: dropped.length }) : "") : ""),
    );
    if (bad.length) say(bad.join(" · "), true);
  };
  void onModDrag((d) => {
    veil.hidden = true;
    if (!box.isConnected || !box.offsetParent || !state) return;
    const stop = busy ? t("mod.drop_busy") : state.running ? t("mod.running") : "";
    if (d.phase === "over") {
      dropText.textContent = stop || tf("mod.drop_here", { name: hooks.name() ?? "" });
      veil.hidden = false;
    } else if (d.phase === "drop" && d.names.length && !stop) {
      if (timer) stopWaiting();
      dropped = d.names.map((name, at) => ({ at, name }));
      void nextDropped();
    }
  });

  let timer = 0;
  const stopWaiting = () => {
    clearInterval(timer);
    timer = 0;
    replace(waitBox);
  };
  /** Nexus pide bajar desde su web: se abre, y la app espera el archivo en Descargas. */
  const nexusDownload = (m: Pick<ModFound, "id" | "name">, domain: string) => wait(m.name, ["mod.w_step1", "mod.w_step2", "mod.w_step3"], m.id, { files: { site: domain, id: m.id } }, domain);
  const wait = async (name: string, steps: string[], id: number, place: Parameters<typeof modsearchOpen>[1], domain: string) => {
    stopWaiting();
    try {
      await downloadsWatch(id);
      await modsearchOpen(hooks.id() ?? "", place);
    } catch (e) {
      return fail(e);
    }
    say("");
    const offer = h("div");
    replace(waitBox, h("div", { class: "card" }, h("strong", null, tf("mod.w_wait", { name })), h("ol", null, ...steps.map((x) => h("li", null, t(x)))), h("p", { class: "sub" }, t("mod.w_else")), offer, h("button", { class: "link", onclick: stopWaiting }, t("mod.w_stop"))));
    box.scrollIntoView({ block: "start" });
    const key = shown;
    let last = "";
    const take = (a: Arrived) => {
      stopWaiting();
      void receive(() => packsTake(who(), a.name, domain));
    };
    timer = window.setInterval(() => {
      if (key !== shown) return stopWaiting();
      if (busy) return;
      const mine = timer;
      void downloadsLook().then((a) => {
        if (!a || mine !== timer || busy) return;
        // El suyo y recién bajado se abre solo; con los demás, decide el usuario.
        if (a.sure && !a.old && !state?.running) return take(a);
        if (a.name === last) return;
        last = a.name;
        replace(offer, h("div", { class: "row" }, h("span", null, tf(a.old ? "mod.w_had" : "mod.w_other", { name: a.name })), h("button", { class: "btn", onclick: () => take(a) }, t("mod.w_take"))));
      }, () => undefined);
    }, 1500);
  };
  const bananaDownload = (m: Pick<ModFound, "id" | "name">, where: HTMLElement) => {
    replace(where, h("span", { class: "sub" }, t("mod.s_wait")));
    const get = (f: BananaFile) => {
      replace(where);
      void receive(() => packsBanana(who(), m.id, f.id, m.name));
    };
    void bananaFiles(m.id).then((all) => {
      if (all.length === 1 && all[0].clean) return get(all[0]);
      replace(
        where,
        all.length ? h("p", { class: "sub" }, t("mod.d_pick")) : h("p", { class: "sub" }, t("mod.d_none")),
        ...all.map((f) => h("div", { class: "row" }, h("button", { class: "btn secondary", disabled: !f.clean, onclick: () => get(f) }, f.name), h("span", { class: "sub" }, [tf("mod.d_size", { mb: (f.bytes / 1e6).toFixed(1) }), formatDate(f.updated), f.note, f.clean ? "" : t("mod.d_unsafe")].filter(Boolean).join(" · ")))),
      );
    }, (e) => replace(where, h("span", { class: "alert-text" }, errorText(e))));
  };
  /** Modrinth: se pone directo, porque cada tipo tiene su carpeta. Si trae otros mods, primero se dice cuáles. */
  const modrinthDownload = (m: ModFound, where: HTMLElement) => {
    if (!allowed()) return say(t(state?.running ? "mod.running" : "err.mod_anticheat"), true);
    replace(where, h("span", { class: "sub" }, t("mod.s_wait")));
    const get = (all: CraftItem[]) => {
      replace(where);
      void run(() => modrinthGet(who(), m.id, accepted), all.length > 1 ? tf("mc.done_many", { n: all.length }) : t("mc.done_" + all[0].what));
    };
    const key = shown;
    void modrinthPlan(who(), m.id).then((all) => {
      if (key !== shown) return;
      if (all.length === 1) return get(all);
      const mb = (all.reduce((n, i) => n + i.bytes, 0) / 1e6).toFixed(1);
      replace(where, h("p", null, t("mc.needs")), h("ul", { class: "mod-files" }, ...all.map((i) => h("li", null, `${i.name} ${i.version}`))), h("button", { class: "btn secondary", onclick: () => get(all) }, tf("mc.get_all", { n: all.length, mb })));
    }, (e) => replace(where, h("span", { class: "alert-text" }, errorText(e))));
  };
  const actions = (m: ModFound, domain: string) => {
    const key = `${shopNow()}/${m.id}`;
    const have = packs?.mods.find((p) => p.source === key);
    const more = h("div");
    return h(
      "div",
      null,
      have ? h("div", { class: "row" }, h("span", { class: "chip" }, t(have.on ? "mod.have_on" : "mod.have_off")), h("button", { class: "link", onclick: () => go_to("mine") }, t("mod.have_manage"))) : null,
      h(
        "div",
        { class: "row" },
        h("button", { class: "btn", disabled: busy, "aria-label": tf("mod.d_get_name", { name: m.name }), onclick: () => (java() ? modrinthDownload(m, more) : banana() ? bananaDownload(m, more) : void nexusDownload(m, domain)) }, t(have ? "mod.d_again" : "mod.d_get")),
        h("button", { class: "link", onclick: () => visit(java() ? { modrinth: { id: m.id } } : banana() ? { banana: { id: m.id } } : { mod: { site: domain, id: m.id } }) }, t("mod.s_open")),
      ),
      more,
    );
  };

  const visit = (place: Parameters<typeof modsearchOpen>[1]) => void modsearchOpen(hooks.id() ?? "", place).then(() => say(t("mod.s_opened")), fail);
  const paintFound = () => {
    const r = found;
    if (!r) return replace(results);
    if (!r.sure) {
      return replace(
        results,
        h("p", null, tf(r.games.length ? "mod.g_unsure" : "mod.g_none", { name: picked().called ?? hooks.name() ?? "" })),
        h("div", { class: "row" }, ...r.games.map((g) => h("button", { class: "btn secondary", onclick: () => choose({ ...picked(), site: g.domain }) }, g.name))),
        h("p", { class: "sub" }, t("mod.s_try_other")),
        otherGame(true),
      );
    }
    replace(site, ...r.games.map((g) => h("option", { value: g.domain }, g.mods ? `${g.name} (${g.mods})` : g.name)));
    site.value = r.games[0].domain;
    const last = (page + 1) * r.per >= r.total;
    replace(
      results,
      java() ? null : h("div", { class: "row" }, h("label", { for: "mod-site" }, t("mod.s_site")), site),
      java() ? null : otherGame(false),
      r.mods.length ? h("p", { class: "sub" }, tf(what.value === "packs" ? "mod.s_total_packs" : "mod.s_total", { n: r.total })) : h("p", null, t("mod.s_none")),
      what.value === "packs" ? h("p", { class: "sub" }, t("mod.s_packs_help"), " ", h("button", { class: "link", onclick: () => void packsTool("vortex").catch(fail) }, t("mod.s_vortex"))) : null,
      h(
        "ul",
        { class: "mod-list" },
        ...r.mods.map((m) =>
          h(
            "li",
            { class: "mod-row" },
            m.pic ? picture(() => foundPicture(m.slug ?? `${java() ? "modrinth" : banana() ? "gamebanana" : r.games[0].domain}/${m.id}`), m.name) : null,
            h("strong", null, m.name),
            m.adult ? h("span", { class: "chip warn" }, "+18") : null,
            h("div", null, m.summary),
            h("div", { class: "sub" }, tf(banana() ? "mod.s_row_short" : "mod.s_row", { author: m.author || "—", likes: m.likes.toLocaleString(), downloads: m.downloads.toLocaleString(), date: formatDate(m.updated) })),
            m.needs.length ? needsBox(m.needs, r.games[0].domain, true) : null,
            m.slug ? h("div", { class: "sub" }, tf("mod.s_pack_row", { n: m.count, gb: (m.bytes / 1e9).toFixed(1) })) : null,
            m.slug
              ? h("button", { class: "link", onclick: () => visit({ pack: { site: r.games[0].domain, slug: m.slug ?? "" } }) }, t("mod.s_open_pack"))
              : actions(m, r.games[0].domain),
          ),
        ),
      ),
      h("div", { class: "row" }, page > 0 ? h("button", { class: "btn secondary", onclick: () => find(page - 1) }, t("mod.s_prev")) : null, last ? null : h("button", { class: "btn secondary", onclick: () => find(page + 1) }, t("mod.s_next"))),
    );
  };
  const SITES = [["nexus", "Nexus Mods"], ["workshop", "Steam Workshop"], ["gamebanana", "GameBanana"], ["moddb", "ModDB"], ["curseforge", "CurseForge"], ["thunderstore", "Thunderstore"], ["github", "GitHub"]] as const;
  const sites = h("div", { class: "row" });
  const intro = h("p", { class: "sub" });
  const how = h("p", { class: "sub" });
  const adultRow = h("label", { class: "inline" }, adult, t("mod.s_adult"));
  /** El buscador de Minecraft es otro: Java se baja de Modrinth y Bedrock, de páginas que se abren. */
  const paintShop = () => {
    const c = craft();
    form.hidden = results.hidden = !!c && !java();
    shop.hidden = adultRow.hidden = !!c;
    craftWhat.hidden = !java();
    what.hidden = !!c || banana();
    if (c) clearRow.hidden = rememberRow.hidden = true;
    else clearRow.hidden = rememberRow.hidden = !adult.checked;
    intro.textContent = t(!c ? "mod.s_intro" : java() ? "mc.s_java" : "mc.s_bedrock");
    how.textContent = t(!c ? "mod.s_how" : java() ? "mc.h_java" : "mc.h_bedrock");
    const from = (id: "bedrock" | "mcpedl" | "curse_minecraft", name: string) => h("button", { class: java() ? "link" : "btn secondary", onclick: () => void wait(name, ["mc.w_step1", java() ? "mc.w_step2_java" : "mc.w_step2_bedrock", "mc.w_step3"], 0, id, "") }, name);
    replace(sites, ...(!c ? SITES.map(([id, name]) => h("button", { class: "link", onclick: () => visit(id) }, name)) : java() ? [from("curse_minecraft", "CurseForge")] : [from("bedrock", "CurseForge"), from("mcpedl", "MCPEDL")]));
  };
  const mySites = h("div");
  const paintSites = (all: OwnSite[]) => {
    const text = h("input", { type: "text", id: "mod-site-new", placeholder: t("mod.s_own_address"), "aria-label": t("mod.s_own_address") });
    text.maxLength = 300;
    const again = () => void modsites().then(paintSites, () => undefined);
    const form = h("form", { class: "row" }, text, h("button", { class: "btn secondary", type: "submit" }, t("mod.s_own_add")));
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      void modsitesAdd(text.value).then(() => (say(t("mod.s_own_added")), again()), fail);
    });
    replace(mySites, ...all.map((s) => h("div", { class: "row" }, h("button", { class: "link", onclick: () => visit({ own: { id: s.id } }) }, s.name), h("button", { class: "link", "aria-label": tf("mod.s_own_remove", { name: s.name }), onclick: () => void modsitesRemove(s.id).then(again, fail) }, t("mod.remove")))), h("details", null, h("summary", null, t("mod.s_own")), h("p", { class: "sub" }, t("mod.s_own_help")), form));
  };
  void modsites().then(paintSites, () => undefined);
  replace(
    search,
    h(
      "div",
      { class: "card" },
      h("h2", null, t("mod.s_title")),
      intro,
      form,
      adultRow,
      clearRow,
      rememberRow,
      how,
      results,
      h("h3", null, t("mod.s_also")),
      sites,
      mySites,
      h("p", { class: "sub" }, t("mod.s_also_help")),
    ),
  );

  // ---------- Carga ----------

  const render = () => {
    renderTabs();
    paintShop();
    if (found) paintFound();
    renderWarning();
    renderImage();
    renderMine();
    learn();
  };
  let loads = 0;
  const load = async () => {
    const mark = ++loads;
    const { game, exe } = who();
    if (!game || !exe) {
      state = packs = null;
      render();
      return say(t("mod.no_game"));
    }
    try {
      const [s, p] = await Promise.all([modsState({ game, exe }), packsList({ game, exe })]);
      if (mark !== loads) return;
      state = s;
      packs = p;
    } catch (e) {
      if (mark !== loads) return;
      state = packs = null;
      fail(e);
    }
    render();
  };
  replace(box, tabs, warning, waitBox, status, mine, search, image, veil);

  return {
    async refresh() {
      const key = `${hooks.id()}|${hooks.game()}`;
      if (key !== shown) {
        // Otro juego: nada de lo anterior vale.
        if (preview) void packsDrop();
        if (timer) stopWaiting();
        const fresh = shown.split("|")[0] !== String(hooks.id());
        dropped = [];
        if (fresh) {
          found = null;
          turn++;
          go.disabled = false;
          words.value = "";
          tab = "mine";
          replace(results);
        }
        shown = key;
        state = packs = preview = null;
        place.reset();
        pictures.clear();
        about.clear();
        aboutSite = "";
        accepted = false;
        for (const o of [drafts, proxies]) for (const k of Object.keys(o)) delete o[k];
        if (!busy) say(t("mod.loading"));
        render();
        await load();
        if (key !== shown) return;
        if (!busy && state) say("");
        if (fresh && state) {
          // Sin mods puestos, lo útil es el buscador; con ellos, se carga por detrás.
          if (tab === "mine" && craft()?.kind !== "unopened" && !preview && !hasMods(packs)) tab = "search";
          renderTabs();
          preload();
        }
        return;
      }
      if (!busy) await load();
    },
  };
}
