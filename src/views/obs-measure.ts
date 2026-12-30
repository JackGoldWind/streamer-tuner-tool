import { h, replace } from "../dom";
import { formatMetric, formatMs, formatPct1, tf } from "../format";
import { t } from "../i18n";
import { errorText, obsMeasureStart, obsMeasureStop, obsSourceVisible, onObsMeasure, type MeasureProgress, type SourceCost, type Snapshot } from "../ipc";
import { costLevel, sortCosts } from "../obs-logic";

/** Segundos por fuente: oculta y visible. */
const SECONDS_PER_SOURCE = 12;

/** Consumo de OBS ahora y medición fuente por fuente. */
export function mountMeasure(box: HTMLElement): { onSnapshot(s: Snapshot): void } {
  const now = h("p", null, t("obsm.no_obs"));
  const message = h("div", { class: "msg", role: "status" });
  const progress = h("div");
  const table = h("div");
  const hidden = new Set<string>();
  let last: MeasureProgress | null = null;
  let running = false;
  let connected = false;
  let busyOutputs = false;
  let toggling = false;

  const start = h("button", { class: "btn", onclick: () => void begin() }, t("obsm.start"));
  const stop = h("button", { class: "btn secondary", onclick: () => void obsMeasureStop() }, t("obsm.stop"));

  const say = (text: string, error = false) => replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);
  const buttons = () => {
    start.disabled = running || !connected || busyOutputs;
    stop.hidden = !running;
  };

  const begin = async () => {
    running = true;
    last = null;
    hidden.clear();
    say("");
    replace(table);
    replace(progress, h("p", null, t("obsm.starting")));
    buttons();
    try {
      await obsMeasureStart();
    } catch (e) {
      running = false;
      replace(progress);
      say(errorText(e), true);
      buttons();
    }
  };

  const key = (r: SourceCost) => `${r.scene}|${r.item_id}`;
  const toggle = async (r: SourceCost) => {
    if (toggling || running) return;
    toggling = true;
    const show = hidden.has(key(r));
    try {
      await obsSourceVisible(r.scene, r.item_id, show);
      if (show) hidden.delete(key(r));
      else hidden.add(key(r));
      say(tf(show ? "obsm.shown" : "obsm.hidden", { name: r.name }));
    } catch (e) {
      say(errorText(e), true);
    }
    toggling = false;
    renderTable();
  };

  const renderTable = () => {
    const rows = sortCosts(last?.rows ?? []);
    if (rows.length === 0) return replace(table);
    replace(
      table,
      h(
        "table",
        { class: "roles" },
        h("thead", null, h("tr", null, ...["source", "weight", "ms", "gpu", "cpu", "action"].map((k) => h("th", null, t("obsm.c_" + k))))),
        h(
          "tbody",
          null,
          ...rows.map((r) => {
            const level = costLevel(r);
            return h(
              "tr",
              null,
              h(
                "th",
                null,
                r.name,
                h("div", { class: "sub" }, `${t("obskind." + r.kind)} · ${r.scene}`),
                level === "high" || level === "mid" ? h("div", { class: "sub" }, t("obstip." + r.kind)) : null,
              ),
              h("td", null, h("span", { class: `chip ${level === "high" ? "warn" : level === "low" ? "ok" : ""}` }, t("obsm.l_" + level))),
              h("td", null, formatMs(Math.max(0, r.ms))),
              h("td", null, r.gpu == null ? t("metric.na") : formatPct1(Math.max(0, r.gpu))),
              h("td", null, r.cpu == null ? t("metric.na") : formatPct1(Math.max(0, r.cpu))),
              h("td", null, h("button", { class: "btn secondary", disabled: running, onclick: () => void toggle(r) }, t(hidden.has(key(r)) ? "obsm.show" : "obsm.hide"))),
            );
          }),
        ),
      ),
      h("p", { class: "sub" }, t("obsm.table_note")),
    );
  };

  void onObsMeasure((p) => {
    last = p;
    running = p.state === "running";
    if (running) {
      const left = (p.total - p.done) * SECONDS_PER_SOURCE;
      const fill = h("div", { class: "bar-fill" });
      fill.style.width = `${p.total ? (p.done * 100) / p.total : 0}%`;
      replace(
        progress,
        h("p", null, tf("obsm.progress", { n: Math.min(p.done + 1, p.total), total: p.total, name: p.current, min: Math.max(1, Math.ceil(left / 60)) })),
        h("div", { class: "bar" }, fill),
      );
    } else {
      replace(progress);
      if (p.state === "done") say(t(p.rows.length ? "obsm.done" : "obsm.empty"));
      else if (p.state === "stopped") say(t("obsm.stopped"));
      else say(errorText(p.state), true);
    }
    buttons();
    renderTable();
  });

  replace(
    box,
    h("h2", null, t("obsm.title")),
    now,
    h("p", { class: "sub" }, t("obsm.intro")),
    h("div", { class: "check-actions" }, start, stop),
    message,
    progress,
    table,
  );
  buttons();

  return {
    onSnapshot(s) {
      connected = s.obs !== null;
      const v = s.obs?.vertical;
      busyOutputs = !!s.obs && (s.obs.streaming || s.obs.recording || !!v?.streaming || !!v?.recording);
      const p = s.procs.find((x) => x.role === "Obs");
      now.textContent = p
        ? tf("obsm.now", { gpu: formatPct1(p.gpu_3d_pct), enc: formatPct1(p.gpu_encode_pct), cpu: formatPct1(p.cpu_pct), ram: formatMetric(p.ram_mb, "MB"), vram: formatMetric(p.vram_mb, "MB") }) +
          (busyOutputs ? ` ${t("obsm.busy")}` : "")
        : t("obsm.no_obs");
      buttons();
    },
  };
}
