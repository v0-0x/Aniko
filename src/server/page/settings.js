// Settings. A change is saved as it's made. Another device doesn't get those
// about how this computer is set up.

import { api, attempt, el, empty, field, fill, icon, select, signed, state } from "./ui.js";
import { refill } from "./live.js";
import { whereabouts } from "./shell.js";
import { pageOf, pages } from "./sections.js";
import { maker } from "./settingparts.js";

/** What a text is compared by. */
const fold = (text) => text.toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "");
const wordsOf = (text) => fold(text).split(/[^a-z0-9]+/).filter(Boolean);

/** Whether each of the words begins one in a text. */
function matches(words, ...texts) {
  const found = wordsOf(texts.join(" "));
  return words.every((word) => found.some((one) => one.startsWith(word)));
}

/** Leaves only what has the words; all of a group or a part that's named so. */
function sift(section, part, words) {
  const groups = Array.from(section.querySelectorAll(".settings-group"));
  const named = groups.filter((group) => {
    const names = Array.from(group.children).filter((one) => !one.classList.contains("settings-rows"));
    return matches(words, ...names.map((one) => one.textContent));
  });
  const rows = Array.from(section.querySelectorAll(".settings-rows > *, .rows-in > *")).filter((row) => !row.matches(".rows-in, .settings-group"));
  const isRow = (row) => row.classList.contains("setting");
  const isMeant = (row) => named.some((group) => group.contains(row)) || (isRow(row) && matches(words, row.textContent, row.dataset.words || ""));
  const some = rows.filter(isMeant);
  const all = !some.some(isRow) && matches(words, part.name, part.about, part.words) ? rows : some;
  rows.forEach((row) => row.classList.toggle("sifted", !all.includes(row)));
  groups.forEach((group) => group.classList.toggle("sifted", !group.querySelector(".setting:not(.sifted)")));
  section.classList.toggle("sifted", !all.length);
  return all.length > 0;
}

export async function settings(root, params, asked) {
  let all = await api("settings");
  const known = pages();
  let { page, part } = pageOf(known, asked.get("tab"));
  let lookedFor = [];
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
  const make = maker({
    isHere,
    get: () => all,
    save,
    opened: new Set(),
    redraw: async (changes) => {
      if (await save(changes)) {
        all = await api("settings");
        show();
      }
    },
  });

  const panel = el("div.settings-panel");
  const nav = el("nav", { "aria-label": "Settings sections" });
  const menu = el("div.settings-menu");
  const search = field("Search settings", "", null, { type: "search" });

  const open = (id) => {
    ({ page, part } = pageOf(known, id));
    lookedFor = [];
    search.value = "";
    history.replaceState(null, "", "#/settings?tab=" + id);
    dispatchEvent(new Event("moved"));
    show();
  };

  /** Every part, with only the settings that have the words. */
  const found = () => {
    const parts = [].concat(...known.map((one) => one.parts));
    const none = empty("search", "No settings match", "Try other words, or pick a section on the left.");
    const sections = parts.map((one) =>
      el(
        "section.found-part",
        null,
        el("button", { onclick: () => open(one.id) }, icon(one.icon), el("span", null, one.name), icon("chevronRight")),
        one.show(make),
      ),
    );
    const siftAll = () => {
      const found = sections.map((section, i) => sift(section, parts[i], lookedFor));
      none.hidden = found.some(Boolean);
    };
    const box = el("div", null, sections, none);
    siftAll();
    // Some of them come once they're looked up.
    new MutationObserver(siftAll).observe(box, { childList: true, subtree: true });
    return box;
  };
  const shownPart = (one, i) =>
    el(
      "section.settings-part",
      { "data-part": one.id },
      page.parts.length > 1 &&
        one.name !== page.name &&
        !one.isTitled && [el("h3.part-name", null, icon(one.icon), one.name), el("p.part-about", null, one.about)],
      one.show(make),
    );
  const show = () => {
    const link = (one) =>
      el("button", { class: one === page && !lookedFor.length ? "on" : "", "aria-current": one === page && !lookedFor.length ? "page" : null, onclick: () => open(one.id) }, icon(one.icon), el("span", null, one.name));
    refill(nav, known.map(link));
    fill(menu, select(known.map((one) => [one.id, one.name]), page.id, open));
    refill(
      panel,
      !isHere && el("p.only-there", null, "Folders, programs and the network are set up on the computer Aniko runs on."),
      lookedFor.length ? found() : [el("header", null, el("h2", null, page.name), el("p", null, page.about)), page.parts.map(shownPart)],
    );
    if (!part) return;
    const at = panel.querySelector(`[data-part="${part}"]`);
    part = null;
    if (at) requestAnimationFrame(() => at.scrollIntoView({ block: "start" }));
  };
  search.addEventListener("input", () => {
    lookedFor = wordsOf(search.value);
    show();
  });
  search.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || !search.value) return;
    e.stopPropagation();
    open(page.id);
  });
  fill(
    root,
    el(
      "div.content.settings",
      null,
      el(
        "aside",
        null,
        el("h1", null, "Settings"),
        signed("search", search),
        menu,
        nav,
        el("p.about-app", null, `Aniko ${state.app.version} · ${whereabouts()}`),
        el("p.about-app", null, "Made by simo :)"),
      ),
      panel,
    ),
  );
  show();
  return {};
}
