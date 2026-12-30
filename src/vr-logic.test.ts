import { describe, expect, it } from "vitest";
import {
  bestPick,
  changeFileName,
  cfgInputKind,
  choiceOptions,
  draftKey,
  pruneDrafts,
  setDraft,
  draftValue,
  connectionText,
  connectionWarning,
  crashAgeText,
  createFresh,
  issueToStep,
  loadedLines,
  loadedUniversalName,
  logAgeText,
  logTimeText,
  newestUndoable,
  stepButton,
  supportLabelKey,
  SYMPTOMS,
  undoableChange,
  worseModText,
  type Draft,
} from "./vr-logic";
import { errorText, type Loader } from "./ipc";
import type { Change, ModRef, SetupStep, UniversalPick, VrSupport } from "./ipc";

const mod = (id: string): ModRef => ({
  id,
  title: id,
  author: "autor",
  website: "https://example.com/" + id,
  source: "Own",
  motion_controls: true,
  cost: "Free",
  price_key: null,
  installable: false,
  guide_steps: [],
});
const pick: UniversalPick = { kind: "Uuvr", mods: [mod("uuvr")], tested_config: false };
const support = (over: Partial<VrSupport>): VrSupport => ({
  kind: "Unknown",
  native: null,
  specific: [],
  universal: null,
  engine: null,
  ...over,
});

describe("supportLabelKey", () => {
  it("da una clave por tipo", () => {
    expect(supportLabelKey("Native")).toBe("vr.kind.Native");
    expect(supportLabelKey("SpecificMod")).toBe("vr.kind.SpecificMod");
    expect(supportLabelKey("UniversalMod")).toBe("vr.kind.UniversalMod");
    expect(supportLabelKey("Unknown")).toBe("vr.kind.Unknown");
  });
});

describe("bestPick", () => {
  it("nativo gana a todo", () => {
    expect(bestPick(support({ native: "VrOnly", specific: [mod("a")], universal: pick }))).toEqual({ kind: "native" });
  });
  it("el específico va antes que el universal", () => {
    const r = bestPick(support({ specific: [mod("a"), mod("b")], universal: pick }));
    expect(r).toEqual({ kind: "mod", mod: mod("a") });
  });
  it("solo universal", () => {
    expect(bestPick(support({ universal: pick }))).toEqual({ kind: "universal", pick });
  });
  it("vacío da null", () => {
    expect(bestPick(support({}))).toBeNull();
  });
});

describe("logAgeText", () => {
  it("con fecha dice que es del último arranque", () => {
    const text = logAgeText("2026-12-01T10:00:00+01:00");
    expect(text).toContain("último arranque");
    expect(text).not.toContain("{");
  });
  it("sin fecha da dato no disponible", () => {
    expect(logAgeText(null)).toBe("dato no disponible");
  });
});

describe("SYMPTOMS", () => {
  it("son 6 y empiezan por UpsideDown", () => {
    expect(SYMPTOMS).toHaveLength(6);
    expect(SYMPTOMS[0]).toBe("UpsideDown");
    expect(SYMPTOMS).toEqual(["UpsideDown", "NoControls", "BlackInHeadset", "Stutter", "NoVr", "Crash"]);
  });
});

describe("worseModText", () => {
  it("nombra lo cargado y dice con mandos solo si el dato es true", () => {
    const text = worseModText("UUVR", mod("StanleyVR"));
    expect(text).toContain("UUVR");
    expect(text).toContain("StanleyVR");
    expect(text).toContain("con mandos de movimiento");
  });
  it("false dice sin mandos", () => {
    expect(worseModText("UUVR", { ...mod("X"), motion_controls: false })).toContain("sin mandos de movimiento");
  });
  it("null no afirma que tenga mandos", () => {
    const text = worseModText(null, { ...mod("X"), motion_controls: null });
    expect(text).not.toContain("con mandos");
    expect(text).toContain("dato no disponible");
    expect(text).not.toContain("{");
  });
});

describe("loadedUniversalName", () => {
  const detect = ["uuvr", "uevr"];
  it("elige el mod universal del registro, no el primero", () => {
    expect(loadedUniversalName([{ name: "ConfigurationManager" }, { name: "UUVR" }], [], detect)).toBe("UUVR");
  });
  it("sin coincidencia en el registro usa la carpeta de plugins", () => {
    expect(loadedUniversalName([{ name: "Otro" }], ["Otro", "uuvr-mono-legacy"], detect)).toBe("uuvr-mono-legacy");
  });
  it("sin nada devuelve null", () => {
    expect(loadedUniversalName([{ name: "Otro" }], ["Otro"], detect)).toBeNull();
    expect(loadedUniversalName([], [], [])).toBeNull();
  });
});

