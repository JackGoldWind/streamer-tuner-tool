import { formatDate, tf } from "./format";
import { locale, t } from "./i18n";
import type { CfgKind, Change, CrashFacts, DetectedConnection, ChangeOp, ModRef, ModState, SetupStep, SupportKind, Symptom, UniversalPick, VrSupport } from "./ipc";

/** Clave de es.json con el tipo de soporte VR de un juego. */
export function supportLabelKey(k: SupportKind): string {
  return "vr.kind." + k;
}

export type BestPick =
  | { kind: "native" }
  | { kind: "mod"; mod: ModRef }
  | { kind: "universal"; pick: UniversalPick };

/** Mejor opción: VR nativo, luego el primer mod específico, luego el universal; nada si no hay. */
export function bestPick(s: VrSupport): BestPick | null {
  if (s.native) return { kind: "native" };
  if (s.specific.length > 0) return { kind: "mod", mod: s.specific[0] };
  if (s.universal) return { kind: "universal", pick: s.universal };
  return null;
}

/** De cuándo es el registro del juego; sin fecha, "dato no disponible". */
export function logAgeText(modified: string | null): string {
  if (!modified) return t("metric.na");
  return tf("vr.log_age", { fecha: formatDate(modified) });
}

export const SYMPTOMS: Symptom[] = ["UpsideDown", "NoControls", "BlackInHeadset", "Stutter", "NoVr", "Crash"];

/** Texto del aviso "lo cargado es peor": nombra lo cargado (si se sabe) y el mod hecho para el juego, con sus mandos solo según su dato. */
export function worseModText(loaded: string | null, mod: ModRef): string {
  const mandos = t("vr.motion_controls." + String(mod.motion_controls));
  return loaded
    ? tf("game.vr_worse", { cargado: loaded, mod: mod.title, mandos })
    : tf("game.vr_worse_no_name", { mod: mod.title, mandos });
}

/** Nombre del mod universal cargado: el primer mod del registro (o, si no, la carpeta de plugins) cuyo nombre contiene un nombre de detección. */
export function loadedUniversalName(logMods: { name: string }[], plugins: string[], detectNames: string[]): string | null {
  const detect = detectNames.filter((d) => d !== "").map((d) => d.toLowerCase());
  const matches = (n: string) => detect.some((d) => n.toLowerCase().includes(d));
  return logMods.find((m) => matches(m.name))?.name ?? plugins.find(matches) ?? null;
}

/** El cambio más reciente sin deshacer de un paso (solo ese se puede deshacer desde el paso). */
export function undoableChange(stepId: string, changes: Change[]): Change | null {
  let best: Change | null = null;
  for (const c of changes) {
    if (c.step_id !== stepId || c.undone) continue;
    if (!best || c.at >= best.at) best = c;
  }
  return best;
}

/** Ids de los cambios que se pueden deshacer: de cada archivo, solo el más reciente sin deshacer
 * (uno anterior fallaría: el archivo ya no está como lo dejó). La lista viene con el más reciente primero. */
export function newestUndoable(changes: Change[]): Set<string> {
  const newest = new Map<string, string>();
  for (const c of [...changes].sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0))) {
    if (c.undone) continue;
    const file = ("WriteCfg" in c.op ? c.op.WriteCfg.path : c.op.Rename.from).toLowerCase();
    if (!newest.has(file)) newest.set(file, c.id);
  }
  return new Set(newest.values());
}

/** Si el cierre es del último arranque, anterior, o no se sabe (sin fecha de ese arranque). */
export function crashAgeText(c: Pick<CrashFacts, "happened_at" | "newer_than_log" | "log_date_known">): string {
  if (c.newer_than_log) return t("crash.recent");
  return c.log_date_known ? tf("crash.old", { fecha: formatDate(c.happened_at) }) : t("crash.unknown_start");
}

/** Qué mods carga el juego ahora. Con cargador mandan sus carpetas; el registro es solo lo del último arranque. */
export function loadedLines(state: ModState): string[] {
  const { loader, plugins, log } = state;
  const folders = plugins.length > 0 ? tf("game.vr_loaded_plugins", { lista: plugins.join(", ") }) : null;
  const history =
    log && log.mods.length > 0
      ? `${tf("game.vr_loaded_log", { lista: log.mods.map((m) => (m.version ? `${m.name} ${m.version}` : m.name)).join(", ") })} — ${logAgeText(log.modified)}`
      : null;
  const none = t("game.vr_loaded_none");
  let lines: (string | null)[];
  if (!loader) lines = history ? [history] : [folders ?? none];
  else if (!loader.enabled || loader.health !== "Ok") lines = [t("game.vr_loaded_inactive"), history];
  else lines = [folders ?? none, history];
  return lines.filter((l): l is string => l !== null);
}

/** Datos que se vuelven a pedir sin vaciar lo que ya se ve. */
export interface Fresh<T> {
  readonly data: T | null;
  /** La última petición falló: `data` es de una anterior. */
  readonly stale: boolean;
  readonly error: unknown;
  /** Pide los datos; solo cuenta la petición más reciente. No lanza. */
  fetch(get: () => Promise<T>): Promise<"ok" | "failed" | "superseded">;
  reset(): void;
}

