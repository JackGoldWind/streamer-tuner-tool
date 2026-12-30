import { h, replace } from "../dom";
import { formatDate, formatDuration, formatEvidence, formatMetric, formatMs, formatPct1, tf } from "../format";
import { t } from "../i18n";
import {
  errorText,
  obsApply,
  obsApplyPlan,
  obsBackup,
  obsBackups,
  obsReport,
  obsRestore,
  type Encode,
  type Finding,
  type ObsBackup,
  type ObsReport,
  type Snapshot,
} from "../ipc";
import { editableFamilies, hardwareOf, initialPreset, PRESETS, recommended, SceneCosts, type Editable } from "../obs-logic";
import { mountGameDvr } from "./gamedvr";
import { mountGroups } from "./obs-groups";
import { mountStreamHistory } from "./stream-history";
import { mountMeasure } from "./obs-measure";
import { mountProfile } from "./obs-profile";
import { mountCommunity } from "./community";
import { mountPlan } from "./obs-plan";
import { mountSaved } from "./obs-saved";
import { mountTrial } from "./obs-trial";
import { mountTune } from "./obs-tune";

const targetName = (e: Encode) =>
  e.target.startsWith("multi:") ? tf("obsc.target.multi", { name: e.name }) : t("obsc.target." + e.target);

function findingText(f: Finding): string {
  if (f.id === "upload") {
    const [total, need] = f.value.split("|");
    return tf("obsf.upload", { v: formatEvidence(total), need });
  }
  return tf("obsf." + f.id, { v: f.value });
}

