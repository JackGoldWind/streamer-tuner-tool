import { h, replace } from "../dom";
import { tf } from "../format";
import { t } from "../i18n";
import { connectionText } from "../vr-logic";
import { checkLabel, isInformational, costLabelKey, firstFreeMode, readyToPlay, showUndo, sortChecks } from "../headset-logic";
import {
  applyOpenxr,
  closeProgram,
  connectionReport,
  errorText,
  listHeadsets,
  setHeadset,
  setMode,
  undoOpenxr,
  vrSettings,
  type Check,
  type ConnectionMode,
  type ConnectionReport,
  type HeadsetProfile,
  type VrSettings,
} from "../ipc";

const NONE = "";

/** Valor junto a la etiqueta: Mbps del Wi-Fi o ruta del runtime; nunca un 0 inventado. */
function evidenceText(c: Check): string | null {
  // La conexión detectada ya va entera en el título de su fila (con la hora).
  if (!c.evidence || c.id === "live_connection") return null;
  return c.id === "pc_wired" ? tf("headset.mbps", { n: c.evidence }) : c.evidence;
}

export function mountHeadset(root: HTMLElement): { refresh(): void } {
  const message = h("div", { class: "msg", role: "status" });
  const body = h("div");
  let profiles: HeadsetProfile[] = [];
  let settings: VrSettings = { headset: null, mode: null, openxr_undo: null };
  let report: ConnectionReport | null = null;
  let busy = false;
  let waiting = false;
  let loading = false;
  // Los pasos manuales marcados viven solo en memoria.
  const manualDone = new Set<string>();

  const say = (text: string, error = false) =>
    replace(message, text ? h("div", { class: error ? "alert-text" : "sub", role: error ? "alert" : "status" }, text) : null);

  /** Pide confirmación al usuario antes de una acción con efectos. */
  const confirmAction = (text: string) => window.confirm(text);

  const refresh = async () => {
    loading = true;
    render();
    try {
      settings = await vrSettings();
      report = settings.headset ? await connectionReport() : null;
    } catch (e) {
      report = null;
      say(errorText(e), true);
    }
    loading = false;
    render();
  };

  /** Ejecuta una acción con efectos y vuelve a comprobar, sea cual sea el resultado. */
  const act = async (fn: () => Promise<void>, okKey: string | null, uac = false) => {
    busy = true;
    waiting = uac;
    say("");
    render();
    try {
      await fn();
      if (okKey) say(t(okKey));
    } catch (e) {
      say(errorText(e), true);
    }
    busy = false;
    waiting = false;
    await refresh();
  };

  const picker = (current: string | null) => {
    const sel = h(
      "select",
      { id: "headset-pick", disabled: busy || loading },
      h("option", { value: NONE }, t("headset.pick_none")),
      ...profiles.map((p) => h("option", { value: p.id }, t(p.name_key))),
    );
    sel.value = current ?? NONE;
    sel.addEventListener("change", () => {
      if (!sel.value) return;
      manualDone.clear();
      void act(async () => void (await setHeadset(sel.value)), null);
    });
    return h("label", { for: "headset-pick" }, t("headset.pick"), sel);
  };

  const undoButton = (): HTMLElement =>
    h(
      "button",
      {
        class: "btn secondary",
        disabled: busy || loading,
        onclick: () => {
          if (!confirmAction(t("headset.undo_confirm"))) return;
          void act(() => undoOpenxr(), "headset.undone", true);
        },
      },
      t("headset.undo"),
    );

  const fixControls = (c: Check): Array<HTMLElement | null> => {
    const fix = c.fix;
    const dis = busy || loading;
    if (fix.type === "SetOpenXr") {
      const path = fix.value;
      return [
        h(
          "button",
          {
            class: "btn",
            disabled: dis,
            onclick: () => {
              if (!confirmAction(tf("headset.apply_confirm", { ruta: path }))) return;
              void act(() => applyOpenxr(path), "headset.applied", true);
            },
          },
          t("headset.apply"),
        ),
      ];
    }
    if (fix.type === "CloseProgram") {
      const exe = fix.value;
      return [
        h(
          "button",
          {
            class: "btn",
            disabled: dis,
            onclick: () => {
              if (!confirmAction(tf("headset.close_confirm", { programa: exe }))) return;
              void act(() => closeProgram(exe), "headset.closed");
            },
          },
          t("headset.close"),
        ),
      ];
    }
    if (fix.type === "Guided") return [h("div", { class: "sub" }, t(fix.value))];
    return [];
  };

  const checkRow = (c: Check): HTMLElement => {
    const ev = evidenceText(c);
    const detected = report?.env.connection ?? null;
    const label =
      c.id.startsWith("conflict:")
        ? tf("check.conflict", { programa: c.id.slice("conflict:".length) })
        : c.id === "live_connection"
          ? detected
            ? `${t(checkLabel(c))}: ${connectionText(detected)}`
            : t("check.live_connection_none")
          : t(checkLabel(c));
    const title = h("div", { class: "check-title" }, label, ev ? h("span", { class: "sub" }, ` · ${ev}`) : null);
    let extra: Array<HTMLElement | null> = [];
    if (c.status === "Fail") extra = fixControls(c);
    if (c.status === "Manual" && !isInformational(c)) {
      const box = h("input", { type: "checkbox", id: `done-${c.id}`, checked: manualDone.has(c.id) });
      box.addEventListener("change", () => {
        if (box.checked) manualDone.add(c.id);
        else manualDone.delete(c.id);
        render();
      });
      extra = [h("label", { class: "inline" }, box, t("headset.done"))];
      // Un Manual con arreglo guiado distinto de su propio paso (p. ej. OpenXR sin dato) muestra el texto.
      if (c.fix.type === "Guided" && !c.id.startsWith("step:")) extra.push(h("div", { class: "sub" }, t(c.fix.value)));
    }
    // Deshacer queda a mano junto al check de OpenXR mientras haya un runtime anterior guardado.
    if (c.id === "openxr" && showUndo(settings.openxr_undo)) extra.push(undoButton());
    const cls = c.status === "Fail" ? "fail" : c.status === "Ok" ? "ok" : "manual";
    return h(
      "li",
      { class: `check ${cls}` },
      h("span", { class: `dot ${cls}`, "aria-hidden": "true" }),
      h("div", { class: "check-main" }, title, h("div", { class: "check-actions" }, ...extra)),
    );
  };

  const render = () => {
    if (profiles.length === 0 && !settings.headset) {
      return replace(body, h("p", { class: "sub" }, t("metric.na")));
    }
    if (!settings.headset) {
      return replace(
        body,
        h("div", { class: "card" }, h("h2", null, t("headset.title")), h("div", { class: "form" }, picker(null)), h("p", { class: "sub" }, t("headset.pick_note"))),
      );
    }
    const profile = profiles.find((p) => p.id === settings.headset);
    const head = h(
      "div",
      { class: "card" },
      h("h2", null, `${t("headset.title")} · ${profile ? t(profile.name_key) : settings.headset}`),
      h("div", { class: "form" }, picker(settings.headset)),
    );
    if (!report) return replace(body, head, loading ? h("p", { class: "sub" }, t("headset.checking")) : null);

    const r = report;
    const modeSel = h(
      "select",
      { id: "headset-mode", disabled: busy || loading },
      r.mode ? null : h("option", { value: NONE }, t("headset.pick_none")),
      ...(profile?.modes ?? []).map((m) => h("option", { value: m.mode }, `${t("mode." + m.mode)} (${t(costLabelKey(m.cost))})`)),
    );
    modeSel.value = r.mode ?? NONE;
    modeSel.addEventListener("change", () => {
      if (!modeSel.value) return;
      manualDone.clear();
      void act(async () => void (await setMode(modeSel.value as ConnectionMode)), null);
    });

    const recommended = profile?.modes.find((m) => m.mode === r.advice.mode);
    const paidNote =
      r.advice.cost === "Paid"
        ? [
            recommended?.price_key ? h("p", { class: "sub" }, t(recommended.price_key)) : null,
            h(
              "p",
              { class: "sub" },
              r.advice.free_alternative
                ? tf("conn.paid_with_free_alt", { modo: t("mode." + r.advice.free_alternative) })
                : t("conn.paid_no_free_alt"),
            ),
          ]
        : [];

    // Si el usuario elige a mano un modo de pago distinto del recomendado, también ve su precio y la alternativa gratis.
    const picked = r.mode && r.mode !== r.advice.mode ? profile?.modes.find((m) => m.mode === r.mode) : undefined;
    const pickedFree = picked ? firstFreeMode(profile?.modes ?? [], picked.mode) : null;
    const pickedNote =
      picked && picked.cost === "Paid"
        ? [
            picked.price_key ? h("p", { class: "sub" }, t(picked.price_key)) : null,
            h(
              "p",
              { class: "sub" },
              pickedFree ? tf("conn.paid_with_free_alt", { modo: t("mode." + pickedFree) }) : t("conn.paid_no_free_alt"),
            ),
          ]
        : [];

    const advice = h(
      "div",
      { class: "card" },
      h("h3", null, t("headset.recommended")),
      h(
        "p",
        null,
        r.advice.mode ? `${t("mode." + r.advice.mode)} (${t(costLabelKey(r.advice.cost))})` : t("headset.no_recommendation"),
      ),
      h("p", { class: "sub" }, t(r.advice.reason_key)),
      ...paidNote,
      h(
        "div",
        { class: "form" },
        h("label", { for: "headset-mode" }, t("headset.mode"), modeSel),
        h("button", { class: "btn secondary", disabled: busy || loading, onclick: () => void refresh() }, t("headset.recheck")),
      ),
      ...pickedNote,
    );

    const ordered = sortChecks(r.checks);
    const ready = ordered.length > 0 && readyToPlay(ordered, manualDone);
    const checks = h(
      "div",
      { class: "card" },
      h("h3", null, t("headset.checks")),
      ordered.length === 0
        ? h("p", { class: "sub" }, t("headset.no_checks"))
        : h("ul", { class: "checks" }, ...ordered.map(checkRow)),
      waiting ? h("p", { class: "sub", role: "status" }, t("headset.waiting_uac")) : null,
      ordered.length === 0
        ? null
        : ready
          ? h("div", { class: "chip ok ready" }, t("headset.ready"))
          : h("div", { class: "sub" }, t("headset.not_ready")),
    );
    replace(body, head, advice, checks);
  };

  replace(root, body, message);
  void (async () => {
    try {
      profiles = await listHeadsets();
    } catch {
      profiles = [];
    }
    await refresh();
  })();
  // Al volver a la pestaña se vuelve a comprobar: así un SteamVR cerrado no deja un Ok viejo.
  return { refresh: () => void (busy || loading || refresh()) };
}
