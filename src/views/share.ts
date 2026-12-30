import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, shareForget, sharePreview, shareQuality, shareRun, shareSet, shareStatus, type ShareRecord, type ShareStatus } from "../ipc";
import { toolName } from "../tools";

const EVERY_MS = 15 * 60_000;
const FIRST_MS = 60_000;
export const QUALITIES = ["low", "medium", "high", "ultra"] as const;

/** Cada dato que se envía, con su nombre: la lista es la misma que sale del PC. */
const FIELDS = [
  "game", "quality", "game_fps", "game_low", "vr", "headset", "gpu", "vram_gb", "cpu", "ram_gb", "height", "fps", "family", "preset", "bitrate", "vertical", "lag", "skipped", "vram_pct", "gpu_pct", "minutes", "rid",
] as const satisfies readonly (keyof ShareRecord)[];
// Si se añade un dato al envío y no a esta lista, la compilación falla.
type Missing = Exclude<keyof ShareRecord, (typeof FIELDS)[number]>;
const complete: Missing extends never ? true : never = true;
void complete;

function value(r: ShareRecord, k: (typeof FIELDS)[number]): string {
  const v = r[k];
  if (k === "rid") return t("share.random");
  if (v === null) return t("metric.na");
  if (typeof v === "boolean") return t(v ? "share.yes" : "share.no");
  return k === "quality" ? t("share.q_" + v) : String(v);
}

const table = (r: ShareRecord) => h("table", { class: "roles" }, h("tbody", null, ...FIELDS.map((k) => h("tr", null, h("th", null, t("share.f_" + k)), h("td", null, value(r, k))))));

async function preview(box: HTMLElement): Promise<void> {
  if (box.childElementCount) return replace(box);
  replace(box, t("share.loading"));
  try {
    const list = await sharePreview();
    replace(box, h("h3", null, t("share.preview")), list[0] ? table(list[0]) : h("p", null, t("share.nothing_yet")), h("p", { class: "sub" }, t("share.never")));
  } catch (e) {
    replace(box, errorText(e));
  }
}

const later = () => void shareRun().catch(() => undefined);

/** Pregunta en Inicio, casilla del pie y envío automático. */
export function mountShare(ask: HTMLElement, foot: HTMLElement): void {
  const status = h("span", { class: "sub", role: "status" });
  const footPreview = h("div", { class: "share-preview" });

  const turn = async (on: boolean) => {
    try {
      await shareSet(on);
      if (on) later();
      replace(status, t(on ? "share.on" : "share.off"));
    } catch (e) {
      replace(status, errorText(e));
    }
    await refresh();
  };

  const forget = async () => {
    if (!window.confirm(t("share.forget_confirm"))) return;
    try {
      await shareForget();
      replace(status, t("share.forgotten"));
    } catch {
      replace(status, t("share.forget_failed"));
    }
    await refresh();
  };

  const renderAsk = (s: ShareStatus) => {
    ask.hidden = s.enabled !== null;
    if (ask.hidden) return replace(ask);
    const shown = h("div");
    replace(
      ask,
      h("h2", null, t("share.title")),
      h("p", null, t("share.ask")),
      h("p", { class: "sub" }, t("share.ask_what")),
      h(
        "div",
        { class: "check-actions" },
        h("button", { class: "btn", onclick: () => void turn(true) }, t("share.accept")),
        h("button", { class: "btn secondary", onclick: () => void turn(false) }, t("share.decline")),
        h("button", { class: "link", onclick: () => void preview(shown) }, t("share.see")),
      ),
      shown,
    );
  };

  const renderFoot = (s: ShareStatus) => {
    const box = h("input", { type: "checkbox", id: "share-on", checked: s.enabled === true });
    box.addEventListener("change", () => void turn(box.checked));
    replace(
      foot,
      h("label", { class: "inline", for: "share-on" }, box, t("share.auto")),
      h("button", { class: "link", onclick: () => void preview(footPreview) }, t("share.see")),
      s.sent > 0 ? h("button", { class: "link", onclick: () => void forget() }, tf("share.forget", { n: s.sent })) : null,
      status,
      footPreview,
    );
  };

  const refresh = async () => {
    const s = await shareStatus().catch(() => null);
    ask.hidden = foot.hidden = !s?.available;
    if (!s?.available) return;
    renderAsk(s);
    renderFoot(s);
  };

  ask.hidden = foot.hidden = true;
  void refresh();
  // Al abrir se espera un poco para no estorbar; `share_run` no hace nada sin permiso.
  setTimeout(later, FIRST_MS);
  setInterval(later, EVERY_MS);
}

/** Gráficos con los que se juega: sin esto, comparar FPS entre equipos engaña. */
export async function qualityPicker(game: string | null): Promise<HTMLElement | null> {
  const s = game ? await shareStatus().catch(() => null) : null;
  if (!game || !s?.available || s.enabled !== true) return null;
  const status = h("span", { class: "sub", role: "status" });
  const select = h("select", { id: "share-quality" }, h("option", { value: "" }, t("share.q_unknown")), ...QUALITIES.map((q) => h("option", { value: q }, t("share.q_" + q))));
  select.value = s.quality[game.toLowerCase()] ?? "";
  select.addEventListener("change", () => {
    shareQuality(game, select.value || null).then(
      () => {
        replace(status, t("share.q_saved"));
        later();
      },
      (e) => replace(status, errorText(e)),
    );
  });
  return h("div", { class: "form" }, h("label", { for: "share-quality" }, tf("share.q_ask", { game: toolName(game) }), select), status);
}
