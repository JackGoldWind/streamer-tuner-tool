import { nearest } from "../community";
import { h, replace } from "../dom";
import { tf } from "../format";
import { locale, t } from "../i18n";
import { community, errorText, profileSave, shareStatus, type Community, type PlayRow } from "../ipc";
import { pickPlays, playCombo, type ModFilter, type Sort } from "../profiles";
import { toolName } from "../tools";
import { setupLine } from "./profiles";
import { settingsList } from "./share-result";

const MAX_ROWS = 8;
const FPS = [0, 30, 60, 90, 120, 144];

/** Solo jugar: con qué ajustes y a cuántos FPS les va a otros con la misma gráfica. */
export function mountPlayCommunity(box: HTMLElement, hooks: { game(): string | null; saved(): void }): { refresh(): Promise<void>; select(): void } {
  let data: Community | null = null;
  let game = "";
  let [vr, minFps, mods, sort]: [boolean, number, ModFilter, Sort] = [false, 0, "any", "fps"];
  const status = h("p", { role: "status" });
  const body = h("div");
  box.hidden = true;

  const save = async (r: PlayRow) => {
    try {
      await profileSave({
        id: "",
        name: tf("cp.name", { fps: Math.round(r.game_fps) }),
        game: r.game,
        stream: false,
        vr: r.vr,
        setup: { quality: r.quality, upscale: r.upscale, framegen: r.framegen, mods: r.mods },
        note: r.vr ? "" : tf("cp.note", { size: `${r.width}×${r.height}` }),
        obs: null,
        from: { kind: "play", combo: playCombo(r) },
        vote: null,
      });
      replace(status, t("cp.saved"));
      hooks.saved();
    } catch (e) {
      replace(status, errorText(e));
    }
  };

  const picker = <T extends string>(id: string, label: string, values: readonly T[], text: (v: T) => string, now: T, set: (v: T) => void) => {
    const s = h("select", { id }, ...values.map((v) => h("option", { value: v }, text(v))));
    s.value = now;
    s.addEventListener("change", () => {
      set(s.value as T);
      render();
    });
    return h("label", { for: id }, t(label), s);
  };

  const row = (r: PlayRow) =>
    h(
      "tr",
      null,
      h("th", null, setupLine(r), h("div", { class: "sub" }, r.vr ? "VR" : `${r.width}×${r.height}`), r.settings ? settingsList(r.settings, "cp.settings") : null, h("button", { class: "link", onclick: () => void save(r) }, t("cp.save"))),
      h("td", null, h("strong", null, `${Math.round(r.game_fps)} FPS`), r.game_low === null ? null : h("div", { class: "sub" }, tf("gp.low", { n: Math.round(r.game_low) }))),
      h("td", null, r.gpu_pct === null ? t("metric.na") : `${Math.round(r.gpu_pct)} %`),
      h("td", null, r.pcs === 1 ? t("cp.pc") : tf("cp.pcs", { n: r.pcs }), r.up + r.down > 0 ? h("div", { class: "sub" }, tf("cp.votes", { up: r.up, down: r.down })) : null),
    );

  const render = () => {
    const d = data;
    if (!d) return replace(body);
    const mine = hooks.game()?.toLowerCase();
    const known = [...new Set(d.play.map((r) => r.game))].sort((a, b) => toolName(a).localeCompare(toolName(b)));
    const games = [...new Set([...(mine ? [mine] : []), ...known])];
    if (!games.includes(game)) game = games[0] ?? "";
    const m = nearest(d.play, game, d.gpu, vr);
    const top = pickPlays(m.rows, minFps, mods, sort).slice(0, MAX_ROWS);
    const inVr = h("input", { type: "checkbox", id: "cp-vr", checked: vr });
    inVr.addEventListener("change", () => {
      vr = inVr.checked;
      render();
    });
    replace(
      body,
      games.length === 0
        ? null
        : h(
            "div",
            { class: "form" },
            picker("cp-game", "com.game", games, toolName, game, (v) => (game = v)),
            picker("cp-fps", "cp.min", FPS.map(String), (v) => (v === "0" ? t("cp.any") : `${v} FPS`), String(minFps), (v) => (minFps = Number(v))),
            picker("cp-mods", "gp.mods", ["any", "without", "with"] as const, (v) => t("cp.mods_" + v), mods, (v) => (mods = v)),
            picker("cp-sort", "cp.sort", ["fps", "quality", "votes"] as const, (v) => t("cp.sort_" + v), sort, (v) => (sort = v)),
            h("label", { class: "inline", for: "cp-vr" }, inVr, t("com.vr")),
          ),
      m.rows.length === 0
        ? h("p", null, tf("cp.none", { gpu: d.gpu || t("metric.na") }))
        : top.length === 0
          ? h("p", null, t("cp.no_match"))
          : h(
              "div",
              null,
              h("p", null, tf("com." + m.kind, { gpu: d.gpu, other: m.rows[0].gpu })),
              h("table", { class: "roles" }, h("thead", null, h("tr", null, ...["setup", "fps", "gpu", "pcs"].map((k) => h("th", null, t("cp.h_" + k))))), h("tbody", null, ...top.map(row))),
              h("p", { class: "sub" }, t("cp.note_gpu")),
            ),
      h("p", { class: "sub" }, tf("com.source", { n: d.pcs, date: new Date(`${d.updated}T12:00:00`).toLocaleDateString(locale) })),
    );
  };

  const load = async () => {
    replace(status, t("com.loading"));
    try {
      data = await community();
      replace(status);
    } catch {
      replace(status, t("com.failed"));
    }
    render();
  };

  replace(box, h("h2", null, t("cp.title")), h("p", { class: "sub" }, t("cp.intro")), status, body);
  return {
    async refresh() {
      const s = await shareStatus().catch(() => null);
      box.hidden = !s?.available;
      if (!s?.available || data) return;
      // Quien comparte ya aceptó hablar con internet; los demás lo piden con el botón.
      if (s.enabled) return load();
      replace(body, h("button", { class: "btn secondary", onclick: () => void load() }, t("com.search")));
    },
    /** Cambió el juego elegido arriba. */
    select() {
      game = "";
      if (data) render();
    },
  };
}
