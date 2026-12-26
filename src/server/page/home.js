// Home: what to go on with, over the art of the first of it, and the lists.

import {
  api, attempt, el, empty, fill, filled, go, heading, icon, iconButton, menu, query, state, word,
} from "./ui.js";
import { address, continueCard, poster, posters, row } from "./cards.js";
import { banner } from "./banner.js";
import { pickSomething } from "./picker.js";
import { missingPrograms } from "./system.js";
import { app as shell } from "./shell.js";
import { showUnseenNews, updateBanner } from "./updates.js";
import { addLibraryFolder } from "./folders.js";
import { scan, scanAll } from "./browse.js";
import { slot } from "./plugins.js";
import { deviceNotes, syncButton } from "./devices.js";

const ORDERS = [
  ["activity", "Recent activity"],
  ["title", "Title"],
  ["score", "Score"],
  ["progress", "Progress"],
  ["airing", "Next airing"],
];

/** How the lists are shown in this browser. */
const LOOK = "home-look";

function toContinueWords({ media, episode, title, left, watched }) {
  const facts = [
    `Episode ${episode}${media.count ? ` of ${media.count}` : ""}`,
    title,
    left > 0 && `${Math.ceil(left / 60)} min left`,
  ];
  return [
    el("small", null, "Continue watching"),
    el("h1", null, media.title),
    el("p", null, facts.filter(Boolean).join(" · ")),
    left > 0 && el("span.progress", null, el("u", { style: { width: watched * 100 + "%" } })),
    el(
      "div.buttons",
      null,
      filled("play", left > 0 ? "Resume" : `Play episode ${episode}`, () => go(`/play/episode/${media.id}/${episode}`), { "data-is": "play" }),
      word(null, "Details", () => (location.hash = address(media)), { "data-is": "details" }),
    ),
  ];
}

/** What there is before there's anything to watch. */
function welcome() {
  const app = state.app;
  const step = (symbol, name, text, isDone, label, act) =>
    el("div.step", null, icon(symbol), el("strong", null, name), el("p", null, text), isDone ? el("em", null, "Done") : label && filled(null, label, act));
  const save = (folders) =>
    attempt(() => api("settings", { library: { folders } })).then(() => dispatchEvent(new Event("changed")));
  const here = "Your files are found and matched by themselves.";
  const computers = "It plays what your computers at home share: turn on library sharing there, in Settings › Devices.";
  const folder = shell
    ? step("devices", "Find your computers", computers, false, "Devices", () => go("/settings?tab=devices"))
    : app.isHere
    ? step("folder", "Choose your library folder", here, app.hasFolders, "Choose a folder", () => addLibraryFolder(app.folders, save))
    : step("folder", "Choose your library folder", "Under Settings › Library, on the computer Sabiko runs on. " + here, app.hasFolders);
  return el(
    "div.welcome",
    null,
    el("h1", null, "Welcome to Sabiko"),
    el("p", null, "Three quick steps, in any order."),
    el(
      "div.steps",
      null,
      step("login", "Connect AniList", "Your lists, progress and scores. Optional.", app.viewer, "Log in", () => dispatchEvent(new Event("login"))),
      folder,
      step("puzzle", "Add extensions", "For anime online, more torrents and manga. Optional.", app.hasExtensions, "Browse", () => go("/extensions")),
    ),
  );
}

function genres(all, chosen, onchange) {
  const counts = {};
  all.forEach((media) => media.genres.forEach((genre) => (counts[genre] = (counts[genre] || 0) + 1)));
  const names = Object.keys(counts).sort((a, b) => counts[b] - counts[a]).slice(0, 14);
  if (names.length < 2) return null;
  const one = (name, genre) =>
    word(null, name, () => onchange(genre === chosen ? null : genre), { class: genre === chosen ? "on" : "", "aria-pressed": String(genre === chosen) });
  return el("div.genres", null, one("All", null), names.map((name) => one(name, name)));
}

