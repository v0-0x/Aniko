// Home: what to go on with, over the art of the first of it, and the lists.

import {
  api, attempt, chip, el, empty, fill, filled, go, heading, icon, iconButton, menu, picture, query, state, word,
} from "./ui.js";
import { bell } from "./bell.js";
import { address, chips, continueCard, poster, posters, row } from "./cards.js";
import { banner } from "./banner.js";
import { pickSomething } from "./picker.js";
import { missingPrograms } from "./system.js";
import { app as shell } from "./shell.js";
import { showUnseenNews, updateBanner } from "./updates.js";
import { addLibraryFolder } from "./folders.js";
import { scan, scanAll } from "./library.js";
import { savedRow } from "./saved.js";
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

function toContinueWords({ media, episode, title, left, watched, resumeAt, runtime }) {
  const isStarted = resumeAt > 0;
  const minutes = isStarted ? Math.max(1, Math.round(left / 60)) : runtime;
  return [
    el("small", null, "Continue watching"),
    el("h1", null, el("a", { href: address(media), tabindex: state.isTv ? "-1" : null }, media.title)),
    el(
      "p",
      null,
      `Episode ${episode}`,
      media.count > 0 && el("em", null, ` of ${media.count}`),
      title && ` · ${title}`,
      minutes > 0 && el("em", null, ` · ${minutes} min${isStarted ? " left" : ""}`),
    ),
    isStarted && el("span.progress", null, el("u", { style: { width: watched * 100 + "%" } })),
    // On a TV the cards below are what's picked.
    !state.isTv &&
      el(
        "div.buttons",
        null,
        filled("play", isStarted ? "Resume" : `Play episode ${episode}`, () => go(`/play/episode/${media.id}/${episode}`), { class: "white", "data-is": "play" }),
        word(null, "Details", () => (location.hash = address(media)), { class: "art-word", "data-is": "details" }),
      ),
  ];
}

/** What's at the top without anything to go on with. */
const greeting = () =>
  el("div.banner.high.greeting", null, picture(null), el("i.shade"), el("div.words", null, el("small", null, "Welcome to"), el("h1", null, "Aniko")));

/** What there is before there's anything to watch. */
function welcome() {
  const app = state.app;
  const step = (symbol, name, text, isDone, label, act) => ({ symbol, name, text, isDone, label, act });
  const save = (folders) =>
    attempt(() => api("settings", { library: { folders } })).then(() => dispatchEvent(new Event("changed")));
  const here = "Aniko scans it and matches your files to AniList.";
  const computers = "In Aniko on your computer, open Settings › Devices & network and share with this device.";
  const folder = shell
    ? step("folderOpen", "Watch your computer's library", computers, false, "See devices", () => go("/settings?tab=devices"))
    : app.isHere
      ? step("folderOpen", "Choose your library folder", here, app.hasFolders, "Choose a folder", () => addLibraryFolder(app.folders, save))
      : step("folderOpen", "Choose your library folder", "Under Settings › Library, on the computer Aniko runs on. " + here, app.hasFolders);
  const steps = [
    step("login", "Connect AniList", "Sync your lists, progress and scores. Optional.", app.viewer, "Log in", () => dispatchEvent(new Event("login"))),
    folder,
    step("puzzle", "Add extensions", "Get streaming, torrent and manga providers.", app.hasExtensions, "Browse marketplace", () => go("/extensions")),
  ];
  return el(
    "div.card.welcome",
    null,
    el("h3", null, "Let’s set things up"),
    el("p", null, "Three quick steps."),
    el(
      "div.steps",
      null,
      steps.map((one, i) =>
        el(
          "div.step",
          { class: one.isDone ? "done" : "" },
          el("div", null, el("span.sign", null, icon(one.symbol)), el("small", null, `Step ${i + 1}${one.isDone ? " · done" : ""}`)),
          el("strong", null, one.name),
          el("p", null, one.text),
          !one.isDone && one.label && (i ? word : filled)(null, one.label, one.act, { class: "small" }),
        ),
      ),
    ),
  );
}

function genres(all, chosen, onchange) {
  const counts = {};
  all.forEach((media) => media.genres.forEach((genre) => (counts[genre] = (counts[genre] || 0) + 1)));
  const names = Object.keys(counts).sort((a, b) => counts[b] - counts[a]).slice(0, 14);
  if (names.length < 2) return null;
  const one = (name, genre) => chip(name, genre === chosen, () => onchange(genre === chosen ? null : genre));
  return chips([one("All", null)].concat(names.map((name) => one(name, name))));
}

