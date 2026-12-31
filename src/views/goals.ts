import { h, replace } from "../dom";
import { tf } from "../format";
import { allProfiles, BUILT_IN, currentProfile, evenPacing, FPS_RANGE, judge, parseStore, validFps, type GoalStore, type Profile, type Sample, type Verdict } from "../goals";
import { t } from "../i18n";
import { getGame, type Snapshot } from "../ipc";
import { ObsWindow, renderCounts, skippedCounts } from "../obs-window";
import type { Priority } from "../stream-plan";
import { usePriority } from "./obs-plan";

const KEY = "goals";
const WINDOW_S = 60;

const label = (p: Profile) => `${p.name || t("goal.n_" + p.id)} · ${p.fps} FPS`;

/** Meta de FPS y si se está cumpliendo ahora mismo. `go` lleva a otra pestaña. */
export function mountGoals(box: HTMLElement, go: (tab: "live" | "obs") => void): { onSnapshot(s: Snapshot): void; refresh(): Promise<void>; profile(): Profile; state(): Verdict["state"]; choose(id: string): void } {
  let store: GoalStore = parseStore(localStorage.getItem(KEY));
  let game: string | null = null;
  let samples: Sample[] = [];
  let streamFps = 0;
  let obsWindow = new ObsWindow(WINDOW_S);
  const now = () => currentProfile(store, game);

  const restart = () => {
    samples = [];
    obsWindow = new ObsWindow(WINDOW_S);
  };
  const save = () => {
    try {
      localStorage.setItem(KEY, JSON.stringify(store));
    } catch {
      // Sin almacenamiento la meta solo dura hasta cerrar.
    }
    const p = now();
    usePriority(p.priority, p.vr);
    restart();
    renderPicker();
    renderVerdict();
  };

  const picker = h("div");
  const verdict = h("div", { role: "status" });
  const editor = h("div");
  editor.hidden = true;

  const renderPicker = () => {
    const p = now();
    const select = h("select", { id: "goal-profile" }, ...allProfiles(store).map((x) => h("option", { value: x.id }, label(x))));
    select.value = p.id;
    const own = !!game && store.byGame[game.toLowerCase()] !== undefined;
    select.addEventListener("change", () => {
      if (own && game) store.byGame[game.toLowerCase()] = select.value;
      else store.selected = select.value;
      save();
    });
    const only = h("input", { type: "checkbox", checked: own });
    only.addEventListener("change", () => {
      if (!game) return;
      if (only.checked) store.byGame[game.toLowerCase()] = p.id;
      else delete store.byGame[game.toLowerCase()];
      save();
    });
    const remove = () => {
      if (!window.confirm(tf("goal.remove_confirm", { name: p.name }))) return;
      store = parseStore(JSON.stringify({ ...store, custom: store.custom.filter((x) => x.id !== p.id) }));
      save();
    };
    replace(
      picker,
      h(
        "div",
        { class: "form" },
        h("label", { for: "goal-profile" }, t("goal.pick"), select),
        h("button", { class: "btn secondary", onclick: () => (editor.hidden = !editor.hidden) }, t("goal.new")),
        BUILT_IN.some((x) => x.id === p.id) ? null : h("button", { class: "btn secondary", onclick: remove }, t("goal.remove")),
      ),
      h("p", { class: "sub" }, `${t("goal.d_" + p.priority)}${p.vr ? " " + t("goal.d_vr") : ""}`),
      game
        ? h("label", { class: "inline" }, only, tf("goal.only", { game }))
        : h("p", { class: "sub" }, t("goal.no_game"), " ", h("button", { class: "link", onclick: () => go("live") }, t("goal.pick_game"))),
    );
  };

  const buildEditor = () => {
    const name = h("input", { type: "text", id: "goal-name", placeholder: t("goal.name_hint") });
    name.maxLength = 40;
    const fps = h("input", { type: "number", id: "goal-fps", min: String(FPS_RANGE[0]), max: String(FPS_RANGE[1]), step: "1", value: "60" });
    const priority = h("select", { id: "goal-priority" }, ...(["fluid", "balanced", "quality"] as const).map((v) => h("option", { value: v }, t("plan.pr_" + v))));
    priority.value = "balanced";
    const vr = h("input", { type: "checkbox" });
    const error = h("div", { class: "alert-text", role: "alert" });
    const add = () => {
      const p: Profile = { id: `c${Date.now()}`, name: name.value.trim(), fps: Number(fps.value), priority: priority.value as Priority, vr: vr.checked };
      if (!p.name || !validFps(p.fps)) return replace(error, tf("goal.bad", { min: FPS_RANGE[0], max: FPS_RANGE[1] }));
      replace(error);
      store.custom.push(p);
      if (game && store.byGame[game.toLowerCase()] !== undefined) store.byGame[game.toLowerCase()] = p.id;
      else store.selected = p.id;
      name.value = "";
      editor.hidden = true;
      save();
    };
    replace(
      editor,
      h(
        "div",
        { class: "form" },
        h("label", { for: "goal-name" }, t("goal.name"), name),
        h("label", { for: "goal-fps" }, "FPS", fps),
        h("label", { for: "goal-priority" }, t("plan.priority"), priority),
        h("label", { class: "inline" }, vr, t("goal.vr")),
        h("button", { class: "btn", onclick: add }, t("goal.save")),
      ),
      error,
    );
  };

  const verdictNow = () => judge(samples, now().fps, { lag: obsWindow.pct(renderCounts), skipped: obsWindow.pct(skippedCounts) });
  const renderVerdict = () => {
    const p = now();
    const v = verdictNow();
    const known = v.state !== "no_fps" && v.state !== "wait";
    const css = v.state === "ok" ? "ok" : known ? "alert" : "";
    replace(
      verdict,
      h(
        "div",
        { class: `goal ${css}` },
        h("div", { class: "goal-title" }, t(v.state === "no_fps" && p.vr ? "goal.s_no_vr" : "goal.s_" + v.state)),
        known ? h("div", { class: `bar ${v.state === "ok" ? "" : "alert"}` }, h("div", { class: "bar-fill", style: `width:${Math.round(v.hit)}%` })) : null,
        known ? h("div", { class: "sub" }, tf("goal.numbers", { goal: p.fps, avg: `${Math.round(v.avg)} FPS`, low: `${Math.round(v.low)} FPS`, hit: Math.round(v.hit) })) : null,
      ),
      ...v.tips.map((id) => h("div", { class: "rec" }, h("span", { class: "chip warn" }, t("goal.do")), h("span", null, tf("goal.t_" + id, { goal: p.fps })))),
      !p.vr && streamFps > 0 && !evenPacing(p.fps, streamFps) ? h("p", { class: "sub" }, tf("goal.pacing", { goal: p.fps, stream: streamFps, even: Math.max(1, Math.round(p.fps / streamFps)) * streamFps })) : null,
      known && v.state !== "ok"
        ? h("div", { class: "check-actions" }, h("button", { class: "btn secondary", onclick: () => go("obs") }, t("goal.go_obs")), h("button", { class: "btn secondary", onclick: () => go("live") }, t("goal.go_stutter")))
        : null,
    );
  };

  const refresh = async () => {
    const g = await getGame().catch(() => null);
    if (g !== game) {
      game = g;
      restart();
      renderPicker();
    }
    renderVerdict();
  };

  buildEditor();
  replace(box, h("h2", null, t("goal.title")), h("p", { class: "sub" }, t("goal.intro")), picker, editor, verdict);
  renderPicker();
  renderVerdict();

  let ticks = 0;
  return {
    refresh,
    /** Meta general; la propia de cada juego no cambia. */
    choose(id) {
      store.selected = id;
      save();
    },
    profile: now,
    state: () => verdictNow().state,
    onSnapshot(s) {
      const g = s.gpu;
      samples.push({
        fps: now().vr ? (s.headset?.fps ?? null) : s.game_fps,
        gpu: g?.gpu_pct ?? null,
        vram: g && g.vram_total_mb > 0 ? (g.vram_used_mb * 100) / g.vram_total_mb : null,
        core: s.system?.cpu_core_pct ?? null,
      });
      samples = samples.slice(-WINDOW_S);
      obsWindow.push(s.obs);
      streamFps = s.obs ? Math.round(s.obs.output_fps) : 0;
      if (box.offsetParent !== null && ++ticks % 3 === 0) renderVerdict();
    },
  };
}