/** What's shown, in which order, and what's to do for all of it. */
function more(look, choose) {
  const { isHere, viewer, folders } = state.app;
  const sync = () => {
    if (!viewer) return dispatchEvent(new Event("login"));
    return attempt(() => api("anilist/sync", null), "Your lists are up to date");
  };
  return (e) =>
    menu(
      e.currentTarget,
      [
        { heading: "Show" },
        { label: "Only downloaded anime", isOn: look.isHere, act: () => choose({ isHere: !look.isHere }) },
        { label: "Everything in my lists", isOn: !look.isHere, act: () => choose({ isHere: false }) },
        { heading: "Sort by" },
      ].concat(
        ORDERS.map(([order, label]) => ({ label, isOn: look.order === order, act: () => choose({ order }) })),
        [
          { heading: "Everything" },
          { icon: "refresh", label: "Full rescan (match everything again)", act: scanAll },
          { icon: "refresh", label: "Sync with AniList", act: sync },
        ],
        isHere &&
          folders.map((folder) => ({
            icon: "folder",
            label: folders.length === 1 ? "Open library folder" : `Open ${folder}`,
            act: () => attempt(() => api("computer/open", { folder })),
          })),
      ),
    );
}

export async function home(root) {
  const look = Object.assign({ order: "activity", isHere: false }, JSON.parse(localStorage.getItem(LOOK) || "{}"));
  let genre = null;
  const [newer, programs, notes] = [updateBanner(), missingPrograms(), deviceNotes()];

  const show = async () => {
    const { rows, unknown } = await api("home" + query({ order: look.order }));
    const has = (media) => (!genre || media.genres.includes(genre)) && (!look.isHere || media.here > 0);
    const all = [].concat(...rows.filter((one) => one.kind === "list").map((one) => one.items));
    if (genre && !all.some((media) => media.genres.includes(genre))) genre = null;
    const first = rows.find((one) => one.kind === "continue");
    const top = first && first.items.length ? banner(first.items, toContinueWords) : null;
    let count = 0;
    const choose = (changes) => {
      localStorage.setItem(LOOK, JSON.stringify(Object.assign(look, changes)));
      show();
    };
    const parts = rows.map((one) => {
      if (one.kind === "continue") return top && row(null, one.items, (item, i) => continueCard(item, () => top.showSoon(i)));
      if (one.kind === "reading") {
        // That's not about files of anime.
        const items = look.isHere ? [] : one.items.filter(has);
        return row(one.name, items, (media) => poster(media), items.length);
      }
      if (one.kind === "genres") {
        return genres(all, genre, (chosen) => {
          genre = chosen;
          show();
        });
      }
      const items = one.items.filter(has);
      count += items.length;
      return items.length > 0 && el("section", null, heading(one.name, items.length), posters(items));
    });
    const isEmpty = !rows.some((one) => one.items.length);
    const clear = () => {
      genre = null;
      choose({ isHere: false });
    };
    if (!isEmpty && !count && (genre || look.isHere)) parts.push(nothing(genre, look.isHere, clear));
    const tools = el(
      "div.tools",
      null,
      iconButton("dice", "What should I watch?", pickSomething),
      state.status.canSync && syncButton(),
      iconButton("refresh", "Refresh the library", scan),
      iconButton("more", "Show, sort and more", more(look, choose)),
    );
    const looking = unknown === 1 ? "1 anime in your library is" : `${unknown} anime in your library are`;
    fill(
      root,
      top,
      tools,
      el(
        "div.content",
        { class: top ? "over" : "" },
        !top && !isEmpty && el("h1", null, "Home"),
        slot("after-home-screen-toolbar"),
        newer,
        notes,
        isEmpty && welcome(),
        unknown > 0 && el("p", null, `${looking} still being looked up on AniList.`),
        programs,
        parts,
        slot("home-screen-bottom"),
      ),
    );
  };
  await show();
  showUnseenNews();
  return { update: show, isArt: true };
}

/** What there is when the genre, or having files, leaves nothing. */
function nothing(genre, isHere, clear) {
  const why = genre
    ? isHere
      ? `None of your downloaded anime is tagged ${genre}.`
      : `Nothing in your lists is tagged ${genre}.`
    : "None of the anime in your lists are downloaded yet.";
  return empty("filter", "Nothing matches these filters", why, word("close", "Clear filters", clear));
}
