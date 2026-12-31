import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, gamePrograms, gamesInstalled, type InstalledGame } from "../ipc";
import { MAX_FOUND, searchGames } from "../library";

export interface Picked {
  name: string;
  exe: string;
}

/** Buscador de juegos instalados: vale con el juego cerrado. */
export function mountPicker(pick: (p: Picked) => void): { el: HTMLElement; open(): void } {
  let games: InstalledGame[] | null = null;
  let turn = 0;
  const input = h("input", { type: "search", id: "game-find", placeholder: t("lib.placeholder") });
  const count = h("span", { class: "sub" });
  const list = h("div", { class: "lib-list" });
  const status = h("div", { role: "status" });
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "sub" }, text) : null);

  const choose = async (g: InstalledGame) => {
    const mine = ++turn;
    say(tf("lib.looking", { name: g.name }));
    try {
      const programs = await gamePrograms(g.id);
      if (mine !== turn) return;
      if (!programs.length) return say(tf("lib.no_program", { name: g.name }), true);
      const others = h("select", { id: "game-program" }, ...programs.map((p) => h("option", { value: p }, p)));
      others.addEventListener("change", () => pick({ name: g.name, exe: others.value }));
      replace(status, h("div", { class: "found" }, tf("lib.picked", { name: g.name })), programs.length > 1 ? h("label", { class: "sub", for: "game-program" }, t("lib.program"), " ", others) : null);
      input.value = "";
      list.hidden = true;
      pick({ name: g.name, exe: programs[0] });
    } catch (e) {
      if (mine === turn) say(errorText(e), true);
    }
  };

  const paint = () => {
    if (!games) return;
    const found = searchGames(games, input.value);
    count.textContent = tf("lib.count", { n: games.length });
    replace(
      list,
      ...found.slice(0, MAX_FOUND).map((g) => h("button", { class: "lib-game", onclick: () => void choose(g) }, h("span", null, g.name), h("span", { class: "sub" }, t("lib.s_" + g.store)))),
      found.length === 0 ? h("p", { class: "sub" }, t(games.length ? "lib.nothing" : "lib.empty")) : found.length > MAX_FOUND ? h("p", { class: "sub" }, tf("lib.more", { n: found.length - MAX_FOUND })) : null,
    );
  };

  const load = async () => {
    say(t("lib.loading"));
    try {
      games = await gamesInstalled();
      say("");
      paint();
    } catch (e) {
      say(errorText(e), true);
    }
  };
  const open = () => {
    list.hidden = false;
    if (games) paint();
    else void load();
  };
  input.addEventListener("focus", open);
  input.addEventListener("input", open);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") list.hidden = true;
    const first = list.querySelector<HTMLButtonElement>(".lib-game");
    if (e.key === "Enter" && first && input.value.trim()) first.click();
  });
  list.hidden = true;
  void gamesInstalled().then((l) => ((games = l), paint()), () => undefined);
  const again = h("button", { class: "link", onclick: () => ((list.hidden = false), void load()) }, t("lib.again"));
  return { el: h("div", { class: "lib" }, h("label", { for: "game-find" }, t("lib.title")), h("div", { class: "lib-top" }, input, count, again), list, status), open: () => input.focus() };
}
