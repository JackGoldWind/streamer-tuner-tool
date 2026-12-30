import { h, replace } from "../dom";
import { formatMetric, formatPct1, tf } from "../format";
import { t } from "../i18n";
import { getGame, toolsReport, type ProcUsage, type Snapshot } from "../ipc";
import { averageGpu, review, type ToolRow } from "../tools";

const EVERY_MS = 5000;
const GPU_READS = 30;
const FINE_SHOWN = 8;

/** Programas abiertos: cuáles quitan recursos al juego o al directo y qué ajustar. */
export function mountTools(box: HTMLElement): { onSnapshot(s: Snapshot): void; refresh(): Promise<void>; heavy(): Promise<ToolRow[] | null> } {
  let reads: ProcUsage[][] = [];
  const body = h("div");
  replace(box, h("h2", null, t("tool.title")), h("p", { class: "sub" }, t("tool.intro")), body);
  replace(body, h("p", null, t("tool.wait")));

  const usage = (r: ToolRow) =>
    [
      r.cpu >= 0.1 ? `${t("col.cpu")} ${formatPct1(r.cpu)}` : "",
      r.gpu >= 0.1 ? `${t("col.gpu3d")} ${formatPct1(r.gpu)}` : "",
      r.encoder >= 0.1 ? `${t("col.encoder")} ${formatPct1(r.encoder)}` : "",
      r.vram >= 1 ? `${t("col.vram")} ${formatMetric(r.vram, "MB")}` : "",
      `${t("col.ram")} ${formatMetric(r.ram, "MB")}`,
    ]
      .filter(Boolean)
      .join(" · ");

  let busy = false;
  /** Programas que conviene ajustar ahora; `null` si no se han podido leer. */
  const heavy = async () => {
    const [list, game] = await Promise.all([toolsReport().catch(() => null), getGame().catch(() => null)]);
    return list && review(list, averageGpu(reads), game).filter((r) => r.over.length > 0);
  };
  const refresh = async () => {
    if (busy) return;
    busy = true;
    const [list, game] = await Promise.all([toolsReport().catch(() => null), getGame().catch(() => null)]);
    busy = false;
    if (!list) return;
    const rows = review(list, averageGpu(reads), game);
    const heavy = rows.filter((r) => r.over.length > 0);
    const fine = rows.filter((r) => r.over.length === 0).slice(0, FINE_SHOWN);
    replace(
      body,
      heavy.length === 0 ? h("p", { class: "found" }, t("tool.fine")) : h("p", null, tf("tool.found", { n: heavy.length })),
      ...heavy.map((r) =>
        h(
          "div",
          { class: "rec" },
          h("span", { class: "chip warn" }, t("tool.adjust")),
          h(
            "span",
            null,
            `${r.name}: ${r.over.map((o) => t("tool.o_" + o)).join(", ")}`,
            h("div", { class: "sub" }, usage(r)),
            h("div", { class: "sub" }, t("tool.a_" + r.tip)),
          ),
        ),
      ),
      fine.length > 0 ? h("h3", null, t("tool.ok_title")) : null,
      h("ul", { class: "env" }, ...fine.map((r) => h("li", null, h("span", null, r.name), h("span", { class: "sub" }, usage(r))))),
    );
  };
  window.setInterval(() => {
    if (box.offsetParent !== null) void refresh();
  }, EVERY_MS);

  return {
    refresh,
    heavy,
    onSnapshot(s) {
      reads.push(s.procs);
      reads = reads.slice(-GPU_READS);
    },
  };
}
