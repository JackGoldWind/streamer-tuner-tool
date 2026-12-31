import { h } from "../dom";
import { gameCover, type InstalledGame } from "../ipc";

/** Direcciones ya pedidas; `null` si ese juego no tiene imagen. */
const asked = new Map<string, Promise<string | null>>();
export function coverUrl(id: string, wide: boolean): Promise<string | null> {
  const key = `${id}|${wide}`;
  let url = asked.get(key);
  if (!url) {
    url = gameCover(id, wide).then(
      (b) => (b.byteLength > 0 ? URL.createObjectURL(new Blob([b])) : null),
      () => null,
    );
    asked.set(key, url);
  }
  return url;
}

const TONES = 6;
const tone = (name: string) => [...name].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7) % TONES;

const waiting = new WeakMap<Element, () => void>();
// Las listas largas solo cargan las carátulas que se ven.
const seen = new IntersectionObserver((list) => {
  for (const e of list) {
    if (!e.isIntersecting) continue;
    seen.unobserve(e.target);
    waiting.get(e.target)?.();
  }
}, { rootMargin: "200px" });

/** Carátula del juego; sin imagen, un color fijo con su nombre. */
export function cover(g: Pick<InstalledGame, "id" | "name">, css = ""): HTMLElement {
  const box = h("span", { class: `cover tone-${tone(g.name)} ${css}` }, h("span", { class: "cover-name" }, g.name));
  waiting.set(box, () =>
    void coverUrl(g.id, false).then((url) => {
      if (!url) return;
      const img = h("img", { src: url, alt: "" });
      img.addEventListener("error", () => img.remove());
      box.append(img);
    }),
  );
  seen.observe(box);
  return box;
}
