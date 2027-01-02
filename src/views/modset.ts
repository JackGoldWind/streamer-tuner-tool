import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { type ModGame, type ModItem, type ModSheet } from "../ipc";
import { edits, fromHex, groups, modText, rows, technical, toHex, valid } from "../modset";

type Hooks = { game(): ModGame; still(): boolean; run(work: () => Promise<unknown>, done: string): Promise<void>; fail(e: unknown): void; render(): void };
/** De dónde salen los ajustes y cómo se enseñan. */
export type Source = {
  read(id: string): Promise<ModSheet[]>;
  write(g: ModGame, id: string, file: string, values: Record<string, string>): Promise<void>;
  /** Textos de ayuda y de «volver a como viene». */
  help: string;
  normal: string;
  reset: string;
  rest: string;
  /** El botón que los despliega. */
  open?: string;
  /** Si no hay ninguno. */
  none?: string;
  text?(i: ModItem): { name: string; help: string };
  rare?(i: ModItem): boolean;
};

/** Los ajustes propios de cada mod, desplegados debajo de él. */
export function modSettings(hooks: Hooks, from: Source) {
  const text = from.text ?? ((i: ModItem) => ({ name: modText(i.name), help: modText(i.help) }));
  const rare = from.rare ?? technical;
  /** Se conservan al volver a dibujar la lista, con lo que esté a medias. */
  const open = new Map<string, { box: HTMLElement; redraw(): void }>();
  let game = "";

  const panel = (id: string) => {
    const box = h("div", { class: "mod-set" }, h("p", { class: "sub" }, t("ms.loading")));
    let pages: ModSheet[] = [];
    let drafts: Record<string, string>[] = [];
    const load = async () => {
      pages = await from.read(id);
      drafts = pages.map(() => ({}));
      draw();
    };
    const draw = () => {
      if (!pages.length) return;
      const unfold = [...box.querySelectorAll("details")].map((d) => d.open);
      const count = () => pages.reduce((n, p, k) => {
        const e = edits(p, drafts[k]!);
        return n + rows(p.items).filter((r) => r.some((i) => i.key in e)).length;
      }, 0);
      const good = () => pages.every((p, k) => p.items.every((i) => !(i.key in edits(p, drafts[k]!)) || valid(i, drafts[k]![i.key]!)));
      const save = h("button", { class: "btn", onclick: () => void store() }, t("ms.save"));
      const undo = h("button", { class: "btn secondary", onclick: () => ((drafts = pages.map(() => ({}))), draw()) }, t("ms.undo"));
      const tell = h("span", { class: "sub" });
      const refresh = () => {
        const n = count();
        save.disabled = !n || !good() || hooks.still();
        undo.hidden = !n;
        tell.textContent = n ? (good() ? tf(n === 1 ? "ms.change" : "ms.changes", { n }) : t("ms.wrong")) : "";
      };
      const store = () =>
        hooks.run(async () => {
          for (const [k, p] of pages.entries()) {
            const e = edits(p, drafts[k]!);
            if (Object.keys(e).length) await from.write(hooks.game(), id, p.file, e);
          }
          await load();
        }, t("ms.saved"));

      const row = (l: ModItem[], k: number, repeated: boolean): HTMLElement => {
        const i = l[0]!;
        const color = l.length === 3;
        const now = (x: ModItem) => drafts[k]![x.key] ?? x.value;
        const field = `ms-${id}-${k}-${i.key}`;
        const set = (x: ModItem, v: string) => {
          drafts[k]![x.key] = v;
          refresh();
          differs();
        };
        /** «Como viene»: el mod decide, y dice qué pondría. */
        const free = i.normal === "auto";
        const plain = (v: string) => (v === "true" ? t("ms.yes") : v === "false" ? t("ms.no") : modText(v));
        const auto = i.auto ? tf("ms.auto_is", { value: plain(i.options.find((o) => o.value === i.auto.split(" ")[0])?.name ?? i.auto) }) : t("mod.v_auto");
        const shown = () => (free && now(i) === "auto" && i.kind !== "choice" ? "" : now(i));
        let control: HTMLInputElement | HTMLSelectElement;
        if (i.kind === "choice") {
          const known = i.options.some((o) => o.value === now(i));
          control = h("select", { id: field }, known ? null : h("option", { value: now(i) }, now(i)), ...i.options.map((o) => h("option", { value: o.value }, free && o.value === "auto" ? auto : plain(o.name))));
          control.value = now(i);
        } else if (i.kind === "bool") {
          const c = h("input", { type: "checkbox", id: field });
          c.checked = now(i) === "true";
          control = c;
        } else {
          control = h("input", { type: color ? "color" : i.kind === "text" || free ? "text" : "number", placeholder: free ? auto : undefined, id: field, step: i.kind === "float" ? "any" : undefined, min: i.min === null ? undefined : String(i.min), max: i.max === null ? undefined : String(i.max) });
          control.value = color ? toHex(l.map(now)) : shown();
        }
        const show = () => {
          if (control instanceof HTMLInputElement && i.kind === "bool") control.checked = now(i) === "true";
          else control.value = color ? toHex(l.map(now)) : shown();
        };
        control.addEventListener("input", () => {
          if (color) fromHex(control.value).forEach((v, n) => set(l[n]!, v));
          else set(i, control instanceof HTMLInputElement && i.kind === "bool" ? String(control.checked) : control.value.trim() || (free ? "auto" : ""));
          control.toggleAttribute("aria-invalid", !color && !valid(i, now(i)));
        });
        const normal = l.every((x) => x.normal !== null) ? l.map((x) => x.normal!) : null;
        const said = normal && (color ? toHex(normal) : i.kind === "bool" ? t(normal[0] === "true" ? "ms.on" : "ms.off") : i.kind === "choice" ? modText(i.options.find((o) => o.value === normal[0])?.name ?? normal[0]!) : normal[0]! || t("ms.empty"));
        const back = h("button", { class: "link", onclick: () => (l.forEach((x, n) => set(x, normal![n]!)), control.removeAttribute("aria-invalid"), show()) }, free ? t("ms.normal_auto") : tf(from.normal, { value: said ?? "" }));
        const differs = () => (back.hidden = !normal || l.every((x, n) => now(x) === normal[n]));
        differs();
        const name = h("label", { for: field }, color && i.group ? modText(i.group) : text(i).name);
        // Una explicación igual que la de arriba no se repite.
        const note = repeated ? "" : text(i).help;
        const help = note && h("div", { class: "sub" }, note);
        return h("div", { class: "mod-set-row" }, i.kind === "bool" ? h("div", { class: "inline" }, control, name) : h("div", { class: "mod-set-pair" }, name, control), help || null, back);
      };

      let last = "";
      const list = (items: ModItem[], k: number) =>
        groups(items).flatMap(([g, l]) => {
          const all = rows(l);
          const alone = all.length === 1 && all[0]!.length === 3;
          return [g && !alone ? h("h4", null, modText(g)) : null, ...all.map((r) => {
            const note = text(r[0]!).help;
            const same = note === last;
            last = note;
            return row(r, k, same);
          })];
        });
      const body = pages.flatMap((p, k) => {
        if (p.unreadable) return [h("p", { class: "alert-text" }, t("err.ms_unreadable"))];
        const plain = p.items.filter((i) => !rare(i));
        const rest = p.items.filter(rare);
        return [pages.length > 1 && p.title ? h("h4", null, modText(p.title)) : null, ...list(plain, k), rest.length ? h("details", null, h("summary", null, tf(from.rest, { n: rest.length })), ...list(rest, k)) : null];
      });
      const reset = h("button", { class: "link", onclick: () => {
        pages.forEach((p, k) => p.unreadable || p.items.forEach((i) => i.normal !== null && (drafts[k]![i.key] = i.normal)));
        draw();
      } }, t(from.reset));
      if (from.none && pages.every((p) => !p.unreadable && !p.items.length)) return replace(box, h("p", { class: "sub" }, t(from.none)));
      replace(box, h("p", { class: "sub" }, t(from.help)), ...body, reset, h("div", { class: "row mod-set-end" }, save, undo, tell));
      box.querySelectorAll("details").forEach((d, n) => (d.open = unfold[n] ?? !pages.some((p) => p.items.some((i) => !rare(i)))));
      refresh();
    };
    load().catch((e: unknown) => {
      open.delete(id);
      hooks.render();
      hooks.fail(e);
    });
    return { box, redraw: draw };
  };

  return {
    /** El botón, y el panel si está abierto. */
    of(id: string, name: string, idle = false): HTMLElement {
      const g = hooks.game();
      if (game !== g.game) {
        open.clear();
        game = g.game;
      }
      const now = open.get(id);
      now?.redraw();
      const flip = () => {
        if (!open.delete(id)) open.set(id, panel(id));
        hooks.render();
      };
      return h("div", null, h("button", { class: "btn secondary", "aria-expanded": String(!!now), "aria-label": tf(now ? "ms.close_of" : "ms.open_of", { name }), onclick: flip }, t(now ? "ms.close" : (from.open ?? "ms.open"))), now && idle ? h("p", { class: "sub" }, t("ms.idle")) : null, now?.box);
    },
  };
}
