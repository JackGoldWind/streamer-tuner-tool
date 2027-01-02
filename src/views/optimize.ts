import { h, replace } from "../dom";
import { tf } from "../format";
import { fileChanges, parseNumber, rawName, sorted, usable, valuesOf } from "../gamefile";
import { currentProfile, parseStore } from "../goals";
import { t } from "../i18n";
import { errorText, gamefilesList, gamefilesRestore, gamefilesSet, gamefilesState, nvidiaRestore, nvidiaSet, nvidiaState, type FileField, type FileSetup, type FileState, type NvSetup, type NvState } from "../ipc";
import { ALL, changes, NONE, parseValue, together, unusual, valueOf, type NvDef, type NvValue } from "../nvidia";
import { changeLines, optionText, valueText } from "../nvidia-text";
import { fileFor, LOOKS, nvFor, type Look } from "../optimize";
import { prefs } from "../prefs";
import { toolName } from "../tools";
import { screenOf, sizeNow, withSize } from "../screen";
import { fileName, sizeOptions, valueText as fileText } from "./gamefile";

const DONE = "opt-done";
/** Cuándo se optimizó cada juego, por programa. */
export function tuned(): Record<string, string> {
  try {
    return (JSON.parse(localStorage.getItem(DONE) ?? "{}") as Record<string, string> | null) ?? {};
  } catch {
    return {};
  }
}
function remember(exe: string, on: boolean) {
  const all = tuned();
  if (on) all[exe] = new Date().toISOString();
  else delete all[exe];
  try {
    localStorage.setItem(DONE, JSON.stringify(all));
  } catch {
    // Sin almacenamiento solo se pierde la marca de Inicio.
  }
}