const step = (over: Partial<SetupStep>): SetupStep => ({
  id: "x",
  kind: "Manual",
  text_key: "k",
  evidence: null,
  done: null,
  substeps: [],
  suggested: null,
  ...over,
});
const autoStep = (id: string, done: boolean | null): SetupStep =>
  step({ id, kind: { Auto: { DisableRaiPalLoader: { dll: "winhttp.dll" } } }, done });
const change = (id: string, step_id: string, at: string, undone = false): Change => ({
  id,
  game_exe: "g.exe",
  step_id,
  op: { Rename: { from: "C:/juegos/g/winhttp.dll", to: "C:/juegos/g/winhttp.dll.disabled" } },
  at,
  after_sha256: null,
  undone,
});

describe("stepButton", () => {
  it("auto aplicado y sin deshacer: Deshacer", () => {
    expect(stepButton(autoStep("disable_raipal", true), [change("1", "disable_raipal", "2026-12-09T10:00:00")])).toBe("undo");
  });
  it("auto pendiente: Aplicar", () => {
    expect(stepButton(autoStep("disable_raipal", false), [])).toBe("apply");
    expect(stepButton(autoStep("disable_raipal", null), [])).toBe("apply");
  });
  it("auto pendiente aunque haya un cambio ya deshecho: Aplicar", () => {
    expect(stepButton(autoStep("disable_raipal", false), [change("1", "disable_raipal", "2026-12-09T10:00:00", true)])).toBe("apply");
  });
  it("auto hecho por fuera, sin cambio de la app: nada", () => {
    expect(stepButton(autoStep("disable_raipal", true), [])).toBe("none");
  });
  it("auto hecho con cambio solo de otro paso: nada", () => {
    expect(stepButton(autoStep("disable_raipal", true), [change("1", "otro", "2026-12-09T10:00:00")])).toBe("none");
  });
  it("manual: nada", () => {
    expect(stepButton(step({ id: "connection", done: false }), [change("1", "connection", "2026-12-09T10:00:00")])).toBe("none");
  });
});

describe("undoableChange", () => {
  it("el más reciente sin deshacer de ese paso", () => {
    const cs = [
      change("a", "p", "2026-12-09T09:00:00"),
      change("b", "p", "2026-12-09T11:00:00"),
      change("c", "p", "2026-12-09T12:00:00", true),
      change("d", "q", "2026-12-09T13:00:00"),
    ];
    expect(undoableChange("p", cs)?.id).toBe("b");
    expect(undoableChange("z", cs)).toBeNull();
  });
});

describe("newestUndoable", () => {
  const write = (id: string, at: string, path: string, undone = false): Change => ({
    ...change(id, "editor", at, undone),
    op: { WriteCfg: { path } },
  });
  it("solo el último sin deshacer de cada archivo", () => {
    const ids = newestUndoable([
      write("c", "2026-12-09T12:00:00", "C:/x/a.cfg", true),
      write("b", "2026-12-09T11:00:00", "C:/x/A.cfg"),
      write("a", "2026-12-09T10:00:00", "C:/x/a.cfg"),
      write("d", "2026-12-09T09:00:00", "C:/x/otro.cfg"),
      change("e", "disable_raipal", "2026-12-09T08:00:00"),
    ]);
    expect([...ids].sort()).toEqual(["b", "d", "e"]);
  });
  it("en el mismo segundo manda el orden del registro (el primero es el más reciente)", () => {
    const at = "2026-12-09T10:00:00";
    expect([...newestUndoable([write("2", at, "a.cfg"), write("1", at, "a.cfg")])]).toEqual(["2"]);
  });
});

describe("crashAgeText", () => {
  const c = { happened_at: "2026-12-09T10:00:00", newer_than_log: false, log_date_known: true };
  it("anterior, último o sin saberlo", () => {
    expect(crashAgeText({ ...c, newer_than_log: true })).toBe("Es del último arranque del juego.");
    expect(crashAgeText(c)).toContain("anterior al último arranque");
    const unknown = crashAgeText({ ...c, log_date_known: false });
    expect(unknown).toContain("último arranque desconocida");
    expect(unknown).not.toContain("anterior al último arranque");
  });
});

