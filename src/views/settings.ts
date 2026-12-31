import { h, replace } from "../dom";
import { tf } from "../format";
import { lang, langFromInstaller, setLang, t, type Lang } from "../i18n";
import { ACCENTS, HOMES, onPrefs, prefs, setPrefs } from "../prefs";
import { installerLang, newVersion, openLink } from "../ipc";
import { dueCheck } from "../updates";

const AUTO = "update-auto";
const LAST = "update-last";
const INSTALLED = "lang-installer";

const read = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
const save = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Sin almacenamiento solo se pierde la elección al cerrar.
  }
};

/** Pantalla de inicio, color y secciones que se enseñan. Se aplica al momento. */
export function mountLook(box: HTMLElement): void {
  const homes = HOMES.map((id) => h("button", { class: "look", onclick: () => setPrefs({ home: id }) }, h("span", { class: `sketch ${id}`, "aria-hidden": "true" }, ...Array.from({ length: 6 }, () => h("i"))), h("strong", null, t("look.h_" + id)), h("span", { class: "sub" }, t("look.d_" + id))));
  const colors = ACCENTS.map((id) => h("button", { class: `swatch ${id}`, title: t("look.c_" + id), "aria-label": t("look.c_" + id), onclick: () => setPrefs({ accent: id }) }));
  const box1 = h("input", { type: "checkbox", id: "use-stream" });
  const box2 = h("input", { type: "checkbox", id: "use-vr" });
  box1.addEventListener("change", () => setPrefs({ stream: box1.checked }));
  box2.addEventListener("change", () => setPrefs({ vr: box2.checked }));
  replace(
    box,
    h("h2", null, t("look.title")),
    h("p", { class: "sub" }, t("look.intro")),
    h("div", { class: "look-list", role: "group", "aria-label": t("look.title") }, ...homes),
    h("h3", null, t("look.color")),
    h("div", { class: "swatches", role: "group", "aria-label": t("look.color") }, ...colors),
    h("h3", null, t("look.use")),
    h("label", { class: "inline", for: "use-stream" }, box1, t("look.use_stream")),
    h("label", { class: "inline", for: "use-vr" }, box2, t("look.use_vr")),
    h("p", { class: "sub" }, t("look.use_note")),
    h("button", { class: "btn secondary", onclick: () => setPrefs({ met: false }) }, t("look.again")),
  );
  onPrefs(() => {
    const p = prefs();
    homes.forEach((b, i) => b.setAttribute("aria-pressed", String(HOMES[i] === p.home)));
    colors.forEach((b, i) => b.setAttribute("aria-pressed", String(ACCENTS[i] === p.accent)));
    box1.checked = p.stream;
    box2.checked = p.vr;
  });
}

/** Idioma y aviso de versión nueva. `notice` es la franja de arriba. */
export function mountSettings(box: HTMLElement, notice: HTMLElement): void {
  const status = h("span", { class: "sub", role: "status" });

  const check = async (asked: boolean) => {
    if (asked) replace(status, t("upd.checking"));
    try {
      const v = await newVersion();
      save(LAST, String(Date.now()));
      if (v) {
        replace(notice, h("div", { class: "card update" }, h("span", null, tf("upd.new", { v })), h("button", { class: "btn", onclick: () => void openLink("releases").catch(() => undefined) }, t("upd.open"))));
        replace(status);
      } else {
        replace(notice);
        replace(status, asked ? t("upd.none") : "");
      }
    } catch {
      // Si nadie lo pidió, un fallo de red no molesta.
      if (asked) replace(status, t("upd.failed"));
    }
  };

  const language = h("select", { id: "lang" }, h("option", { value: "es" }, "Español"), h("option", { value: "en" }, "English"));
  language.value = lang;
  language.addEventListener("change", () => {
    if (window.confirm(t("set.lang_confirm"))) setLang(language.value as Lang);
    else language.value = lang;
  });

  void installerLang().then(
    (chosen) => {
      const next = langFromInstaller(chosen, read(INSTALLED), lang);
      if (chosen) save(INSTALLED, chosen);
      // Sin poder guardarlo, recargar no serviría y se repetiría siempre.
      if (next && read(INSTALLED) === chosen) setLang(next);
    },
    () => undefined,
  );

  const auto = h("input", { type: "checkbox", id: "update-auto", checked: read(AUTO) === "1" });
  auto.addEventListener("change", () => {
    save(AUTO, auto.checked ? "1" : "0");
    if (auto.checked) void check(true);
  });

  box.append(
    h("label", { class: "inline", for: "lang" }, t("set.lang"), language),
    h("label", { class: "inline", for: "update-auto", title: t("upd.hint") }, auto, t("upd.auto")),
    h("button", { class: "link", onclick: () => void check(true) }, t("upd.check")),
    status,
    h("p", { class: "sub" }, t("upd.hint")),
  );
  if (dueCheck(auto.checked, read(LAST), Date.now())) void check(false);
}
