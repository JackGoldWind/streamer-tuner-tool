import { describe, expect, it } from "vitest";
import en from "./i18n/en.json";
import es from "./i18n/es.json";
import { langFromInstaller, pickLang, t } from "./i18n";

const [spanish, english]: Record<string, string>[] = [es, en];
const marks = (s: string) => [...new Set(s.match(/\{\w+\}/g) ?? [])].sort();

describe("t", () => {
  it("devuelve el titulo de la app", () => {
    expect(t("app.title")).toBe("Streamer Tuner Tool");
  });
  it("devuelve la clave si falta", () => {
    expect(t("no.existe")).toBe("no.existe");
  });
});

describe("idiomas", () => {
  it("tienen los mismos textos y los mismos marcadores", () => {
    expect(Object.keys(english)).toEqual(Object.keys(spanish));
    expect(Object.keys(spanish).filter((k) => marks(spanish[k]).join() !== marks(english[k]).join())).toEqual([]);
  });
  it("no queda español en los textos en inglés", () => {
    expect(Object.keys(english).filter((k) => /[áéíóúñ¿¡«]/i.test(english[k]))).toEqual([]);
  });
  it("manda lo elegido y, si no, el idioma de Windows", () => {
    expect([pickLang(null, "es-MX"), pickLang(null, "en-GB"), pickLang(null, "pt-BR"), pickLang("en", "es-ES"), pickLang("xx", "es")]).toEqual(["es", "en", "en", "en", "es"]);
  });
});

describe("langFromInstaller", () => {
  it("sigue al instalador solo cuando se elige otro idioma", () => {
    expect(langFromInstaller("en", null, "es")).toBe("en");
    expect(langFromInstaller("en", "es", "es")).toBe("en");
    // Ya se aplicó y el usuario lo cambió en la app.
    expect(langFromInstaller("en", "en", "es")).toBeNull();
    expect(langFromInstaller("es", null, "es")).toBeNull();
    expect(langFromInstaller(null, null, "es")).toBeNull();
  });
});

it("todo texto que pide la pantalla existe", () => {
  const files = import.meta.glob(["./**/*.ts", "!./**/*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
  const missing = Object.entries(files).flatMap(([f, s]) => [...s.matchAll(/\bt[f]?\("([a-z]+\.[a-z0-9_]+)"/g)].map((m) => m[1]).filter((k) => !k.endsWith("_") && !(k in es)).map((k) => `${f}: ${k}`));
  expect(missing).toEqual([]);
});
