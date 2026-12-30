import { h, replace } from "../dom";
import { formatDate, tf } from "../format";
import { t } from "../i18n";
import { pcReport, type PcAdvice, type PcReport } from "../ipc";

const adviceText = (a: PcAdvice) => {
  const [v = "", w = ""] = a.value.split("|");
  return tf("pca." + a.id, { v, w });
};
const gb = (v: number) => `${Math.round(v)} GB`;

/** Ficha del PC y consejos. */
export function mountPc(box: HTMLElement): { refresh(): Promise<void> } {
  const render = ({ info: p, advice }: PcReport) => {
    const onOff = (v: boolean | null) => (v === null ? null : t(v ? "pc.on" : "pc.off"));
    const line = (key: string, v: string | null) => h("li", null, `${t("pc." + key)}: ${v ?? t("metric.na")}`);
    replace(
      box,
      h("h2", null, t("pc.title")),
      h(
        "ul",
        { class: "env" },
        line("cpu", p.cpu && (p.cores ? `${p.cpu} (${tf("pc.cores", { n: p.cores, m: p.threads ?? p.cores })})` : p.cpu)),
        line("ram", p.ram_gb === null ? null : gb(p.ram_gb)),
        line("gpu", p.gpu && (p.vram_gb === null ? p.gpu : `${p.gpu} (${gb(p.vram_gb)})`)),
        line("driver", p.driver),
        line("pcie", p.pcie && tf("pc.pcie_of", { n: p.pcie[0], m: p.pcie[1] })),
        line("game_mode", onOff(p.game_mode)),
        line("hags", onOff(p.hags)),
        line("plan", p.plan && t("pc.plan_" + p.plan)),
        line("disks", p.disks.map((d) => tf("pc.disk", { name: d.name, free: gb(d.free_gb), total: gb(d.total_gb) })).join("; ") || null),
        line("gpu_errors", p.gpu_errors === null ? null : p.gpu_errors > 0 ? tf("pc.last", { n: p.gpu_errors, date: formatDate(p.gpu_error_last) }) : "0"),
        line("obs_failures", String(p.obs_failures)),
      ),
      h("h3", null, t("pc.advice")),
      advice.length === 0 ? h("p", null, t("pc.fine")) : null,
      ...advice.map((a) =>
        h("div", { class: "rec" }, h("span", { class: `chip ${a.warn ? "warn" : ""}` }, t(a.warn ? "obsc.level_warn" : "obsc.level_info")), h("span", null, adviceText(a))),
      ),
      h("button", { class: "btn secondary", onclick: () => void refresh() }, t("obsc.refresh")),
    );
  };
  const refresh = async () => {
    const r = await pcReport().catch(() => null);
    if (r) render(r);
    else replace(box, h("h2", null, t("pc.title")), h("p", null, t("metric.na")));
  };
  return { refresh };
}
