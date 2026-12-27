// What the settings are made of: groups of rows, and what a row is set with.

import { el, field, icon, iconButton, select, toggle } from "./ui.js";
import { chooseFolder } from "./folders.js";

/** A setting: its name and what it does at the left, how it's set at the right. */
export const line = (name, text, ...control) =>
  el("div.setting", null, el("div", null, el("strong", null, name), text && el("p", null, text)), el("div.set", null, control));

/** One that needs the whole width: what it's set with is below its name. */
export const stack = (name, text, ...control) =>
  el("div.setting.stacked", null, el("strong", null, name), control, text && el("p", null, text));

/** Settings that go together. */
export const group = (name, text, ...rows) =>
  el("section.settings-group", null, el("h3.label", null, name), text && el("p", null, text), el("div.settings-rows", null, rows));

/** The same in a box that's opened, which `opened` remembers by the name. */
export function drawer(opened, name, ...rows) {
  const turn = () => {
    const isOpen = box.classList.toggle("open");
    if (isOpen) opened.add(name);
    else opened.delete(name);
    head.setAttribute("aria-expanded", String(isOpen));
  };
  const head = el("button", { onclick: turn, "aria-expanded": String(opened.has(name)) }, name, icon("chevronDown"));
  const box = el("section.settings-group.drawer", { class: opened.has(name) ? "open" : "" }, head, el("div.settings-rows", null, rows));
  return box;
}

/** Other words a row is found by. */
export function alsoFoundBy(row, words) {
  row.dataset.words = words;
  return row;
}

/** A field for what others shouldn't read. */
export function secret(name, value, save, props) {
  const input = field("", value, save, Object.assign({ type: "password", autocomplete: "off", "aria-label": name }, props));
  const see = iconButton("eye", "Show it", () => {
    const isHidden = input.type === "password";
    input.type = isHidden ? "text" : "password";
    see.replaceChildren(icon(isHidden ? "eyeOff" : "eye"));
  });
  return el("span.secret", null, input, see);
}

/** A field for a folder, which can also be chosen. */
export function folderField(name, value, usual, save) {
  const input = field(usual, value, save, { "aria-label": name });
  const browse = iconButton("folderOpen", "Browse", () => chooseFolder(name, save, value || null), { class: "browse" });
  return el("span.folder-field", null, el("span.with-sign", null, icon("folderPlain"), input, value && icon("check")), browse);
}

/** Something to choose from, `width` pixels wide or as wide as there's room. */
export const pickOf = (width, options, value, save) => select(options, value, save, { style: { width: width ? width + "px" : "100%" } });

/** What makes rows of the settings `all`; `redraw` draws everything again. */
export function maker({ isHere, get, save, redraw, opened }) {
  const now = (section, key) => get().settings[section][key];
  const change = (section, key, value) => save({ [section]: { [key]: value } });
  /** `again` when other settings depend on it. */
  const saves = (section, key, again, read) => (value) => {
    const changes = { [section]: { [key]: read ? read(value) : value } };
    return again ? redraw(changes) : save(changes);
  };
  return {
    isHere,
    opened,
    now,
    save,
    change,
    redraw,
    get all() {
      return get();
    },
    onOff: (section, key, name, text, again) => line(name, text, toggle(now(section, key), name, saves(section, key, again))),
    pick: (section, key, name, text, width, options, again) => line(name, text, pickOf(width, options, now(section, key), saves(section, key, again))),
    typed: (section, key, name, text, props, read) =>
      stack(name, text, field("", now(section, key), saves(section, key, false, read), Object.assign({ "aria-label": name }, props))),
    number: (section, key, name, text, width, min, max) =>
      line(name, text, field("", now(section, key), saves(section, key, false, Number), { type: "number", min, max, "aria-label": name, style: { width: width + "px" } })),
    /** From 0 to 1, shown as a share of a hundred after its name. */
    share: (section, key, says, text, [min, max, step]) => {
      const at = Math.round(now(section, key) * 100);
      const range = el("input", { type: "range", min, max, step, value: at });
      const row = stack(says(at), text, range);
      range.addEventListener("input", () => (row.firstChild.textContent = says(range.value)));
      range.addEventListener("change", () => change(section, key, range.value / 100));
      return row;
    },
  };
}
