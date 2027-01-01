import { h, replace } from "../dom";
import { tf } from "../format";
import { fileChanges, usable, valuesOf } from "../gamefile";
import { currentProfile, parseStore } from "../goals";
import { t } from "../i18n";
import { errorText, gamefilesList, gamefilesRestore, gamefilesSet, gamefilesState, nvidiaRestore, nvidiaSet, nvidiaState, type FileState, type NvState } from "../ipc";
import { changes, valueOf } from "../nvidia";
import { valueText } from "../nvidia-text";
import { fileFor, LOOKS, nvFor, type Look } from "../optimize";
import { prefs } from "../prefs";
import { toolName } from "../tools";
import { fileName, valueText as fileText } from "./gamefile";

const LOOK = "opt-look";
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

interface Row {
  name: string;
  help: string;
  now: string;
  next: string;
}

/** Un botón que pone lo recomendado en NVIDIA y en el archivo del juego, enseñando antes cada cambio. */
export function mountOptimize(box: HTMLElement, hooks: { game(): string | null; id(): string | null; changed(): void; advanced(): void }): { refresh(): Promise<void> } {
  let turn = 0;
  let nv: NvState | null = null;
  let file: FileState | null = null;
  let game: string | null = null;
  const look = (): Look => LOOKS.find((l) => l === localStorage.getItem(LOOK)) ?? "balanced";

  const render = (message = "", error = false) => {
    const exe = game;
    if (!exe) return replace(box, h("p", null, t("opt.pick")));
    const goal = currentProfile(parseStore(localStorage.getItem("goals")), exe);
    const aim = { goal: goal.fps, stream: prefs().stream, vr: goal.vr };
    const usableFile = file && !file.locked && !file.read_only && file.fields.length > 0 ? file : null;
    const want = nv ? nvFor(look(), aim) : {};
    const nvKeys = nv ? changes(nv.setup, want) : [];
    const now = usableFile ? valuesOf(usableFile) : {};
    const wantFile = usableFile ? usable(usableFile, fileFor(look(), usableFile, aim, nv !== null)) : {};
    const fileKeys = usableFile ? fileChanges(now, wantFile) : [];
    const rows: Row[] = [
      ...fileKeys.map((k) => ({ name: fileName(k), help: t("gf.help_" + k), now: fileText(k, now[k]), next: fileText(k, wantFile[k]) })),
      ...nvKeys.map((k) => ({ name: t("nv." + k), help: t("nv.help_" + k), now: nv ? valueText(k, valueOf(nv.setup, k)) : "", next: valueText(k, want[k]) })),
    ];
    // Con el juego abierto su archivo no se toca, y así no se queda a medias.
    const wait = usableFile?.running === true && fileKeys.length > 0;
    const status = h("div", { class: "msg", role: "status" }, message ? h("div", { class: error ? "alert-text" : "found" }, message) : null);
    const act = async (button: HTMLButtonElement, work: () => Promise<string | { failed: string }>) => {
      button.disabled = true;
      let [text, bad] = ["", false];
      try {
        const r = await work();
        [text, bad] = typeof r === "string" ? [r, false] : [r.failed, true];
      } catch (e) {
        [text, bad] = [errorText(e), true];
      }
      if (await load()) render(text, bad);
      hooks.changed();
    };

    const set = () => {
      const shared = nvKeys.length > 0 && nv?.shared ? "\n\n" + tf("nv.shared", { name: nv.profile ?? "" }) : "";
      if (!window.confirm(`${tf("opt.confirm", { game: toolName(exe) })}\n\n${rows.map((r) => `• ${r.name}: ${r.now} → ${r.next}`).join("\n")}${shared}\n\n${t("opt.confirm_end")}`)) return;
      const [f, n] = [usableFile, nv];
      void act(apply, async () => {
        if (f && fileKeys.length) await gamefilesSet(f.id, Object.fromEntries(fileKeys.map((k) => [k, wantFile[k]])));
        if (n && nvKeys.length) {
          try {
            await nvidiaSet(exe, { ...n.setup, ...want });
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
    const apply = h("button", { class: "btn big-btn", disabled: rows.length === 0 || wait, onclick: set }, t("opt.apply"));
    const undo = h("button", { class: "btn secondary", onclick: back }, t("opt.undo"));
    const canUndo = (nv?.changed.length ?? 0) > 0 || (file?.changed.length ?? 0) + (file?.lost.length ?? 0) > 0;

    if (!nv && !usableFile) return replace(box, h("p", null, t("opt.nothing")), file?.locked ? h("p", { class: "sub" }, t("gf.locked")) : null, status);
    replace(
      box,
      h("h2", null, t("opt.title")),
      h(
        "div",
        { class: "looks", role: "group", "aria-label": t("opt.title") },
        ...LOOKS.map((l) => h("button", { "aria-pressed": String(l === look()), onclick: () => (localStorage.setItem(LOOK, l), render()) }, t("opt.l_" + l))),
      ),
      h("p", { class: "sub" }, t("opt.d_" + look()), " ", tf(aim.vr ? "opt.for_vr" : aim.stream ? "opt.for_stream" : "opt.for_play", { n: goal.fps })),
      rows.length === 0
        ? h("p", { class: "found" }, t("opt.same"))
        : h(
            "table",
            { class: "plan" },
            h("thead", null, h("tr", null, h("th", null, t("opt.h_name")), h("th", null, t("opt.h_now")), h("th", null, t("opt.h_next")))),
            h("tbody", null, ...rows.map((r) => h("tr", null, h("th", null, r.name, h("div", { class: "sub" }, r.help)), h("td", null, r.now), h("td", { class: "next" }, r.next)))),
          ),
      wait ? h("p", { class: "alert-text" }, t("gf.running"), " ", h("button", { class: "link", onclick: () => void refresh() }, t("gf.again"))) : null,
      h("div", { class: "check-actions" }, apply, canUndo ? undo : null, h("button", { class: "link", onclick: () => hooks.advanced() }, t("opt.advanced"))),
      h("p", { class: "sub" }, t("opt.safe")),
      status,
      usableFile ? null : h("p", { class: "sub" }, t(file?.locked ? "gf.locked" : file?.read_only ? "gf.read_only" : "opt.only_nv")),
      nv ? null : h("p", { class: "sub" }, t("opt.only_file")),
    );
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
    [game, nv, file] = [exe, n, f];
    return true;
  };
  const refresh = async () => {
    if (hooks.game()?.toLowerCase() !== game) replace(box, h("p", { class: "sub" }, t("opt.loading")));
    if (await load()) render();
  };
  return { refresh };
}