describe("loadedLines", () => {
  const log = { mods: [{ name: "UUVR", version: "0.3.1" }], openvr: true, openxr: false, unknown_controllers: false, modified: "2026-12-08T10:00:00" };
  const loader: Loader = { target: "x", rai_pal: true, enabled: true, health: "Ok", in_temp: false };
  it("cargador desactivado: nada cargado; el registro es historia con su fecha", () => {
    const lines = loadedLines({ loader: { ...loader, enabled: false }, plugins: ["uuvr-mono-legacy"], log });
    expect(lines[0]).toBe("Ningún mod: el cargador no está funcionando ahora.");
    expect(lines[1]).toContain("UUVR 0.3.1");
    expect(lines[1]).toContain("según el último arranque");
  });
  it("cargador sano: sus carpetas, no el registro viejo", () => {
    const lines = loadedLines({ loader, plugins: ["StanleyVR"], log });
    expect(lines[0]).toContain("StanleyVR");
    expect(lines[0]).not.toContain("UUVR");
    expect(loadedLines({ loader: { ...loader, health: "TargetMissing" }, plugins: [], log: null })).toEqual([
      "Ningún mod: el cargador no está funcionando ahora.",
    ]);
  });
  it("sin cargador: lo que se sepa, o nada", () => {
    expect(loadedLines({ loader: null, plugins: [], log })[0]).toContain("UUVR 0.3.1");
    expect(loadedLines({ loader: null, plugins: [], log: null })).toEqual(["Ningún mod detectado"]);
  });
});

describe("errorText", () => {
  it("el .disabled que sobra sale con su nombre", () => {
    expect(errorText("exists:winhttp.dll.disabled")).toContain("winhttp.dll.disabled");
    expect(errorText("exists")).not.toContain("{");
    expect(errorText("exists:../otra cosa")).toBe(errorText("exists"));
  });
});

describe("createFresh", () => {
  const later = <T,>() => {
    let ok!: (v: T) => void;
    let fail!: (e: unknown) => void;
    const promise = new Promise<T>((a, b) => ((ok = a), (fail = b)));
    return { promise, ok, fail };
  };
  it("una respuesta vieja que llega tarde no pisa a la nueva", async () => {
    const f = createFresh<string>();
    const [a, b] = [later<string>(), later<string>()];
    const ra = f.fetch(() => a.promise);
    const rb = f.fetch(() => b.promise);
    b.ok("nuevo");
    expect(await rb).toBe("ok");
    a.ok("viejo");
    expect(await ra).toBe("superseded");
    expect(f.data).toBe("nuevo");
  });
  it("si falla conserva lo anterior y lo marca como no actual", async () => {
    const f = createFresh<string>();
    await f.fetch(async () => "uno");
    expect(f.stale).toBe(false);
    expect(await f.fetch(() => Promise.reject("io"))).toBe("failed");
    expect([f.data, f.stale, f.error]).toEqual(["uno", true, "io"]);
    await f.fetch(async () => "dos");
    expect([f.data, f.stale]).toEqual(["dos", false]);
  });
  it("al cambiar de juego, lo que estaba en vuelo se descarta", async () => {
    const f = createFresh<string>();
    const a = later<string>();
    const ra = f.fetch(() => a.promise);
    f.reset();
    a.ok("del otro juego");
    expect(await ra).toBe("superseded");
    expect(f.data).toBeNull();
  });
});

describe("cfgInputKind", () => {
  it("un control por tipo", () => {
    expect(cfgInputKind("Bool")).toBe("checkbox");
    expect(cfgInputKind({ Choice: ["a", "b"] })).toBe("select");
    expect(cfgInputKind({ Int: { min: 0, max: 5 } })).toBe("number");
    expect(cfgInputKind({ Float: { min: null, max: null } })).toBe("number");
    expect(cfgInputKind("Text")).toBe("text");
  });
});

describe("connectionWarning", () => {
  it("la conexión no encaja (SteamLink con StanleyVR): clave de aviso", () => {
    expect(connectionWarning([step({ id: "connection", done: false }), step({ id: "other", done: false })])).toBe("game.vr_conn_warning");
  });
  it("encaja (MetaLink): nada", () => {
    expect(connectionWarning([step({ id: "connection", done: true })])).toBeNull();
  });
  it("sin dato o sin paso de conexión: nada", () => {
    expect(connectionWarning([step({ id: "connection", done: null })])).toBeNull();
    expect(connectionWarning([step({ id: "openxr", done: false })])).toBeNull();
    expect(connectionWarning([])).toBeNull();
  });
});