/** Ajustes actuales del juego (su archivo y NVIDIA). Solo cambian si el usuario elige un preset o toca alguno. */
export function mountOptimize(box: HTMLElement, hooks: { game(): string | null; id(): string | null; changed(): void; advanced(): void }): { refresh(): Promise<void> } {
  let turn = 0;
  let nv: NvState | null = null;
  let file: FileState | null = null;
  let game: string | null = null;
  /** Lo elegido y aún sin poner. Vacío: el juego como está ahora. */
  let nvWant: NvSetup = {};
  let fileWant: FileSetup = {};
  let look: Look | "now" | "own" = "now";
  let showPending = false;
  const reset = () => {
    [nvWant, fileWant, look] = [{}, {}, "now"];
  };

  const render = (message = "", error = false) => {
    const exe = game;
    if (!exe) return replace(box, h("p", null, t("opt.pick")));
    const goal = currentProfile(parseStore(localStorage.getItem("goals")), exe);
    const aim = { goal: goal.fps, stream: prefs().stream, vr: goal.vr };
    const usableFile = file && !file.locked && !file.read_only && file.fields.length > 0 ? file : null;
    const now = usableFile ? valuesOf(usableFile) : {};
    const nvChanged = () => (nv ? changes(nv.setup, nvWant) : []);
    const fileChanged = () => (usableFile ? fileChanges(now, fileWant) : []);
    const invalid = new Map<string, string>();
    const choose = (l: Look | "now") => {
      reset();
      look = l;
      if (l !== "now") {
        if (nv) nvWant = nvFor(l, aim);
        if (usableFile) fileWant = usable(usableFile, fileFor(l, usableFile, aim, nv !== null));
      }
      render();
    };
    // Con el juego abierto su archivo no se toca, y así no se queda a medias.
    const waiting = () => usableFile?.running === true && fileChanged().length > 0;
    const status = h("div", { class: "msg", role: "status" }, message ? h("div", { class: error ? "alert-text" : "found" }, message) : null);
    const act = async (button: HTMLButtonElement, work: () => Promise<string | { failed: string }>) => {
      button.disabled = true;
      let [text, bad] = ["", false];
      try {
        const r = await work();
        [text, bad] = typeof r === "string" ? [r, false] : [r.failed, true];
        // Si falló, lo elegido se conserva para volver a intentarlo.
        if (!bad) reset();
      } catch (e) {
        [text, bad] = [errorText(e), true];
      }
      if (await load()) render(text, bad);
      hooks.changed();
    };

    const lines = () => [...fileChanged().map((k) => `${fileName(k)}: ${fileText(k, now[k])} → ${fileText(k, fileWant[k])}`), ...(nv ? changeLines(nv.setup, nvWant).map((l) => "NVIDIA · " + l) : [])];
    const set = () => {
      const [fileKeys, nvKeys] = [fileChanged(), nvChanged()];
      const shared = nvKeys.length > 0 && nv?.shared ? "\n\n" + tf("nv.shared", { name: nv.profile ?? "" }) : "";
      if (!window.confirm(`${tf("opt.confirm", { game: toolName(exe) })}\n\n${lines().map((l) => "• " + l).join("\n")}${shared}\n\n${t("opt.confirm_end")}`)) return;
      const [f, n, files, nvidia] = [usableFile, nv, { ...fileWant }, { ...nvWant }];
      void act(apply, async () => {
        if (f && fileKeys.length) await gamefilesSet(f.id, Object.fromEntries(fileKeys.map((k) => [k, files[k]])));
        if (n && nvKeys.length) {
          try {
            await nvidiaSet(exe, { ...n.setup, ...nvidia });
          } catch (e) {
            // Se dice qué parte quedó puesta: no fue todo mal.
            return { failed: fileKeys.length ? tf("opt.half", { why: errorText(e) }) : errorText(e) };
          }
        }
        remember(exe, true);
        return t("opt.done");
      });
    };
    const back = () => {
      if (!window.confirm(t("opt.undo_confirm"))) return;
      const [f, n] = [file, nv];
      void act(undo, async () => {
        let kept = 0;
        if (f && f.changed.length + f.lost.length > 0) kept += await gamefilesRestore(f.id, null);
        if (n && n.changed.length > 0) kept += await nvidiaRestore(exe, null);
        remember(exe, false);
        return kept > 0 ? tf("nv.undone_kept", { n: kept }) : t("nv.undone");
      });
    };
    const apply = h("button", { class: "btn big-btn", onclick: set }, t("opt.apply"));
    const undo = h("button", { class: "btn secondary", onclick: back }, t("opt.undo"));
    const canUndo = (nv?.changed.length ?? 0) > 0 || (file?.changed.length ?? 0) + (file?.lost.length ?? 0) > 0;

    if (!nv && !usableFile) return replace(box, h("p", null, t("opt.nothing")), file?.locked ? h("p", { class: "sub" }, t("gf.locked")) : null, status);

    const looks = h("div", { class: "looks", role: "group", "aria-label": t("opt.title") }, ...(["now", ...LOOKS] as const).map((l) => h("button", { "data-look": l, onclick: () => choose(l) }, t("opt.l_" + l))));
    const about = h("p", { class: "sub", role: "status" });
    const pending = h("div");
    const marks: (() => void)[] = [];
    /** Pone al día lo que depende de lo elegido, sin rehacer los controles. */
    const sync = () => {
      const l = lines();
      if (look === "own" && !l.length && !invalid.size) look = "now";
      for (const b of looks.querySelectorAll<HTMLElement>("button")) b.setAttribute("aria-pressed", String(b.dataset.look === look));
      const preset = look !== "now" && look !== "own";
      replace(about, t("opt.d_" + look), preset ? ` ${tf(aim.vr ? "opt.for_vr" : aim.stream ? "opt.for_stream" : "opt.for_play", { n: goal.fps })}` : null, preset && !l.length ? ` ${t("opt.same")}` : null);
      const bad = [...invalid.values()][0];
      replace(
        pending,
        l.length ? h("details", { class: "nv-pending", open: showPending || undefined, ontoggle: (e) => (showPending = (e.target as HTMLDetailsElement).open) }, h("summary", null, `${t("nv.pending")} (${l.length})`), h("ul", null, ...l.map((x) => h("li", null, x))), h("button", { class: "link", onclick: () => choose("now") }, t("nv.discard"))) : null,
        bad ? h("p", { class: "alert-text" }, bad) : null,
        waiting() ? h("p", { class: "alert-text" }, t("gf.running"), " ", h("button", { class: "link", onclick: () => void refresh() }, t("gf.again"))) : null,
      );
      apply.disabled = !l.length || invalid.size > 0 || waiting();
      for (const m of marks) m();
    };
    const row = (id: string, name: string, help: string, control: HTMLElement, before: () => string | null) => {
      const was = h("div", { class: "sub next" });
      marks.push(() => {
        const b = before();
        replace(was, b === null ? null : tf("gf.raw_now", { v: b }));
      });
      return h("div", { class: "nv-row" }, h("div", null, h("label", { for: id }, name), control, was), h("div", { class: "sub" }, help));
    };
    const number = (id: string, value: string, placeholder: string, typed: (text: string) => string | null) => {
      const el = h("input", { type: "text", inputmode: "numeric", id, placeholder, value });
      el.addEventListener("input", () => {
        const bad = typed(el.value);
        if (bad) invalid.set(id, bad);
        else invalid.delete(id);
        look = "own";
        sync();
      });
      return el;
    };
    const fileRow = (f: FileField) => {
      const id = "opt-gf-" + f.key;
      const value = fileWant[f.key] ?? now[f.key];
      const put = (v: string) => (fileWant = { ...fileWant, [f.key]: v });
      let control: HTMLElement;
      if (f.options.length) {
        const el = h("select", { id }, ...f.options.map((v) => h("option", { value: v }, fileText(f.key, v))));
        el.value = value;
        el.addEventListener("change", () => {
          put(el.value);
          look = "own";
          sync();
        });
        control = el;
      } else
        control = number(id, f.zero && value === "0" ? "" : value, f.zero ? t("nv.no_limit") : "", (text) => {
          const v = parseNumber(f, text);
          if (v === undefined) return tf("gf.bad_number", { name: fileName(f.key), min: f.min, max: f.max });
          put(v);
          return null;
        });
      return row(id, fileName(f.key), t("gf.help_" + f.key), control, () => (fileChanged().includes(f.key) ? fileText(f.key, now[f.key]) : null));
    };
    /** Ancho y alto van juntos, aunque el juego los guarde por separado. */
    const sizeRow = (f: FileState) => {
      const screen = screenOf(f.fields);
      if (!screen.size) return null;
      const text = (v: string | null) => v?.replace("x", " × ") ?? t("gf.size_auto");
      const [old, value] = [sizeNow(screen, now), sizeNow(screen, { ...now, ...fileWant })];
      const el = h("select", { id: "opt-size" }, ...sizeOptions(old));
      el.value = value ?? "";
      el.addEventListener("change", () => {
        fileWant = { ...fileWant, ...withSize(screen, f.fields, now, el.value) };
        look = "own";
        sync();
      });
      return row("opt-size", t("gf.size"), t("gf.size_help"), el, () => (sizeNow(screen, { ...now, ...fileWant }) !== old ? text(old) : null));
    };
    const nvRow = (s: NvState, d: NvDef) => {
      const id = "opt-nv-" + d.key;
      const old = valueOf(s.setup, d.key);
      const value = nvWant[d.key] ?? old;
      const put = (v: NvValue) => (nvWant = { ...nvWant, [d.key]: v });
      let control: HTMLElement;
      if (d.values.length) {
        const el = h("select", { id }, old === null ? h("option", { value: "" }, t("nv.other")) : null, ...d.values.map((v) => h("option", { value: v }, optionText(s, d.key, v))));
        el.value = String(value ?? "");
        el.addEventListener("change", () => {
          put(el.value || null);
          look = "own";
          const more = together(d.key, el.value || null);
          nvWant = { ...nvWant, ...more };
          if (!Object.keys(more).length) return sync();
          render();
          document.getElementById(id)?.focus();
        });
        control = el;
      } else
        control = number(id, value === null || value === d.normal ? "" : d.code ? valueText(d.key, value) : String(value), old === null ? t("nv.other") : d.extra ? optionText(s, d.key, NONE) : t("nv.no_limit"), (text) => {
          const v = parseValue(d, text);
          if (v === undefined) return d.code ? tf("nv.bad_code", { name: t("nv." + d.key) }) : tf("nv.bad_number", { name: t("nv." + d.key), min: d.range?.[0] ?? 0, max: d.range?.[1] ?? 0 });
          // Vacío sobre un valor que la app no conoce: no se toca.
          put(text.trim() === "" && old === null ? null : v);
          return null;
        });
      return row(id, t("nv." + d.key), t("nv.help_" + d.key), control, () => (nvChanged().includes(d.key) ? optionText(s, d.key, old) : null));
    };
    // Los básicos, los que ya no están como vienen de fábrica y los que toca lo elegido.
    const shown = nv ? new Set([...unusual(nv.setup), ...nvChanged()]) : new Set<string>();
    const fields = usableFile ? sorted(usableFile.fields.filter((f) => rawName(f.key) === null)) : [];
    const extra = usableFile ? usableFile.fields.length - fields.length : 0;
    const driver = nv;
    replace(
      box,
      h("h2", null, t("opt.title")),
      looks,
      about,
      fields.length || extra ? h("h3", null, t("opt.g_file")) : null,
      usableFile ? sizeRow(usableFile) : null,
      ...fields.map(fileRow),
      extra > 0 ? h("p", null, tf("opt.extra", { n: extra }), " ", h("button", { class: "link", onclick: () => hooks.advanced() }, t("opt.extra_go"))) : null,
      driver ? h("h3", null, t("opt.g_nv")) : null,
      ...(driver ? ALL.filter((d) => d.easy || shown.has(d.key)).map((d) => nvRow(driver, d)) : []),
      usableFile ? null : h("p", { class: "sub" }, t(file?.locked ? "gf.locked" : file?.read_only ? "gf.read_only" : "opt.only_nv")),
      nv ? null : h("p", { class: "sub" }, t("opt.only_file")),
      h("p", { class: "sub" }, t("opt.safe")),
      h("div", { class: "nv-bar" }, pending, status, h("div", { class: "check-actions" }, apply, canUndo ? undo : null, h("button", { class: "link", onclick: () => hooks.advanced() }, t("opt.advanced")))),
    );
    sync();
  };

  const load = async () => {
    const mine = ++turn;
    const exe = hooks.game()?.toLowerCase() ?? null;
    const [n, f] = exe
      ? await Promise.all([
          nvidiaState(exe).catch(() => null),
          gamefilesList(exe, hooks.id()).then((l) => (l.current ? gamefilesState(l.current) : null)).catch(() => null),
        ])
      : [null, null];
    if (mine !== turn) return false;
    if (exe !== game) reset();
    [game, nv, file] = [exe, n, f];
    return true;
  };
  const refresh = async () => {
    if (hooks.game()?.toLowerCase() !== game) replace(box, h("p", { class: "sub" }, t("opt.loading")));
    if (await load()) render();
  };
  return { refresh };
}
