// The Themes menu: the colors, the holiday themes and what's in their air. It
// stays open, to try one after another.

import { api, attempt, el, fill, go, icon, loading, menu, state, toggle } from "./ui.js";
import { holidayIcon } from "./holiday.js";

/** A small window in a theme's colors. */
function smallWindow({ background, text, accent, faint }) {
  const line = (background) => el("i", { style: { background } });
  return el(
    "span.small-window",
    { style: { background } },
    el("b", { style: { background: text } }),
    line(faint),
    line(faint),
    el("u", { style: { background: accent } }),
  );
}

/** Buttons of which the ones that are on say so. */
function tile(kind, isOn, name, act, ...inside) {
  return el("button." + kind, { class: isOn ? "on" : "", "aria-pressed": String(isOn), "aria-label": name, onclick: act }, inside);
}

/**
 * Everything there is to choose from. `ui` gives what's chosen, and `change`
 * takes what's to be another.
 */
export function looks(all, ui, change) {
  const colors = all.themes.map((theme) =>
    tile(
      "theme",
      ui.theme === theme.id,
      theme.name,
      () => change({ theme: theme.id, accent: "" }),
      smallWindow(theme.colors),
      icon("check"),
      el("span", null, theme.name),
    ),
  );
  const holidays = all.holidays.map((one) =>
    tile("holiday", ui.holiday === one.id, `${one.name}, ${one.when}`, () => change({ holiday: one.id }), holidayIcon(one.id), el("span", null, one.name)),
  );
  const today = all.holidays.find((one) => one.id === all.today);
  const mode = (id, sign, name, note) =>
    tile("mode", ui.holiday === id, name, () => change({ holiday: id }), sign, el("span", null, name, el("em", null, note)));
  return {
    colors: el("div.themes", null, colors),
    holidays: [
      el(
        "div.modes",
        null,
        mode("auto", icon("calendar"), "By the date", today ? `${today.name} now` : "None right now"),
        mode("off", el("i.none"), "Off", "Plain colors all year"),
      ),
      el("div.holidays", null, holidays),
    ],
  };
}

export async function chooseLook(anchor) {
  const box = el("div.looks", null, loading());
  const close = menu(anchor, [box]);
  let [all, ui] = [null, null];
  const change = async (changes) => {
    const isDone = await attempt(async () => {
      ui = (await api("settings", { ui: changes })).ui;
    });
    show();
    if (isDone) dispatchEvent(new Event("changed"));
  };
  const toSettings = () => {
    close();
    go("/settings?tab=look");
  };
  const show = () => {
    const at = Array.from(box.querySelectorAll("button, input")).indexOf(document.activeElement);
    const worn = all.holidays.find((one) => one.id === (ui.holiday === "auto" ? all.today : ui.holiday));
    const { colors, holidays } = looks(all, ui, change);
    const theme = all.themes.find((one) => one.id === ui.theme) || all.themes[0];
    const animation = worn ? `Animation: ${worn.effect}` : "Holiday animations";
    const moves = toggle(Boolean(worn) && ui.holidayEffects, animation, (isOn) => change({ holidayEffects: isOn }));
    moves.querySelector("input").disabled = !worn;
    fill(
      box,
      el(
        "header",
        null,
        smallWindow(theme.colors),
        el("p", null, el("strong", null, "Themes"), el("em", null, worn ? `${theme.name} with ${worn.name}` : theme.name)),
      ),
      el("small", null, "Colors"),
      colors,
      el("small", null, "Holiday theme"),
      holidays,
      el("label.moves", { class: worn ? "" : "off" }, icon("sparkles"), el("span", null, animation), moves),
      el("button.to-settings", { onclick: toSettings }, icon("settings2"), el("span", null, "More in Settings"), icon("chevronRight")),
    );
    const next = box.querySelectorAll("button, input")[at] || box.querySelector(".on");
    if (next) next.focus({ preventScroll: true });
  };
  try {
    const [themes, settings] = await Promise.all([api("themes"), api("settings")]);
    [all, ui] = [themes, settings.settings.ui];
    show();
  } catch (e) {
    fill(box, el("p", null, e.message));
  }
}

/** What the bar's button shows: the holiday while there's one. */
export const lookIcon = () => (state.app.holiday ? holidayIcon(state.app.holiday) : icon("palette"));
