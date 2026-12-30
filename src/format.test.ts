import { describe, expect, it } from "vitest";
import { alertLevel, formatEvidence, formatMetric } from "./format";

describe("formatEvidence", () => {
  it("usa la coma decimal española", () => {
    expect(formatEvidence("94.2")).toBe("94,2");
    expect(formatEvidence("30.0")).toBe("30,0");
    expect(formatEvidence("1234.5")).toBe("1234,5");
  });
  it("deja intacto lo que no es un número", () => {
    expect(formatEvidence("abc")).toBe("abc");
  });
});

describe("formatMetric", () => {
  it("muestra dato no disponible sin valor", () => {
    expect(formatMetric(null, "%")).toBe("dato no disponible");
    expect(formatMetric(undefined, "MB")).toBe("dato no disponible");
  });
  it("formatea porcentaje, MB y fps", () => {
    expect(formatMetric(87.4, "%")).toBe("87 %");
    expect(formatMetric(7600, "MB")).toBe("7.600 MB");
    expect(formatMetric(90, "fps")).toBe("90 fps");
  });
  it("un cero real no es dato no disponible", () => {
    expect(formatMetric(0, "%")).toBe("0 %");
  });
});

describe("alertLevel", () => {
  it("aplica los umbrales", () => {
    expect(alertLevel("vram", 91)).toBe("alert");
    expect(alertLevel("vram", 90)).toBe("ok");
    expect(alertLevel("encoder", 85)).toBe("ok");
    expect(alertLevel("encoder", 85.1)).toBe("alert");
    expect(alertLevel("obsDropped", 1.5)).toBe("alert");
    expect(alertLevel("obsRenderLag", 1)).toBe("ok");
    expect(alertLevel("obsRenderLag", 1.2)).toBe("alert");
    expect(alertLevel("reprojection", 10.5)).toBe("alert");
  });
  it("sin dato es na", () => {
    expect(alertLevel("reprojection", null)).toBe("na");
  });
});
