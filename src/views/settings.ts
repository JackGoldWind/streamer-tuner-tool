import { h, replace } from "../dom";
import { tf } from "../format";
import { lang, langFromInstaller, setLang, t, type Lang } from "../i18n";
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

/** Idioma y aviso de versión nueva. `notice` es la franja de arriba; `box`, la fila del pie. */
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