/** What's shown, in which order, and what's to do for all of it. */
function more(look, choose) {
  const { isHere, viewer, folders } = state.app;
  const sync = () => {
    if (!viewer) return dispatchEvent(new Event("login"));
    return attempt(() => api("anilist/sync", null), "Synced with AniList");
  };
  return (e) =>
    menu(
      e.currentTarget,
      [
        { heading: "Show" },
        { icon: "drive", label: "Only downloaded anime", isOn: look.isHere, act: () => choose({ isHere: !look.isHere }) },
        { icon: "listFilter", label: "Everything in my lists", isOn: !look.isHere, act: () => choose({ isHere: false }) },
        "line",
        { heading: "Sort by" },
      ].concat(
        ORDERS.map(([order, label]) => ({ icon: "arrange", label, isOn: look.order === order, act: () => choose({ order }) })),
        [
          "line",
          { icon: "refresh", label: "Full rescan (re-match everything)", act: scanAll },
          { icon: "sparkles", label: "Sync with AniList", act: sync },
        ],
        isHere &&
          folders.map((folder) => ({
            icon: "folderOpen",
            label: folders.length === 1 ? "Open library folder" : `Open ${folder}`,
            act: () => attempt(() => api("computer/open", { folder })),
          })),
      ),
    );
}

export async function home(root) {
  const look = Object.assign({ order: "activity", isHere: false }, JSON.parse(localStorage.getItem(LOOK) || "{}"));
  let genre = null;
  const programs = missingPrograms();
  const above = el("div.above-art.none", null, updateBanner(), deviceNotes());
  const looking = el("p.card.looking", { hidden: true });
  above.append(looking);
  // What's in it comes and goes by itself.
  const settle = () => above.classList.toggle("none", !above.innerText.trim());
  new MutationObserver(settle).observe(above, { childList: true, subtree: true });

  const show = async () => {
    const [{ rows, unknown }, saved] = await Promise.all([api("home" + query({ order: look.order })), savedRow()]);
    const has = (media) => (!genre || media.genres.includes(genre)) && (!look.isHere || media.here > 0);
    const all = [].concat(...rows.filter((one) => one.kind === "list").map((one) => one.items));
    if (genre && !all.some((media) => media.genres.includes(genre))) genre = null;
    const first = rows.find((one) => one.kind === "continue");
    const isGoing = Boolean(first && first.items.length);
    const top = isGoing ? banner(first.items, toContinueWords) : greeting();
    let count = 0;
    const choose = (changes) => {
      localStorage.setItem(LOOK, JSON.stringify(Object.assign(look, changes)));
      show();
    };
    const parts = rows.map((one) => {
      if (one.kind === "continue") return [isGoing && row(null, one.items, (item, i) => continueCard(item, () => top.showSoon(i))), saved];
      if (one.kind === "reading") {
        // That's not about files of anime.
        const items = look.isHere ? [] : one.items.filter(has);
        const toPage = (media) => ({ icon: "info", label: "Manga page", act: () => (location.hash = address(media)) });
        return row(one.name, items, (media) => poster(media, null, [toPage(media), "line"]), items.length, null, "list");
      }
      if (one.kind === "genres") {
        return genres(all, genre, (chosen) => {
          genre = chosen;
          show();
        });
      }
      const items = one.items.filter(has);
      count += items.length;
      return items.length > 0 && el("section.list", null, heading(one.name, items.length), posters(items));
    });
    if (!first) parts.unshift(saved);
    const isEmpty = !rows.some((one) => one.items.length);
    const clear = () => {
      genre = null;
      choose({ isHere: false });
    };
    if (!isEmpty && !count && (genre || look.isHere)) parts.push(nothing(genre, look.isHere, clear));
    const tools = el(
      "div.cluster.glass",
      null,
      iconButton("dice", "What should I watch?", pickSomething),
      iconButton("folderSync", "Refresh the library", scan, { disabled: Boolean(state.status.scan) }),
      state.status.canSync && syncButton(),
      iconButton("moreVertical", "Show, sort and more", more(look, choose)),
    );
    looking.hidden = !unknown;
    fill(looking, unknown > 0 && [icon("refresh"), `${unknown} ${unknown === 1 ? "anime in your library is" : "anime in your library are"} still being looked up on AniList.`]);
    fill(
      root,
      above,
      el("div.art-and-tools", null, top, tools, el("div.cluster.glass.bell-cluster", null, bell())),
      el(
        "div.content.over",
        null,
        slot("after-home-screen-toolbar"),
        isEmpty && welcome(),
        programs,
        parts,
        slot("home-screen-bottom"),
      ),
    );
  };
  await show();
  showUnseenNews();
  return { update: show };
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
