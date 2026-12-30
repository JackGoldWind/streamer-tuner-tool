import { h, replace } from "../dom";
import { formatDate, tf } from "../format";
import { t } from "../i18n";
import {
  applySetupStep,
  errorText,
  listChanges,
  modConfig,
  resetModConfig,
  setModConfig,
  setupRemove,
  setupReport,
  undoChange,
  type CfgEntry,
  type CfgFile,
  type Change,
  type SetupStep,
} from "../ipc";
import { cfgInputKind, changeFileName, choiceOptions, draftKey, draftValue, newestUndoable, pruneDrafts, setDraft, type Draft, stepButton, stepMatches, undoableChange } from "../vr-logic";

export interface SetupPanel {
  el: HTMLElement;
  /** Cambia de juego: descarta lo anterior y calcula los pasos (para el aviso de conexión). */
  load(exe: string | null): Promise<void>;
  /** Abre el panel; con un id de paso (o `close:*`), lo deja a la vista. */
  open(stepId?: string): void;
}

type Part = "steps" | "changes" | "config" | "remove";

let counter = 0;

/** Panel "Configurar" de la ficha de un juego: pasos, ajustes del mod, cambios hechos y cómo quitarlo.
 * `onChanged`: se abrió el panel o terminó una acción, y la ficha debe volver a leer el juego. */
