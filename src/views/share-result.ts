import { h, replace } from "../dom";
import { formatDate, tf } from "../format";
import { t } from "../i18n";
import { errorText, listSessions, shareLook, sharePublish, shareSet, shareStatus, type GameSession, type GameSetup, type ShareLook } from "../ipc";
import { described, lastToShare, MODS, QUALITIES, UPSCALES } from "../profiles";
import { rawName } from "../gamefile";
import { fileName, valueText } from "./gamefile";

/** Los ajustes del juego, con su nombre y el que usa el archivo. */
export const settingsList = (all: Record<string, string>, open: string) =>
  h(
    "details",
    null,
    h("summary", null, tf(open, { n: Object.keys(all).length })),
    h("table", { class: "roles" }, h("tbody", null, ...Object.entries(all).map(([k, v]) => h("tr", null, h("th", null, fileName(k), rawName(k) === null ? null : h("div", { class: "sub" }, rawName(k))), h("td", null, valueText(k, v)))))),
  );

const SKIP = "pub-skip";
const skipped = (): string[] => (localStorage.getItem(SKIP) ?? "").split(",");

/** Aviso en la página del juego: hay una prueba que se puede compartir y aún no se ha compartido. */
export function mountShareNudge(box: HTMLElement, hooks: { exe(): string | null; id(): string | null; open(gs: GameSession): void }): { refresh(): Promise<void> } {
  let turn = 0;
  box.hidden = true;
  const refresh = async () => {
    const mark = ++turn;
    box.hidden = true;
    const exe = hooks.exe();
    if (!exe) return;
    const gs = lastToShare(await listSessions(exe).catch(() => []), skipped());
    if (!gs || !(await shareStatus().catch(() => null))?.available) return;
    const look = await shareLook(gs.id, hooks.id()).catch(() => null);
    if (mark !== turn || !look || look.why || look.public) return;
    replace(
      box,
      h("p", null, tf("pub.nudge", { fps: Math.round(look.fps ?? 0), date: formatDate(gs.started_at) })),
      h(
        "div",
        { class: "row" },
        h("button", { class: "btn", onclick: () => ((box.hidden = true), hooks.open(gs)) }, t("pub.nudge_go")),
        h("button", { class: "link", onclick: () => (localStorage.setItem(SKIP, [gs.id, ...skipped()].filter(Boolean).slice(0, 50).join(",")), (box.hidden = true)) }, t("pub.nudge_no")),
      ),
    );
    box.hidden = false;
  };
  return { refresh };
}

/** Tras una prueba de solo jugar: qué falta para compartirla y el botón de publicarla. */
export function shareResult(gs: GameSession, game: string | null, saved: () => void, ready: () => void = () => undefined): HTMLElement {
  const box = h("div", { class: "card" });
  const body = h("div");
  const status = h("div", { class: "msg", role: "status" });
  let busy = false;
  box.hidden = true;
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const load = async () => {
    const s = await shareStatus().catch(() => null);
    if (!s?.available) return;
    const look = await shareLook(gs.id, game).catch(() => null);
    box.hidden = !look;
    if (look) paint(look);
  };

  const paint = (x: ShareLook) => {
    if (x.why) return replace(body, h("p", null, t("pub.why_" + x.why)));
    const pick = (kind: "quality" | "upscale" | "mods", values: readonly string[]) => {
      const s = h("select", { id: "pub-" + kind }, h("option", { value: "" }, t("gp.pick")), ...values.map((v) => h("option", { value: v }, t(`gp.${kind}_${v}`))));
      s.value = x.setup[kind] ?? "";
      return s;
    };
    const [quality, upscale, mods] = [pick("quality", QUALITIES), pick("upscale", UPSCALES), pick("mods", MODS)];
    const framegen = h("input", { type: "checkbox", id: "pub-framegen", checked: x.setup.framegen });
    const told = () => ({ quality: quality.value || null, upscale: upscale.value || null, framegen: framegen.checked, mods: mods.value || null }) as GameSetup;
    const send = async (on: boolean) => {
      if (busy) return;
      const setup = told();
      if (!described(setup)) return say(t("err.share_setup"), true);
      busy = true;
      publish.disabled = true;
      say(t("pub.sending"));
      try {
        if (!x.enabled) await shareSet(true);
        await sharePublish(gs.id, game, setup, on);
        say(t(on ? "pub.done" : "pub.undone"));
        saved();
      } catch (e) {
        say(errorText(e), true);
      }
      busy = false;
      await load();
    };
    const publish = h("button", { class: "btn", onclick: () => void send(true) }, t(x.public ? "pub.again" : "pub.publish"));
    replace(
      body,
      x.public ? h("p", { class: "found" }, t(x.sent ? "pub.is_public" : "pub.waiting")) : h("p", null, tf("pub.intro", { fps: Math.round(x.fps ?? 0) })),
      h(
        "div",
        { class: "form" },
        h("label", { for: "pub-quality" }, t("gp.quality"), quality),
        h("label", { for: "pub-upscale" }, t("gp.upscale"), upscale),
        h("label", { for: "pub-mods" }, t("gp.mods"), mods),
        h("label", { class: "inline", for: "pub-framegen" }, framegen, t("gp.framegen")),
      ),
      x.settings ? settingsList(x.settings, "pub.settings") : h("p", { class: "sub" }, t("pub.no_settings")),
      x.settings && x.now ? h("p", { class: "alert-text" }, t("pub.now")) : null,
      h("p", { class: "sub" }, t("pub.what")),
      x.enabled ? null : h("p", null, t("pub.turns_on")),
      h("div", { class: "row" }, publish, x.public ? h("button", { class: "link", onclick: () => void send(false) }, t("pub.undo")) : null),
    );
  };

  replace(box, h("h2", null, t("pub.title")), body, status);
  void load().then(ready);
  return box;
}
