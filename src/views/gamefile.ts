import { nearest } from "../community";
import { h, replace } from "../dom";
import { tf } from "../format";
import { FILE_COST, fileChanges, rawName, FILE_PRESETS, filePreset, fromQuality, MAX_FILE_OWN, parseNumber, parseShelf, sorted, usable, valuesOf, type FileOwn } from "../gamefile";
import { currentProfile, parseStore } from "../goals";
import { lang, t } from "../i18n";
import { community, errorText, gamefilesFolder, gamefilesForget, gamefilesGuide, gamefilesList, gamefilesPick, gamefilesRestore, gamefilesSet, gamefilesState, type Community, type FileField, type FileList, type FileSetup, type FileState } from "../ipc";
import { pickPlays } from "../profiles";
import { GROUPS, helpFor, readName, readValue, type Group, type Named } from "../setting-names";
import { screenOf, sizeNow, sizes, withSize } from "../screen";
import { toolName } from "../tools";
import { setupLine } from "./profiles";

const OWN = "gf-presets";
const MAX_ROWS = 5;
/** Con más opciones que estas se ofrece un buscador. */
const MANY = 12;
const MAX_FOUND = 40;

const LEVELS: Record<string, string> = { "0": "low", "1": "medium", "2": "high", "3": "epic", "4": "cine" };
const NAMES = ["on", "off", "low", "medium", "high", "ultra", "psycho", "insane"];
const WINDOW = ["full", "borderless", "window"];
/** Unity numera aparte el modo de pantalla: 2 es de Mac. */
const UNITY_WINDOW: Record<string, string> = { "0": "full", "1": "borderless", "3": "window" };
const UNITY_MODE = "raw:Screenmanager Fullscreen mode";
const named = (key: string, value = ""): Named | null => {
  const raw = rawName(key);
  return raw === null ? null : readName(raw, value, lang);
};
export const fileName = (key: string) => named(key)?.text ?? t("gf." + key);
export function valueText(key: string, v: string): string {
  if (/^raw:(Preferred)?FullscreenMode$/.test(key) && WINDOW[Number(v)]) return t("gf.w_" + WINDOW[Number(v)]);
  if (key === UNITY_MODE && UNITY_WINDOW[v]) return t("gf.w_" + UNITY_WINDOW[v]);
  if (rawName(key) !== null) return v === "on" || v === "off" ? t("gf.v_" + v) : readValue(v, lang);
  // Por debajo de 20 no son FPS, sino el número de una opción del menú.
  if (key === "limit") return v === "0" ? t("nv.no_limit") : Number(v) < 20 ? v : `${v} FPS`;
  if (key === "scale") return v === "0" ? t("gf.v_game") : `${v} %`;
  if (key === "aniso") return v === "1" ? t("gf.v_off") : `${v}×`;
  const name = LEVELS[v] ?? v.toLowerCase();
  return LEVELS[v] || NAMES.includes(name) ? t("gf.v_" + name) : v;
}
/** Resoluciones para elegir, con la de la pantalla delante. */
export function sizeOptions(now: string | null): HTMLElement[] {
  const text = (x: string) => x.replace("x", " × ");
  const list = sizes({ w: Math.round(window.screen.width * devicePixelRatio), h: Math.round(window.screen.height * devicePixelRatio) }, now);
  return [...(now ? [] : [h("option", { value: "" }, t("gf.size_auto"))]), ...list.map((x, i) => h("option", { value: x }, i ? text(x) : tf("gf.size_own", { v: text(x) })))];
}
/** El valor como se enseña en la lista: un 0 o un 1 que parece un interruptor lo dice. */
const shownValue = (f: FileField, v: string) => (f.suggest.join() === "0,1" && (v === "0" || v === "1") ? `${t(v === "1" ? "gf.v_on" : "gf.v_off")} (${v})` : valueText(f.key, v));
const lines = (fields: FileField[], now: FileSetup, want: FileSetup) =>
  fileChanges(now, want).map((k) => {
    const f = fields.find((x) => x.key === k)!;
    return `${fileName(k)}${rawName(k) !== null ? ` (${rawName(k)})` : ""}: ${shownValue(f, now[k])} → ${shownValue(f, want[k])}`;
  });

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
  let open: Set<Group> | null = null;
  let query = "";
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
    const screen = screenOf(s.fields);
    const size = h("select", { id: "gf-size", disabled: s.locked || undefined, onchange: () => {
      Object.assign(values, withSize(screen, s.fields, values, size.value));
      draft = values;
      render();
    } });
    /** Ancho y alto se pueden escribir también más abajo. */
    const paintSize = () => {
      const v = sizeNow(screen, values);
      replace(size, ...sizeOptions(v));
      size.value = v ?? "";
    };
    const apply = h("button", { class: "btn", onclick: () => void set() }, t("nv.apply"));
    const sync = () => {
      draft = values;
      if (screen.size) paintSize();
      const l = lines(s.fields, now, values);
      apply.disabled = stopped !== null || invalid.size > 0 || l.length === 0;
      replace(pending, l.length ? h("div", { class: "nv-pending" }, h("strong", null, t("nv.pending")), h("ul", null, ...l.map((x) => h("li", null, x))), h("button", { class: "link", onclick: () => ((draft = null), say(""), render()) }, t("nv.discard"))) : null);
    };

    const control = (f: FileField, typed = false): HTMLElement => {
      const id = "gf-" + f.key;
      if (f.suggest.length && !typed) {
        const all = [...new Set([...f.suggest, f.value, values[f.key]])];
        const el = h("select", { id }, ...all.map((v) => h("option", { value: v }, shownValue(f, v))), h("option", { value: "…" }, t("gf.other_value")));
        el.value = values[f.key];
        el.disabled = s.locked;
        el.addEventListener("change", () => {
          if (el.value === "…") {
            const input = control(f, true);
            el.replaceWith(input);
            return input.focus();
          }
          values[f.key] = el.value;
          sync();
        });
        return el;
      }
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
      const el = h("input", { type: "text", id, placeholder: f.zero ? t(f.key === "scale" ? "gf.v_game" : "nv.no_limit") : "", value: f.zero && values[f.key] === "0" ? "" : values[f.key] });
      if (rawName(f.key) === null) el.inputMode = "numeric";
      el.disabled = s.locked;
      el.addEventListener("input", () => {
        const v = parseNumber(f, el.value);
        if (v === undefined) invalid.add(f.key);
        else {
          invalid.delete(f.key);
          values[f.key] = v;
        }
        say(v === undefined ? rawName(f.key) !== null && f.min === f.max ? tf("gf.bad_raw", { name: fileName(f.key), v: f.value }) : tf("gf.bad_number", { name: fileName(f.key), min: f.min, max: f.max }) : "", true);
        sync();
      });
      return el;
    };
    const rawInfo = (f: FileField) => {
      const n = named(f.key, f.value)!;
      const help = helpFor(n);
      const range = f.min < f.max ? " · " + tf("gf.raw_range", { min: f.min, max: f.max }) : "";
      return h("div", null, help ? h("div", { class: "sub" }, t("gf.help_" + help)) : null, h("div", { class: "sub" }, tf("gf.raw_now", { v: shownValue(f, now[f.key]) }) + range + " · ", h("code", null, n.raw)));
    };
    const row = (f: FileField) => {
      const undo = h("button", { class: "link", onclick: () => void back(undo, f.key) }, t("nv.undo_one"));
      return h(
        "div",
        { class: "nv-row" },
        h("div", null, h("label", { for: "gf-" + f.key }, fileName(f.key)), control(f), s.changed.includes(f.key) ? undo : s.lost.includes(f.key) ? h("div", { class: "sub" }, t("gf.lost")) : null),
        rawName(f.key) !== null ? rawInfo(f) : h("div", null, h("div", { class: "sub" }, t("gf.help_" + f.key)), h("span", { class: "chip" }, t("gf.cost_" + FILE_COST[f.key]))),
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
      const l = lines(s.fields, now, values);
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
    const top = new Set([...screen.modes, ...screen.scales]);
    const screenBox = () => {
      if (!screen.size && !top.size) return [];
      const pick = (keys: string[]) => keys.map((k) => row(s.fields.find((f) => f.key === k)!));
      const scaler = screen.scales.some((k) => /dlss|fsr|xess|upscal|superres/i.test(k));
      return [
        h("h3", null, t("gf.screen")),
        h("p", { class: "sub" }, t("gf.screen_help")),
        screen.size ? h("div", { class: "nv-row" }, h("div", null, h("label", { for: "gf-size" }, t("gf.size")), size), h("div", { class: "sub" }, t("gf.size_help"))) : null,
        ...pick(screen.modes),
        ...pick(screen.scales),
        scaler || s.locked ? null : h("p", { class: "sub" }, t("gf.no_scaler")),
      ];
    };
    /** Las demás opciones, por temas. Cada tema se pinta al abrirlo: algún juego trae cientos. */
    const extras = () => {
      const all = raws.map((f) => ({ f, n: named(f.key, f.value)! })).sort((a, b) => a.n.text.localeCompare(b.n.text, lang, { numeric: true }));
      const used = GROUPS.filter((g) => all.some((x) => x.n.group === g));
      open ??= new Set(common.length + top.size < 5 ? used.slice(0, 1) : []);
      const shown = open;
      const group = (g: Group) => {
        const mine = all.filter((x) => x.n.group === g);
        const inside = h("div");
        const paint = () => inside.childElementCount || replace(inside, h("p", { class: "sub" }, t("gf.gh_" + g)), ...mine.map((x) => row(x.f)));
        if (shown.has(g)) paint();
        return h("details", { class: "gf-group", open: shown.has(g) || undefined, ontoggle: (e) => {
          if (!(e.target as HTMLDetailsElement).open) return void shown.delete(g);
          shown.add(g);
          paint();
        } }, h("summary", null, `${t("gf.g_" + g)} (${mine.length})`), inside);
      };
      const results = h("div");
      const list = () => {
        const clean = (x: string) => x.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
        const parts = clean(query).split(/\s+/).filter(Boolean);
        if (!parts.length) return replace(results, ...used.map(group));
        const found = all.filter((x) => parts.every((p) => clean(`${x.n.text} ${x.n.raw} ${x.n.words}`).includes(p)));
        replace(results, h("p", { class: "sub" }, found.length ? tf("gf.found", { n: found.length }) : t("gf.found_none")), ...found.slice(0, MAX_FOUND).map((x) => row(x.f)));
      };
      const find = h("input", { type: "search", id: "gf-find", class: "gf-find", placeholder: t("gf.find"), "aria-label": t("gf.find"), value: query });
      find.addEventListener("input", () => ((query = find.value), list()));
      list();
      return [h("h3", null, tf("gf.raw_title", { n: raws.length })), h("p", { class: "sub" }, t("gf.raw_help")), raws.length > MANY ? find : null, results];
    };
    const raws = s.fields.filter((f) => rawName(f.key) !== null && !top.has(f.key));
    const common = s.fields.filter((f) => rawName(f.key) === null && !top.has(f.key));
    if (s.fields.length === 0) return replace(body, h("p", null, t("gf.empty")));
    replace(
      body,
      stopped ? h("div", { class: "alert-text" }, t(stopped), " ", s.running && !s.locked ? h("button", { class: "link", onclick: () => void load() }, t("gf.again")) : null) : null,
      registry() ? h("p", { class: "sub" }, t("gf.in_registry")) : null,
      s.engine === "unreal" ? h("p", { class: "sub" }, t("gf.unreal")) : null,
      s.lost.length ? h("p", { class: "sub" }, tf("gf.lost_some", { n: s.lost.length })) : null,
      ...(s.locked
        ? []
        : [
            plain && !mine.length ? null : h("h3", null, t("nv.presets")),
            h("div", { class: "check-actions" }, ...(plain ? [] : FILE_PRESETS).map((p) => h("button", { class: "btn secondary", title: tf("gf.pd_" + p, { n: goal }), onclick: () => use(filePreset(p, s, goal), tf("gf.pd_" + p, { n: goal })) }, tf("gf.p_" + p, { n: goal }))), ...mine.map(ownButton)),
            plain && !registry() ? h("p", { class: "sub" }, t("gf.plain")) : null,
            ...(plain ? [] : [h("h3", null, t("gf.others")), othersBox(s, use)]),
          ]),
      ...screenBox(),
      common.length ? h("h3", null, t(s.locked || (plain && !mine.length) ? "nv.all" : "gf.all")) : null,
      ...sorted(common).map(row),
      ...(raws.length ? extras() : []),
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
        return h("div", { class: "check-actions" }, h("strong", null, `${Math.round(r.game_fps)} FPS`), h("span", null, `${setupLine(r)} · ${screen} · ${r.pcs === 1 ? t("cp.pc") : tf("cp.pcs", { n: r.pcs })}`), h("button", { class: "btn secondary", onclick: () => use(fromQuality(s, r.quality), text) }, t("gf.others_use")));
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
  /** ¿El elegido está en el Registro? */
  const registry = () => list?.files.some((f) => f.id === picked && f.file === null) ?? false;
  /** Cambia de archivo dentro del mismo juego. */
  const filesBox = (files: FileList["files"]) => {
    if (files.length < 2) return null;
    const name = (f: FileList["files"][number]) => f.file ?? t("gf.file_registry");
    const el = h("select", { id: "gf-file" }, ...files.map((f, i) => h("option", { value: f.id }, tf(i ? "gf.file_other" : "gf.file_main", { file: name(f), n: f.n }))));
    el.value = picked ?? files[0].id;
    el.addEventListener("change", () => {
      if (state && draft && fileChanges(valuesOf(state), draft).length && !window.confirm(t("gf.switch_ask"))) {
        el.value = picked ?? files[0].id;
        return;
      }
      [picked, draft, open, query] = [el.value, null, null, ""];
      say("");
      void load();
    });
    return h("div", { class: "row" }, h("label", { for: "gf-file" }, t("gf.files")), el);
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
    if (l.current) return replace(chooser, filesBox(l.files), h("div", { class: "check-actions" }, folder, guide, link("gf.pick_other", pick), l.by_hand ? link("gf.forget", forget) : null));
    replace(chooser, h("p", null, t(l.unopened ? "gf.unopened" : l.registry && !l.folder ? "gf.registry" : l.folder ? "gf.unreadable" : "gf.not_found")), h("div", { class: "check-actions" }, link("gf.pick_file", pick, "btn secondary"), folder, guide));
  };

  const refresh = async () => {
    const program = hooks.game();
    const mine = ++turn;
    const key = `${program}|${hooks.id()}`;
    if (key !== shownKey) {
      [picked, state, draft, open, query] = [null, null, null, null, ""];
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
    // Se respeta el archivo que tenía abierto.
    const next = list.files.some((f) => f.id === picked) ? picked : list.current;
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
