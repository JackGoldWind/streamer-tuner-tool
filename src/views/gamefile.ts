import { nearest } from "../community";
import { h, replace } from "../dom";
import { tf } from "../format";
import { FILE_COST, fileChanges, rawName, FILE_PRESETS, filePreset, fromQuality, MAX_FILE_OWN, parseNumber, parseShelf, sorted, usable, valuesOf, type FileOwn } from "../gamefile";
import { currentProfile, parseStore } from "../goals";
import { t } from "../i18n";
import { community, errorText, gamefilesFolder, gamefilesForget, gamefilesGuide, gamefilesList, gamefilesPick, gamefilesRestore, gamefilesSet, gamefilesState, type Community, type FileField, type FileList, type FileSetup, type FileState } from "../ipc";
import { pickPlays } from "../profiles";
import { toolName } from "../tools";
import { setupLine } from "./profiles";

const OWN = "gf-presets";
const MAX_ROWS = 5;

const LEVELS: Record<string, string> = { "0": "low", "1": "medium", "2": "high", "3": "epic", "4": "cine" };
const NAMES = ["on", "off", "low", "medium", "high", "ultra", "psycho", "insane"];
export const fileName = (key: string) => rawName(key) ?? t("gf." + key);
export function valueText(key: string, v: string): string {
  if (rawName(key) !== null) return v === "on" || v === "off" ? t("gf.v_" + v) : v;
  if (key === "limit") return v === "0" ? t("nv.no_limit") : `${v} FPS`;
  if (key === "scale") return `${v} %`;
  if (key === "aniso") return v === "1" ? t("gf.v_off") : `${v}×`;
  const name = LEVELS[v] ?? v.toLowerCase();
  return LEVELS[v] || NAMES.includes(name) ? t("gf.v_" + name) : v;
}
const lines = (now: FileSetup, want: FileSetup) => fileChanges(now, want).map((k) => `${fileName(k)}: ${valueText(k, now[k])} → ${valueText(k, want[k])}`);

