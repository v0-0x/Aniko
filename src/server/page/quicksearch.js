// Looking for an anime or manga from anywhere, also over the player, with
// Ctrl+K.

import { api, chip, dialog, el, field, fill, go, icon, loading, picture, query, state, word } from "./ui.js";
import { address, formatName } from "./cards.js";

const MOST = 8;
const WAIT = 300;
const KINDS = [["ANIME", "Anime"], ["MANGA", "Manga"]];

let close = null;

/** Opens it, or closes it if it's open. */
export function turnSearch() {
  if (close) return close();
  close = dialog("Search", make, () => (close = null), "quick");
  return undefined;
}

function make(body, shut) {
  let kind = "ANIME";
  let found = [];
  /** Which of them Enter opens. */
  let at = 0;
  /** What's shown was looked for with this. */
  let shown = null;
  let timer = 0;
  let turn = 0;

  const input = field("", "", null, { autocomplete: "off" });
  const kinds = el("div.choices");
  const list = el("div.found-media");
  const more = el("button.more-of-it", { hidden: true });
  const typed = () => input.value.trim();
  const isLong = () => typed().length > 1;

  const leaveTo = (path) => {
    shut();
    go(path);
  };
  const toSearch = () => leaveTo("/search" + query({ q: typed(), type: kind === "MANGA" ? kind : null }));
  const mark = (index) => {
    at = Math.max(0, Math.min(found.length - 1, index));
    Array.from(list.children).forEach((one, i) => one.classList.toggle("on", i === at));
    if (list.children[at]) list.children[at].scrollIntoView({ block: "nearest" });
  };
  const line = (media, i) => {
    const count = media.count > 0 && `${media.count} ${kind === "MANGA" ? "ch" : "eps"}`;
    const facts = [formatName(media.format), media.year, count];
    const one = el(
      "button",
      { onclick: () => leaveTo(address(media).slice(1)) },
      picture(media.cover),
      el("span", null, el("strong", null, media.title), el("em", null, facts.filter(Boolean).join(" · "))),
      icon("arrowRight"),
    );
    one.addEventListener("mouseenter", () => mark(i));
    one.addEventListener("focus", () => mark(i));
    return one;
  };

  const say = (...what) => {
    found = [];
    fill(list, what);
  };
  const find = async () => {
    const mine = (turn += 1);
    shown = typed();
    say(loading());
    try {
      const { items } = await api("search" + query({ q: shown, type: kind }));
      if (mine !== turn) return;
      found = items.slice(0, MOST);
      if (!found.length) return void say(el("p", null, "No results"));
      fill(list, found.map(line));
      mark(0);
    } catch (e) {
      if (mine === turn) say(el("p", null, `Couldn't search AniList. ${e.message}`), word("refresh", "Try again", find));
    }
  };
  const look = () => {
    clearTimeout(timer);
    more.hidden = !typed();
    fill(more, `Advanced search for “${typed()}”`, icon("arrowRight"));
    if (isLong()) {
      if (typed() !== shown) timer = setTimeout(find, WAIT);
      return;
    }
    turn += 1;
    shown = null;
    const key = /Mac/.test(navigator.platform) ? "⌘ K" : "Ctrl K";
    say(el("p", null, state.isTv ? "Type to search AniList" : `Type to search AniList · ${key} to toggle`));
  };
  const choose = (chosen) => () => {
    kind = chosen;
    shown = null;
    drawKinds();
    look();
    input.focus();
  };
  const drawKinds = () => {
    const name = `Search ${kind === "MANGA" ? "manga" : "anime"}…`;
    input.placeholder = name;
    input.setAttribute("aria-label", name);
    if (state.app.hasManga) fill(kinds, KINDS.map(([id, label]) => chip(label, id === kind, choose(id))));
  };

  const enter = () => {
    const isFresh = shown === typed();
    if (isFresh && found[at]) {
      // A TV's keyboard is closed by it: the remote picks one then.
      if (state.isTv) list.children[at].focus();
      else list.children[at].click();
    } else if (typed() && !state.isTv) toSearch();
  };
  input.addEventListener("input", look);
  input.addEventListener("keydown", (e) => {
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (e.key === "Enter") enter();
    else if (by && !state.isTv) mark(at + by);
    else return;
    e.preventDefault();
  });
  more.addEventListener("click", toSearch);
  drawKinds();
  look();
  body.append(el("div.quick-field", null, icon("search"), input, kinds), list, more);
}
