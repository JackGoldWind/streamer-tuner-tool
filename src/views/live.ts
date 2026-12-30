import { h, replace } from "../dom";
import { alertLevel, formatMetric, formatMs, formatPct1, tf, type AlertLevel, type AlertMetric } from "../format";
import { t } from "../i18n";
import {
  errorText,
  getGame,
  listWindowedProcesses,
  liveConnection,
  obsState,
  setGame,
  verticalInfo,
  type DetectedConnection,
  type ProcUsage,
  type Role,
  type Snapshot,
  type VerticalConfig,
  type VerticalStatus,
  type WindowedProcess,
} from "../ipc";
import { droppedCounts, ObsWindow, renderCounts, skippedCounts } from "../obs-window";
import { keepSelection } from "../select";
import { connectionText } from "../vr-logic";

const NONE = "";

/** Selector del juego a vigilar: elige exe y PID y se lo pasa al backend. */
function gamePicker(): HTMLElement {
  const select = h("select", { id: "live-game" });
  const message = h("div", { class: "msg", role: "status" });
  let procs: WindowedProcess[] = [];

  /** Recarga la lista; mantiene el PID elegido o, si el juego se reinició, el mismo exe. */
  const load = async (initialExe?: string | null) => {
    const prevPid = initialExe === undefined ? select.value : null;
    const prevExe = initialExe ?? procs.find((p) => String(p.pid) === prevPid)?.exe ?? null;
    try {
      procs = await listWindowedProcesses();
    } catch {
      procs = [];
    }
    replace(
      select,
      h("option", { value: NONE }, t("live.game_none")),
      ...procs.map((p) => h("option", { value: String(p.pid) }, `${p.exe} — ${p.title}`)),
    );
    const sameExe = prevExe && procs.find((p) => p.exe.toLowerCase() === prevExe.toLowerCase());
    const fallback = sameExe ? String(sameExe.pid) : NONE;
    select.value = keepSelection(prevPid ?? fallback, [NONE, ...procs.map((p) => String(p.pid))], fallback);
  };
  const apply = () => {
    const p = procs.find((x) => String(x.pid) === select.value);
    replace(message);
    setGame(p ? p.exe : null, p ? p.pid : null).catch((e) =>
      replace(message, h("div", { class: "alert-text" }, errorText(e))),
    );
  };
  select.addEventListener("change", apply);

  void getGame()
    .catch(() => null)
    .then((exe) => load(exe));

  return h(
    "div",
    { class: "form" },
    h("label", { for: "live-game" }, t("live.game"), select),
    h("button", { class: "btn secondary", onclick: () => void load() }, t("games.refresh")),
    message,
  );
}

const ROLES: Array<[Role, string]> = [
  ["Obs", "role.Obs"],
  ["Game", "role.Game"],
  ["VrStreamer", "role.VrStreamer"],
  ["VrRuntime", "role.VrRuntime"],
];

function tile(
  labelKey: string,
  value: string,
  level: AlertLevel | "plain",
  alertKey?: AlertMetric,
  extra?: HTMLElement,
): HTMLElement {
  return h(
    "div",
    { class: `tile ${level}` },
    h("div", { class: "label" }, t(labelKey)),
    h("div", { class: level === "na" ? "big na" : "big" }, value),
    extra,
    level === "alert" && alertKey ? h("div", { class: "alert-text" }, t("alert." + alertKey)) : null,
  );
}

function sum(list: ProcUsage[], pick: (p: ProcUsage) => number): number | null {
  return list.length === 0 ? null : list.reduce((a, p) => a + pick(p), 0);
}

function roleRow(role: Role, labelKey: string, procs: ProcUsage[], conn?: DetectedConnection | null): HTMLElement {
  const mine = procs.filter((p) => p.role === role);
  const cell = (v: number | null, unit: "%" | "MB") =>
    h("td", { class: v === null ? "na" : "" }, formatMetric(v, unit));
  return h(
    "tr",
    null,
    h(
      "th",
      null,
      t(labelKey),
      role === "VrRuntime" && mine.length > 0
        ? h("div", { class: "sub" }, conn ? connectionText(conn) : t("live.connection_none"))
        : null,
    ),
    cell(sum(mine, (p) => p.gpu_3d_pct), "%"),
    cell(sum(mine, (p) => p.gpu_encode_pct), "%"),
    cell(sum(mine, (p) => p.vram_mb), "MB"),
    cell(sum(mine, (p) => p.cpu_pct), "%"),
    cell(sum(mine, (p) => p.ram_mb), "MB"),
  );
}