describe("issueToStep", () => {
  it("cada causa con arreglo en Configurar lleva a su paso", () => {
    expect(issueToStep("mod_unsupported_connection")).toBe("connection");
    expect(issueToStep("mod_installed_from_temp")).toBe("loader_reinstall");
    expect(issueToStep("mod_target_missing")).toBe("loader_reinstall");
    expect(issueToStep("universal_instead_of_specific")).toBe("disable_raipal");
    expect(issueToStep("several_streamers")).toBe("close:*");
  });
  it("mod universal: si Configurar no puede desactivarlo, al paso de quitarlo a mano", () => {
    const manual = [step({ id: "connection" }), step({ id: "remove_other_loader" })];
    expect(issueToStep("universal_instead_of_specific", manual)).toBe("remove_other_loader");
    expect(issueToStep("universal_instead_of_specific", [autoStep("disable_raipal", false)])).toBe("disable_raipal");
    expect(issueToStep("universal_instead_of_specific", null)).toBe("disable_raipal");
    expect(issueToStep("several_streamers", [step({ id: "close:a.exe" })])).toBe("close:*");
  });
  it("el resto no", () => {
    expect(issueToStep("crash_low_memory")).toBeNull();
  });
});

describe("changeFileName", () => {
  it("solo el nombre, nunca la ruta", () => {
    expect(changeFileName({ WriteCfg: { path: String.raw`C:\a\b\mod.cfg` } })).toBe("mod.cfg");
    expect(changeFileName({ Rename: { from: "C:/a/winhttp.dll", to: "C:/a/winhttp.dll.disabled" } })).toBe("winhttp.dll");
  });
});

describe("logTimeText", () => {
  it("fecha ISO a formato local; sin dato, no disponible", () => {
    expect(logTimeText(null)).toBe("dato no disponible");
    expect(logTimeText("2026-12-09T10:00:00")).not.toContain("2026-12-09T");
  });
  it("hora del registro de SteamVR: formato local", () => {
    const text = logTimeText("Wed Dec 09 2026 10:00:00.123");
    expect(text).not.toContain("Wed");
    expect(text).toContain("2026");
  });
  it("texto que no es fecha: se muestra tal cual", () => {
    expect(logTimeText("Wed Dec 09 10:00:00.123")).toBe("Wed Dec 09 10:00:00.123");
  });
});

describe("connectionText", () => {
  const base = { driver: "vrlink", hmd: "x", logged_at: null, file_modified: null };
  it("nombre de la conexión con la hora del registro", () => {
    const text = connectionText({ ...base, kind: "SteamLink", logged_at: "Wed Dec 09 2026 14:05:00.523" });
    expect(text).toContain("Steam Link");
    expect(text).toContain("registro de SteamVR");
    expect(text).toContain("2026");
  });
  it("sin hora en el registro usa la del archivo", () => {
    const text = connectionText({ ...base, kind: "MetaLink", file_modified: "2026-12-09T14:05:00+01:00" });
    expect(text).toContain("Meta Link");
    expect(text).toContain("modificado");
  });
});

describe("borradores", () => {
  const k = draftKey("a.cfg", "S", "K");
  it("el borrador gana al valor del archivo", () => {
    const d = new Map<string, Draft>();
    expect(draftValue(d, k, "1")).toBe("1");
    setDraft(d, k, "5", "1");
    expect(draftValue(d, k, "1")).toBe("5");
    expect(draftValue(d, draftKey("a.cfg", "S", "otra"), "9")).toBe("9");
  });
  it("volver a escribir el original no deja borrador", () => {
    const d = new Map<string, Draft>();
    setDraft(d, k, "5", "1");
    setDraft(d, k, "1", "1");
    expect(d.has(k)).toBe(false);
  });
  it("si el archivo cambió por debajo (deshacer), el borrador se descarta; los demás quedan", () => {
    const d = new Map<string, Draft>();
    const k2 = draftKey("a.cfg", "S", "K2");
    setDraft(d, k, "5", "1");
    setDraft(d, k2, "7", "2");
    pruneDrafts(d, new Map([[k, "3"], [k2, "2"]]));
    expect(d.has(k)).toBe(false);
    expect(d.get(k2)).toEqual({ value: "7", base: "2" });
    expect(draftValue(d, k, "3")).toBe("3");
  });
  it("un borrador de un ajuste que ya no existe se descarta", () => {
    const d = new Map<string, Draft>();
    setDraft(d, k, "5", "1");
    pruneDrafts(d, new Map());
    expect(d.size).toBe(0);
  });
  it("claves distintas por archivo, sección y clave", () => {
    expect(draftKey("a", "b", "c")).not.toBe(draftKey("a", "bc", ""));
  });
});

describe("choiceOptions", () => {
  it("valor dentro de las opciones: se elige", () => {
    expect(choiceOptions(["A", "B"], "b")).toEqual({ options: ["A", "B"], selected: "B" });
  });
  it("valor fuera: se añade y se elige", () => {
    expect(choiceOptions(["A", "B"], "Z")).toEqual({ options: ["A", "B", "Z"], selected: "Z" });
  });
});
