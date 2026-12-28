// The bell: what's new of the user's anime and manga, and what Aniko did or
// needs. On a phone it's over the art of Home.

import { api, attempt, chip, el, fill, go, icon, iconButton, loading, menu, picture, state, word } from "./ui.js";

const TABS = [["shows", "Shows"], ["system", "System"]];
const TOPIC_ICONS = { downloaded: "download", scan: "folderSearch", autoDownload: "rss", update: "refresh", waiting: "cloudOff" };

/** The page a piece of news leads to. */
export function pageOf({ topic, media }) {
  const pages = { downloadFailed: "downloads", scan: "library", scanFailed: "library", autoDownload: "auto", update: "settings?tab=updates" };
  if (pages[topic]) return "/" + pages[topic];
  return media && `/${media.isManga ? "manga" : "anime"}/${media.id}`;
}

/** How long ago, short: now, 5m, 2h, 3d, 4w. */
function since(at) {
  const seconds = Math.max(0, Date.now() / 1000 - at);
  if (seconds < 60) return "now";
  const [length, unit] = seconds < 3600 ? [60, "m"] : seconds < 86400 ? [3600, "h"] : seconds < 14 * 86400 ? [86400, "d"] : [7 * 86400, "w"];
  return Math.floor(seconds / length) + unit;
}

const countOf = (list) => state.app[list === "shows" ? "newShows" : "newSystem"];

function setCount(list, count) {
  state.app[list === "shows" ? "newShows" : "newSystem"] = count;
  dispatchEvent(new Event("news"));
}

function show(anchor) {
  const box = el("div.news", null, loading());
  const close = menu(anchor, [box], null, !anchor.closest(".bar"), "popover");
  let all = null;
  let shown = countOf("shows") || !countOf("system") ? "shows" : "system";
  /** How many were new when their list was opened: they stay marked. */
  const marked = {};

  const line = (one, isNew) => {
    const address = pageOf(one);
    const open = () => {
      close();
      go(address);
    };
    return el(
      address ? "button.piece" : "div.piece",
      { onclick: address && open },
      one.image ? picture(one.image) : el("span.picture", null, icon(TOPIC_ICONS[one.topic] || "alert")),
      el("span", null, el("strong", null, one.title), el("em", null, one.text)),
      isNew && el("i", { "aria-label": "New" }),
      el("time", { title: new Date(one.at * 1000).toLocaleString() }, since(one.at)),
    );
  };
  const see = (list) => {
    if (marked[list] != null) return;
    marked[list] = countOf(list);
    if (!marked[list]) return;
    setCount(list, 0);
    api("news/seen", { list }).catch(() => {});
  };
  const clear = () =>
    attempt(async () => {
      await api("news", undefined, "DELETE");
      all.system = [];
      draw();
    });
  const draw = () => {
    see(shown);
    const choose = (list) => () => {
      shown = list;
      draw();
    };
    const items = all[shown];
    fill(
      box,
      el(
        "header",
        null,
        TABS.map(([list, name]) => chip(name, list === shown, choose(list), countOf(list) || null)),
        el("span.grow"),
        shown === "system" && items.length > 0 && word(null, "Clear", clear, { class: "small quiet" }),
      ),
      items.length ? el("div.pieces", null, items.map((one, i) => line(one, i < marked[shown]))) : el("p", null, "Nothing new"),
    );
  };
  api("news").then(
    (news) => {
      all = news;
      draw();
    },
    () => fill(box, el("p", null, "Notifications couldn't be loaded")),
  );
}

export function bell() {
  const count = state.app.newShows + state.app.newSystem;
  const button = iconButton("bell", "Notifications", (e) => show(e.currentTarget), { class: "bell" });
  if (count > 0) {
    button.setAttribute("aria-label", `Notifications, ${count} new`);
    button.append(el("b.new-count", null, count > 9 ? "9+" : String(count)));
  }
  return button;
}
