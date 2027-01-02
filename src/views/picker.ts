import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { errorText, gameAdd, gameAddedSet, gamesAddFolder, gamePrograms, gamesInstalled, type InstalledGame } from "../ipc";
import { byRecent, MAX_FOUND, parsePicks, searchGames } from "../library";
import { cover } from "./covers";

export interface Picked {
  id: string;
  name: string;
  /** `null` mientras se busca; vacío si no se encontró. */
  exe: string | null;
}
const PICKS = "lib-picks";
export const readPicks = () => parsePicks(localStorage.getItem(PICKS));

let library: Promise<InstalledGame[]> | null = null;
/** Los juegos instalados se leen una vez; `again` vuelve a mirar. */
export function installed(again = false): Promise<InstalledGame[]> {
  if (!library || again) {
    const asked = gamesInstalled();
    library = asked;
    asked.catch(() => (library = library === asked ? null : library));
  }
  return library;
}

/** Lista de juegos instalados con buscador: vale con el juego cerrado. `status` va junto al juego elegido. */
export function mountPicker(pick: (p: Picked) => void): { el: HTMLElement; status: HTMLElement; choose(id: string): Promise<void>; mark(exe: string | null): void } {
  let games: InstalledGame[] | null = null;
  let order: InstalledGame[] = [];
  let picked: string | null = null;
  let turn = 0;
  const input = h("input", { type: "search", id: "game-find", placeholder: t("lib.placeholder"), "aria-label": t("lib.title") });
  const count = h("span", { class: "sub" });
  const list = h("div", { class: "lib-list" });
  const loading = h("div", { role: "status" });
  const status = h("div", { role: "status" });
  /** Los enlaces de un juego añadido por el usuario. */
  const own = h("div");
  const say = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "alert-text" : "sub" }, text) : null);

  const choose = async (g: InstalledGame) => {
    const mine = ++turn;
    const use = (exe: string) => {
      try {
        localStorage.setItem(PICKS, JSON.stringify({ ...readPicks(), [g.id]: { at: Date.now(), exe } }));
      } catch {
        // Sin almacenamiento solo se pierde el orden de la lista.
      }
      pick({ id: g.id, name: g.name, exe });
    };
    // La página cambia ya: buscar el programa en el disco puede tardar varios segundos.
    picked = g.id;
    light();
    paintOwn(g, false);
    const before = readPicks()[g.id]?.exe ?? null;
    say(before ? "" : tf("lib.looking", { name: g.name }));
    if (before) use(before);
    else pick({ id: g.id, name: g.name, exe: null });
    try {
      const programs = await gamePrograms(g.id);
      if (mine !== turn) return;
      if (!programs.length) {
        if (before) return say("");
        pick({ id: g.id, name: g.name, exe: "" });
        return say(tf("lib.no_program", { name: g.name }), true);
      }
      const others = h("select", { id: "game-program" }, ...programs.map((p) => h("option", { value: p }, p)));
      others.value = before && programs.includes(before) ? before : programs[0];
      others.addEventListener("change", () => use(others.value));
      replace(status, programs.length > 1 ? h("label", { class: "sub", for: "game-program" }, t("lib.program"), " ", others) : null);
      if (others.value !== before) use(others.value);
    } catch (e) {
      if (mine === turn) say(errorText(e), true);
    }
  };

  /** Cambiar el nombre o quitar de la lista; las tiendas ponen el suyo. */
  const paintOwn = (g: InstalledGame, naming: boolean, note = "") => {
    if (!g.added) return replace(own, note ? h("div", { class: "sub" }, note) : null);
    const name = h("input", { type: "text", id: "own-name", maxlength: "80", value: g.name });
    const set = async (to: string | null) => {
      try {
        await gameAddedSet(g.id, to);
        await load(true);
        const now = games?.find((x) => x.id === g.id);
        if (to !== null && now) return void choose(now);
        picked = null;
        turn++;
        replace(own);
        say("");
        const next = order[0];
        if (next) void choose(next);
      } catch (e) {
        say(errorText(e), true);
      }
    };
    const save = () => void set(name.value);
    name.addEventListener("keydown", (e) => e.key === "Enter" && save());
    replace(
      own,
      note ? h("div", { class: "sub" }, note) : null,
      naming
        ? h("div", { class: "row" }, h("label", { for: "own-name" }, t("lib.name")), name, h("button", { class: "btn", onclick: save }, t("lib.name_save")))
        : h("div", { class: "row" }, h("button", { class: "link", onclick: () => paintOwn(g, true) }, t("lib.rename")), h("button", { class: "link", onclick: () => (g.added === "hand" || window.confirm(t("lib.forget_folder_ask"))) && void set(null) }, t(g.added === "hand" ? "lib.forget" : "lib.forget_folder"))),
    );
    if (naming) name.focus();
  };

  /** Señala el elegido sin rehacer la lista. */
  const light = () => {
    for (const b of list.querySelectorAll<HTMLElement>(".lib-game")) b.dataset.id === picked ? b.setAttribute("aria-current", "true") : b.removeAttribute("aria-current");
  };
  const paint = () => {
    if (!games) return;
    const found = searchGames(order, input.value);
    count.textContent = tf("lib.count", { n: games.length });
    replace(
      list,
      ...found.slice(0, MAX_FOUND).map((g) =>
        h("button", { class: "lib-game", "data-id": g.id, "aria-current": g.id === picked ? "true" : undefined, onclick: () => void choose(g) }, cover(g, "small"), h("span", null, g.name, h("span", { class: "sub" }, t("lib.s_" + g.store)))),
      ),
      found.length === 0 ? h("p", { class: "sub" }, t(games.length ? "lib.nothing" : "lib.empty")) : found.length > MAX_FOUND ? h("p", { class: "sub" }, tf("lib.more", { n: found.length - MAX_FOUND })) : null,
    );
  };
  const load = async (again = false) => {
    replace(loading, h("p", { class: "sub" }, t("lib.loading")));
    try {
      games = await installed(again);
      // El orden se decide aquí: si cambiara al elegir, la lista se movería bajo el ratón.
      order = byRecent(games, readPicks());
      replace(loading);
      paint();
    } catch (e) {
      replace(loading, h("p", { class: "alert-text" }, errorText(e)));
    }
  };
  input.addEventListener("input", paint);
  input.addEventListener("keydown", (e) => {
    const first = list.querySelector<HTMLButtonElement>(".lib-game");
    if (e.key === "Enter" && first && input.value.trim()) first.click();
  });
  void load();
  /** Abre la ventana de Windows; mientras tanto no se puede abrir otra. */
  const adding = async (work: () => Promise<void>) => {
    add.disabled = addFolder.disabled = true;
    replace(loading, h("p", { class: "sub" }, t("lib.add_busy")));
    let text = "";
    let bad = false;
    try {
      await work();
    } catch (e) {
      [text, bad] = [errorText(e), true];
    }
    add.disabled = addFolder.disabled = false;
    if (bad) replace(loading, h("p", { class: "alert-text" }, text));
    else if (loading.textContent === t("lib.add_busy")) replace(loading);
  };
  const add = h("button", { class: "link", onclick: () => void adding(async () => {
    const got = await gameAdd();
    if (!got) return;
    input.value = "";
    await load(true);
    const g = games?.find((x) => x.id === got.id);
    if (!g) return;
    void choose(g);
    paintOwn(g, !got.known && g.added !== null, t(got.known || !g.added ? "lib.added_known" : "lib.added_new").replace("{name}", g.name));
    list.querySelector(`[data-id="${g.id}"]`)?.scrollIntoView({ block: "nearest" });
  }) }, t("lib.add"));
  const addFolder = h("button", { class: "link", onclick: () => void adding(async () => {
    const n = await gamesAddFolder();
    if (n === null) return;
    if (n) await load(true);
    replace(loading, h("p", { class: n ? "found" : "sub" }, n ? tf("lib.added_folder", { n }) : t("lib.added_none")));
  }) }, t("lib.add_folder"));
  const again = h("button", { class: "link", onclick: () => void load(true) }, t("lib.again"));
  return {
    el: h("div", { class: "lib" }, input, loading, list, h("div", { class: "lib-foot" }, count, again), h("div", { class: "lib-foot" }, add, addFolder)),
    status: h("div", null, status, own),
    async choose(id) {
      if (!games) await load();
      const g = games?.find((x) => x.id === id);
      if (g) await choose(g);
    },
    mark(exe) {
      // Se eligió un programa abierto que no es el de la lista.
      if (!picked || exe === null || exe === readPicks()[picked]?.exe) return;
      picked = null;
      turn++;
      replace(status);
      replace(own);
      light();
    },
  };
}
