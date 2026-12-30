import { describe, expect, it } from "vitest";
import { checkLabel, costLabelKey, firstFreeMode, readyToPlay, sortChecks, showUndo, verticalComparison } from "./headset-logic";
import type { Check, ConnectionMode, Cost, ModeSpec } from "./ipc";

const c = (id: string, status: Check["status"]): Check => ({
  id,
  status,
  evidence: null,
  fix: { type: "None", value: null },
});

describe("sortChecks", () => {
  it("pone Fail primero, luego Manual y luego Ok, conservando el orden de cada grupo", () => {
    const input = [
      c("software", "Ok"),
      c("step:a", "Manual"),
      c("openxr", "Fail"),
      c("pc_wired", "Ok"),
      c("conflict:x.exe", "Fail"),
      c("step:b", "Manual"),
    ];
    expect(sortChecks(input).map((x) => x.id)).toEqual([
      "openxr",
      "conflict:x.exe",
      "step:a",
      "step:b",
      "software",
      "pc_wired",
    ]);
  });
  it("no modifica la lista original", () => {
    const input = [c("a", "Ok"), c("b", "Fail")];
    sortChecks(input);
    expect(input.map((x) => x.id)).toEqual(["a", "b"]);
  });
});

describe("checkLabel", () => {
  it("usa check.<id> para las comprobaciones normales", () => {
    expect(checkLabel(c("software", "Ok"))).toBe("check.software");
    expect(checkLabel(c("openxr", "Ok"))).toBe("check.openxr");
  });
  it("usa check.conflict para los conflictos", () => {
    expect(checkLabel(c("conflict:oculusclient.exe", "Fail"))).toBe("check.conflict");
  });
  it("usa la propia clave del paso para los pasos", () => {
    expect(checkLabel(c("step:step.vd_connect", "Manual"))).toBe("step.vd_connect");
  });
});

describe("readyToPlay", () => {
  it("es false si hay algún Fail", () => {
    expect(readyToPlay([c("a", "Fail")], new Set())).toBe(false);
  });
  it("es false si hay un Manual sin marcar", () => {
    expect(readyToPlay([c("a", "Ok"), c("step:x", "Manual")], new Set())).toBe(false);
  });
  it("es true si no hay Fail y todos los Manual están marcados", () => {
    expect(readyToPlay([c("a", "Ok"), c("step:x", "Manual")], new Set(["step:x"]))).toBe(true);
  });
  it("la conexión detectada sin dato (Manual) no bloquea, pero su Fail sí", () => {
    expect(readyToPlay([c("a", "Ok"), c("live_connection", "Manual")], new Set())).toBe(true);
    expect(readyToPlay([c("a", "Ok"), c("live_connection", "Fail")], new Set())).toBe(false);
  });
  it("es true con todo Ok", () => {
    expect(readyToPlay([c("a", "Ok")], new Set())).toBe(true);
  });
});

describe("verticalComparison", () => {
  it("same si los dos se conocen y coinciden", () => {
    expect(verticalComparison(true, true)).toBe("same");
    expect(verticalComparison(false, false)).toBe("same");
  });
  it("different si los dos se conocen y difieren", () => {
    expect(verticalComparison(true, false)).toBe("different");
    expect(verticalComparison(false, true)).toBe("different");
  });
  it("unknown si falta alguno", () => {
    expect(verticalComparison(null, true)).toBe("unknown");
    expect(verticalComparison(true, undefined)).toBe("unknown");
    expect(verticalComparison(undefined, null)).toBe("unknown");
  });
});

describe("showUndo", () => {
  it("se ofrece solo si hay un runtime anterior guardado", () => {
    expect(showUndo("C:/x/oculus_openxr.json")).toBe(true);
    expect(showUndo(null)).toBe(false);
    expect(showUndo(undefined)).toBe(false);
    expect(showUndo("")).toBe(false);
  });
});

describe("costLabelKey", () => {
  it("da la clave de cada coste", () => {
    expect(costLabelKey("Free")).toBe("cost.free");
    expect(costLabelKey("Paid")).toBe("cost.paid");
    expect(costLabelKey("Unknown")).toBe("cost.unknown");
  });
});

describe("firstFreeMode", () => {
  const spec = (mode: ConnectionMode, cost: Cost) => ({ mode, cost }) as ModeSpec;
  const modes = [spec("VirtualDesktop", "Paid"), spec("LinkCable", "Free"), spec("AirLink", "Free")];
  it("da el primer gratis en el orden del perfil", () => {
    expect(firstFreeMode(modes, "VirtualDesktop")).toBe("LinkCable");
  });
  it("no devuelve el propio modo", () => {
    expect(firstFreeMode(modes, "LinkCable")).toBe("AirLink");
  });
  it("sin gratis da null", () => {
    expect(firstFreeMode([spec("VirtualDesktop", "Paid")], "VirtualDesktop")).toBeNull();
  });
});
