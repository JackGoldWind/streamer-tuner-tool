import { h, replace } from "../dom";
import { formatDate, tf } from "../format";
import { t } from "../i18n";
import { errorText, listSessions, nvidiaSet, nvidiaState, obsApplyPlan, obsReport, profileRemove, profileSave, profilesList, shareStatus, shareVote, type GameProfile, type GameSetup, type NvSetup, type NvState, type StreamPlan } from "../ipc";
import { described, lastResult, MODS, planNow, QUALITIES, UPSCALES, type Result } from "../profiles";
import { freeName } from "../mods";
import { meets } from "../nvidia";
import { toolName } from "../tools";
import { nvLine } from "../nvidia-text";
import { confirmNvidia } from "./nvidia";

/** "Altos · DLSS/FSR calidad · sin mods", con lo que falte dicho como tal. */
export function setupLine(s: GameSetup): string {
  const part = (k: string, v: string | null) => (v ? t(`gp.${k}_${v}`) : t("gp.unknown_" + k));
  return [part("quality", s.quality), part("upscale", s.upscale), s.framegen ? t("gp.framegen_on") : null, part("mods", s.mods)].filter(Boolean).join(" · ");
}
export const planLine = (p: StreamPlan) => `${p.height}p · ${p.fps} FPS · ${p.preset} · ${p.bitrate_kbps} kbps`;

const options = (kind: string, values: readonly string[]) => [h("option", { value: "" }, t("gp.pick")), ...values.map((v) => h("option", { value: v }, t(`gp.${kind}_${v}`)))];

const empty = (game: string): GameProfile => ({ id: "", name: "", game, stream: false, vr: false, setup: { quality: null, upscale: null, framegen: false, mods: null }, note: "", obs: null, from: null, vote: null });

export interface ProfilesView {
  reload(): Promise<void>;
  /** Perfiles de un juego. */
  of(game: string): GameProfile[];
}

