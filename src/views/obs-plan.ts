import { h, replace } from "../dom";
import { formatEvidence, tf } from "../format";
import { t } from "../i18n";
import type { ObsReport, StreamPlan } from "../ipc";
import { hardwareOf, hasAv1, presetFor } from "../obs-logic";
import { HEIGHTS, makePlan, type Answers, type Platform, type Priority } from "../stream-plan";

const KEY = "obs-plan";
const PLATFORMS: Platform[] = ["twitch", "youtube", "kick"];
const DEFAULTS: Answers = { platforms: ["twitch"], height: "auto", fps: "auto", upload: null, priority: "balanced", vr: true, vertical: true };

function loadAnswers(): Answers {
  try {
    return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Answers>) };
  } catch {
    return DEFAULTS;
  }
}

const answers = loadAnswers();

function remember(): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(answers));
  } catch {
    // Sin almacenamiento solo se pierden las respuestas al cerrar.
  }
}

/** La meta de juego elegida en Inicio también manda en los ajustes que se aconsejan para OBS. */
export function usePriority(priority: Priority, vr: boolean): void {
  answers.priority = priority;
  answers.vr = vr;
  remember();
}

/** Subida que puso el usuario, en Mbps; `null` si no la sabe. */
export const uploadMbps = (): number | null => answers.upload;