/** Ajustes del archivo de cada juego: presets, cada ajuste explicado, lo que usan otros y vuelta atrás. */
export function mountGameFile(box: HTMLElement, hooks: { game(): string | null; id(): string | null; name(): string | null }): { refresh(): Promise<void> } {
  let list: FileList | null = null;
  let picked: string | null = null;
  let lastExe: string | null = null;
  let shownKey = "";
  const heading = h("h2", null, t("gf.title"));
  let state: FileState | null = null;
  let draft: FileSetup | null = null;
  let others: Community | null = null;
  let turn = 0;
  let showRaw = false;
  const status = h("div", { class: "msg", role: "status" });
  const body = h("div");
  const chooser = h("div");
  replace(box, heading, h("p", { class: "sub" }, t("gf.intro")), chooser, status, body);
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const render = () => {
    const s = state;
    if (!s) return replace(body);
    const now = valuesOf(s);
    const values: FileSetup = { ...now, ...draft };
    const invalid = new Set<string>();
    const stopped = s.locked ? "gf.locked" : s.read_only ? "gf.read_only" : s.running ? "gf.running" : null;
    const pending = h("div");
    const apply = h("button", { class: "btn", onclick: () => void set() }, t("nv.apply"));
    const sync = () => {
      draft = values;
      const l = lines(now, values);
      apply.disabled = stopped !== null || invalid.size > 0 || l.length === 0;
      replace(pending, l.length ? h("div", { class: "nv-pending" }, h("strong", null, t("nv.pending")), h("ul", null, ...l.map((x) => h("li", null, x))), h("button", { class: "link", onclick: () => ((draft = null), say(""), render()) }, t("nv.discard"))) : null);
    };

    const control = (f: FileField) => {
      const id = "gf-" + f.key;
      if (f.options.length) {
        const el = h("select", { id }, ...f.options.map((v) => h("option", { value: v }, valueText(f.key, v))));
        el.value = values[f.key];
        el.disabled = s.locked;
        el.addEventListener("change", () => {
          values[f.key] = el.value;
          sync();
        });
        return el;
      }
      const el = h("input", { type: "text", id, placeholder: f.zero ? t("nv.no_limit") : "", value: f.zero && values[f.key] === "0" ? "" : values[f.key] });
      if (rawName(f.key) === null) el.inputMode = "numeric";
      el.disabled = s.locked;
      el.addEventListener("input", () => {
        const v = parseNumber(f, el.value);
        if (v === undefined) invalid.add(f.key);
        else {
          invalid.delete(f.key);
          values[f.key] = v;
        }
        say(v === undefined ? rawName(f.key) !== null ? tf("gf.bad_raw", { name: fileName(f.key), v: f.value }) : tf("gf.bad_number", { name: t("gf." + f.key), min: f.min, max: f.max }) : "", true);
        sync();
      });
      return el;
    };
    const row = (f: FileField) => {
      const undo = h("button", { class: "link", onclick: () => void back(undo, f.key) }, t("nv.undo_one"));
      return h(
        "div",
        { class: "nv-row" },
        h("div", null, h("label", { for: "gf-" + f.key }, fileName(f.key)), control(f), s.changed.includes(f.key) ? undo : s.lost.includes(f.key) ? h("div", { class: "sub" }, t("gf.lost")) : null),
        rawName(f.key) !== null ? h("div", { class: "sub" }, tf("gf.raw_now", { v: valueText(f.key, now[f.key]) })) : h("div", null, h("div", { class: "sub" }, t("gf.help_" + f.key)), h("span", { class: "chip" }, t("gf.cost_" + FILE_COST[f.key]))),
      );
    };

    const use = (setup: FileSetup, text: string) => {
      draft = { ...values, ...usable(s, setup) };
      say(`${text} ${t(fileChanges(now, draft).length ? "nv.preset_check" : "nv.preset_same")}`);
      render();
    };
    const goal = currentProfile(parseStore(localStorage.getItem("goals")), exe()).fps;
    const shelf = parseShelf(localStorage.getItem(OWN));
    const mine = shelf[s.id] ?? [];
    const save = (l: FileOwn[]) => {
      localStorage.setItem(OWN, JSON.stringify({ ...shelf, [s.id]: l }));
      render();
    };
    const name = h("input", { type: "text", id: "gf-name", placeholder: t("nv.own_name"), "aria-label": t("nv.own_name") });
    name.maxLength = 40;
    const keep = () => {
      const n = name.value.trim();
      if (!n) return say(t("nv.own_need_name"), true);
      const rest = mine.filter((p) => p.name.toLowerCase() !== n.toLowerCase());
      if (rest.length < mine.length && !window.confirm(tf("nv.own_replace", { name: n }))) return;
      if (rest.length >= MAX_FILE_OWN) return say(t("nv.own_full"), true);
      say(tf("nv.own_saved", { name: n }));
      save([...rest, { name: n, setup: { ...values } }]);
    };
    const ownButton = (p: FileOwn) =>
      h(
        "span",
        { class: "nv-own" },
        h("button", { class: "btn secondary", onclick: () => use(p.setup, tf("nv.own_used", { name: p.name })) }, p.name),
        h("button", { class: "link", title: t("nv.own_remove"), "aria-label": `${t("nv.own_remove")}: ${p.name}`, onclick: () => window.confirm(tf("nv.own_remove_ask", { name: p.name })) && save(mine.filter((x) => x !== p)) }, "✕"),
      );

    const set = async () => {
      const l = lines(now, values);
      if (!l.length || !window.confirm(`${tf("gf.confirm", { game: s.name })}\n\n${l.map((x) => "• " + x).join("\n")}\n\n${t("gf.confirm_end")}`)) return;
      await change(apply, async () => {
        await gamefilesSet(s.id, Object.fromEntries(fileChanges(now, values).map((k) => [k, values[k]])));
        return t("gf.done");
      });
    };
    const back = (button: HTMLButtonElement, key: string | null) =>
      change(button, async () => {
        const kept = await gamefilesRestore(s.id, key);
        return kept > 0 ? tf("nv.undone_kept", { n: kept }) : t(key ? "nv.undone_one" : "nv.undone");
      });
    const undoAll = h("button", { class: "btn secondary", disabled: stopped !== null, onclick: () => void back(undoAll, null) }, t("nv.undo"));

    const plain = s.engine === "plain";
    const raws = s.fields.filter((f) => rawName(f.key) !== null);
    if (s.fields.length === 0) return replace(body, h("p", null, t("gf.empty")));
    replace(
      body,
      stopped ? h("div", { class: "alert-text" }, t(stopped), " ", s.running && !s.locked ? h("button", { class: "link", onclick: () => void load() }, t("gf.again")) : null) : null,
      s.engine === "unreal" ? h("p", { class: "sub" }, t("gf.unreal")) : null,
      s.lost.length ? h("p", { class: "sub" }, tf("gf.lost_some", { n: s.lost.length })) : null,
      ...(s.locked
        ? []
        : [
            plain && !mine.length ? null : h("h3", null, t("nv.presets")),
            h("div", { class: "check-actions" }, ...(plain ? [] : FILE_PRESETS).map((p) => h("button", { class: "btn secondary", title: tf("gf.pd_" + p, { n: goal }), onclick: () => use(filePreset(p, s, goal), tf("gf.pd_" + p, { n: goal })) }, tf("gf.p_" + p, { n: goal }))), ...mine.map(ownButton)),
            plain ? h("p", { class: "sub" }, t("gf.plain")) : null,
            ...(plain ? [] : [h("h3", null, t("gf.others")), othersBox(s, use)]),
          ]),
      h("h3", null, t(s.locked || (plain && !mine.length) ? "nv.all" : "gf.all")),
      ...sorted(s.fields.filter((f) => rawName(f.key) === null)).map(row),
      raws.length ? h("details", { open: showRaw || undefined, ontoggle: (e) => (showRaw = (e.target as HTMLDetailsElement).open) }, h("summary", null, tf("gf.raw_title", { n: raws.length })), h("p", { class: "sub" }, t("gf.raw_help")), ...raws.map(row)) : null,
      ...(s.locked
        ? []
        : [
            h("div", { class: "nv-bar" }, pending, h("div", { class: "check-actions" }, apply, s.changed.length + s.lost.length > 0 ? undoAll : null)),
            h("details", null, h("summary", null, t("nv.own_title")), h("p", { class: "sub" }, t("gf.own_help")), h("div", { class: "check-actions" }, name, h("button", { class: "btn secondary", onclick: keep }, t("nv.own_save")))),
          ]),
    );
    sync();
  };

  /** Lo que usan en ese juego otros con la misma gráfica. */
  const othersBox = (s: FileState, use: (setup: FileSetup, text: string) => void) => {
    const program = exe();
    if (!program) return null;
    if (!others) {
      const b = h("button", { class: "btn secondary", onclick: () => void search(b) }, t("gf.others_search"));
      return h("div", null, h("p", { class: "sub" }, t("gf.others_intro")), b);
    }
    const m = nearest(others.play, program, others.gpu, false);
    const top = pickPlays(m.rows, 0, "any", "fps").slice(0, MAX_ROWS);
    if (!top.length) return h("p", { class: "sub" }, tf("cp.none", { gpu: others.gpu || t("metric.na") }));
    return h(
      "div",
      null,
      h("p", { class: "sub" }, tf("com." + m.kind, { gpu: others.gpu, other: top[0].gpu })),
      ...top.map((r) => {
        const screen = `${r.width}×${r.height}`;
        const text = tf("gf.others_used", { screen, upscale: t("gp.upscale_" + r.upscale), framegen: t(r.framegen ? "gf.v_on" : "gf.v_off") });
        return h("div", { class: "check-actions" }, h("strong", null, `${Math.round(r.game_fps)} FPS`), h("span", null, `${setupLine(r)} · ${screen} · ${tf("cp.pcs", { n: r.pcs })}`), h("button", { class: "btn secondary", onclick: () => use(fromQuality(s, r.quality), text) }, t("gf.others_use")));
      }),
    );
  };
  const search = async (b: HTMLButtonElement) => {
    b.disabled = true;
    try {
      others = await community();
      say("");
    } catch {
      say(t("com.failed"), true);
    }
    render();
  };
  const exe = () => lastExe?.toLowerCase() ?? null;

  const load = async () => {
    const mine = ++turn;
    const id = picked;
    state = null;
    if (!id) return render();
    try {
      const s = await gamefilesState(id);
      if (mine !== turn) return;
      state = s;
    } catch (e) {
      if (mine !== turn) return;
      say(errorText(e), true);
    }
    render();
  };

  /** Hace el cambio y enseña cómo quedó; si falla, conserva lo elegido. */
  const change = async (button: HTMLButtonElement, work: () => Promise<string>) => {
    button.disabled = true;
    let [message, error] = ["", false];
    try {
      message = await work();
      draft = null;
    } catch (e) {
      [message, error] = [errorText(e), true];
    }
    say(message, error);
    await load();
  };

  /** Una acción sobre el archivo del juego elegido; enseña el fallo si lo hay. */
  const doing = (work: (program: string, game: string | null) => Promise<unknown>) => async () => {
    if (!lastExe) return;
    say("");
    try {
      if ((await work(lastExe, hooks.id())) === false) return;
    } catch (e) {
      say(errorText(e), true);
    }
  };
  const pick = doing(async (program, game) => {
    if (!(await gamefilesPick(program, game))) return;
    draft = null;
    await refresh();
  });
  const forget = doing(async (program, game) => {
    await gamefilesForget(program, game);
    draft = null;
    await refresh();
  });

  /** El archivo se busca solo. Si no aparece, se dice por qué y se puede señalar en el explorador. */
  const paintChooser = () => {
    const l = list;
    replace(heading, lastExe ? `${t("gf.title")} · ${hooks.name() ?? toolName(lastExe)}` : t("gf.title"));
    if (!l || !lastExe) return replace(chooser, h("p", null, t("opt.pick")));
    const link = (text: string, work: () => Promise<void>, cls = "link") => h("button", { class: cls, onclick: () => void work() }, t(text));
    const folder = l.folder ? link("gf.folder", doing(gamefilesFolder)) : null;
    const id = hooks.id();
    const guide = l.guide && id ? link("gf.guide", doing(() => gamefilesGuide(id))) : null;
    if (l.current) return replace(chooser, h("div", { class: "check-actions" }, folder, guide, link("gf.pick_other", pick), l.by_hand ? link("gf.forget", forget) : null));
    replace(chooser, h("p", null, t(l.unopened ? "gf.unopened" : l.registry && !l.folder ? "gf.registry" : l.folder ? "gf.unreadable" : "gf.not_found")), h("div", { class: "check-actions" }, link("gf.pick_file", pick, "btn secondary"), folder, guide));
  };

  const refresh = async () => {
    const program = hooks.game();
    const mine = ++turn;
    const key = `${program}|${hooks.id()}`;
    if (key !== shownKey) {
      [picked, state, draft] = [null, null, null];
      say("");
      replace(body);
      replace(chooser, h("p", { class: "sub" }, t("gf.searching")));
    }
    try {
      const l = await gamefilesList(program, hooks.id());
      if (mine !== turn) return;
      list = l;
    } catch (e) {
      if (mine !== turn) return;
      replace(chooser);
      say(errorText(e), true);
      return;
    }
    const next = list.current;
    lastExe = program;
    shownKey = key;
    const still = next === picked;
    picked = next;
    paintChooser();
    if (!still) {
      draft = null;
      say("");
    } else if (draft && state && fileChanges(valuesOf(state), draft).length) return;
    await load();
  };
  return { refresh };
}
