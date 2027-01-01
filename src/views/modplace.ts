import { h } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { packsDevelopers, packsPlacePick, packsPlaceSet, type ModGame, type ModPlace } from "../ipc";
import { placeNotes } from "../mods";

type Host = { game(): ModGame; still(): boolean; run(work: () => Promise<unknown>, done: string): void; fail(e: unknown): void; render(): void };

/** Dónde se guardan los mods de un juego y si se copian o se enlazan. */
export function placeChooser(host: Host) {
  let links: boolean | null = null;
  let picked: ModPlace | "app" | null = null;
  let open = false;
  const reset = () => {
    links = null;
    picked = null;
  };
  return {
    reset,
    view(now: ModPlace): HTMLElement {
      const w = picked && picked !== "app" ? picked : now;
      const on = links ?? now.links;
      const disk = (k: string | null) => t("mod.disk_" + (k ?? "unknown"));
      const radio = (value: boolean) => {
        const el = h("input", { type: "radio", name: "mod-links", id: "mod-links-" + value });
        el.checked = on === value;
        el.addEventListener("change", () => {
          links = value;
          host.render();
        });
        const k = value ? "links" : "copies";
        return h("div", { class: "mod-choice" }, h("label", { class: "inline" }, el, h("strong", null, t("mod.w_" + k))), h("div", { class: "sub" }, t(`mod.w_${k}_help`)));
      };
      const notes = picked === "app" ? [] : placeNotes(on, w);
      const blocked = notes.includes("permission");
      const same = on === now.links && !picked;
      const choose = () => void packsPlacePick(host.game()).then((n) => n && ((picked = n), host.render()), host.fail);
      const apply = () =>
        host.run(async () => {
          await packsPlaceSet(host.game(), on, picked === "app" ? "app" : picked ? "picked" : "keep");
          reset();
        }, t("mod.w_done"));
      const el = h(
        "details",
        { class: "mod" },
        h("summary", null, h("strong", null, t("mod.w_title")), h("span", { class: "sub" }, `${t(now.links ? "mod.w_links" : "mod.w_copies")} · ${now.app ? t("mod.w_app") : now.folder}`)),
        radio(false),
        radio(true),
        h("p", null, tf("mod.w_folder", { folder: picked === "app" ? t("mod.w_app") : w.app ? t("mod.w_app") : w.folder })),
        picked === "app" ? null : h("p", { class: "sub" }, tf("mod.w_disks", { game: disk(w.game_disk), mods: disk(w.mods_disk) })),
        h("div", { class: "row" }, h("button", { class: "btn secondary", onclick: choose }, t("mod.w_pick")), now.app && !picked ? null : h("button", { class: "btn secondary", onclick: () => ((picked = now.app ? null : "app"), host.render()) }, t("mod.w_use_app"))),
        ...notes.map((n) => h("p", { class: n === "slower" || n === "permission" || n === "unplug" ? "alert-text" : "sub" }, t("mod.w_note_" + n))),
        blocked ? h("button", { class: "link", onclick: () => void packsDevelopers().catch(host.fail) }, t("mod.w_developers")) : null,
        h("p", { class: "sub" }, t("mod.w_scope")),
        h("button", { class: "btn", disabled: host.still() || same || blocked, onclick: apply }, t("mod.w_apply")),
      );
      el.open = open;
      el.addEventListener("toggle", () => (open = el.open));
      return el;
    },
  };
}