/** «Tus perfiles»: cómo juegas a cada juego y cuántos FPS te dio la última prueba. */
export function mountProfiles(box: HTMLElement, hooks: { game(): string | null; test(p: GameProfile): void; changed(): void; nvidia(): void }): ProfilesView {
  let all: GameProfile[] = [];
  let results = new Map<string, Result | null>();
  let sharing = false;
  const message = h("div", { class: "msg", role: "status" });
  const list = h("div");
  const editor = h("div", { class: "goal" });
  editor.hidden = true;

  const say = (text: string, error = false) => replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
  const attempt = async (job: () => Promise<unknown>, done: string) => {
    try {
      await job();
      say(done);
      return true;
    } catch (e) {
      say(errorText(e), true);
      return false;
    }
  };

  const edit = (p: GameProfile) => {
    const name = h("input", { type: "text", id: "gp-name", placeholder: t("gp.name_hint"), value: p.name });
    name.maxLength = 60;
    const game = h("input", { type: "text", id: "gp-game", placeholder: t("games.manual_placeholder"), value: p.game });
    const use = h("select", { id: "gp-use" }, h("option", { value: "play" }, t("gp.use_play")), h("option", { value: "stream" }, t("gp.use_stream")));
    use.value = p.stream ? "stream" : "play";
    const vr = h("input", { type: "checkbox", id: "gp-vr", checked: p.vr });
    const quality = h("select", { id: "gp-quality" }, ...options("quality", QUALITIES));
    const upscale = h("select", { id: "gp-upscale" }, ...options("upscale", UPSCALES));
    const mods = h("select", { id: "gp-mods" }, ...options("mods", MODS));
    [quality.value, upscale.value, mods.value] = [p.setup.quality ?? "", p.setup.upscale ?? "", p.setup.mods ?? ""];
    const framegen = h("input", { type: "checkbox", id: "gp-framegen", checked: p.setup.framegen });
    const note = h("textarea", { id: "gp-note", rows: "2", placeholder: t("gp.note_hint") });
    note.value = p.note;
    note.maxLength = 600;
    let obs = p.obs;
    const obsLine = h("div");
    const paintObs = () => {
      obsLine.hidden = use.value !== "stream";
      const read = async () => {
        const plan = await obsReport(null).then(planNow, () => null);
        if (!plan) return say(t("gp.obs_cannot"), true);
        obs = plan;
        paintObs();
      };
      replace(
        obsLine,
        h("p", { class: "sub" }, obs ? tf("gp.obs_saved", { plan: planLine(obs) }) : t("gp.obs_none")),
        h(
          "div",
          { class: "check-actions" },
          h("button", { class: "btn secondary", onclick: () => void read() }, t("gp.obs_read")),
          obs ? h("button", { class: "link", onclick: () => ((obs = null), paintObs()) }, t("gp.obs_clear")) : null,
        ),
      );
    };
    use.addEventListener("change", paintObs);
    paintObs();
    let nvidia = p.nvidia ?? null;
    const nvidiaLine = h("div");
    const paintNvidia = () => {
      const read = async () => {
        if (!game.value.trim()) return say(t("gp.need_name"), true);
        await attempt(async () => (nvidia = (await nvidiaState(game.value.trim())).setup), "");
        paintNvidia();
      };
      replace(
        nvidiaLine,
        h("p", { class: "sub" }, nvidia ? tf("gp.nv_saved", { line: nvLine(nvidia) }) : t("gp.nv_none")),
        h(
          "div",
          { class: "check-actions" },
          h("button", { class: "btn secondary", onclick: () => void read() }, t("gp.nv_read")),
          nvidia ? h("button", { class: "link", onclick: () => ((nvidia = null), paintNvidia()) }, t("gp.obs_clear")) : null,
        ),
      );
    };
    paintNvidia();
    const save = async () => {
      if (!name.value.trim() || !game.value.trim()) return say(t("gp.need_name"), true);
      const next: GameProfile = {
        ...p,
        name: name.value,
        game: game.value.trim(),
        stream: use.value === "stream",
        vr: vr.checked,
        setup: { quality: quality.value || null, upscale: upscale.value || null, framegen: framegen.checked, mods: mods.value || null } as GameSetup,
        note: note.value,
        obs: use.value === "stream" ? obs : null,
        nvidia,
      };
      if (!(await attempt(() => profileSave(next), t("gp.saved")))) return;
      editor.hidden = true;
      await reload();
    };
    replace(
      editor,
      h("h3", null, t(p.id ? "gp.edit_title" : "gp.new_title")),
      h(
        "div",
        { class: "form" },
        h("label", { for: "gp-name" }, t("gp.name"), name),
        h("label", { for: "gp-game" }, t("gp.game"), game),
        h("label", { for: "gp-use" }, t("gp.use"), use),
        h("label", { class: "inline", for: "gp-vr" }, vr, t("com.vr")),
      ),
      h("p", { class: "sub" }, t("gp.setup_help")),
      h(
        "div",
        { class: "form" },
        h("label", { for: "gp-quality" }, t("gp.quality"), quality),
        h("label", { for: "gp-upscale" }, t("gp.upscale"), upscale),
        h("label", { for: "gp-mods" }, t("gp.mods"), mods),
        h("label", { class: "inline", for: "gp-framegen" }, framegen, t("gp.framegen")),
      ),
      h("label", { class: "stack", for: "gp-note" }, t("gp.note"), note),
      nvidiaLine,
      obsLine,
      h(
        "div",
        { class: "check-actions" },
        h("button", { class: "btn", onclick: () => void save() }, t("gp.save")),
        h("button", { class: "btn secondary", onclick: () => (editor.hidden = true) }, t("gp.cancel")),
      ),
    );
    editor.hidden = false;
    editor.scrollIntoView({ block: "center" });
    name.focus();
  };

  /** Se crea al momento, sin ajustes; sin juego elegido, hay que decir cuál. */
  const blank = async () => {
    const game = hooks.game();
    if (!game) return edit(empty(""));
    const name = freeName(t("gp.blank_name"), all.filter((p) => p.game === game.toLowerCase()).map((p) => p.name.toLowerCase()));
    if (await attempt(() => profileSave({ ...empty(game), name }), tf("gp.blanked", { name }))) await reload();
  };

  const remove = async (p: GameProfile) => {
    if (!window.confirm(tf("gp.remove_confirm", { name: p.name }))) return;
    if (await attempt(() => profileRemove(p.id), t("gp.removed"))) await reload();
  };
  const applyObs = async (p: GameProfile) => {
    if (!p.obs || !window.confirm(tf("gp.obs_confirm", { plan: planLine(p.obs) }))) return;
    await attempt(() => obsApplyPlan(p.obs as StreamPlan), t("plan.applied"));
  };
  const applyNvidia = async (p: GameProfile) => {
    let now: NvState | undefined;
    if (!p.nvidia || !(await attempt(async () => (now = await nvidiaState(p.game)), "")) || !now) return;
    if (meets(p.nvidia, now.setup)) return say(t("gp.nv_already"));
    if (!confirmNvidia(p.game, now, p.nvidia)) return;
    if (await attempt(() => nvidiaSet(p.game, p.nvidia as NvSetup), t("nv.done"))) hooks.nvidia();
  };
  const vote = async (p: GameProfile, ok: boolean) => {
    if (await attempt(() => shareVote(p.id, ok), t("gp.voted"))) await reload();
  };

  const opinion = (p: GameProfile, r: Result | null) => {
    if (!p.from) return null;
    if (!sharing) return h("div", { class: "sub" }, t("gp.vote_off"));
    if (!r) return h("div", { class: "sub" }, t("gp.vote_first"));
    const button = (ok: boolean) => h("button", { class: p.vote === ok ? "btn" : "btn secondary", "aria-pressed": String(p.vote === ok), onclick: () => void vote(p, ok) }, t(ok ? "gp.vote_yes" : "gp.vote_no"));
    return h("div", { class: "check-actions" }, h("span", { class: "sub" }, t("gp.vote_ask")), button(true), button(false));
  };

  const card = (p: GameProfile, best: boolean) => {
    const r = results.get(p.id) ?? null;
    const place = r?.screen ? `${r.screen[0]}×${r.screen[1]} · ` : "";
    return h(
      "div",
      { class: "profile" },
      h(
        "div",
        { class: "profile-main" },
        h("div", null, h("strong", null, p.name), " ", h("span", { class: "chip" }, t(p.stream ? "gp.use_stream" : "gp.use_play")), p.vr ? h("span", { class: "chip" }, "VR") : null, best ? h("span", { class: "chip ok" }, t("gp.best")) : null),
        h("div", { class: "sub" }, setupLine(p.setup)),
        p.obs ? h("div", { class: "sub" }, `OBS: ${planLine(p.obs)}`) : null,
        p.nvidia ? h("div", { class: "sub" }, `NVIDIA: ${nvLine(p.nvidia)}`) : null,
        p.note ? h("div", { class: "sub note-text" }, p.note) : null,
        p.from ? h("div", { class: "sub" }, t("gp.from")) : null,
        p.stream || described(p.setup) ? null : h("div", { class: "sub" }, t("gp.incomplete")),
      ),
      h(
        "div",
        { class: "profile-fps" },
        r ? h("div", { class: "big" }, `${Math.round(r.fps)} FPS`) : h("div", { class: "sub" }, t("gp.untested")),
        r?.low ? h("div", { class: "sub" }, tf("gp.low", { n: Math.round(r.low) })) : null,
        r ? h("div", { class: "sub" }, place + formatDate(r.when)) : null,
        r && r.streamOk !== null ? h("span", { class: `chip ${r.streamOk ? "ok" : "warn"}` }, t(r.streamOk ? "gp.stream_ok" : "gp.stream_bad")) : null,
      ),
      h(
        "div",
        { class: "check-actions profile-actions" },
        h("button", { class: "btn", onclick: () => hooks.test(p) }, t("gp.test")),
        p.obs ? h("button", { class: "btn secondary", onclick: () => void applyObs(p) }, t("gp.obs_use")) : null,
        p.nvidia ? h("button", { class: "btn secondary", onclick: () => void applyNvidia(p) }, t("gp.nv_use")) : null,
        h("button", { class: "link", onclick: () => edit(p) }, t("gp.edit")),
        h("button", { class: "link", onclick: () => void remove(p) }, t("gp.remove")),
        opinion(p, r),
      ),
    );
  };

  const render = () => {
    const mine = hooks.game()?.toLowerCase();
    const games = [...new Set(all.map((p) => p.game))].sort((a, b) => Number(b === mine) - Number(a === mine) || toolName(a).localeCompare(toolName(b)));
    replace(
      list,
      ...(games.length === 0 ? [h("p", null, t("gp.none"))] : []),
      ...games.flatMap((g) => {
        const here = all.filter((p) => p.game === g);
        const tested = here.filter((p) => results.get(p.id));
        // «Mejor» solo tiene sentido entre dos o más pruebas de la misma clase.
        const top = (stream: boolean) => {
          const same = tested.filter((p) => p.stream === stream && !p.vr).sort((a, b) => (results.get(b.id)?.fps ?? 0) - (results.get(a.id)?.fps ?? 0));
          return same.length > 1 ? same[0].id : null;
        };
        const best = [top(false), top(true)];
        return [h("h3", null, toolName(g)), ...here.map((p) => card(p, best.includes(p.id)))];
      }),
    );
  };

  const reload = async () => {
    try {
      all = await profilesList();
    } catch (e) {
      all = [];
      say(errorText(e), true);
    }
    sharing = await shareStatus().then((s) => s.available && s.enabled === true, () => false);
    const games = [...new Set(all.map((p) => p.game))];
    const found = await Promise.all(games.map((g) => listSessions(g).catch(() => [])));
    results = new Map(all.map((p) => [p.id, lastResult(p, found[games.indexOf(p.game)])]));
    render();
    hooks.changed();
  };

  replace(
    box,
    h("h2", null, t("gp.title")),
    h("p", { class: "sub" }, t("gp.intro")),
    message,
    h("div", { class: "row" }, h("button", { class: "btn secondary", onclick: () => edit(empty(hooks.game() ?? "")) }, t("gp.new")), h("button", { class: "btn secondary", onclick: () => void blank() }, t("gp.blank"))),
    editor,
    list,
  );
  void reload();
  return { reload, of: (game) => all.filter((p) => p.game === game.toLowerCase()) };
}
