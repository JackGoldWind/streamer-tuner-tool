import { expect, test } from "vitest";
import es from "./i18n/es.json";
import { HELP_KEYS, helpFor, readName, readValue, split } from "./setting-names";

const name = (key: string, value = "1") => readName(key, value, "es").text;

test("separa los nombres pegados o con guiones", () => {
  expect(split("bUseVSync")).toEqual(["use", "vertical", "sync"]);
  expect(split("LIGHTSHAFTQUALITY")).toEqual(["light", "shaft", "quality"]);
  expect(split("motionblurEnabled")).toEqual(["motion", "blur", "enabled"]);
  expect(split("r_screen_space-reflections")).toEqual(["screen", "space", "reflections"]);
});

test("los traduce para alguien que no sabe inglés", () => {
  const cases: Record<string, string> = {
    ShadowQuality: "Calidad de las sombras",
    shadow_quality: "Calidad de las sombras",
    shadowquality: "Calidad de las sombras",
    "sg.LightShaftQuality": "Calidad de los rayos de luz",
    motionblurEnabled: "Desenfoque de movimiento",
    bMuteAudio: "Silenciar sonido",
    MusicVolume: "Volumen de la música",
    MaxFpsOption: "Límite de FPS",
    FrameRateLimit_OnBattery: "Límite de FPS con batería",
    CameraVerticalSensitivity: "Sensibilidad vertical de la cámara",
    DynamicShadowEnable: "Sombras dinámicas",
    amd_fsr_2_0_sharpness: "Nitidez de FSR 2.0",
    ResolutionSizeX: "Ancho de la resolución",
    no_vsync: "Sin sincronización vertical",
    SSRSetting: "Reflejos en pantalla",
    "ShadowQuality › GraphicDetail": "Calidad de las sombras",
    "FOVSetting[1]": "Campo de visión (n.º 2)",
  };
  for (const [key, text] of Object.entries(cases)) expect(name(key), key).toBe(text);
  expect(["ShadowQuality", "bUseHDR", "FilmGrainEnable"].map((k) => readName(k, "2", "en").text)).toEqual(["Shadow quality", "HDR", "Film grain"]);
});

test("lo que no entiende se queda en inglés y aparte", () => {
  expect(readName("bPurgePendingKillObjects", "1", "es")).toMatchObject({ text: "Purge pending kill objects", group: "unknown" });
  expect(name("AppShadowQuality")).toBe(name("ShadowQuality"));
  expect(readName("SIPH", "1", "es").group).toBe("unknown");
});

test("cada opción va a su tema", () => {
  const group = (k: string, v = "1") => readName(k, v, "es").group;
  expect(["ShadowQuality", "ResolutionSizeX", "MusicVolume", "MouseSensitivity", "ShowSubtitles", "GameDifficulty", "VolumetricFogQuality", "bEnableCameraMotionBlur"].map((k) => group(k))).toEqual(["image", "screen", "sound", "control", "hud", "other", "image", "image"]);
});

test("traduce los valores escritos con palabras", () => {
  expect(["HIGHEST", "Borderless", "No Limit", "SHADOW_QUALITY_HIGH", "Anisotropic16", "VERY_LOW", "TAA", "2"].map((v) => readValue(v, "es"))).toEqual(["Lo más alto", "Ventana sin bordes", "Sin límite", "Alto", "16×", "Muy bajo", "TAA", "2"]);
  expect(["HIGHEST", "No Limit", "TAA", "FXAA"].map((v) => readValue(v, "en"))).toEqual(["Highest", "No Limit", "TAA", "FXAA"]);
});

test("las explicaciones existen", () => {
  for (const k of HELP_KEYS) expect((es as Record<string, string>)["gf.help_" + k], k).toBeTruthy();
  expect(helpFor(readName("ShadowQuality", "1", "es"))).toBe("shadows");
  expect(helpFor(readName("MusicVolume", "1", "es"))).toBeNull();
});
