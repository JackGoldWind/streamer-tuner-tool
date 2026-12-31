import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { detectEnvironment, pcReport } from "../ipc";
import { prefs, setPrefs } from "../prefs";
import { installed } from "./picker";

const STEPS = 3;

/** Tres preguntas al abrir la app por primera vez. `goal` guarda la meta elegida; sin elegir, no cambia. */
export function mountWelcome(box: HTMLElement, goal: { now(): string; set(id: string): void }): { open(): void } {
  let step = 0;
  let use = { stream: true, vr: false };
  let picked: string | null = null;
  const facts = h("div", { class: "facts" });

  const look = async () => {
    const line = (key: string, value: string | null | undefined, good = false) => h("div", null, h("span", { class: "sub" }, t("wel." + key)), h("strong", { class: good ? "found" : "" }, value || t("metric.na")));
    replace(facts, h("p", { class: "sub" }, t("wel.looking")));
    const [pc, env, games] = await Promise.all([pcReport().catch(() => null), detectEnvironment().catch(() => null), installed().catch(() => null)]);
    replace(
      facts,
      line("gpu", pc?.info.gpu ?? env?.gpu_name),
      line("cpu", pc?.info.cpu),
      line("ram", pc?.info.ram_gb ? `${Math.round(pc.info.ram_gb)} GB` : null),
      use.stream ? line("obs", env && t(env.obs_installed ? "wel.found" : "wel.missing"), env?.obs_installed) : null,
      line("games", games && String(games.length)),
    );
  };

  const close = () => {
    setPrefs({ met: true });
    box.hidden = true;
  };
  const finish = () => {
    setPrefs({ ...use, met: true });
    if (picked && picked !== goal.now()) goal.set(picked);
    box.hidden = true;
  };
  const card = (name: string, text: string, on: boolean, act: () => void) => h("button", { class: "choice", "aria-pressed": String(on), onclick: () => (act(), render()) }, h("strong", null, name), h("span", { class: "sub" }, text));

  const body = (): (HTMLElement | null)[] => {
    if (step === 0) {
      const any = use.stream || use.vr;
      return [
        h("h1", null, t("wel.use")),
        h("p", { class: "sub" }, t("wel.use_text")),
        h(
          "div",
          { class: "choices" },
          card(t("wel.play"), t("wel.play_text"), !any, () => (use = { stream: false, vr: false })),
          card(t("wel.stream"), t("wel.stream_text"), use.stream, () => (use = { ...use, stream: !use.stream })),
          card(t("wel.vr"), t("wel.vr_text"), use.vr, () => (use = { ...use, vr: !use.vr })),
        ),
      ];
    }
    if (step === 1) return [h("h1", null, t("wel.pc")), h("p", { class: "sub" }, t("wel.pc_text")), facts];
    const goals = ["story", "balanced", "smooth"];
    const now = picked ?? goal.now();
    return [
      h("h1", null, t("wel.goal")),
      h("p", { class: "sub" }, t("wel.goal_text")),
      h("div", { class: "choices" }, ...goals.map((id, i) => card(t("wel.g_" + id), tf("wel.g_text", { n: [60, 90, 120][i] }), id === now, () => (picked = id)))),
      goals.includes(now) ? null : h("p", { class: "sub" }, t("wel.goal_own")),
    ];
  };
  const render = () => {
    const move = (by: number) => {
      step += by;
      if (step === 1 && by > 0) void look();
      render();
      box.querySelector<HTMLElement>("h1")?.focus();
    };
    replace(
      box,
      h(
        "div",
        { class: "welcome-in" },
        h("div", { class: "steps", role: "img", "aria-label": tf("wel.step", { n: step + 1, m: STEPS }) }, ...Array.from({ length: STEPS }, (_, i) => h("i", { class: i <= step ? "on" : "" }))),
        ...body(),
        h(
          "div",
          { class: "home-top" },
          step === 0 ? h("button", { class: "btn secondary", onclick: close }, t("wel.skip")) : h("button", { class: "btn secondary", onclick: () => move(-1) }, t("wel.back")),
          h("button", { class: "btn big-btn", onclick: () => (step === STEPS - 1 ? finish() : move(1)) }, t(step === STEPS - 1 ? "wel.end" : "wel.next")),
        ),
      ),
    );
    box.querySelector("h1")?.setAttribute("tabindex", "-1");
  };
  return {
    open() {
      [step, picked] = [0, null];
      const p = prefs();
      use = { stream: p.stream, vr: p.vr };
      box.hidden = false;
      render();
    },
  };
}
