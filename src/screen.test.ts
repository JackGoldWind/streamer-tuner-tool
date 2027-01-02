import { expect, it } from "vitest";
import type { FileField } from "./ipc";
import { screenOf, sizeNow, sizes, withSize } from "./screen";

const field = (key: string, value: string, options: string[] = []): FileField => ({ key, value, options, suggest: [], min: 0, max: 0, zero: false });
const values = (l: FileField[]) => Object.fromEntries(l.map((f) => [f.key, f.value]));

it("reconoce la resolución, el modo y el escalado de Unreal", () => {
  const l = [field("scale", "100"), field("raw:ResolutionSizeX", "1920"), field("raw:ResolutionSizeY", "1080"), field("raw:FullscreenMode", "1"), field("raw:DLSSQuality", "2"), field("raw:ShadowFadeResolution", "8"), field("raw:bUseDesktopResolutionForFullscreen", "on", ["off", "on"])];
  const s = screenOf(l);
  expect(s).toEqual({ size: { w: "raw:ResolutionSizeX", h: "raw:ResolutionSizeY" }, modes: ["raw:FullscreenMode"], scales: ["scale", "raw:DLSSQuality"] });
  expect(sizeNow(s, values(l))).toBe("1920x1080");
  expect(withSize(s, l, values(l), "1280x720")).toEqual({ "raw:ResolutionSizeX": "1280", "raw:ResolutionSizeY": "720", "raw:bUseDesktopResolutionForFullscreen": "off" });
});

it("en Unity deja de usar la del escritorio", () => {
  const l = [field("raw:Screenmanager Resolution Width", "1920"), field("raw:Screenmanager Resolution Height", "1080"), field("raw:Screenmanager Resolution Use Native", "1"), field("raw:Screenmanager Fullscreen mode", "1")];
  const s = screenOf(l);
  expect(s.modes).toEqual(["raw:Screenmanager Fullscreen mode"]);
  expect(withSize(s, l, values(l), "1600x900")["raw:Screenmanager Resolution Use Native"]).toBe("0");
});

it("respeta cómo lo escribe cada juego", () => {
  for (const [old, want] of [["1920x1080", "1280x720"], ["1920 1080 60", "1280 720 60"]]) {
    const l = [field("raw:Resolution", old)];
    const s = screenOf(l);
    expect(withSize(s, l, values(l), "1280x720")).toEqual({ "raw:Resolution": want });
  }
  const l = [field("raw:width", "1920.0"), field("raw:height", "1080.0")];
  expect(withSize(screenOf(l), l, values(l), "1280x720")).toEqual({ "raw:width": "1280.0", "raw:height": "720.0" });
  // Un ancho y un alto de secciones distintas no son la misma pantalla.
  expect(screenOf([field("raw:a › width", "1920"), field("raw:b › height", "1080")]).size).toBeNull();
  expect(screenOf([field("raw:Resolution", "4")]).size).toBeNull();
});

it("ofrece las de su misma forma sin pasarse de la pantalla", () => {
  expect(sizes({ w: 2560, h: 1440 }, "1024x768")).toEqual(["2560x1440", "1920x1080", "1600x900", "1366x768", "1280x720", "1024x768"]);
  expect(sizes({ w: 3440, h: 1440 }, null)).toEqual(["3440x1440", "2560x1080"]);
});
