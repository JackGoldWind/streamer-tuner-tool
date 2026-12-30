import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, obsProfilerRead, obsProfilerSetup, type ObsProfile } from "../ipc";
import { profileRows, profileTotal, shareLevel, type ProfileRow } from "../obs-profile";

const EVERY_MS = 2000;
/** Lecturas sin respuesta antes de explicar cómo añadir el script. */
const PATIENCE = 3;

/** Dos decimales: muchas fuentes tardan centésimas. */
const fine = (ms: number) => `${ms.toFixed(2).replace(".", ",")} ms`;

/** Tiempo real de dibujo de cada fuente, sin ocultar nada: sirve también emitiendo. */
export function mountProfile(box: HTMLElement): void {
  const message = h("div", { class: "msg", role: "status" });
  const help = h("div");
  const table = h("div");
  let timer: number | undefined;
  let missed = 0;

  const start = h("button", { class: "btn", onclick: () => begin() }, t("prof.start"));
  const stop = h("button", { class: "btn secondary", onclick: () => end() }, t("prof.stop"));
  stop.hidden = true;

  const say = (text: string, error = false) => replace(message, text ? h("div", { class: error ? "alert-text" : "found" }, text) : null);

  const begin = () => {
    missed = 0;
    start.hidden = true;
    stop.hidden = false;
    replace(help);
    say(t("prof.waiting"));
    void read();
    timer = window.setInterval(() => void read(), EVERY_MS);
  };
  const end = () => {
    window.clearInterval(timer);
    timer = undefined;
    start.hidden = false;
    stop.hidden = true;
    say("");
  };

  const read = async () => {
    // En otra pestaña no se pide nada, y OBS deja de medir a los pocos segundos.
    if (box.offsetParent === null) return;
    try {
      const p = await obsProfilerRead();
      if (timer === undefined) return;
      if (p) {
        missed = 0;
        say("");
        replace(help);
        render(p);
      } else if (++missed === PATIENCE) await explain();
    } catch (e) {
      end();
      say(errorText(e), true);
    }
  };

  const explain = async () => {
    const path = await obsProfilerSetup();
    say(t("prof.no_answer"));
    const copied = h("span", { class: "sub" });
    replace(
      help,
      h(
        "ol",
        null,
        h("li", null, t("prof.how1")),
        h("li", null, t("prof.how2")),
        h("li", null, t("prof.how3")),
        h("li", null, t("prof.how4")),
      ),
      h("p", { class: "sub" }, path),
      h(
        "div",
        { class: "check-actions" },
        h(
          "button",
          { class: "btn secondary", onclick: () => void navigator.clipboard.writeText(path).then(() => replace(copied, t("prof.copied")), () => replace(copied, t("prof.copy_failed"))) },
          t("prof.copy"),
        ),
        copied,
      ),
    );
  };

  const row = (r: ProfileRow) => {
    const level = shareLevel(r.share);
    const pesa = level !== "low";
    return h(
      "tr",
      null,
      h(
        "th",
        null,
        r.name,
        h("div", { class: "sub" }, t("obskind." + r.label) + (r.times > 1 ? ` · ${tf("prof.times", { n: r.times })}` : "")),
        ...r.filters.map((f) => h("div", { class: "sub" }, tf("prof.filter", { name: f.name, gpu: fine(f.gpuMs), cpu: fine(f.cpuMs) }))),
        pesa ? h("div", { class: "sub" }, t("obstip." + r.label)) : null,
      ),
      h("td", null, h("span", { class: `chip ${level === "high" ? "warn" : level === "low" ? "ok" : ""}` }, t("obsm.l_" + level))),
      h("td", null, fine(r.gpuMs)),
      h("td", null, fine(r.cpuMs)),
    );
  };
  const grid = (first: string, rows: ProfileRow[]) =>
    h(
      "table",
      { class: "roles" },
      h("thead", null, h("tr", null, ...[first, "prof.c_weight", "prof.c_gpu", "prof.c_cpu"].map((k) => h("th", null, t(k))))),
      h("tbody", null, ...rows.map(row)),
    );

  const render = (p: ObsProfile) => {
    const rows = profileRows(p, "input");
    const scenes = profileRows(p, "scene").map((s) => ({ ...s, label: "scene_total" }));
    if (rows.length === 0) return replace(table, h("p", null, t("prof.empty")));
    const total = profileTotal(rows);
    replace(
      table,
      h("p", null, tf("prof.total", { gpu: fine(total.gpuMs), cpu: fine(total.cpuMs), frame: fine(p.frame_ns / 1e6) })),
      grid("prof.c_source", rows),
      scenes.length > 0 ? h("h3", null, t("prof.scenes")) : null,
      scenes.length > 0 ? grid("prof.c_scene", scenes) : null,
      h("p", { class: "sub" }, t("prof.note")),
    );
  };

  replace(
    box,
    h("h2", null, t("prof.title")),
    h("p", { class: "sub" }, t("prof.intro")),
    h("div", { class: "check-actions" }, start, stop),
    message,
    help,
    table,
  );
}
