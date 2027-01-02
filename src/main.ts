import "./style.css";
import { h, replace } from "./dom";
import { parseStore } from "./goals";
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
import { onPrefs } from "./prefs";
import { mountBaseline } from "./views/baseline";
import { mountGames } from "./views/games";
import { mountGoals } from "./views/goals";
import { mountHeadset } from "./views/headset";
import { mountHome } from "./views/home";
import { mountLive } from "./views/live";
import { mountLiveReport } from "./views/live-report";
import { mountObs } from "./views/obs";
import { mountLiveAlerts } from "./views/live-alerts";
import { mountPc } from "./views/pc";
import { mountPrecheck } from "./views/precheck";
import { mountLook, mountSettings } from "./views/settings";
import { mountShare } from "./views/share";
import { mountShell, type SectionId } from "./views/shell";
import { mountStutter } from "./views/stutter";
import { mountTools } from "./views/tools";
import { mountVrSearch } from "./views/vrsearch";
import { mountVrTune } from "./views/vrtune";
import { mountWinTune } from "./views/wintune";
import { mountWelcome } from "./views/welcome";

document.title = t("app.title");
document.documentElement.lang = lang;
onPrefs((p) => (document.documentElement.dataset.accent = p.accent));
const app = document.getElementById("app");

if (app) {
  const card = () => h("div", { class: "card" });
  const link = (name: Parameters<typeof openLink>[0], css = "link") => h("button", { class: css, onclick: () => void openLink(name).catch(() => undefined) }, t("foot." + name));
  const brand = h("div", { class: "brand" }, h("img", { src: icon, alt: "", width: "28", height: "28" }), t("app.title"));

  const enter: Partial<Record<SectionId, () => void>> = {};
  const { panels, go, top } = mountShell(app, [link("kofi", "kofi")], (id) => enter[id]?.());
  app.querySelector(".side")?.prepend(brand);
  const banner = h("div", { class: "live-alerts", role: "alert" });
  const notice = h("div", { role: "status" });
  top.append(banner, notice);

  // Transmitir
  const [preBox, goalsBox, liveBox, stutterBox, reportBox] = [card(), card(), h("div"), card(), card()];
  const [checkBox, alertsBox] = [h("div"), h("div")];
  preBox.append(checkBox, alertsBox);
  panels.pre.append(preBox, goalsBox);
  onPrefs((p) => (preBox.hidden = !p.stream));
  const goals = mountGoals(goalsBox, go);
  panels.live.append(liveBox, stutterBox);
  const live = mountLive(liveBox);
  const stutter = mountStutter(stutterBox);
  panels.streams.append(reportBox);
  const report = mountLiveReport(reportBox);
  const obs = mountObs(panels.obs);
  const baseline = mountBaseline(panels.baseline);

  // Mi equipo
  const [pcBox, toolsBox] = [card(), card()];
  panels.pc.append(pcBox, toolsBox);
  const pc = mountPc(pcBox);
  const tools = mountTools(toolsBox);
  const pre = mountPrecheck(checkBox, { go, goal: () => ({ profile: goals.profile(), state: goals.state() }), tools: () => tools.heavy() });
  const alerts = mountLiveAlerts(banner, alertsBox, () => goals.profile());

  const headset = mountHeadset(panels.headset);
  mountVrSearch(panels.vrsearch);
  const vrtune = mountVrTune(panels.vrtune);
  const wintune = mountWinTune(panels.wintune);
  const games = mountGames(panels.games, () => go("baseline"));

  // Inicio
  const [shareAsk, homeBox] = [card(), h("div")];
  panels.home.append(homeBox, shareAsk);
  const home = mountHome(homeBox, {
    go,
    open(id) {
      go("games");
      games.open(id);
    },
    goal: () => ({ fps: goals.profile().fps, vr: goals.profile().vr, state: goals.state() }),
  });

  // Ajustes
  const [lookBox, setBox, shareBox, aboutBox] = [card(), card(), card(), card()];
  const [settings, shareFoot] = [h("div", { class: "settings" }), h("div", { class: "settings" })];
  setBox.append(h("h2", null, t("set.title")), settings);
  shareBox.append(h("h2", null, t("set.share")), shareFoot);
  const version = h("p", { class: "sub" });
  void appVersion().then((v) => replace(version, `${t("app.title")} ${v}`), () => undefined);
  aboutBox.append(h("h2", null, t("set.about")), version, h("div", { class: "check-actions" }, link("releases"), link("repo"), link("issues"), link("kofi")));
  panels.settings.append(lookBox, setBox, shareBox, aboutBox);
  mountLook(lookBox);
  mountSettings(settings, notice);
  mountShare(shareAsk, shareFoot);

  Object.assign(enter, {
    home: () => home.refresh(),
    pre: () => void goals.refresh(),
    live: () => void stutter.refresh(),
    streams: () => void report.refresh(),
    obs: () => obs.refresh(),
    headset: () => headset.refresh(),
    vrtune: () => void vrtune.refresh(),
    wintune: () => void wintune.refresh(),
    games: () => games.refresh(),
    pc: () => {
      void pc.refresh();
      void tools.refresh();
    },
  } satisfies typeof enter);
  void goals.refresh();
  go("home");

  const welcomeBox = h("div", { class: "welcome", hidden: true });
  document.body.append(welcomeBox);
  const welcome = mountWelcome(welcomeBox, { now: () => parseStore(localStorage.getItem("goals")).selected, set: (id) => goals.choose(id) });
  onPrefs((p) => {
    app.inert = !p.met;
    if (!p.met) welcome.open();
  });

  void onSnapshot((s) => {
    goals.onSnapshot(s);
    pre.onSnapshot(s);
    alerts.onSnapshot(s);
    tools.onSnapshot(s);
    live.onSnapshot(s);
    games.onSnapshot(s);
    obs.onSnapshot(s);
    home.onSnapshot(s);
  });
  void onSessionDone((r) => {
    if (!isGameSession(r)) return baseline.onDone(r);
    games.onDone(r);
    obs.onTestDone();
  });
  void onSessionError((code) => {
    if (sessionOwner.kind === "baseline") return baseline.onError(code);
    games.onError(code);
    obs.onTestError(code);
  });
}