/** Estados del vertical que están encendidos; vacío = no activo. */
function verticalStates(v: VerticalStatus): string[] {
  const out: string[] = [];
  if (v.streaming) out.push("live.vertical_streaming");
  if (v.recording) out.push("live.vertical_recording");
  if (v.backtrack) out.push("live.vertical_backtrack");
  return out;
}

function kbps(v: number | null): string {
  return v === null || v === undefined ? t("metric.na") : tf("live.vertical_kbps", { n: v });
}

/** Ficha del directo vertical: estado en vivo y, si se pudo leer, su configuración. */
function verticalCard(vertical: VerticalStatus | null | undefined, info: VerticalConfig | null): HTMLElement {
  const states = vertical ? verticalStates(vertical) : [];
  const state = vertical
    ? states.length
      ? states.map((k) => t(k)).join(" · ")
      : t("live.vertical_idle")
    : t("metric.na");
  const detail = info
    ? h(
        "div",
        { class: "sub" },
        h("div", null, `${t("live.vertical_size")}: ${info.width}×${info.height}`),
        h("div", null, `${t("live.vertical_encoder")} (${t("live.vertical_stream")}): ${info.stream_encoder ?? t("metric.na")} · ${kbps(info.stream_bitrate_kbps)}`),
        h("div", null, `${t("live.vertical_encoder")} (${t("live.vertical_record")}): ${info.record_encoder ?? t("metric.na")} · ${kbps(info.record_bitrate_kbps)}`),
      )
    : undefined;
  return h(
    "div",
    { class: `tile vertical ${states.length ? "active" : ""}` },
    h("div", { class: "label" }, t("live.vertical")),
    h("div", { class: vertical ? "vertical-state" : "big na" }, state),
    detail,
  );
}

