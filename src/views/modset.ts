import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { reloadedConfig, reloadedConfigSet, type ModGame, type ModItem, type ModSheet } from "../ipc";
import { edits, fromHex, groups, modText, rows, technical, toHex, valid } from "../modset";

type Hooks = { game(): ModGame; still(): boolean; run(work: () => Promise<unknown>, done: string): Promise<void>; fail(e: unknown): void; render(): void };

/** Los ajustes propios de cada mod, desplegados debajo de él. */
export function modSettings(hooks: Hooks) {
  /** Se conservan al volver a dibujar la lista, con lo que esté a medias. */
  const open = new Map<string, { box: HTMLElement; redraw(): void }>();
  let game = "";

  const panel = (id: string) => {
    const box = h("div", { class: "mod-set" }, h("p", { class: "sub" }, t("ms.loading")));
    let pages: ModSheet[] = [];
    let drafts: Record<string, string>[] = [];
    const load = async () => {
      pages = await reloadedConfig(id);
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
            if (Object.keys(e).length) await reloadedConfigSet(hooks.game(), id, p.file, e);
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
        let control: HTMLInputElement | HTMLSelectElement;
        if (i.kind === "choice") {
          const known = i.options.some((o) => o.value === now(i));
          control = h("select", { id: field }, known ? null : h("option", { value: now(i) }, now(i)), ...i.options.map((o) => h("option", { value: o.value }, modText(o.name))));
          control.value = now(i);
        } else if (i.kind === "bool") {
          const c = h("input", { type: "checkbox", id: field });
          c.checked = now(i) === "true";
          control = c;
        } else {
          control = h("input", { type: color ? "color" : i.kind === "text" ? "text" : "number", id: field, step: i.kind === "float" ? "any" : undefined, min: i.min === null ? undefined : String(i.min), max: i.max === null ? undefined : String(i.max) });
          control.value = color ? toHex(l.map(now)) : now(i);
        }
        const show = () => {
          if (control instanceof HTMLInputElement && i.kind === "bool") control.checked = now(i) === "true";
          else control.value = color ? toHex(l.map(now)) : now(i);
        };
        control.addEventListener("input", () => {
          if (color) fromHex(control.value).forEach((v, n) => set(l[n]!, v));
          else set(i, control instanceof HTMLInputElement && i.kind === "bool" ? String(control.checked) : control.value);
          control.toggleAttribute("aria-invalid", !color && !valid(i, now(i)));
        });
        const normal = l.every((x) => x.normal !== null) ? l.map((x) => x.normal!) : null;
        const said = normal && (color ? toHex(normal) : i.kind === "bool" ? t(normal[0] === "true" ? "ms.on" : "ms.off") : i.kind === "choice" ? modText(i.options.find((o) => o.value === normal[0])?.name ?? normal[0]!) : normal[0]! || t("ms.empty"));
        const back = h("button", { class: "link", onclick: () => (l.forEach((x, n) => set(x, normal![n]!)), control.removeAttribute("aria-invalid"), show()) }, tf("ms.normal", { value: said ?? "" }));
        const differs = () => (back.hidden = !normal || l.every((x, n) => now(x) === normal[n]));
        differs();
        const name = h("label", { for: field }, modText(color && i.group ? i.group : i.name));
        // Una explicación igual que la de arriba no se repite.
        const help = i.help && !repeated && h("div", { class: "sub" }, modText(i.help));
        return h("div", { class: "mod-set-row" }, i.kind === "bool" ? h("div", { class: "inline" }, control, name) : h("div", { class: "mod-set-pair" }, name, control), help || null, back);
      };

      let last = "";
      const list = (items: ModItem[], k: number) =>
        groups(items).flatMap(([g, l]) => {
          const all = rows(l);
          const alone = all.length === 1 && all[0]!.length === 3;
          return [g && !alone ? h("h4", null, modText(g)) : null, ...all.map((r) => {
            const same = r[0]!.help === last;
            last = r[0]!.help;
            return row(r, k, same);
          })];
        });
      const body = pages.flatMap((p, k) => {
        if (p.unreadable) return [h("p", { class: "alert-text" }, t("err.ms_unreadable"))];
        const plain = p.items.filter((i) => !technical(i));
        const rest = p.items.filter(technical);
        return [pages.length > 1 && p.title ? h("h4", null, modText(p.title)) : null, ...list(plain, k), rest.length ? h("details", null, h("summary", null, tf("ms.technical", { n: rest.length })), ...list(rest, k)) : null];
      });
      const reset = h("button", { class: "link", onclick: () => {
        pages.forEach((p, k) => p.unreadable || p.items.forEach((i) => i.normal !== null && (drafts[k]![i.key] = i.normal)));
        draw();
      } }, t("ms.reset"));
      replace(box, h("p", { class: "sub" }, t("ms.help")), ...body, reset, h("div", { class: "row mod-set-end" }, save, undo, tell));
      box.querySelectorAll("details").forEach((d, n) => (d.open = unfold[n] ?? !pages.some((p) => p.items.some((i) => !technical(i)))));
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
      return h("div", null, h("button", { class: "btn secondary", "aria-expanded": String(!!now), "aria-label": tf(now ? "ms.close_of" : "ms.open_of", { name }), onclick: flip }, t(now ? "ms.close" : "ms.open")), now && idle ? h("p", { class: "sub" }, t("ms.idle")) : null, now?.box);
    },
  };
}