/** Preguntas sobre cómo se quiere transmitir y ajustes aconsejados. */
export function mountPlan(box: HTMLElement, apply: (p: StreamPlan) => void): (r: ObsReport) => void {
  let report: ObsReport | null = null;
  const a = answers;
  const result = h("div", { role: "status" });

  const changed = () => {
    remember();
    renderResult();
  };

  const check = (id: string, label: string, on: boolean, set: (v: boolean) => void) => {
    const input = h("input", { type: "checkbox", id, checked: on });
    input.addEventListener("change", () => {
      set(input.checked);
      changed();
    });
    return h("label", { class: "inline", for: id }, input, label);
  };
  const select = (id: string, label: string, options: [string, string][], value: string, set: (v: string) => void) => {
    const el = h("select", { id }, ...options.map(([v, text]) => h("option", { value: v }, text)));
    el.value = value;
    el.addEventListener("change", () => {
      set(el.value);
      changed();
    });
    return h("label", { for: id }, label, el);
  };

  const renderForm = (r: ObsReport) => {
    const canvas = r.video?.base[1] ?? 1080;
    const upload = h("input", { type: "number", id: "plan-upload", min: "1", max: "2000", step: "1", placeholder: t("plan.upload_hint"), value: a.upload == null ? "" : String(a.upload) });
    upload.addEventListener("input", () => {
      const n = Number(upload.value);
      a.upload = upload.value !== "" && Number.isFinite(n) && n > 0 ? n : null;
      changed();
    });
    const hasVertical = r.encodes.some((e) => e.target === "vertical" && e.editable);
    replace(
      box,
      h("h2", null, t("plan.title")),
      h("p", { class: "sub" }, t("plan.intro")),
      h("h3", null, t("plan.where")),
      h(
        "div",
        { class: "check-actions" },
        ...PLATFORMS.map((p) =>
          check(`plan-${p}`, t("plan.p_" + p), a.platforms.includes(p), (on) => {
            a.platforms = PLATFORMS.filter((x) => (x === p ? on : a.platforms.includes(x)));
          }),
        ),
        hasVertical ? check("plan-vertical", t("plan.vertical"), a.vertical, (on) => (a.vertical = on)) : null,
      ),
      h("h3", null, t("plan.how")),
      h(
        "div",
        { class: "form" },
        select(
          "plan-height",
          t("plan.height"),
          [["auto", t("plan.auto")], ...HEIGHTS.filter((x) => x <= canvas).map((x): [string, string] => [String(x), `${x}p`])],
          String(a.height),
          (v) => (a.height = v === "auto" ? "auto" : Number(v)),
        ),
        select(
          "plan-fps",
          "FPS",
          [["auto", t("plan.auto")], ["60", "60"], ["30", "30"]],
          String(a.fps),
          (v) => (a.fps = v === "auto" ? "auto" : v === "30" ? 30 : 60),
        ),
        select(
          "plan-priority",
          t("plan.priority"),
          (["fluid", "balanced", "quality"] as Priority[]).map((p): [string, string] => [p, t("plan.pr_" + p)]),
          a.priority,
          (v) => (a.priority = v as Priority),
        ),
        h("label", { for: "plan-upload" }, t("plan.upload"), upload),
      ),
      check("plan-vr", t("plan.vr"), a.vr, (on) => (a.vr = on)),
      result,
    );
  };

  const renderResult = () => {
    const r = report;
    if (!r) return;
    const main = r.encodes.find((e) => e.target === "main");
    const vert = r.encodes.find((e) => e.target === "vertical" && e.editable);
    if (a.platforms.length === 0) return replace(result, h("p", { class: "alert-text" }, t("plan.pick_one")));
    const p = makePlan(
      { ...a, vertical: a.vertical && vert !== undefined },
      {
        canvasHeight: r.video?.base[1] ?? 1080,
        bitrate: main?.bitrate_kbps ?? null,
        verticalSends: Math.max(1, vert?.sends ?? 1),
        verticalBitrate: vert?.bitrate_kbps ?? null,
      },
    );
    const na = t("metric.na");
    const kbps = (v: number | null | undefined) => (v == null ? na : `${v} kbps`);
    const line = (label: string, now: string, next: string) =>
      h("tr", null, h("th", null, label), h("td", null, now), h("td", { class: now === next ? "" : "found" }, next));
    const hw = hardwareOf(r.available, main?.family)[0];
    const canApply = main?.editable === true && r.video !== null && hw !== undefined;
    const preset = (nvenc: string) => presetFor(hw ?? "nvenc", nvenc);
    // AV1 solo compensa si todo va a YouTube: las demás plataformas piden H.264.
    const av1 = a.platforms.length === 1 && a.platforms[0] === "youtube" && hasAv1(r.available) && !main?.encoder.includes("av1");
    const go = () =>
      hw &&
      apply({
        encoder: hw,
        height: p.height,
        fps: p.fps,
        preset: preset(p.preset),
        bitrate_kbps: p.bitrate,
        tune: p.tune,
        vertical: p.vertical && { preset: preset(p.vertical.preset), bitrate_kbps: p.vertical.bitrate },
      });
    replace(
      result,
      h("h3", null, t("plan.result")),
      h(
        "table",
        { class: "roles" },
        h("thead", null, h("tr", null, h("th", null, ""), h("th", null, t("plan.now")), h("th", null, t("plan.advised")))),
        h(
          "tbody",
          null,
          line(t("plan.r_video"), r.video ? `${r.video.output[1]}p · ${r.video.fps ?? na} FPS` : na, `${p.height}p · ${p.fps} FPS`),
          line(t("obsc.bitrate"), kbps(main?.bitrate_kbps), kbps(p.bitrate)),
          line(t("obsc.preset"), main?.preset ?? na, preset(p.preset)),
          p.vertical ? line(t("plan.r_vertical"), `${vert?.preset ?? na} · ${kbps(vert?.bitrate_kbps)}`, `${preset(p.vertical.preset)} · ${kbps(p.vertical.bitrate)}`) : null,
        ),
      ),
      h("p", null, tf("plan.upload_need", { v: formatEvidence(p.totalMbps.toFixed(1)), need: p.needMbps })),
      h("p", { class: "sub" }, t("plan.free_quality")),
      h("ul", { class: "env" }, ...[...p.notes, ...(av1 ? [{ id: "av1", vars: undefined }] : [])].map((n) => h("li", null, tf("plan.n_" + n.id, n.vars ?? {})))),
      canApply ? null : h("p", { class: "sub" }, t("plan.cannot_apply")),
      r.obs_running ? h("p", { class: "alert-text" }, t("obsc.close_obs")) : null,
      h("button", { class: "btn", onclick: go, disabled: !canApply || r.obs_running || !p.fits }, t("plan.apply")),
    );
  };

  return (r) => {
    report = r;
    renderForm(r);
    renderResult();
  };
}
