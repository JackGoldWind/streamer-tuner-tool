import { isGood, matches, stableShare, toPlan } from "../community";
import { h, replace } from "../dom";
import { tf } from "../format";
import { currentProfile, parseStore } from "../goals";
import { locale, t } from "../i18n";
import { community, errorText, getGame, profileSave, shareStatus, streamReports, type Community, type CommunityRow, type GameSetup, type ObsReport, type StreamPlan } from "../ipc";
import { streamCombo } from "../profiles";
import { toolName } from "../tools";

const MAX_ROWS = 6;

/** «Equipos como el tuyo»: ajustes que les funcionan a otros con la misma gráfica y juego. */
export function mountCommunity(box: HTMLElement, apply: (p: StreamPlan) => void): (r: ObsReport) => Promise<void> {
  let report: ObsReport | null = null;
  let data: Community | null = null;
  let game = "";
  let vr: boolean | null = null;
  const status = h("p", { role: "status" });
  const body = h("div");
  box.hidden = true;

  /** Se guarda con los ajustes de OBS; en Juegos se prueba y se opina. */
  const keep = async (r: CommunityRow, obs: StreamPlan) => {
    try {
      await profileSave({
        id: "",
        name: `${obs.height}p · ${obs.fps} FPS · ${obs.preset}`,
        game: r.game,
        stream: true,
        vr: r.vr,
        setup: { quality: r.quality as GameSetup["quality"], upscale: null, framegen: false, mods: null },
        note: "",
        obs,
        from: { kind: "stream", combo: streamCombo(r) },
        vote: null,
      });
      replace(status, t("cp.saved_tab"));
    } catch (e) {
      replace(status, errorText(e));
    }
  };

  const rowOf = (r: CommunityRow, best: boolean) => {
    const plan = report && isGood(r) && toPlan(r, report);
    const go = () => plan && window.confirm(tf("com.confirm", { video: `${plan.height}p · ${plan.fps} FPS`, preset: plan.preset, bitrate: plan.bitrate_kbps })) && apply(plan);
    return h(
      "tr",
      null,
      h("th", null, `${r.height}p · ${r.fps} FPS`, r.vertical ? h("div", { class: "sub" }, t("com.with_vertical")) : null),
      h("td", null, r.preset ?? t("metric.na")),
      h("td", null, h("span", { class: `chip ${isGood(r) ? "ok" : "warn"}` }, tf("com.stable", { n: r.stable, total: r.pcs, pct: Math.round(stableShare(r) * 100) })), r.up + r.down > 0 ? h("div", { class: "sub" }, tf("cp.votes", { up: r.up, down: r.down })) : null),
      h("td", null, r.game_fps === null ? t("metric.na") : `${Math.round(r.game_fps)} FPS`, r.quality ? h("div", { class: "sub" }, tf("com.graphics", { q: t("share.q_" + r.quality).toLowerCase() })) : null, r.modded > 0 ? h("div", { class: "sub" }, tf("com.modded", { n: r.modded, total: r.pcs })) : null),
      h("td", null, plan ? h("button", { class: best ? "btn" : "btn secondary", onclick: go, disabled: report?.obs_running === true }, t("com.apply")) : isGood(r) ? h("span", { class: "sub" }, t("com.cannot")) : null, plan ? h("button", { class: "link", onclick: () => void keep(r, plan) }, t("cp.save")) : null),
    );
  };

  const render = async () => {
    const d = data;
    if (!d) return replace(body);
    const now: string | null = await getGame().catch(() => null);
    const recorded: (string | null)[] = await streamReports().then((x) => x.list.map((r) => r.game)).catch(() => []);
    const mine = [now, ...recorded].flatMap((g) => (g ? [g.toLowerCase()] : []));
    // Primero los míos, aunque aún no haya datos; después, el resto por orden alfabético.
    const known = [...new Set(d.rows.map((r) => r.game))].sort((a, b) => toolName(a).localeCompare(toolName(b)));
    const games = [...new Set([...mine, ...known])];
    if (!games.includes(game)) game = games[0] ?? "";
    const wantsVr = vr ?? currentProfile(parseStore(localStorage.getItem("goals")), game || null).vr;
    const pick = h("select", { id: "com-game" }, ...games.map((g) => h("option", { value: g }, toolName(g))));
    pick.value = game;
    pick.addEventListener("change", () => {
      game = pick.value;
      void render();
    });
    const inVr = h("input", { type: "checkbox", id: "com-vr", checked: wantsVr });
    inVr.addEventListener("change", () => {
      vr = inVr.checked;
      void render();
    });
    const m = matches(d.rows, game, d.gpu, wantsVr);
    const top = m.rows.slice(0, MAX_ROWS);
    replace(
      body,
      games.length
        ? h("div", { class: "form" }, h("label", { for: "com-game" }, t("com.game"), pick), h("label", { class: "inline", for: "com-vr" }, inVr, t("com.vr")))
        : null,
      top.length === 0
        ? h("p", null, tf("com.none", { gpu: d.gpu || t("metric.na") }))
        : h(
            "div",
            null,
            h("p", null, tf("com." + m.kind, { gpu: d.gpu, other: top[0].gpu })),
            h("table", { class: "roles" }, h("thead", null, h("tr", null, ...["video", "preset", "stable", "fps"].map((k) => h("th", null, t("com.h_" + k))), h("th"))), h("tbody", null, ...top.map((r, i) => rowOf(r, i === 0 && isGood(r))))),
            isGood(top[0]) ? null : h("p", { class: "alert-text" }, t("com.none_good")),
            report?.obs_running ? h("p", { class: "alert-text" }, t("obsc.close_obs")) : null,
            h("p", { class: "sub" }, t("com.note")),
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
    await render();
  };

  replace(box, h("h2", null, t("com.title")), h("p", { class: "sub" }, t("com.intro")), status, body);
  return async (r) => {
    report = r;
    const s = await shareStatus().catch(() => null);
    box.hidden = !s?.available;
    if (!s?.available) return;
    if (data) return render();
    // Quien comparte ya aceptó hablar con internet; los demás lo piden con el botón.
    if (s.enabled) return load();
    replace(body, h("button", { class: "btn secondary", onclick: () => void load() }, t("com.search")));
  };
}
