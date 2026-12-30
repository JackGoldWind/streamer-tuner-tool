import { describe, expect, it } from "vitest";
import { keepSelection } from "./select";

describe("keepSelection", () => {
  it("mantiene la opción elegida si sigue en la lista", () => {
    expect(keepSelection("42", ["", "7", "42"], "")).toBe("42");
  });
  it("vuelve a la opción por defecto si ya no está", () => {
    expect(keepSelection("42", ["", "7"], "")).toBe("");
    expect(keepSelection("", ["7"], "__manual__")).toBe("__manual__");
  });
});
