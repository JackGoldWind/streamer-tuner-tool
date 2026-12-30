import { h, replace } from "../dom";
import { formatDate, setupText, tf } from "../format";
import { t } from "../i18n";
import { listWindowedProcesses, obsSaved, obsSavedApply, obsSavedRemove, obsSavedSet, type ObsReport, type SavedSettings, type WindowedProcess } from "../ipc";
import { keepSelection } from "../select";

/** Ajustes predeterminados y ajustes de cada juego. `run` hace el cambio y después relee todo. */
export function mountSaved(
  box: HTMLElement,
  run: (job: () => Promise<unknown>, done: string) => Promise<void>,
): { refresh(r: ObsReport): Promise<void> } {
  const game = h("select", { id: "saved-game" });
  let list: SavedSettings[] = [];
  let procs: WindowedProcess[] = [];
  let running = false;

  const find = (exe: string) => list.find((s) => s.game.toLowerCase() === exe.toLowerCase());
  const name = (exe: string) => exe || t("saved.default");

  const save = (exe: string) => {
    if (find(exe) && !window.confirm(tf("saved.replace_confirm", { name: name(exe) }))) return;
    void run(() => obsSavedSet(exe), tf("saved.saved", { name: name(exe) }));
  };
  const use = (s: SavedSettings) => {
    if (window.confirm(tf("saved.use_confirm", { name: name(s.game) }))) void run(() => obsSavedApply(s.game), t("saved.used"));
  };
  const remove = (s: SavedSettings) => {
    if (window.confirm(tf("saved.remove_confirm", { name: name(s.game) }))) void run(() => obsSavedRemove(s.game), t("saved.removed"));
  };

  const state = (s: SavedSettings) => [
    h("p", { class: "sub" }, `${s.setup ? setupText(s.setup) : t("metric.na")} · ${formatDate(s.at)}`),
    s.current ? h("p", { class: "found" }, t("saved.current")) : null,
  ];
  const useButton = (s: SavedSettings, key: string) => h("button", { class: "btn", disabled: running || s.current, onclick: () => use(s) }, t(key));

  const loadGames = async () => {
    procs = await listWindowedProcesses().catch(() => []);
    render();
  };

  const render = () => {
    const def = find("");
    const games = list.filter((s) => s.game !== "");
    const isOpen = (s: SavedSettings) => procs.some((p) => p.exe.toLowerCase() === s.game.toLowerCase());
    const prev = game.value;
    const exes = [...new Set(procs.map((p) => p.exe))];
    replace(game, ...exes.map((e) => h("option", { value: e }, e)));
    game.value = keepSelection(prev, exes, exes[0] ?? "");
    replace(
      box,
      h("h2", null, t("saved.title")),
      h("p", null, t("saved.intro")),
      running && list.length ? h("p", { class: "alert-text" }, t("saved.close_obs")) : null,
      h("h3", null, t("saved.default")),
      ...(def ? state(def) : [h("p", { class: "sub" }, t("saved.no_default"))]),
      h(
        "div",
        { class: "check-actions" },
        h("button", { class: `btn ${def ? "secondary" : ""}`, onclick: () => save("") }, t(def ? "saved.update_default" : "saved.save_default")),
        def ? useButton(def, "saved.use_default") : null,
      ),
      h("h3", null, t("saved.games")),
      games.length === 0 ? h("p", { class: "sub" }, t("saved.no_games")) : null,
      ...games.map((s) =>
        h(
          "div",
          null,
          h("p", null, h("strong", null, s.game)),
          ...state(s),
          isOpen(s) && !s.current ? h("p", { class: "alert-text" }, t("saved.open_other")) : null,
          h(
            "div",
            { class: "check-actions" },
            useButton(s, "saved.use"),
            h("button", { class: "btn secondary", onclick: () => save(s.game) }, t("saved.update")),
            h("button", { class: "btn secondary", onclick: () => remove(s) }, t("saved.remove")),
          ),
        ),
      ),
      exes.length
        ? h(
            "div",
            { class: "form" },
            h("label", { for: "saved-game" }, t("games.game"), game),
            h("button", { class: "btn secondary", onclick: () => save(game.value) }, t("saved.save_game")),
          )
        : h("p", { class: "sub" }, t("saved.open_game")),
      h("button", { class: "btn secondary", onclick: () => void loadGames() }, t("games.refresh")),
    );
  };

  return {
    async refresh(r) {
      running = r.obs_running;
      [list, procs] = await Promise.all([obsSaved(), listWindowedProcesses().catch(() => [])]);
      render();
    },
  };
}
