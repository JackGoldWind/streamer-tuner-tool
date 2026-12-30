import { h, replace } from "../dom";
import { formatDate, formatMetric, tf } from "../format";
import { t } from "../i18n";
import {
  detectEnvironment,
  errorText,
  getBaseline,
  obsConnect,
  obsSettings,
  obsState,
  sessionOwner,
  sessionProgress,
  startBaseline,
  cancelSession,
  type Baseline,
  type Environment,
} from "../ipc";
import { createProgress } from "../progress";

export function mountBaseline(root: HTMLElement): {
  onDone(b: Baseline): void;
  onError(code: string): void;
} {
  const envBox = h("div", { class: "card" });
  const connState = h("div", { class: "status" });
  const message = h("div", { class: "msg", role: "status" });
  const resultBox = h("div", { class: "card" });

  const progress = createProgress("baseline", "baseline.progress", () => {
    void cancelSession()
      .then(() => {
        progress.stop();
        startBtn.disabled = false;
        say(t("baseline.cancelled"));
      })
      .catch((e) => say(errorText(e), true));
  });

  const host = h("input", { type: "text", value: "localhost", id: "obs-host" });
  const port = h("input", { type: "number", value: "4455", id: "obs-port" });
  const pass = h("input", { type: "password", value: "", id: "obs-pass" });
  const startBtn = h("button", { class: "btn", onclick: () => void begin() }, t("baseline.start"));

  const say = (text: string, error = false) => {
    replace(message, text ? h("div", { class: error ? "alert-text" : "sub" }, text) : null);
  };

  const refreshState = async () => {
    try {
      const s = await obsState();
      replace(connState, h("span", { class: `chip ${s === "connected" ? "ok" : "warn"}` }, t("obs." + s)));
    } catch {
      replace(connState, h("span", { class: "chip warn" }, t("obs.not_configured")));
    }
  };

  const connect = async () => {
    say("");
    try {
      await obsConnect(host.value.trim() || "localhost", Number(port.value) || 4455, pass.value);
    } catch (e) {
      say(errorText(e), true);
    }
    pass.value = "";
    window.setTimeout(() => void refreshState(), 1500);
  };

  const begin = async () => {
    say("");
    try {
      await startBaseline();
      sessionOwner.kind = "baseline";
      startBtn.disabled = true;
      progress.start();
    } catch (e) {
      say(errorText(e), true);
    }
  };

  const yesNo = (ok: boolean) => h("span", { class: ok ? "found" : "missing" }, t(ok ? "env.found" : "env.missing"));
  const renderEnv = (e: Environment) =>
    replace(
      envBox,
      h("h2", null, t("env.title")),
      h(
        "ul",
        { class: "env" },
        h("li", null, `${t("env.gpu")}: `, e.gpu_name ? `${e.gpu_name} (${formatMetric(e.vram_total_mb, "MB")})` : t("metric.na")),
        h("li", null, `${t("env.obs")}: `, yesNo(e.obs_installed)),
        h("li", null, `${t("env.obs_ws")}: `, yesNo(e.obs_websocket_config)),
        h("li", null, `${t("env.vd")}: `, yesNo(e.virtual_desktop_installed)),
        h("li", null, `${t("env.link")}: `, yesNo(e.meta_link_installed)),
        h("li", null, `${t("env.steamvr")}: `, yesNo(e.steamvr_installed)),
        h("li", null, `${t("env.rtss")}: `, yesNo(e.rtss_running)),
      ),
    );

  const renderBaseline = (b: Baseline | null) => {
    if (!b) return replace(resultBox, h("h2", null, t("baseline.result")), h("p", { class: "sub" }, t("baseline.none")));
    const u = b.obs_usage;
    replace(
      resultBox,
      h("h2", null, t("baseline.result")),
      h("p", { class: "sub" }, `${t("baseline.taken")}: ${formatDate(b.taken_at)} · ${tf("baseline.samples", { n: b.samples })}`),
      h(
        "ul",
        { class: "env" },
        h("li", null, `${t("baseline.encoder")}: ${b.encoder ?? t("metric.na")}`),
        h("li", null, `${t("baseline.scene")}: ${b.scene ?? t("metric.na")}`),
        h("li", null, `${t("col.gpu3d")}: ${formatMetric(u.gpu_3d_pct, "%")}`),
        h("li", null, `${t("col.encoder")}: ${formatMetric(u.gpu_encode_pct, "%")}`),
        h("li", null, `${t("col.cpu")}: ${formatMetric(u.cpu_pct, "%")}`),
        h("li", null, `${t("col.ram")}: ${formatMetric(u.ram_mb, "MB")}`),
      ),
    );
  };

  replace(
    root,
    envBox,
    h(
      "div",
      { class: "card" },
      h("h2", null, t("baseline.connect_title")),
      connState,
      h(
        "div",
        { class: "form" },
        h("label", { for: "obs-host" }, t("baseline.host"), host),
        h("label", { for: "obs-port" }, t("baseline.port"), port),
        h("label", { for: "obs-pass" }, t("baseline.password"), pass),
        h("button", { class: "btn secondary", onclick: () => void connect() }, t("baseline.connect")),
      ),
      h("p", { class: "sub" }, t("baseline.password_note")),
    ),
    h(
      "div",
      { class: "card" },
      h("h2", null, t("baseline.title")),
      h("p", null, t("baseline.instructions")),
      startBtn,
      message,
    ),
    progress.el,
    resultBox,
  );

  void detectEnvironment().then(renderEnv).catch(() => replace(envBox, h("p", { class: "sub" }, t("err.unknown"))));
  void getBaseline().then(renderBaseline).catch(() => renderBaseline(null));
  void refreshState();
  void obsSettings()
    .then((cfg) => {
      host.value = cfg.host;
      port.value = String(cfg.port);
    })
    .catch(() => undefined);
  void sessionProgress().then((p) => {
    if (p.kind === "baseline") {
      startBtn.disabled = true;
      progress.start();
    }
  }).catch(() => undefined);

  return {
    onDone(b) {
      progress.stop();
      startBtn.disabled = false;
      say(t("baseline.saved"));
      renderBaseline(b);
    },
    onError(code) {
      progress.stop();
      startBtn.disabled = false;
      say(errorText(code), true);
    },
  };
}
