import { h, replace } from "../dom";
import { formatDate, tf } from "../format";
import { t } from "../i18n";
import { errorText, modsCancel, modsearch, modsearchImage, modsearchOpen, modsFolder, modsInstall, modsitesAdd, modsites, modsitesRemove, modsPage, modsProgress, modsRemove, modsSet, modsState, packsAdd, packsConfig, packsDo, packsDrop, packsImage, packsImagePick, packsList, packsPick, packsPreview, packsProfileDrop, packsProfileNew, packsTool, packsVanilla, packsWear, type ModCard, type ModField, type OwnSite, type ModPage, type GameMods, type PackPreview, type Packs } from "../ipc";
import { placeChooser } from "./modplace";
import { changed, fits, readNumber, recommended } from "../mods";

const ADULT = "mods-adult";
const PAGE = 20;
type Hooks = { game(): string | null; id(): string | null; name(): string | null };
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
          ? h("p", { class: "sub" }, t("mod.ac_none"))
          : null,
      s?.running ? h("div", { class: "alert-text" }, t("mod.running")) : null,
    );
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

  // ---------- Los que trae el usuario ----------

  const previewBox = (p: PackPreview) => {
    const close = () => {
      preview = null;
      void packsDrop();
      say("");
      render();
    };
    const again = (part: string) => void packsPreview(who(), part).then((n) => ((preview = { ...n, name: `${p.name} (${part.split("\\").pop()})` }), render()), fail);
    const title = h("h3", null, tf("mod.pv_title", { name: p.name }));
    const tool = p.tool ? toolTip(p.tool) : p.guided ? toolTip("mo2") : null;
    if (p.parts.length) {
      return h("div", { class: "nv-pending" }, title, h("p", null, t("mod.pv_parts")), h("div", { class: "row" }, ...p.parts.map((x) => h("button", { class: "btn secondary", onclick: () => again(x) }, x))), tool, h("button", { class: "link", onclick: close }, t("mod.pv_drop")));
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
          else void packsDrop();
        },
        () => t(preview ? "mod.pv_more" : "mod.pv_added"),
      );
    const paint = () => {
      const c = pick();
      add.disabled = !c || c.blocked || !allowed() || !name.value.trim();
      replace(
        detail,
        c ? h("p", null, tf("mod.pv_count", { n: c.count }), " ", c.replaced ? tf("mod.pv_replaces", { n: c.replaced }) : t("mod.pv_new")) : h("p", { class: "alert-text" }, t("mod.pv_empty")),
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
      h("div", { class: "nv-row" }, h("div", null, h("label", { for: "mod-pv-name" }, t("mod.pv_name")), name), null),
      h("div", { class: "nv-row" }, h("div", null, h("label", { for: "mod-pv-place" }, t("mod.pv_place")), where), h("div", { class: "sub" }, t("mod.pv_place_help"))),
      detail,
      p.programs ? h("p", { class: "sub" }, tf("mod.pv_programs", { n: p.programs })) : null,
      p.guided ? h("p", { class: "alert-text" }, t("mod.pv_guided")) : null,
      tool,
      h("div", { class: "row" }, add, h("button", { class: "btn secondary", onclick: close }, t("mod.pv_drop"))),
    );
  };

  const toolTip = (id: string) => h("p", { class: "sub" }, t("mod.tool_" + id), " ", h("button", { class: "link", onclick: () => void packsTool(id).catch(fail) }, t("mod.tool_open")));

  const renderMine = () => {
    const p = packs;
    if (!p) return replace(mine);
    const act = (id: string, a: Parameters<typeof packsDo>[2], text: string) => void run(() => packsDo(who(), id, a, accepted), text);
    const still = busy || !!state?.running;
    const rows = p.mods.map((m, i) => {
      const sw = h("input", { type: "checkbox", id: "pack-" + m.id, disabled: still || (!m.on && !allowed()) });
      sw.checked = m.on;
      sw.addEventListener("change", () => act(m.id, m.on ? "off" : "on", t(m.on ? "mod.turned_off" : "mod.turned_on")));
      return h(
        "li",
        { class: m.on ? "mod-row" : "mod-row off" },
        m.picture ? packPicture(m.id, m.name) : null,
        h("label", { class: "inline" }, sw, h("strong", null, m.name)),
        h("div", { class: "sub" }, tf("mod.row", { n: m.count, date: formatDate(m.added.replace(" ", "T")) }), m.replaced ? " · " + tf("mod.row_kept", { n: m.replaced }) : ""),
        m.beaten_by.length ? h("div", { class: "sub" }, tf("mod.row_beaten", { names: names(m.beaten_by) })) : null,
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
        h("p", { class: "sub" }, t("mod.mine_intro")),
        h(
          "div",
          { class: "row" },
          h("button", { class: "btn", disabled: still, onclick: pick }, t("mod.add")),
          h("button", { class: "btn secondary", onclick: () => void modsFolder(who()).catch(fail) }, t("mod.folder")),
          h("button", { class: "btn secondary", disabled: still || !p.changed, onclick: () => window.confirm(tf("mod.vanilla_ask", { name: hooks.name() ?? "" })) && void run(() => packsVanilla(who()), (left) => (left ? tf("mod.removed_left", { n: Number(left) }) : t("mod.vanilla_done"))) }, t("mod.vanilla")),
        ),
        preview ? previewBox(preview) : null,
        p.tool && !preview ? toolTip(p.tool) : null,
        profiles(p, still),
        rows.length ? h("ul", { class: "mod-list" }, ...rows) : h("p", { class: "sub" }, t("mod.mine_empty")),
        place.view(p.place),
      ),
    );
  };

  /** Grupos de mods que se usan juntos. */
  const profiles = (p: Packs, still: boolean) => {
    if (!p.mods.length && !p.profiles.length) return null;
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
    const form = h("form", { class: "row" }, name, h("button", { class: "btn secondary", type: "submit", disabled: still }, t("mod.p_save")));
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      if (name.value.trim()) void run(() => packsProfileNew(who(), name.value), tf("mod.p_saved", { name: name.value.trim() }));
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
  adult.checked = localStorage.getItem(ADULT) === "1";
  adult.addEventListener("change", () => {
    if (adult.checked && !window.confirm(t("mod.s_adult_ask"))) adult.checked = false;
    localStorage.setItem(ADULT, adult.checked ? "1" : "0");
    if (found) find(0);
  });
  const results = h("div");
  const what = h("select", { id: "mod-what", "aria-label": t("mod.s_what") }, h("option", { value: "mods" }, t("mod.s_mods")), h("option", { value: "packs" }, t("mod.s_packs")));
  what.addEventListener("change", () => found && find(0));
  const site = h("select", { id: "mod-site", "aria-label": t("mod.s_site") });
  site.addEventListener("change", () => find(0));
  const go = h("button", { class: "btn", type: "submit" }, t("mod.s_go"));
  const form = h("form", { class: "row" }, words, what, order, go);
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    find(0);
  });
  order.addEventListener("change", () => found && find(0));
  const find = (p: number) => {
    const id = hooks.id();
    if (!id) return;
    const mark = ++turn;
    page = p;
    go.disabled = true;
    replace(results, h("p", { class: "sub" }, t("mod.s_wait")));
    void modsearch(id, found ? site.value || null : null, words.value, order.value, p, adult.checked, what.value === "packs").then(
      (r) => {
        if (mark !== turn) return;
        found = r;
        go.disabled = false;
        paintFound();
      },
      (e) => {
        if (mark !== turn) return;
        go.disabled = false;
        replace(results, h("p", { class: "alert-text" }, errorText(e)));
      },
    );
  };
  const visit = (place: Parameters<typeof modsearchOpen>[1]) => void modsearchOpen(hooks.id() ?? "", place).then(() => say(t("mod.s_opened")), fail);
  const paintFound = () => {
    const r = found;
    if (!r) return replace(results);
    if (!r.games.length) return replace(results, h("p", null, t("mod.s_no_game")));
    replace(site, ...r.games.map((g) => h("option", { value: g.domain }, `${g.name} (${g.mods})`)));
    site.value = r.games[0].domain;
    const last = (page + 1) * PAGE >= r.total;
    replace(
      results,
      h("div", { class: "row" }, h("label", { for: "mod-site" }, t("mod.s_site")), site),
      r.mods.length ? h("p", { class: "sub" }, tf(what.value === "packs" ? "mod.s_total_packs" : "mod.s_total", { n: r.total })) : h("p", null, t("mod.s_none")),
      what.value === "packs" ? h("p", { class: "sub" }, t("mod.s_packs_help"), " ", h("button", { class: "link", onclick: () => void packsTool("vortex").catch(fail) }, t("mod.s_vortex"))) : null,
      h(
        "ul",
        { class: "mod-list" },
        ...r.mods.map((m) =>
          h(
            "li",
            { class: "mod-row" },
            m.pic ? picture(() => modsearchImage(m.slug ?? `${r.games[0].domain}/${m.id}`), m.name) : null,
            h("strong", null, m.name),
            m.adult ? h("span", { class: "chip warn" }, "+18") : null,
            h("div", null, m.summary),
            h("div", { class: "sub" }, tf("mod.s_row", { author: m.author || "—", likes: m.likes.toLocaleString(), downloads: m.downloads.toLocaleString(), date: formatDate(m.updated) })),
            m.slug ? h("div", { class: "sub" }, tf("mod.s_pack_row", { n: m.count, gb: (m.bytes / 1e9).toFixed(1) })) : null,
            m.slug
              ? h("button", { class: "link", onclick: () => visit({ pack: { site: r.games[0].domain, slug: m.slug ?? "" } }) }, t("mod.s_open_pack"))
              : h("button", { class: "link", onclick: () => visit({ mod: { site: r.games[0].domain, id: m.id } }) }, t("mod.s_open")),
          ),
        ),
      ),
      h("div", { class: "row" }, page > 0 ? h("button", { class: "btn secondary", onclick: () => find(page - 1) }, t("mod.s_prev")) : null, last ? null : h("button", { class: "btn secondary", onclick: () => find(page + 1) }, t("mod.s_next"))),
    );
  };
  const SITES = [["nexus", "Nexus Mods"], ["workshop", "Steam Workshop"], ["gamebanana", "GameBanana"], ["moddb", "ModDB"], ["curseforge", "CurseForge"], ["thunderstore", "Thunderstore"], ["github", "GitHub"]] as const;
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
      h("p", { class: "sub" }, t("mod.s_intro")),
      form,
      h("label", { class: "inline" }, adult, t("mod.s_adult")),
      results,
      h("h3", null, t("mod.s_also")),
      h("div", { class: "row" }, ...SITES.map(([id, name]) => h("button", { class: "link", onclick: () => visit(id) }, name))),
      mySites,
      h("p", { class: "sub" }, t("mod.s_also_help")),
    ),
  );

  // ---------- Carga ----------

  const render = () => {
    renderWarning();
    renderImage();
    renderMine();
  };
  let loads = 0;
  const load = async () => {
    const mark = ++loads;
    const { game, exe } = who();
    if (!game || !exe) {
      state = packs = null;
      search.hidden = true;
      render();
      return say(t("mod.no_game"));
    }
    search.hidden = false;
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
  replace(box, warning, status, image, mine, search);

  return {
    async refresh() {
      const key = `${hooks.id()}|${hooks.game()}`;
      if (key !== shown) {
        // Otro juego: nada de lo anterior vale.
        if (preview) void packsDrop();
        if (shown.split("|")[0] !== String(hooks.id())) {
          found = null;
          turn++;
          go.disabled = false;
          words.value = "";
          replace(results);
        }
        shown = key;
        state = packs = preview = null;
        place.reset();
        pictures.clear();
        accepted = false;
        for (const o of [drafts, proxies]) for (const k of Object.keys(o)) delete o[k];
        if (!busy) say(t("mod.loading"));
        render();
        await load();
        if (!busy && state) say("");
        return;
      }
      if (!busy) await load();
    },
  };
}
