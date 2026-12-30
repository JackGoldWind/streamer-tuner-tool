import { describe, expect, it } from "vitest";
import { t } from "./i18n";

describe("t", () => {
  it("devuelve el titulo de la app", () => {
    expect(t("app.title")).toBe("Streamer Tuner Tool");
  });
  it("devuelve la clave si falta", () => {
    expect(t("no.existe")).toBe("no.existe");
  });
});
