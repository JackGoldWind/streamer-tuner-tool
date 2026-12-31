import { h, replace } from "../dom";
import { formatDate, formatDuration, formatMetric, formatPct1, tf } from "../format";
import type { Verdict } from "../goals";
import { t } from "../i18n";
import { obsHistory, obsState, type InstalledGame, type ObsState, type Snapshot, type StreamReport } from "../ipc";
import { byRecent, isProgram, lastPlayed } from "../library";
import { droppedCounts, ObsWindow, skippedCounts } from "../obs-window";
import { onPrefs, prefs } from "../prefs";
import { obsOutputs } from "../session-checks";
import { measured, tips } from "../stream-history";
import type { SectionId } from "./shell";
import { cover, coverUrl } from "./covers";
import { tuned } from "./optimize";
import { installed, readPicks } from "./picker";

interface Hooks {
  go(to: SectionId): void;
  open(gameId: string): void;
  goal(): { fps: number; vr: boolean; state: Verdict["state"] };
}
const SHELF = 10;

/** Pantalla de inicio, en el estilo que eligió el usuario. */
export function mountHome(box: HTMLElement, hooks: Hooks): { refresh(): void; onSnapshot(s: Snapshot): void } {
  let games: InstalledGame[] | null = null;
  let failed = false;
  let last: StreamReport | null = null;
  let snap: Snapshot | null = null;
  let obs: ObsState = "not_running";
  let lost = new ObsWindow(60);
  let ticks = 0;

  const when = (g: InstalledGame): string | null => {
    const exe = readPicks()[g.id]?.exe;
    const at = exe ? tuned()[exe.toLowerCase()] : undefined;
    return at ? tf("home.tuned", { date: formatDate(at) }) : null;
  };
  const recent = () => byRecent(games ?? [], readPicks()).filter((g) => !isProgram(g.name));

  /** Cómo acabó el último directo, con lo primero que hay que mirar. */
  const lastStream = (): { title: string; text: string; bad: boolean } | null => {
    if (!last || !prefs().stream) return null;
    const [tip] = tips(last);
    const title = [formatDate(last.started), formatDuration(last.duration_s)].join(" · ");
    if (tip) return { title, text: t("hist.tip_" + tip), bad: true };
    return measured(last) ? { title, text: t("home.stream_ok"), bad: false } : null;
  };
  const row = (title: string, text: string, label: string, act: () => void, tone = "") =>
    h("div", { class: "todo" }, h("div", null, h("strong", null, title), h("div", { class: tone || "sub" }, text)), h("button", { class: "btn secondary", onclick: act }, label));

  const library = () => {
    const hero = lastPlayed(games ?? []);
    const stream = lastStream();
    const art = h("div", { class: "hero-art" });
    const banner = hero
      ? h("section", { class: "hero" }, art, h("div", { class: "hero-text" }, h("span", null, t("home.last_played")), h("h2", null, hero.name), h("p", null, when(hero) ?? t("home.hero_text")), h("button", { class: "btn big-btn", onclick: () => hooks.open(hero.id) }, t("home.hero_go"))))
      : h("section", { class: "hero" }, h("div", { class: "hero-text" }, h("h2", null, t(games || failed ? "home.first" : "lib.loading")), h("p", null, t("home.first_text")), h("button", { class: "btn big-btn", onclick: () => hooks.go("games") }, t("home.first_go"))));
    if (hero) {
      void coverUrl(hero.id, true).then((url) => {
        if (!url) return;
        art.style.backgroundImage = `url("${url}")`;
        banner.classList.add("with-art");
      });
    }
    return [
      h("div", { class: "home-top" }, h("h1", null, t("home.hello")), prefs().stream ? h("button", { class: "btn secondary", onclick: () => hooks.go("pre") }, t("pre.run")) : null),
      banner,
      h("div", { class: "home-top" }, h("h2", null, t("home.games")), h("button", { class: "link", onclick: () => hooks.go("games") }, games ? tf("home.all", { n: games.length }) : t("home.first_go"))),
      games?.length
        ? h("div", { class: "shelf" }, ...recent().slice(0, SHELF).map((g) => h("button", { class: "shelf-game", onclick: () => hooks.open(g.id) }, cover(g), h("span", null, g.name), h("span", { class: "sub" }, when(g) ?? ""))))
        : h("p", { class: "sub" }, t(failed ? "home.games_failed" : games ? "home.no_games" : "lib.loading")),
      stream ? h("h2", null, t("home.stream")) : null,
      stream ? row(stream.title, stream.text, t("home.stream_go"), () => hooks.go("streams"), stream.bad ? "missing" : "found") : null,
    ];
  };

  const guide = () => {
    const p = prefs();
    const choice = (id: string, act: () => void) => h("button", { class: "choice", onclick: act }, h("strong", null, t("home.g_" + id)), h("span", { class: "sub" }, t("home.gd_" + id)));
    const hero = lastPlayed(games ?? []);
    const stream = lastStream();
    const todo = [
      hero && !when(hero) ? row(hero.name, t("home.hero_text"), t("home.see"), () => hooks.open(hero.id)) : null,
      stream?.bad ? row(t("home.stream"), stream.text, t("home.see"), () => hooks.go("streams"), "missing") : null,
    ].filter((x) => x !== null);
    return [
      h("h1", { class: "ask" }, t("home.ask")),
      h("div", { class: "choices" }, choice("play", () => hooks.go("games")), p.stream ? choice("stream", () => hooks.go("pre")) : choice("watch", () => hooks.go("live")), p.vr ? choice("vr", () => hooks.go("headset")) : choice("pc", () => hooks.go("pc"))),
      h("h2", null, t("home.todo")),
      ...(todo.length ? todo : [h("p", { class: "sub" }, t("home.todo_none"))]),
    ];
  };

  const cockpit = () => {
    const [s, g, o] = [snap, snap?.gpu ?? null, snap?.obs ?? null];
    const goal = hooks.goal();
    const vram = g && g.vram_total_mb > 0 ? (g.vram_used_mb * 100) / g.vram_total_mb : null;
    const parts = [lost.pct(skippedCounts), lost.pct(droppedCounts)].filter((v): v is number => v !== null);
    const miss = parts.length ? Math.max(...parts) : null;
    const gauge = (key: string, value: string, note: string, pct: number | null, bad = false) =>
      h("div", { class: `gauge ${bad ? "bad" : ""}` }, h("span", { class: "sub" }, t(key)), h("b", { class: pct === null ? "na" : "" }, value), h("span", { class: "sub" }, note), h("div", { class: "bar" }, h("div", { class: "bar-fill", style: `width:${Math.min(100, Math.max(0, pct ?? 0))}%` })));
    const outputs = o ? obsOutputs(o) : [];
    const state = goal.state === "ok" ? "ok" : goal.state === "below" || goal.state === "stream" ? "alert" : "";
    const fps = s?.headset?.fps ?? s?.game_fps ?? null;
    return [
      h("div", { class: "home-top" }, h("h1", null, t(o?.streaming ? "home.on_air" : "home.off_air")), h("span", { class: `chip ${obs === "connected" ? "ok" : "warn"}` }, t("obs." + obs))),
      h("div", { class: `goal ${state}` }, h("div", { class: "goal-title" }, t(goal.vr && goal.state === "no_fps" ? "goal.s_no_vr" : "goal.s_" + goal.state)), h("button", { class: "link", onclick: () => hooks.go("pre") }, t("home.goal_go"))),
      h(
        "div",
        { class: "gauges" },
        gauge(s?.headset ? "tile.headset_fps" : "tile.game_fps", fps === null ? t("home.no_data") : String(Math.round(fps)), tf("rep.goal", { goal: goal.fps }), fps === null ? null : (fps * 100) / goal.fps, fps !== null && fps < goal.fps * 0.9),
        gauge("tile.gpu", g ? formatMetric(g.gpu_pct, "%") : t("home.no_data"), t(g ? (g.gpu_pct >= 95 ? "home.full" : "home.room") : "home.wait"), g?.gpu_pct ?? null, (g?.gpu_pct ?? 0) >= 95),
        gauge("tile.vram", vram === null ? t("home.no_data") : formatMetric(vram, "%"), t(vram === null ? "home.wait" : vram >= 90 ? "home.full" : "home.room"), vram, (vram ?? 0) >= 90),
        gauge("home.lost", miss === null ? t("home.no_data") : formatPct1(miss), t(miss === null ? "home.lost_wait" : miss > 1 ? "home.lost_bad" : "home.lost_ok"), miss, (miss ?? 0) > 1),
      ),
      h("h2", null, t("home.working")),
      o ? (outputs.length ? h("ul", { class: "env" }, ...outputs.map((id) => h("li", null, t("obs.out." + id)))) : h("p", { class: "sub" }, t("home.working_none"))) : h("p", { class: "sub" }, t("home.working_off")),
      h("div", { class: "check-actions" }, h("button", { class: "btn", onclick: () => hooks.go("pre") }, t("pre.run")), h("button", { class: "btn secondary", onclick: () => hooks.go("live") }, t("home.more"))),
    ];
  };

  const render = () => {
    const style = prefs().home;
    box.className = `home ${style}`;
    replace(box, ...(style === "guide" ? guide() : style === "cockpit" ? cockpit() : library()));
  };
  onPrefs(render);

  const load = async () => {
    void obsState().then((s) => (obs = s), () => undefined);
    const [g, h1] = await Promise.all([installed().catch(() => null), obsHistory().catch(() => [])]);
    [games, failed] = [g, g === null];
    // El que está en marcha aún no tiene resultado.
    last = h1.find((x) => x.end !== "live") ?? null;
    render();
  };
  return {
    refresh: () => void load(),
    onSnapshot(s) {
      snap = s;
      lost.push(s.obs);
      if (!s.obs) lost = new ObsWindow(60);
      if (prefs().home !== "cockpit" || box.offsetParent === null) return;
      if (ticks++ % 5 === 0) void obsState().then((x) => (obs = x), () => undefined);
      // Volver a dibujar quitaría el foco a quien usa el teclado.
      if (!box.contains(document.activeElement)) render();
    },
  };
}
