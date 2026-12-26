// Settings. A change is saved as it's made. Another device doesn't get those
// about how this computer is set up.

import { api, attempt, choices, el, empty, field, fill, heading, select, state, tabs, toggle } from "./ui.js";
import { SECTIONS } from "./sections.js";
import { app } from "./shell.js";

/** A setting: its name and what it does at the left, how it's set at the right. */
export const line = (name, text, ...control) =>
  el("div.setting", null, el("div", null, el("strong", null, name), text && el("p", null, text)), control);

export async function settings(root, params, asked) {
  let all = await api("settings");
  let tab = asked.get("tab") || "library";
  let lookedFor = "";
  const { isHere } = state.app;

  /** Saves changes like `{ ui: { theme } }`. */
  const save = async (changes) => {
    const isDone = await attempt(async () => {
      all.settings = await api("settings", changes);
    });
    if (isDone) dispatchEvent(new Event("changed"));
    else show();
    return isDone;
  };
  const change = (section, key, value) => save({ [section]: { [key]: value } });
  const now = (section, key) => all.settings[section][key];
  const as = (section, key, read) => (value) => change(section, key, read ? read(value) : value);

  /** What the sections are made with. */
  const make = {
    isHere,
    get all() {
      return all;
    },
    now,
    save,
    change,
    line,
    /** The same, and what depends on it is drawn again. */
    redraw: async (changes) => {
      if (await save(changes)) {
        all = await api("settings");
        show();
      }
    },
    /** `again` when others depend on it. */
    onOff: (section, key, name, text, again) =>
      line(name, text, toggle(now(section, key), name, (value) => (again ? make.redraw({ [section]: { [key]: value } }) : change(section, key, value)))),
    one: (section, key, name, text, options) => line(name, text, choices(options, now(section, key), as(section, key))),
    pick: (section, key, name, text, options, again) =>
      line(name, text, select(options, now(section, key), (value) => (again ? make.redraw({ [section]: { [key]: value } }) : change(section, key, value)))),
    typed: (section, key, name, text, props, read) =>
      line(name, text, field(name, now(section, key), as(section, key, read), Object.assign({ class: "narrow", placeholder: "" }, props))),
    number: (section, key, name, text, min, max) =>
      line(name, text, field(name, now(section, key), as(section, key, Number), { type: "number", min, max, class: "short" })),
    /** From 0 to 1, shown as a share of a hundred. */
    share: (section, key, name, text, min, max) => {
      const shown = el("b.share", null, Math.round(now(section, key) * 100) + "%");
      const range = el("input", { type: "range", min, max, value: Math.round(now(section, key) * 100), "aria-label": name });
      range.addEventListener("input", () => (shown.textContent = range.value + "%"));
      range.addEventListener("change", () => change(section, key, range.value / 100));
      return line(name, text, el("span.range", null, range, shown));
    },
  };

  const names = SECTIONS.filter((section) => (isHere || !section.isHere) && !(app && section.isComputers));
  const panel = el("div.panel");
  const nav = el("div");

  /** The settings that have all of the words, by section. */
  const found = (words) => {
    const parts = names.map(({ name, about, show }) => {
      const has = (text) => words.every((word) => text.toLowerCase().includes(word));
      const lines = Array.from(el("div", null, show(make)).querySelectorAll(".setting"));
      const fits = has(`${name} ${about || ""}`) ? lines : lines.filter((line) => has(line.textContent));
      return fits.length > 0 && [heading(name), fits];
    });
    return parts.some(Boolean) ? parts : empty("search", "No such setting", "Try fewer words.");
  };
  const show = () => {
    const words = lookedFor.toLowerCase().split(/\s+/).filter(Boolean);
    const section = names.find((one) => one.id === tab) || names[0];
    const choose = (chosen) => {
      tab = chosen;
      history.replaceState(null, "", "#/settings?tab=" + tab);
      dispatchEvent(new Event("moved"));
      show();
    };
    fill(nav, !words.length && tabs(names.map((one) => [one.id, one.name]), section.id, choose));
    fill(panel, words.length ? found(words) : section.show(make));
  };
  const search = field("Find a setting", "", null, { class: "narrow", type: "search" });
  search.addEventListener("input", () => {
    lookedFor = search.value;
    show();
  });
  fill(
    root,
    el(
      "div.content.settings",
      null,
      el("div.title", null, el("h1", null, "Settings"), search),
      nav,
      panel,
      !isHere && el("p.note", null, "Folders, programs and the network are set up on the computer Sabiko runs on."),
    ),
  );
  show();
  return {};
}
