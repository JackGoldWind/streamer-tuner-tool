import { h, replace } from "../dom";
import { formatEvidence, tf } from "../format";
import { t } from "../i18n";
import type { EncoderGroup, ObsReport, ObsStats, OutputRef, Snapshot } from "../ipc";
import { liveGroups, uploadKbps, type LiveGroup } from "../obs-groups";

export const outputName = (o: OutputRef) => (o.name ? tf("grp.named." + o.id, { name: o.name }) : t("grp.out." + o.id));
const groupName = (g: EncoderGroup) => {
  const [kind, name] = [g.target.split(":")[0], g.outputs[0]?.name ?? ""];
  return g.target.includes(":") ? tf("grp.own." + kind, { name }) : t("grp.enc." + kind);
};

/** Qué vídeos codifica OBS y qué salidas comparten cada uno. */
export function mountGroups(box: HTMLElement): { onSnapshot(s: Snapshot): void; setReport(r: ObsReport | null): void } {
  let groups: EncoderGroup[] = [];
  let stats: ObsStats | null = null;
  let drawn = "";

  const renderGroup = (g: LiveGroup) => {
    const details = [g.encoder, g.preset, g.bitrate_kbps == null ? null : `${g.bitrate_kbps} kbps`].filter(Boolean).join(" · ");
    return h(
      "div",
      null,
      h("h3", null, groupName(g)),
      h("p", { class: "sub" }, details || t("metric.na")),
      h(
        "ul",
        { class: "env" },
        ...g.outputs.map((o) => {
          const active = g.on.includes(o);
          return h("li", null, h("span", { class: `chip ${active ? "ok" : ""}` }, t(active ? "grp.on" : o.enabled ? "grp.off" : "grp.disabled")), ` ${outputName(o)}`);
        }),
      ),
      g.on.length > 1 ? h("p", { class: "found" }, tf("grp.shared", { n: g.on.length })) : null,
    );
  };

  const render = () => {
    const live = liveGroups(groups, stats);
    const key = JSON.stringify([stats !== null, live]);
    if (key === drawn) return;
    drawn = key;
    const busy = live.filter((g) => g.on.length > 0);
    const outputs = busy.reduce((n, g) => n + g.on.length, 0);
    const up = uploadKbps(live);
    replace(
      box,
      h("h2", null, t("grp.title")),
      h("p", null, t("grp.intro")),
      h(
        "p",
        null,
        stats === null ? t("grp.no_obs") : busy.length === 0 ? t("grp.idle") : tf(busy.length === 1 ? "grp.one" : "grp.many", { n: busy.length, m: outputs }),
      ),
      up > 0 ? h("p", null, tf("grp.upload", { v: formatEvidence(String(up / 1000)) })) : null,
      ...live.map(renderGroup),
      h("p", { class: "sub" }, t("grp.note")),
    );
  };

  return {
    onSnapshot(s) {
      stats = s.obs;
      render();
    },
    setReport(r) {
      groups = r?.groups ?? [];
      render();
    },
  };
}