export function mountLive(root: HTMLElement): { onSnapshot(s: Snapshot): void } {
  const status = h("div", { class: "status" });
  const body = h("div", { class: "live-body" });
  replace(root, status, gamePicker(), body);

  // Los % de OBS son de los últimos ~10 s, no del total acumulado desde que OBS empezó.
  const obsWindow = new ObsWindow(10);
  let state = "not_configured";
  let ticks = 0;
  // La configuración del vertical cambia poco: se relee cada ~15 s, no en cada muestra.
  let vInfo: VerticalConfig | null = null;
  const refreshVertical = () => {
    verticalInfo()
      .then((v) => (vInfo = v))
      .catch(() => (vInfo = null));
  };
  refreshVertical();
  // La conexión sale del registro de SteamVR (se lee un archivo): se pide cada ~15 s y en cuanto
  // SteamVR aparece; con SteamVR cerrado se descarta al instante, nunca se enseña la vieja.
  let connection: DetectedConnection | null = null;
  let svrUp = false;
  const refreshConnection = () => {
    liveConnection()
      .then((c) => (connection = svrUp ? c : null))
      .catch(() => (connection = null));
  };
  const renderStatus = () =>
    replace(
      status,
      h("span", { class: `chip ${state === "connected" ? "ok" : "warn"}` }, t("obs." + state)),
    );
  const refreshState = () => {
    obsState()
      .then((s) => {
        state = s;
        renderStatus();
      })
      .catch(() => {
        state = "not_configured";
        renderStatus();
      });
  };
  renderStatus();
  refreshState();

  return {
    onSnapshot(s) {
      if (ticks % 3 === 0) refreshState();
      if (ticks % 15 === 0 && ticks > 0) refreshVertical();
      const up = s.procs.some((p) => p.exe.toLowerCase() === "vrserver.exe");
      if (!up) connection = null;
      if ((up && !svrUp) || (up && ticks % 15 === 0)) {
        svrUp = up;
        refreshConnection();
      }
      svrUp = up;
      ticks++;
      obsWindow.push(s.obs);
      const g = s.gpu;
      const vramPct = g && g.vram_total_mb > 0 ? (g.vram_used_mb / g.vram_total_mb) * 100 : null;
      const vramLevel = alertLevel("vram", vramPct);
      const bar = h(
        "div",
        { class: `bar ${vramLevel}` },
        h("div", { class: "bar-fill", style: `width:${Math.min(100, vramPct ?? 0)}%` }),
      );
      const vramDetail = g
        ? h(
            "div",
            { class: "sub" },
            `${formatMetric(g.vram_used_mb, "MB")} / ${formatMetric(g.vram_total_mb, "MB")}`,
          )
        : undefined;
      const encoder = g ? g.encoder_pct : null;
      const dropped = obsWindow.pct(droppedCounts);
      const skipped = obsWindow.pct(skippedCounts);
      const renderLag = obsWindow.pct(renderCounts);
      const sys = s.system ?? null;
      const ramPct = sys ? (sys.ram_used_mb / sys.ram_total_mb) * 100 : null;
      const obsFps = s.obs?.active_fps ?? null;
      const reproj = s.headset ? s.headset.reprojected_pct : null;

      const wrap = h("div", null, bar);
      if (vramDetail) wrap.appendChild(vramDetail);

      replace(
        body,
        h(
          "div",
          { class: "tiles" },
          tile("tile.vram", formatMetric(vramPct, "%"), vramLevel, "vram", wrap),
          tile("tile.encoder", formatMetric(encoder, "%"), alertLevel("encoder", encoder), "encoder"),
          tile("tile.gpu", formatMetric(g?.gpu_pct, "%"), g ? "plain" : "na"),
          tile("tile.cpu", formatMetric(sys?.cpu_pct, "%"), alertLevel("cpu", sys ? sys.cpu_pct : null), "cpu"),
          tile("tile.ram", formatMetric(ramPct, "%"), alertLevel("ram", ramPct), "ram"),
          tile(
            "tile.obs_fps",
            s.obs ? `${formatMetric(obsFps, "fps")} / ${formatMetric(s.obs.output_fps, "fps")}` : t("metric.na"),
            s.obs ? "plain" : "na",
          ),
          tile("tile.obs_render_ms", formatMs(s.obs?.render_ms), s.obs?.render_ms == null ? "na" : "plain"),
          tile(
            "tile.game_fps",
            formatMetric(s.game_fps, "fps"),
            s.game_fps == null ? "na" : "plain",
          ),
          tile("tile.obs_dropped", formatPct1(dropped), alertLevel("obsDropped", dropped), "obsDropped"),
          tile("tile.obs_skipped", formatPct1(skipped), skipped == null ? "na" : "plain"),
          tile(
            "tile.obs_render_lag",
            formatPct1(renderLag),
            alertLevel("obsRenderLag", renderLag),
            "obsRenderLag",
          ),
          tile(
            "tile.headset_fps",
            formatMetric(s.headset?.fps, "fps"),
            s.headset ? "plain" : "na",
          ),
          tile("tile.reprojection", formatPct1(reproj), alertLevel("reprojection", reproj), "reprojection"),
        ),
        g && g.temp_c === null ? h("p", { class: "sub" }, t("live.gpu_note")) : null,
        h("div", { class: "tiles" }, verticalCard(s.obs?.vertical, vInfo)),
        h(
          "table",
          { class: "roles" },
          h(
            "thead",
            null,
            h(
              "tr",
              null,
              h("th", null, t("col.role")),
              h("th", null, t("col.gpu3d")),
              h("th", null, t("col.encoder")),
              h("th", null, t("col.vram")),
              h("th", null, t("col.cpu")),
              h("th", null, t("col.ram")),
            ),
          ),
          h("tbody", null, ...ROLES.map(([r, k]) => roleRow(r, k, s.procs, connection))),
        ),
        h("p", { class: "note" }, t("live.vram_note")),
      );
    },
  };
}
