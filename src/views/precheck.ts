import { h, replace } from "../dom";
import { tf } from "../format";
import type { Profile, Verdict } from "../goals";
import { t } from "../i18n";
import { detectEnvironment, gameDvrState, obsReport, obsState, pcReport, runPrecheck, stutterStatus, type Snapshot } from "../ipc";
import { precheck, type Row } from "../precheck";
import type { ToolRow } from "../tools";
import { uploadMbps } from "./obs-plan";

interface Sources {
  go(tab: "live" | "obs"): void;
  goal(): { profile: Profile; state: Verdict["state"] };
  tools(): Promise<ToolRow[] | null>;
}

const CHIP = { bad: "bad", warn: "warn", info: "", ok: "ok" } as const;

/** Un botón que revisa lo necesario antes de empezar a transmitir. */
export function mountPrecheck(box: HTMLElement, src: Sources): { onSnapshot(s: Snapshot): void } {
  let last: Snapshot | null = null;
  const result = h("div", { role: "status" });
  const run = h("button", { class: "btn", onclick: () => void check() }, t("pre.run"));

  const line = (r: Row) => {
    const go = r.go;
    return h(
      "div",
      { class: "rec" },
      h("span", { class: `chip ${CHIP[r.level]}` }, t("pre.l_" + r.level)),
      h("span", null, tf("pre." + r.id, r.vars ?? {}), go && r.level !== "ok" ? " " : null, go && r.level !== "ok" ? h("button", { class: "link", onclick: () => src.go(go) }, t("pre.go_" + go)) : null),
    );
  };

  const check = async () => {
    run.disabled = true;
    replace(result, h("p", { class: "talk" }, t("pre.talk")));
    const none = () => null;
    const obs = await obsState().catch(() => "not_running" as const);
    const [audio, report, env, dvr, pc, heavy, stut] = await Promise.all([
      obs === "connected" ? runPrecheck().catch(none) : null,
      obsReport(last?.obs?.scene ?? null).catch(none),
      detectEnvironment().catch(none),
      gameDvrState().catch(none),
      pcReport().catch(none),
      src.tools().catch(none),
      stutterStatus().catch(none),
    ]);
    const g = last?.gpu;
    const { profile, state } = src.goal();
    const rows = precheck({
      obs,
      stats: last?.obs ?? null,
      audio,
      report,
      upload: uploadMbps(),
      // Stuttometer también da los FPS si vigila un juego.
      rtss: env ? env.rtss_running || (stut?.running === true && stut.report?.general !== true) : null,
      goal: { fps: profile.fps, state },
      vram: g && g.vram_total_mb > 0 ? (g.vram_used_mb * 100) / g.vram_total_mb : null,
      heavy: heavy?.map((r) => r.name) ?? null,
      dvr,
      pc,
    });
    const todo = rows.filter((r) => r.level !== "ok");
    const fine = rows.filter((r) => r.level === "ok");
    const bad = rows.some((r) => r.level === "bad");
    const n = todo.filter((r) => r.level !== "info").length;
    replace(
      result,
      h("div", { class: `goal ${bad ? "alert" : n > 0 ? "warn" : "ok"}` }, h("div", { class: "goal-title" }, bad ? t("pre.s_bad") : n > 0 ? tf("pre.s_warn", { n }) : t("pre.s_ok"))),
      ...todo.map(line),
      fine.length > 0 ? h("details", { open: todo.length === 0 }, h("summary", null, tf("pre.fine", { n: fine.length })), ...fine.map(line)) : null,
    );
    run.disabled = false;
    replace(run, t("pre.again"));
  };

  replace(box, h("h2", null, t("pre.title")), h("p", { class: "sub" }, t("pre.intro")), h("div", { class: "check-actions" }, run), result);
  return { onSnapshot: (s) => (last = s) };
}
