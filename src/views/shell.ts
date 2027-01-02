import { h, replace } from "../dom";
import { t } from "../i18n";
import { onPrefs, prefs } from "../prefs";

/** Cada pantalla y la sección del menú en la que está. */
const SECTIONS = {
  home: ["home"],
  games: ["games"],
  stream: ["pre", "live", "streams", "obs", "baseline"],
  vr: ["headset", "vrtune", "vrsearch"],
  system: ["wintune"],
  pc: ["pc"],
  settings: ["settings"],
} as const;
type Section = keyof typeof SECTIONS;
export type SectionId = (typeof SECTIONS)[Section][number];
/** Solo sirven a quien transmite. */
const STREAM_ONLY: SectionId[] = ["streams", "obs", "baseline"];

/** Menú lateral, con las pantallas de cada sección arriba. `entered` avisa al entrar en una. */
export function mountShell(root: HTMLElement, extra: HTMLElement[], entered: (id: SectionId) => void): { panels: Record<SectionId, HTMLElement>; go(id: SectionId): void; top: HTMLElement } {
  const all = Object.keys(SECTIONS) as Section[];
  const ids = all.flatMap((s) => [...SECTIONS[s]] as SectionId[]);
  const panels = Object.fromEntries(ids.map((id) => [id, h("section", { class: "panel", hidden: true })])) as Record<SectionId, HTMLElement>;
  const last: Partial<Record<Section, SectionId>> = {};
  let now: SectionId = "home";
  let started = false;
  const sectionOf = (id: SectionId) => all.find((s) => (SECTIONS[s] as readonly string[]).includes(id)) ?? "home";
  const menu = Object.fromEntries(all.map((s) => [s, h("button", { onclick: () => go(last[s] ?? SECTIONS[s][0]) })])) as unknown as Record<Section, HTMLElement>;
  const tabs = h("nav", { class: "tabs", "aria-label": t("nav.inside") });
  const top = h("div");
  const main = h("main", null, top, tabs, ...ids.map((id) => panels[id]));

  const paint = () => {
    const p = prefs();
    const section = sectionOf(now);
    for (const s of all) {
      replace(menu[s], t(s === "stream" && !p.stream ? "nav.play" : "nav." + s));
      if (s === section) menu[s].setAttribute("aria-current", "page");
      else menu[s].removeAttribute("aria-current");
    }
    menu.vr.hidden = !p.vr && section !== "vr";
    for (const id of ids) panels[id].hidden = id !== now;
    const inside = (SECTIONS[section] as readonly SectionId[]).filter((id) => p.stream || !STREAM_ONLY.includes(id) || id === now);
    tabs.hidden = inside.length < 2;
    replace(tabs, ...inside.map((id) => h("button", { class: "tab", "aria-selected": String(id === now), onclick: () => go(id) }, t("tab." + (id === "pre" && !p.stream ? "goal" : id)))));
  };
  const go = (id: SectionId) => {
    const same = started && now === id;
    started = true;
    now = id;
    last[sectionOf(id)] = id;
    paint();
    if (same) return;
    main.scrollTo(0, 0);
    entered(id);
  };
  root.append(h("aside", { class: "side" }, h("nav", { "aria-label": t("nav.menu") }, ...all.map((s) => menu[s])), ...extra), main);
  onPrefs(paint);
  return { panels, go, top };
}