export function mountObs(root: HTMLElement): {
  onSnapshot(s: Snapshot): void;
  refresh(): void;
  onTestDone(): void;
  onTestError(code: string): void;
} {
  const message = h("div", { class: "msg", role: "status" });
  const stateBox = h("div", { class: "card" });
  const codecBox = h("div", { class: "card" });
  const backupBox = h("div", { class: "card" });
  const sourceBox = h("div", { class: "card" });
  const costBox = h("div", { class: "card" });
  const planBox = h("div", { class: "card" });
  const measureBox = h("div", { class: "card" });
  const profileBox = h("div", { class: "card" });
  mountProfile(profileBox);
  const dvrBox = h("div", { class: "card" });
  const trialBox = h("div", { class: "card" });
  const compareBox = h("div", { class: "card" });
  const show = (el: HTMLElement) => () => el.scrollIntoView({ behavior: "smooth", block: "start" });
  const trial = mountTrial(trialBox, compareBox, { measure: show(profileBox), plan: show(planBox), backups: show(backupBox) });
  const measure = mountMeasure(measureBox);
  const dvr = mountGameDvr(dvrBox);
  const plan = mountPlan(planBox, (p) => void run(() => obsApplyPlan(p), t("plan.applied")));
  const comBox = h("div", { class: "card" });
  const others = mountCommunity(comBox, (p) => void run(() => obsApplyPlan(p), t("plan.applied")));
  const savedBox = h("div", { class: "card" });
  const tuneBox = h("div", { class: "card" });
  const saved = mountSaved(savedBox, (job, done) => run(job, done));
  const tune = mountTune(tuneBox, (job, done) => run(job, done), () => void load());
  const historyBox = h("div", { class: "card" });
  const history = mountStreamHistory(historyBox);
  const groupBox = h("div", { class: "card" });
  const groups = mountGroups(groupBox);
  const costs = new SceneCosts();
  let scene: string | null = null;
  let ticks = 0;
  let busy = false;

  const say = (text: string, error = false) =>
    replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  /** Una sola operación a la vez; al terminar se relee todo. */
  const run = async (job: () => Promise<unknown>, done: string) => {
    if (busy) return;
    busy = true;
    say(t("obsc.working"));
    try {
      trial.quiet();
      await job();
      trial.quiet();
      say(done);
    } catch (e) {
      say(errorText(e), true);
    }
    busy = false;
    await load();
    message.scrollIntoView({ block: "center" });
  };

  const renderState = (r: ObsReport) =>
    replace(
      stateBox,
      h("h2", null, t("obsc.state")),
      h("p", { class: "sub" }, tf("obsc.profile", { name: r.profile })),
      ...(r.findings.length === 0
        ? [h("p", null, t("obsc.no_findings"))]
        : r.findings.map((f) =>
            h(
              "div",
              { class: "rec" },
              h("span", { class: `chip ${f.level === "warn" ? "warn" : ""}` }, t("obsc.level_" + f.level)),
              h("span", null, findingText(f)),
            ),
          )),
      h("button", { class: "btn secondary", onclick: () => void load() }, t("obsc.refresh")),
    );

  const codecForm = (e: Encode, running: boolean, available: string[]): HTMLElement => {
    const current = tf("obsc.current", {
      encoder: e.encoder || t("metric.na"),
      preset: e.preset ?? t("metric.na"),
      bitrate: e.bitrate_kbps == null ? t("metric.na") : `${e.bitrate_kbps} kbps`,
    });
    const head = [
      h("h3", null, targetName(e)),
      h("p", null, current),
      e.sends > 1 ? h("p", { class: "sub" }, tf("obsc.sends", { n: e.sends })) : null,
    ];
    if (!e.editable) return h("div", null, ...head, h("p", { class: "sub" }, t("obsc.not_editable")));
    const id = e.target.replace(":", "-");
    const families = editableFamilies(e, available);
    const encoder = h(
      "select",
      { id: `enc-${id}` },
      ...families.map((f) => h("option", { value: f }, t("obsc.enc_" + f))),
    );
    const preset = h("select", { id: `pre-${id}` });
    const bitrate = h("input", { type: "number", id: `bit-${id}`, min: "1000", max: "20000", step: "500", value: String(recommended(e).bitrate) });
    const fill = (value?: string) => {
      const fam = encoder.value as Editable;
      replace(preset, ...PRESETS[fam].map((p) => h("option", { value: p }, t("preset." + p))));
      preset.value = value ?? initialPreset(e, fam);
    };
    encoder.value = e.family === "other" ? families[0] : e.family;
    encoder.addEventListener("change", () => fill());
    fill();
    const advise = () => {
      const r = recommended(e, hardwareOf(available, e.family)[0]);
      encoder.value = r.encoder;
      fill(r.preset);
      bitrate.value = String(r.bitrate);
    };
    const apply = () => {
      const change = { target: e.target, encoder: encoder.value, preset: preset.value, bitrate_kbps: Number(bitrate.value) };
      void run(() => obsApply(change), t("obsc.applied"));
    };
    return h(
      "div",
      null,
      ...head,
      h(
        "div",
        { class: "form" },
        h("label", { for: `enc-${id}` }, t("obsc.encoder"), encoder),
        h("label", { for: `pre-${id}` }, t("obsc.preset"), preset),
        h("label", { for: `bit-${id}` }, t("obsc.bitrate"), bitrate),
      ),
      h(
        "div",
        { class: "check-actions" },
        h("button", { class: "btn", onclick: apply, disabled: running }, t("obsc.apply")),
        h("button", { class: "btn secondary", onclick: advise }, t("obsc.advise")),
      ),
    );
  };

  const renderCodecs = (r: ObsReport) =>
    replace(
      codecBox,
      h("h2", null, t("obsc.codecs")),
      h("p", { class: "sub" }, t("obsc.codecs_note")),
      r.available.length ? h("p", { class: "sub" }, tf("obsc.available", { list: r.available.join(", ") })) : null,
      r.obs_running ? h("p", { class: "alert-text" }, t("obsc.close_obs")) : null,
      ...r.encodes.map((e) => codecForm(e, r.obs_running, r.available)),
      h("p", { class: "sub" }, t("obsc.test_tip")),
    );

  const renderBackups = (list: ObsBackup[], running: boolean) => {
    const name = h("input", { type: "text", id: "obs-backup-name", placeholder: t("obsc.backup_placeholder"), maxlength: "60" });
    const restore = (b: ObsBackup) => {
      if (!window.confirm(tf("obsc.restore_confirm", { date: formatDate(b.at) }))) return;
      void run(() => obsRestore(b.id), t("obsc.restored"));
    };
    replace(
      backupBox,
      h("h2", null, t("obsc.backups")),
      h("p", { class: "sub" }, t("obsc.backups_note")),
      h(
        "div",
        { class: "form" },
        h("label", { for: "obs-backup-name" }, t("obsc.backup_name"), name),
        h("button", { class: "btn secondary", onclick: () => void run(() => obsBackup(name.value), t("obsc.backed_up")) }, t("obsc.backup_now")),
      ),
      list.length === 0
        ? h("p", { class: "sub" }, t("obsc.no_backups"))
        : h(
            "ul",
            { class: "history" },
            ...list.map((b) =>
              h(
                "li",
                null,
                `${b.name || t("obsc.auto_backup")} · ${formatDate(b.at)} · ${b.profile} `,
                h("button", { class: "btn secondary", onclick: () => restore(b), disabled: running }, t("obsc.restore")),
              ),
            ),
          ),
    );
  };

  const renderSources = (r: ObsReport) => {
    const s = r.scene;
    const b = r.browsers;
    replace(
      sourceBox,
      h("h2", null, t("obsc.sources")),
      b
        ? h("p", null, tf("obsc.browsers", { n: b.processes, cpu: formatPct1(b.cpu_pct), ram: formatMetric(b.ram_mb, "MB") }))
        : null,
      s ? h("h3", null, tf("obsc.scene", { name: s.scene })) : h("p", { class: "sub" }, t("obsc.no_scene")),
      s ? h("p", { class: "sub" }, t("obsc.sources_note")) : null,
      s && s.heavy.length === 0 ? h("p", null, t("obsc.no_heavy")) : null,
      s
        ? h(
            "ul",
            { class: "env" },
            ...s.heavy.map((x) =>
              h(
                "li",
                null,
                `${x.name}: ${t("obskind." + x.kind)}`,
                x.heavy_filters > 0 ? ` · ${tf("obsc.heavy_filters", { n: x.heavy_filters })}` : null,
              ),
            ),
          )
        : null,
      s && s.hidden_browsers.length > 0
        ? h("p", { class: "sub" }, tf("obsc.hidden_list", { list: s.hidden_browsers.join(", ") }))
        : null,
    );
  };

  const renderCosts = () => {
    const list = costs.list();
    replace(
      costBox,
      h("h2", null, t("obsc.costs")),
      h("p", { class: "sub" }, t("obsc.costs_note")),
      list.length === 0
        ? h("p", null, t("obsc.costs_empty"))
        : h(
            "table",
            { class: "roles" },
            h("thead", null, h("tr", null, ...["scene", "avg", "max", "time"].map((k) => h("th", null, t("obsc.cost_" + k))))),
            h(
              "tbody",
              null,
              ...list.map((c) =>
                h(
                  "tr",
                  null,
                  h("th", null, c.scene),
                  h("td", null, formatMs(c.avg)),
                  h("td", null, formatMs(c.max)),
                  h("td", null, formatDuration(c.n)),
                ),
              ),
            ),
          ),
    );
  };

  const load = async () => {
    try {
      const [r, list] = await Promise.all([obsReport(scene), obsBackups()]);
      renderState(r);
      renderCodecs(r);
      renderBackups(list, r.obs_running);
      renderSources(r);
      plan(r);
      void others(r);
      trial.setReport(r);
      groups.setReport(r);
      tune.refresh(r);
      await saved.refresh(r);
      for (const b of [savedBox, tuneBox, planBox, codecBox, backupBox, sourceBox]) b.hidden = false;
    } catch {
      trial.setReport(null);
      groups.setReport(null);
      tune.refresh(null);
      replace(
        stateBox,
        h("h2", null, t("obsc.state")),
        h("p", null, t("obsc.unreadable")),
        h("button", { class: "btn secondary", onclick: () => void load() }, t("obsc.refresh")),
      );
      for (const b of [savedBox, tuneBox, planBox, codecBox, backupBox, sourceBox, comBox]) b.hidden = true;
    }
  };

  const step = (n: number) => h("h2", { class: "step" }, t(`obsc.step${n}`));
  replace(
    root,
    message,
    step(1),
    trialBox,
    step(2),
    historyBox,
    groupBox,
    stateBox,
    profileBox,
    measureBox,
    costBox,
    sourceBox,
    step(3),
    savedBox,
    tuneBox,
    comBox,
    planBox,
    codecBox,
    dvrBox,
    step(4),
    compareBox,
    backupBox,
  );
  renderCosts();

  return {
    onSnapshot(s) {
      costs.push(s);
      measure.onSnapshot(s);
      trial.onSnapshot(s);
      tune.onSnapshot(s);
      groups.onSnapshot(s);
      scene = s.obs?.scene ?? null;
      if (ticks++ % 5 === 0 && !root.hidden) renderCosts();
    },
    refresh() {
      say("");
      renderCosts();
      dvr.refresh();
      trial.refresh();
      void history.refresh();
      void load();
    },
    onTestDone: () => trial.onDone(),
    onTestError: (code) => trial.onError(code),
  };
}
