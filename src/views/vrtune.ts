import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, vrDebugTool, vrTune, vrTuneBack, vrTuneSet, type VrSetting, type VrTune } from "../ipc";
import { VR_PRESETS, vrChanges, vrPreset } from "../vr-tune";

const HZ = "steamvr.preferredRefreshRate";
const MANUAL = "steamvr.supersampleManualOverride";
const SCALE = "steamvr.supersampleScale";
const AUTO_BAND = "driver_vrlink.automaticBandwidth";
const BAND = "driver_vrlink.targetBandwidth";
const SHARP = "driver_vrlink.useSharpening";
const SHARPNESS = "driver_vrlink.sharpeningStrength";
const AUTO = "auto";

/** Ajustes de SteamVR, de Steam Link y resolución de cada juego de VR. */
export function mountVrTune(root: HTMLElement): { refresh(): Promise<void> } {
  const status = h("div", { class: "msg", role: "status" });
  const body = h("div");
  let state: VrTune | null = null;
  let draft: Record<string, number> = {};
  let busy = false;
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const run = async (job: () => Promise<VrTune>, done: string) => {
    if (busy) return;
    busy = true;
    render();
    try {
      state = await job();
      draft = {};
      say(done);
    } catch (e) {
      say(errorText(e), true);
    }
    busy = false;
    render();
  };
  const now = (id: string) => draft[id] ?? state?.settings.find((s) => s.id === id)?.value ?? state?.games.find((g) => g.id === id)?.scale ?? 0;
  const put = (values: Record<string, number>) => {
    draft = { ...draft, ...values };
    render();
  };
  const pct = (v: number) => `${Math.round(v * 100)} %`;

  /** Una fila: nombre, explicación y su control. */
  const row = (id: string, control: HTMLElement, touched: boolean) =>
    h("div", { class: "tune-row" }, h("label", { for: "vrt-" + id }, t("vrt." + id), touched ? h("span", { class: "chip warn" }, t("vrt.pending")) : null, h("div", { class: "sub" }, t("vrt.h_" + id))), control);
  const select = (id: string, options: [string, string][], value: string, change: (v: string) => void) => {
    const el = h("select", { id: "vrt-" + id, disabled: busy || state?.running }, ...options.map(([v, text]) => h("option", { value: v }, text)));
    if (!options.some((o) => o[0] === value)) el.prepend(h("option", { value }, value));
    el.value = value;
    el.addEventListener("change", () => change(el.value));
    return el;
  };
  const onOff = (id: string) => row(id, select(id, [["1", t("vrt.on")], ["0", t("vrt.off")]], String(now(id)), (v) => put({ [id]: Number(v) })), id in vrChanges(state as VrTune, draft));
  const steps = (from: number, to: number, by: number) => Array.from({ length: Math.round((to - from) / by) + 1 }, (_, i) => Math.round((from + i * by) * 100) / 100);
  const pick = (s: VrSetting, list: number[], text: (n: number) => string) => {
    const all = [...new Set([...list, now(s.id)])].sort((a, b) => a - b);
    return row(s.id, select(s.id, all.map((n) => [String(n), text(n)]), String(now(s.id)), (v) => put({ [s.id]: Number(v) })), s.id in vrChanges(state as VrTune, draft));
  };

  const render = () => {
    const s = state;
    if (!s) return;
    const changes = vrChanges(s, draft);
    const n = Object.keys(changes).length;
    const one = (id: string) => s.settings.find((x) => x.id === id) as VrSetting;
    const scale = now(MANUAL) ? String(now(SCALE)) : AUTO;
    const scales = [...new Set([...steps(0.5, 2, 0.1), now(SCALE)])].sort((a, b) => a - b);
    const undo = s.settings.some((x) => x.changed) || s.games.some((g) => g.changed);
    replace(
      body,
      h(
        "div",
        { class: "card" },
        h("h2", null, t("vrt.title")),
        h("p", { class: "sub" }, t("vrt.intro")),
        s.running ? h("p", { class: "missing" }, t("vrt.close")) : null,
        h("h3", null, t("vrt.presets")),
        h("div", { class: "check-actions" }, ...VR_PRESETS.map((p) => h("button", { class: "btn secondary", title: t("vrt.pd_" + p), disabled: busy || s.running, onclick: () => put(vrPreset(p, s)) }, t("vrt.p_" + p)))),
        h("p", { class: "sub" }, t("vrt.presets_note")),
        h("h3", null, t("vrt.image")),
        pick(one(HZ), s.refresh, (v) => `${v} Hz`),
        row(
          SCALE,
          select(SCALE, [[AUTO, s.auto_scale ? tf("vrt.auto_now", { n: pct(s.auto_scale) }) : t("vrt.auto")], ...scales.map((v): [string, string] => [String(v), pct(v)])], scale, (v) => put(v === AUTO ? { [MANUAL]: 0 } : { [MANUAL]: 1, [SCALE]: Number(v) })),
          MANUAL in changes || SCALE in changes,
        ),
        onOff("steamvr.motionSmoothing"),
        onOff("steamvr.allowSupersampleFiltering"),
        onOff("steamvr.enableHomeApp"),
        onOff("steamvr.showMirrorView"),
        h("h3", null, t("vrt.link")),
        h("p", { class: "sub" }, t("vrt.link_note")),
        onOff(AUTO_BAND),
        now(AUTO_BAND) ? null : pick(one(BAND), steps(50, 350, 25), (v) => `${v} Mbps`),
        onOff("driver_vrlink.10bit"),
        onOff(SHARP),
        now(SHARP) ? pick(one(SHARPNESS), steps(0.1, 1, 0.1), pct) : null,
      ),
      s.games.length
        ? h(
            "div",
            { class: "card" },
            h("h3", null, t("vrt.games")),
            h("p", { class: "sub" }, t("vrt.games_note")),
            ...s.games.map((g) => h("div", { class: "tune-row" }, h("label", { for: "vrt-" + g.id }, g.name, g.id in changes ? h("span", { class: "chip warn" }, t("vrt.pending")) : null), select(g.id, [...new Set([...steps(50, 200, 10), now(g.id)])].sort((a, b) => a - b).map((v) => [String(v), `${v} %`]), String(now(g.id)), (v) => put({ [g.id]: Number(v) })))),
          )
        : null,
      s.debug_tool ? h("div", { class: "card" }, h("h3", null, t("vrt.meta")), h("p", null, t("vrt.meta_note")), h("button", { class: "btn secondary", onclick: () => void vrDebugTool().catch((e) => say(errorText(e), true)) }, t("vrt.meta_open"))) : null,
      h(
        "div",
        { class: "tune-foot" },
        n ? h("button", { class: "btn", disabled: busy || s.running, onclick: () => void run(() => vrTuneSet(changes), t("vrt.done")) }, tf("vrt.apply", { n })) : null,
        n ? h("button", { class: "btn secondary", disabled: busy, onclick: () => { draft = {}; render(); } }, t("vrt.discard")) : null,
        undo ? h("button", { class: "btn secondary", disabled: busy || s.running, onclick: () => void run(vrTuneBack, t("vrt.undone")) }, t("vrt.undo")) : null,
        h("button", { class: "link", disabled: busy, onclick: () => void refresh() }, t("vrt.reload")),
      ),
    );
  };
  const refresh = async () => {
    try {
      state = await vrTune();
      render();
    } catch (e) {
      state = null;
      replace(body, h("div", { class: "card" }, h("h2", null, t("vrt.title")), h("p", null, errorText(e)), h("button", { class: "btn secondary", onclick: () => void refresh() }, t("vrt.reload"))));
    }
  };
  replace(root, body, status);
  return { refresh };
}
