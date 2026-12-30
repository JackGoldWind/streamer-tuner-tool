import { h, replace } from "../dom";
import { formatDate, formatDuration, formatPct1, tf } from "../format";
import { t } from "../i18n";
import { obsHistory, type EncoderUsed, type StreamReport } from "../ipc";
import { badStreak, measured, tips } from "../stream-history";
import { outputName } from "./obs-groups";

function encoder(key: string, e: EncoderUsed | null): string | null {
  if (!e) return null;
  const parts = [e.width && e.height ? `${e.width}×${e.height}` : null, e.preset, e.bitrate_kbps ? `${e.bitrate_kbps} kbps` : null];
  return `${t(key)}: ${parts.filter(Boolean).join(" · ")}`;
}

/** Resultado de cada plataforma, según OBS. */
export function outputsTable(s: StreamReport): HTMLElement {
  return h(
    "table",
    { class: "roles" },
    h("thead", null, h("tr", null, ...["output", "lagged", "dropped", "cuts"].map((k) => h("th", null, t("hist." + k))))),
    h(
      "tbody",
      null,
      ...s.outputs.map((o) =>
        h(
          "tr",
          null,
          h("th", null, outputName({ id: o.id, name: o.name, enabled: true })),
          // Sin cierre no hay recuento: un 0 % no sería verdad.
          h("td", null, formatPct1(o.frames > 0 ? o.lagged_pct : null)),
          h("td", null, formatPct1(o.frames > 0 ? o.dropped_pct : null)),
          h("td", null, String(o.cuts)),
        ),
      ),
    ),
  );
}

function renderStream(s: StreamReport): HTMLElement {
  const found = tips(s);
  const state = s.end === "live" ? "live" : found.length > 0 ? "bad" : measured(s) ? "good" : "unknown";
  const chip = state === "good" ? "ok" : state === "bad" ? "warn" : "";
  const used = [encoder("hist.main", s.main), encoder("hist.vertical", s.vertical)].filter(Boolean).join("; ");
  const title = [formatDate(s.started), formatDuration(s.duration_s), s.game].filter(Boolean).join(" · ");
  return h(
    "details",
    null,
    h("summary", null, h("span", { class: `chip ${chip}` }, t("hist." + state)), ` ${title}`),
    used ? h("p", { class: "sub" }, used) : null,
    measured(s) ? outputsTable(s) : h("p", null, t(s.end === "live" ? "hist.wait" : "hist.no_data")),
    s.skipped_pct === null ? null : h("p", null, tf("hist.skipped", { v: formatPct1(s.skipped_pct) })),
    ...found.map((id) => h("div", { class: "rec" }, h("span", { class: "chip warn" }, t("obsc.level_warn")), h("span", null, t("hist.tip_" + id)))),
  );
}

/** Cómo fueron los últimos directos, según los registros de OBS. */
export function mountStreamHistory(box: HTMLElement): { refresh(): Promise<void> } {
  const draw = (...body: (HTMLElement | null)[]) => replace(box, h("h2", null, t("hist.title")), h("p", { class: "sub" }, t("hist.intro")), ...body);
  const refresh = async () => {
    const list = await obsHistory().catch(() => null);
    if (!list) return draw(h("p", null, t("obsc.unreadable")));
    const bad = badStreak(list);
    draw(
      list.length === 0 ? h("p", null, t("hist.none")) : null,
      bad > 1 ? h("p", { class: "alert-text" }, tf("hist.streak", { n: bad })) : null,
      ...list.map(renderStream),
      h("button", { class: "btn secondary", onclick: () => void refresh() }, t("obsc.refresh")),
    );
  };
  return { refresh };
}
