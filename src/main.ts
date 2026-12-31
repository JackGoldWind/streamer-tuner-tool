import "./style.css";
import { h, replace } from "./dom";
import { lang, t } from "./i18n";
import icon from "./icon.png";
import {
  appVersion,
  isGameSession,
  onSessionDone,
  onSessionError,
  onSnapshot,
  openLink,
  sessionOwner,
} from "./ipc";
import { mountBaseline } from "./views/baseline";
import { mountGames } from "./views/games";
import { mountGoals } from "./views/goals";
import { mountHeadset } from "./views/headset";
import { mountLive } from "./views/live";
import { mountLiveReport } from "./views/live-report";
import { mountObs } from "./views/obs";
import { mountLiveAlerts } from "./views/live-alerts";
import { mountPc } from "./views/pc";
import { mountPrecheck } from "./views/precheck";
import { mountSettings } from "./views/settings";
import { mountShare } from "./views/share";
import { mountStutter } from "./views/stutter";
import { mountTools } from "./views/tools";
import { mountVrSearch } from "./views/vrsearch";

document.title = t("app.title");
document.documentElement.lang = lang;
const app = document.getElementById("app");

if (app) {
  const TABS = [
    ["home", "tab.home"],
    ["live", "tab.live"],
    ["streams", "tab.streams"],
    ["headset", "tab.headset"],
    ["vrsearch", "tab.vrsearch"],
    ["obs", "tab.obs"],
    ["baseline", "tab.baseline"],
    ["games", "tab.games"],
  ] as const;
  type TabId = (typeof TABS)[number][0];

  const panels = {} as Record<TabId, HTMLElement>;
  const buttons = {} as Record<TabId, HTMLElement>;
  let headset: { refresh(): void } | null = null;
  let obs: ReturnType<typeof mountObs> | null = null;
  const select = (id: TabId) => {
    if (id === "headset" && panels.headset.hidden) headset?.refresh();
    if (id === "home") {
      void goals.refresh();
      void tools.refresh();
    }
    if (id === "live") {
      void pc.refresh();
      void stutter.refresh();
    }
    if (id === "streams") void report.refresh();
    if (id === "games") games.refresh();
    if (id === "obs" && panels.obs.hidden) obs?.refresh();
    for (const [tid] of TABS) {
      panels[tid].hidden = tid !== id;
      buttons[tid].setAttribute("aria-selected", String(tid === id));
    }
  };

  const nav = h("nav", { class: "tabs", role: "tablist" });
  for (const [id, key] of TABS) {
    buttons[id] = h("button", { role: "tab", class: "tab", onclick: () => select(id) }, t(key));
    panels[id] = h("section", { role: "tabpanel", class: "panel" });
    nav.appendChild(buttons[id]);
  }
  const link = (name: Parameters<typeof openLink>[0], css = "link") => h("button", { class: css, onclick: () => void openLink(name).catch(() => undefined) }, t("foot." + name));
  const banner = h("div", { class: "live-alerts", role: "alert" });
  const [notice, settings] = [h("div", { role: "status" }), h("div", { class: "settings" })];
  const [shareAsk, shareFoot] = [h("div", { class: "card" }), h("div", { class: "settings" })];
  const version = h("span", { class: "sub" });
  void appVersion().then((v) => replace(version, `${t("app.title")} ${v}`), () => undefined);
  app.append(
    h("h1", null, h("img", { src: icon, alt: "", width: "28", height: "28" }), t("app.title")),
    nav,
    banner,
    notice,
    ...TABS.map(([id]) => panels[id]),
    h("footer", null, version, link("releases"), link("repo"), link("issues"), link("kofi", "btn kofi"), settings, shareFoot),
  );

  const [preBox, goalsBox, toolsBox] = [h("div", { class: "card" }), h("div", { class: "card" }), h("div", { class: "card" })];
  const [checkBox, alertsBox] = [h("div"), h("div")];
  preBox.append(checkBox, alertsBox);
  panels.home.append(shareAsk, preBox, goalsBox, toolsBox);
  const goals = mountGoals(goalsBox, (tab) => select(tab));
  const tools = mountTools(toolsBox);
  const pre = mountPrecheck(checkBox, { go: (tab) => select(tab), goal: () => ({ profile: goals.profile(), state: goals.state() }), tools: () => tools.heavy() });
  const alerts = mountLiveAlerts(banner, alertsBox, () => goals.profile());

  const [liveBox, stutterBox, pcBox] = [h("div"), h("div", { class: "card" }), h("div", { class: "card" })];
  panels.live.append(liveBox, stutterBox, pcBox);
  const live = mountLive(liveBox);
  const pc = mountPc(pcBox);
  const stutter = mountStutter(stutterBox);
  const reportBox = h("div", { class: "card" });
  panels.streams.append(reportBox);
  const report = mountLiveReport(reportBox);
  headset = mountHeadset(panels.headset);
  mountVrSearch(panels.vrsearch);
  obs = mountObs(panels.obs);
  const baseline = mountBaseline(panels.baseline);
  const games = mountGames(panels.games, () => select("baseline"));
  mountSettings(settings, notice);
  mountShare(shareAsk, shareFoot);
  select("home");

  void onSnapshot((s) => {
    goals.onSnapshot(s);
    pre.onSnapshot(s);
    alerts.onSnapshot(s);
    tools.onSnapshot(s);
    live.onSnapshot(s);
    games.onSnapshot(s);
    obs?.onSnapshot(s);
  });
  void onSessionDone((r) => {
    if (!isGameSession(r)) return baseline.onDone(r);
    games.onDone(r);
    obs?.onTestDone();
  });
  void onSessionError((code) => {
    if (sessionOwner.kind === "baseline") return baseline.onError(code);
    games.onError(code);
    obs?.onTestError(code);
  });
}