export function mountSetup(onSteps: (steps: SetupStep[] | null) => void, onChanged: () => void): SetupPanel {
  const uid = `setup${++counter}`;
  // Un único aviso de estado, siempre presente, para que el lector de pantalla lo anuncie.
  const live = h("div", { class: "sr-status", role: "status" });
  const body = h("div");
  const el = h("div", { class: "setup" }, live, body);
  let status = "";
  let wantFocus = "";
  const drafts = new Map<string, Draft>();
  // Cada parte de datos tiene su generación: una petición vieja no pisa datos más nuevos.
  const gen: Record<Part, number> = { steps: 0, changes: 0, config: 0, remove: 0 };
  let pendingRefresh = false;

  /** Datos nuevos de un golpe (resultado de una acción): invalida peticiones anteriores en vuelo. */
  const setFiles = (next: CfgFile[]) => {
    gen.config++;
    files = next;
    pruneFiles();
  };
  const setSteps = (next: SetupStep[]) => {
    gen.steps++;
    steps = next;
    onSteps(steps);
  };
  /** Tras cualquier cambio de datos, los borradores sobre un valor que ya no es el del archivo se descartan. */
  function pruneFiles() {
    const current = new Map<string, string>();
    for (const f of files) for (const e of f.entries) current.set(draftKey(f.name, e.section, e.key), e.value);
    pruneDrafts(drafts, current);
  }
  let exe: string | null = null;
  let visible = false;
  let loading = false;
  let busy = false;
  let seq = 0;
  let steps: SetupStep[] | null = null;
  let changes: Change[] = [];
  let files: CfgFile[] = [];
  let remove: string[] = [];
  let focusStep: string | null = null;
  let note: { text: string; error: boolean } | null = null;
  const manualDone = new Set<string>();
  const openFiles = new Set<string>();
  const entryNote = new Map<string, { text: string; error: boolean }>();

  const entryKey = (f: string, e: { section: string; key: string }) => draftKey(f, e.section, e.key);

  /** Pide al backend las partes indicadas; una que falle no tumba a las demás. */
  const fetchParts = async (mine: number, parts: Part[]): Promise<void> => {
    if (!exe) return;
    const e = exe;
    const calls: Record<Part, () => Promise<unknown>> = {
      steps: () => setupReport(e),
      changes: () => listChanges(e),
      config: () => modConfig(e),
      remove: () => setupRemove(e),
    };
    const tokens = parts.map((p) => ++gen[p]);
    const results = await Promise.allSettled(parts.map((p) => calls[p]()));
    if (mine !== seq) return;
    results.forEach((r, i) => {
      const part = parts[i];
      if (tokens[i] !== gen[part]) return;
      if (r.status === "rejected") {
        note = { text: errorText(r.reason), error: true };
        return;
      }
      if (part === "steps") {
        steps = r.value as SetupStep[];
        onSteps(steps);
      } else if (part === "changes") changes = r.value as Change[];
      else if (part === "config") {
        files = r.value as CfgFile[];
        pruneFiles();
      }
      else remove = r.value as string[];
    });
  };

  /** Ejecuta una acción con los botones bloqueados; los resultados de otro juego se descartan. */
  const run = async (fn: (mine: number) => Promise<void>): Promise<void> => {
    if (busy || !exe) return;
    const mine = seq;
    busy = true;
    note = null;
    status = "";
    const a = document.activeElement;
    wantFocus = a instanceof HTMLElement && el.contains(a) ? a.id : "";
    render();
    try {
      await fn(mine);
    } catch (e) {
      if (mine === seq) note = { text: errorText(e), error: true };
    }
    if (mine !== seq) return;
    busy = false;
    onChanged();
    if (pendingRefresh) {
      pendingRefresh = false;
      await fetchParts(mine, visible ? ["steps", "changes", "config", "remove"] : ["steps", "changes"]);
      if (mine !== seq) return;
    }
    render();
  };

  const refreshAll = (mine: number) => fetchParts(mine, ["steps", "changes", "config", "remove"]);

  const apply = (step: SetupStep) => {
    if (typeof step.kind === "object") {
      const a = step.kind.Auto;
      if ("CloseProgram" in a && !window.confirm(tf("headset.close_confirm", { programa: a.CloseProgram.exe }))) return;
      if ("SetOpenXr" in a && !window.confirm(tf("headset.apply_confirm", { ruta: a.SetOpenXr.manifest }))) return;
    }
    void run(async (mine) => {
      const next = await applySetupStep(exe as string, step.id);
      if (mine !== seq) return;
      setSteps(next);
      status = t("setup.applied");
      await fetchParts(mine, ["changes", "config"]);
    });
  };

  const undo = (change: Change) =>
    void run(async (mine) => {
      await undoChange(change.id);
      if (mine !== seq) return;
      await refreshAll(mine);
      if (mine === seq && !note?.error) status = t("setup.undone");
    });

  // ---- Pasos ----

  const stepRow = (step: SetupStep, n: number): HTMLElement => {
    const state = step.done === null ? "manual" : step.done ? "ok" : "fail";
    const button = stepButton(step, changes);
    const undoable = undoableChange(step.id, changes);
    const actions: (HTMLElement | null)[] = [];
    if (button === "apply") {
      actions.push(h("button", { class: "btn", id: `${uid}-s${n}`, disabled: busy, onclick: () => apply(step) }, t("setup.apply")));
    } else if (button === "undo" && undoable) {
      actions.push(h("button", { class: "btn secondary", id: `${uid}-s${n}`, disabled: busy, onclick: () => undo(undoable) }, t("setup.undo")));
    }
    if (step.done !== null) {
      actions.push(h("span", { class: "chip " + (step.done ? "ok" : "warn") }, t(step.done ? "setup.state_done" : "setup.state_pending")));
    } else if (step.kind === "Manual") {
      const box = h("input", { type: "checkbox", id: `${uid}-d${n}`, checked: manualDone.has(step.id) });
      box.addEventListener("change", () => (box.checked ? manualDone.add(step.id) : manualDone.delete(step.id)));
      actions.push(h("label", { class: "inline", for: `${uid}-d${n}` }, box, t("setup.manual_done")));
    }
    return h(
      "li",
      { class: `check ${state}${focusStep === step.id ? " focus" : ""}`, id: `${uid}-step-${n}`, tabindex: "-1", "data-step": step.id },
      h("span", { class: `dot ${state}` }),
      h(
        "div",
        { class: "check-main" },
        h("div", { class: "check-title" }, t(step.text_key)),
        step.evidence ? h("div", { class: "sub" }, step.evidence) : null,
        step.suggested ? h("div", { class: "sub" }, tf("setup.suggested", { modo: t("mode." + step.suggested) })) : null,
        step.substeps.length > 0 ? h("ol", { class: "steps" }, ...step.substeps.map((k) => h("li", null, t(k)))) : null,
        h("div", { class: "check-actions" }, ...actions),
      ),
    );
  };

  // ---- Ajustes del mod ----

  /** Control para un ajuste, según su tipo; `value()` da el texto que se manda al guardar. */
  const control = (entry: CfgEntry, id: string, dkey: string): { input: HTMLElement; value: () => string } => {
    const kind = cfgInputKind(entry.kind);
    const shown = draftValue(drafts, dkey, entry.value);
    if (kind === "checkbox") {
      const box = h("input", { type: "checkbox", id, checked: shown.toLowerCase() === "true", disabled: busy });
      box.addEventListener("change", () => setDraft(drafts, dkey, box.checked ? "true" : "false", entry.value));
      return { input: box, value: () => (box.checked ? "true" : "false") };
    }
    if (kind === "select" && typeof entry.kind === "object" && "Choice" in entry.kind) {
      const { options, selected } = choiceOptions(entry.kind.Choice, shown);
      const sel = h("select", { id, disabled: busy }, ...options.map((o) => h("option", { value: o }, o)));
      sel.value = selected;
      sel.addEventListener("change", () => setDraft(drafts, dkey, sel.value, entry.value));
      return { input: sel, value: () => sel.value };
    }
    const num = kind === "number" && typeof entry.kind === "object" ? ("Int" in entry.kind ? entry.kind.Int : "Float" in entry.kind ? entry.kind.Float : null) : null;
    const isInt = typeof entry.kind === "object" && "Int" in entry.kind;
    const input = h("input", {
      type: kind === "number" ? "number" : "text",
      id,
      value: shown,
      disabled: busy,
      min: num && num.min !== null ? String(num.min) : undefined,
      max: num && num.max !== null ? String(num.max) : undefined,
      step: kind === "number" ? (isInt ? "1" : "any") : undefined,
    });
    input.addEventListener("input", () => setDraft(drafts, dkey, input.value, entry.value));
    return { input, value: () => input.value };
  };

  const entryRow = (file: CfgFile, entry: CfgEntry, n: number): HTMLElement => {
    const id = `${uid}-c${n}`;
    const key = entryKey(file.name, entry);
    const { input, value } = control(entry, id, key);
    const ajuste = `${entry.section} / ${entry.key}`;
    const msg = entryNote.get(key);
    const save = () =>
      void run(async (mine) => {
        entryNote.delete(key);
        try {
          const next = await setModConfig(exe as string, file.name, entry.section, entry.key, value());
          if (mine !== seq) return;
          drafts.delete(key);
          setFiles(next);
          status = t("setup.cfg_saved");
          entryNote.set(key, { text: status, error: false });
          await fetchParts(mine, ["steps", "changes"]);
        } catch (e) {
          if (mine === seq) entryNote.set(key, { text: errorText(e), error: true });
        }
      });
    const reset = () =>
      void run(async (mine) => {
        entryNote.delete(key);
        try {
          const next = await resetModConfig(exe as string, file.name, entry.section, entry.key);
          if (mine !== seq) return;
          drafts.delete(key);
          setFiles(next);
          status = t("setup.cfg_reset");
          entryNote.set(key, { text: status, error: false });
          await fetchParts(mine, ["steps", "changes"]);
        } catch (e) {
          if (mine === seq) entryNote.set(key, { text: errorText(e), error: true });
        }
      });
    return h(
      "div",
      { class: "cfg-entry" },
      h("label", { for: id, class: "cfg-name" }, `${entry.section} / ${entry.key}`),
      // Descripción del autor del mod: texto no fiable, solo se muestra como texto.
      h("div", { class: "sub cfg-desc" }, entry.description.trim() ? tf("setup.cfg_mod_text", { texto: entry.description.trim() }) : t("setup.cfg_no_description")),
      entry.default !== null ? h("div", { class: "sub" }, tf("setup.cfg_default_value", { valor: entry.default })) : null,
      h(
        "div",
        { class: "check-actions" },
        input,
        h("button", { class: "btn", id: `${id}-save`, "aria-label": tf("setup.cfg_save_for", { ajuste }), disabled: busy, onclick: save }, t("setup.cfg_save")),
        h("button", { class: "btn secondary", id: `${id}-reset`, "aria-label": tf("setup.cfg_default_for", { ajuste }), disabled: busy || entry.default === null, onclick: reset }, t("setup.cfg_default")),
      ),
      msg ? h("div", { class: msg.error ? "alert-text" : "sub", role: msg.error ? "alert" : undefined }, msg.text) : null,
    );
  };

  const filesBlock = (): HTMLElement => {
    let n = 0;
    return h(
      "div",
      null,
      h("h3", null, t("setup.cfg_title")),
      h("p", { class: "sub" }, t("setup.cfg_intro")),
      files.length === 0 ? h("p", { class: "sub" }, t("setup.cfg_empty")) : null,
      ...files.map((f) => {
        const d = h(
          "details",
          { class: "cfg-file", open: openFiles.has(f.name) },
          h("summary", null, f.name, " ", h("span", { class: "sub" }, `· ${tf("setup.cfg_file_count", { n: f.entries.length })}${f.modified ? ` · ${formatDate(f.modified)}` : ""}`)),
          ...f.entries.map((e) => entryRow(f, e, n++)),
        );
        d.addEventListener("toggle", () => (d.open ? openFiles.add(f.name) : openFiles.delete(f.name)));
        return d;
      }),
    );
  };

  // ---- Cambios y cómo quitarlo ----

  const changesBlock = (): HTMLElement => {
    const undoable = newestUndoable(changes);
    const sorted = [...changes].sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0));
    return h(
      "div",
      null,
      h("h3", null, t("setup.changes_title")),
      sorted.length === 0 ? h("p", { class: "sub" }, t("setup.changes_empty")) : null,
      h(
        "ul",
        { class: "history" },
        ...sorted.map((c) =>
          h(
            "li",
            null,
            h(
              "span",
              null,
              `${formatDate(c.at)} · `,
              tf("WriteCfg" in c.op ? "setup.change_write" : "setup.change_rename", { archivo: changeFileName(c.op) }),
            ),
            c.undone
              ? h("span", { class: "chip" }, t("setup.change_undone"))
              : undoable.has(c.id)
                ? h("button", { class: "btn secondary", id: `${uid}-undo-${c.id}`, disabled: busy, onclick: () => undo(c) }, t("setup.undo"))
                : null,
          ),
        ),
      ),
    );
  };

  const removeBlock = (): HTMLElement =>
    h(
      "div",
      null,
      h("h3", null, t("setup.remove_title")),
      remove.length === 0
        ? h("p", { class: "sub" }, t("setup.remove_none"))
        : h("ol", { class: "steps" }, ...remove.map((k) => h("li", null, t(k)))),
    );

  // ---- Panel ----

  function render() {
    const target = wantFocus || (document.activeElement instanceof HTMLElement && el.contains(document.activeElement) ? document.activeElement.id : "");
    const toggle = h(
      "button",
      { class: "btn secondary", id: `${uid}-toggle`, "aria-expanded": visible ? "true" : "false", disabled: !exe, onclick: () => (visible ? close() : open()) },
      t(visible ? "game.vr_configure_hide" : "game.vr_configure"),
    );
    live.textContent = status;
    if (!visible || !exe) {
      replace(body, toggle);
    } else {
      replace(
        body,
        toggle,
        h(
          "div",
          { class: "setup-body" },
          h("h3", { id: `${uid}-title`, tabindex: "-1" }, t("setup.title")),
          note ? h("div", { class: "alert-text", role: "alert" }, note.text) : null,
          loading && !steps ? h("p", { class: "sub" }, t("setup.loading")) : null,
          steps && steps.length === 0 ? h("p", { class: "sub" }, t("setup.empty")) : null,
          steps ? h("ol", { class: "checks setup-steps" }, ...steps.map(stepRow)) : null,
          filesBlock(),
          changesBlock(),
          removeBlock(),
        ),
      );
    }
    // Con una acción en curso los botones están bloqueados: el foco se devuelve al terminar.
    if (busy) return;
    if (target) {
      const node = document.getElementById(target);
      if (node && !(node as HTMLButtonElement).disabled) node.focus();
      else if (wantFocus) document.getElementById(`${uid}-title`)?.focus();
    }
    wantFocus = "";
  }

  function close() {
    visible = false;
    focusStep = null;
    render();
  }

  function open(stepId?: string) {
    if (!exe || busy) return;
    const mine = seq;
    visible = true;
    focusStep = stepId ? (steps?.find((s) => stepMatches(s.id, stepId))?.id ?? stepId) : null;
    loading = true;
    note = null;
    render();
    onChanged();
    void (async () => {
      await refreshAll(mine);
      if (mine !== seq) return;
      loading = false;
      if (stepId) focusStep = steps?.find((s) => stepMatches(s.id, stepId))?.id ?? null;
      render();
      const row = focusStep ? el.querySelector<HTMLElement>(".check.focus") : null;
      if (row) {
        row.scrollIntoView({ block: "center" });
        row.focus();
      } else if (stepId) {
        el.scrollIntoView({ block: "start" });
        document.getElementById(`${uid}-title`)?.focus();
      }
    })();
  }

  render();

  return {
    el,
    open,
    async load(next) {
      if (next !== null && next === exe) {
        // Mismo juego: no se toca nada de lo que el usuario ve o escribe; solo se actualizan los datos.
        if (busy) {
          pendingRefresh = true;
          return;
        }
        await fetchParts(seq, visible ? ["steps", "changes", "config", "remove"] : ["steps", "changes"]);
        if (visible && !busy) render();
        return;
      }
      seq += 1;
      const mine = seq;
      exe = next;
      visible = false;
      loading = false;
      busy = false;
      steps = null;
      changes = [];
      files = [];
      remove = [];
      focusStep = null;
      note = null;
      manualDone.clear();
      openFiles.clear();
      entryNote.clear();
      drafts.clear();
      pendingRefresh = false;
      status = "";
      wantFocus = "";
      onSteps(null);
      render();
      if (!exe) return;
      await fetchParts(mine, ["steps", "changes"]);
    },
  };
}