export function createFresh<T>(): Fresh<T> {
  let data: T | null = null;
  let stale = false;
  let error: unknown = null;
  let gen = 0;
  return {
    get data() {
      return data;
    },
    get stale() {
      return stale;
    },
    get error() {
      return error;
    },
    async fetch(get) {
      const mine = ++gen;
      try {
        const next = await get();
        if (mine !== gen) return "superseded";
        data = next;
        stale = false;
        error = null;
        return "ok";
      } catch (e) {
        if (mine !== gen) return "superseded";
        stale = data !== null;
        error = e;
        return "failed";
      }
    },
    reset() {
      gen++;
      data = null;
      stale = false;
      error = null;
    },
  };
}

/** Botón de un paso: Aplicar (automático pendiente), Deshacer (aplicado por la app) o nada. */
export function stepButton(step: SetupStep, changes: Change[]): "apply" | "undo" | "none" {
  if (step.kind === "Manual") return "none";
  if (step.done !== true) return "apply";
  return undoableChange(step.id, changes) ? "undo" : "none";
}

/** Tipo de control del editor de ajustes. */
export function cfgInputKind(kind: CfgKind): "checkbox" | "select" | "number" | "text" {
  if (kind === "Bool") return "checkbox";
  if (kind === "Text") return "text";
  if ("Choice" in kind) return "select";
  return "number";
}

/** Clave del aviso si la conexión actual no encaja con el mod; el backend decide (paso `connection`). */
export function connectionWarning(steps: SetupStep[]): string | null {
  return steps.some((s) => s.id === "connection" && s.done === false) ? "game.vr_conn_warning" : null;
}

const ISSUE_STEPS: Record<string, string[]> = {
  mod_unsupported_connection: ["connection"],
  mod_installed_from_temp: ["loader_reinstall"],
  mod_target_missing: ["loader_reinstall"],
  universal_instead_of_specific: ["disable_raipal", "remove_other_loader"],
  several_streamers: ["close:*"],
};

/** Paso de Configurar que arregla una causa de "Algo falla"; `close:*` es cualquier paso `close:<exe>`.
 * Con varios posibles, el primero que esté en la lista de pasos. */
export function issueToStep(issueId: string, steps: SetupStep[] | null = null): string | null {
  const wanted = ISSUE_STEPS[issueId];
  if (!wanted) return null;
  return wanted.find((w) => steps?.some((s) => stepMatches(s.id, w))) ?? wanted[0];
}

/** ¿El id de paso coincide con el pedido (con `close:*` como comodín)? */
export function stepMatches(stepId: string, wanted: string): boolean {
  return wanted.endsWith(":*") ? stepId.startsWith(wanted.slice(0, -1)) : stepId === wanted;
}

/** Solo el nombre del archivo de un cambio; las rutas no se muestran. */
export function changeFileName(op: ChangeOp): string {
  const path = "WriteCfg" in op ? op.WriteCfg.path : op.Rename.from;
  return path.split(/[\\/]/).filter((p) => p !== "").pop() ?? path;
}

const STEAMVR_TIME = /^[A-Z][a-z]{2} [A-Z][a-z]{2} \d{2} \d{4} \d{2}:\d{2}:\d{2}/;

/** Hora de un registro: ISO o la del registro de SteamVR a formato local; si no se entiende, el texto tal cual. */
export function logTimeText(raw: string | null): string {
  if (!raw) return t("metric.na");
  if (/^\d{4}-\d{2}-\d{2}T/.test(raw)) return formatDate(raw);
  const m = STEAMVR_TIME.exec(raw);
  if (m) {
    const d = new Date(m[0]);
    if (!Number.isNaN(d.getTime())) return d.toLocaleString(locale);
  }
  return raw;
}

/** "Steam Link (hora …)": la conexión que SteamVR tiene ahora, con la hora de su registro. */
export function connectionText(c: DetectedConnection): string {
  return tf(c.logged_at ? "game.vr_conn_live" : "game.vr_conn_live_file", {
    conexion: t("conn.live." + c.kind),
    hora: logTimeText(c.logged_at ?? c.file_modified),
  });
}

/** Clave de un ajuste para guardar lo que el usuario escribió y aún no guardó. */
export function draftKey(file: string, section: string, key: string): string {
  return `${file}\u0000${section}\u0000${key}`;
}

/** Lo escrito sin guardar y el valor del archivo sobre el que se escribió. */
export interface Draft {
  value: string;
  base: string;
}

/** Valor a mostrar: lo escrito sin guardar si hay borrador de ese mismo valor de archivo, si no el del archivo. */
export function draftValue(drafts: Map<string, Draft>, key: string, current: string): string {
  const d = drafts.get(key);
  return d && d.base === current ? d.value : current;
}

/** Guarda un borrador; si se vuelve a escribir el valor original, no queda borrador. */
export function setDraft(drafts: Map<string, Draft>, key: string, value: string, base: string): void {
  if (value === base) drafts.delete(key);
  else drafts.set(key, { value, base });
}

/** Quita los borradores cuyo valor de archivo cambió por debajo (deshacer, preajuste...) o ya no existe. */
export function pruneDrafts(drafts: Map<string, Draft>, current: Map<string, string>): void {
  for (const [k, d] of [...drafts]) {
    if (current.get(k) !== d.base) drafts.delete(k);
  }
}

/** Opciones de un desplegable: si el valor actual no está entre ellas, se añade al final (sin cambiarlo en silencio). */
export function choiceOptions(options: string[], value: string): { options: string[]; selected: string } {
  const found = options.find((o) => o.toLowerCase() === value.toLowerCase());
  if (found !== undefined) return { options, selected: found };
  return { options: [...options, value], selected: value };
}
