// The lists, the library and the schedule.

import {
  ago, api, attempt, confirm, countdown, el, empty, field, fill, filled, heading, icon, menu, onHold,
  picture, plural, query, select, size, state, tabs, timeOfDay, word,
} from "./ui.js";
import {
  address, formatName, mediaMenu, posters, row, statusItems, statusName,
} from "./cards.js";
import { addLibraryFolder } from "./folders.js";
import { slot } from "./plugins.js";
import { whose } from "./devices.js";
import { upload } from "./upload.js";

export const scan = () => attempt(() => api("library/scan", { full: false }), "Looking for new files");

/** Also what was matched by itself is matched anew. */
export const scanAll = () =>
  confirm("Match everything again?", "What you matched by hand stays.", "Match again", () =>
    attempt(() => api("library/scan", { full: true }), "Matching everything again"),
  );

// --- the lists ------------------------------------------------------------------------

export const has = (text) => (media) => media.titles.some((t) => t.toLowerCase().includes(text));

const ORDERS = [["activity", "Last updated"], ["title", "Title"], ["score", "Score"], ["progress", "Progress"]];

export async function lists(root, params, asked) {
  const hasManga = state.app.hasManga;
  let kind = hasManga && asked.get("kind") === "MANGA" ? "MANGA" : "ANIME";
  let shown = asked.get("list");
  let [order, filter, all] = ["activity", "", []];

  /** The address says which list it is, to come back to it. */
  const choose = (list, of) => {
    [shown, kind] = [list, of || kind];
    history.replaceState(null, "", "#/lists" + query({ kind: kind === "MANGA" ? kind : null, list }));
    dispatchEvent(new Event("moved"));
    if (of) update();
    else show();
  };
  const kinds = () =>
    hasManga &&
    el(
      "span.buttons",
      null,
      [["ANIME", "Anime"], ["MANGA", "Manga"]].map(([one, name]) => word(null, name, () => choose(null, one), { class: one === kind ? "on" : "" })),
    );
  const frame = (...parts) => fill(root, el("div.content", null, el("div.title", null, el("h1", null, "My lists"), kinds()), parts));

  const show = () => {
    const first = all.find((list) => list.items.length);
    if (!first) return nothing();
    const list = all.find((one) => one.status === shown) || first;
    const grid = el("div");
    const fillGrid = () => {
      const items = list.items.filter(has(filter.toLowerCase().trim()));
      const none = filter.trim()
        ? empty("filter", "Nothing here", "No title on this list has that in it.")
        : empty("list", "Nothing here yet", "Hold one, or right-click it, to put it on this list.");
      fill(grid, items.length ? posters(items) : none);
    };
    const search = field("Filter by title", filter, null, { class: "narrow" });
    search.addEventListener("input", () => {
      filter = search.value;
      fillGrid();
    });
    const sort = select(ORDERS, order, (chosen) => {
      order = chosen;
      update();
    });
    frame(
      tabs(all.map((one) => [one.status, one.name, one.items.length]), list.status, (status) => choose(status)),
      el("div.controls", null, search, el("small", null, "Sort by"), sort),
      grid,
    );
    return fillGrid();
  };
  const nothing = () => {
    const one = kind === "MANGA" ? "a manga" : "an anime";
    const text = state.app.viewer
      ? `Hold ${one}, or right-click it, to put it on one.`
      : `Log in to see your AniList lists, or hold ${one} to start one here.`;
    const login = () => dispatchEvent(new Event("login"));
    frame(empty("list", "Your lists are empty", text, !state.app.viewer && filled("login", "Log in with AniList", login)));
  };
  const update = async () => {
    all = await api("lists" + query({ order, kind }));
    show();
  };
  await update();
  return { update };
}

// --- the library ---------------------------------------------------------------------------

const SORTS = [
  ["Added", "Recently added"],
  ["Title", "Title"],
  ["Unwatched", "Most unwatched"],
  ["Episodes", "Most episodes"],
  ["Size", "Largest on the disk"],
];
const FORMATS = { Series: "Series", Movie: "Movies", Extra: "OVAs, ONAs and specials" };

const listName = (list) => (list === "None" ? "Not on my list" : statusName(list.On));

/** Episodes that came on the same day. */
function newCard({ media, episodes, isOne, added, path, isWatched }) {
  const name = media.format === "MOVIE" ? "Movie" : `${isOne ? "Episode" : "Episodes"} ${episodes}`;
  const card = el(
    "a.episode",
    { href: "#/play/file/" + encodeURIComponent(path), class: isWatched ? "past" : "" },
    el("span.still", null, picture(media.banner || media.cover), el("i.go", null, icon("play"))),
    el("strong", null, media.title),
    el("em", null, `${name} · added ${ago(added)}`),
  );
  onHold(card, mediaMenu(media, [{ icon: "info", label: "Details", act: () => (location.hash = address(media)) }]));
  return card;
}

/** An anime with what's of it on the disk. */
function onDisk(media) {
  const { size: bytes, unwatched: left, resolutions, groups, hosts } = media.shelf;
  const facts = [plural(media.here, "episode"), left > 0 && `${left} unwatched`, size(bytes), ...resolutions, ...groups, hosts.length > 0 && "on " + hosts.join(", ")];
  const line = el(
    "a.line",
    { href: address(media) },
    picture(media.cover),
    el("span", null, el("strong", null, media.title), el("em", null, facts.filter(Boolean).join(" · "))),
  );
  onHold(line, mediaMenu(media));
  return line;
}

export async function library(root) {
  let filter = "";
  let source = localStorage.getItem("library-whose") || "";
  const look = Object.assign({ sort: "Added" }, JSON.parse(localStorage.getItem("library-look") || "{}"));
  const choose = (changes) => {
    localStorage.setItem("library-look", JSON.stringify(Object.assign(look, changes)));
    update();
  };
  const update = async () => {
    const ask = () => api("library" + query({ look: JSON.stringify(look), whose: source }));
    let found = await ask();
    // A computer that's gone from the list has nothing to show.
    if (source && source !== "here" && !found.hosts.some((host) => host.id === source)) {
      source = "";
      found = await ask();
    }
    const grid = el("div");
    const show = () => {
      const items = found.items.filter(has(filter.toLowerCase().trim()));
      const none = found.lists.length
        ? empty("filter", "Nothing here", "Try another list or title.")
        : empty("folder", "No anime here", "Add video files to your folders, then refresh.");
      if (!items.length) fill(grid, none);
      else fill(grid, look.is_list ? el("div.lines.rows", null, items.map(onDisk)) : posters(items));
    };
    const name = (list) => (list ? JSON.stringify(list) : "");
    const total = found.lists.reduce((all, [, count]) => all + count, 0);
    const lists = [["", "All", total]].concat(found.lists.map(([list, count]) => [name(list), listName(list), count]));
    const formats = [[null, "All kinds"]].concat(found.formats.map(([format]) => [format, FORMATS[format]]));
    const search = field("Filter by title", filter, null, { class: "narrow" });
    search.addEventListener("input", () => {
      filter = search.value;
      show();
    });
    const { isHere, folders } = state.app;
    const save = (folders) => attempt(() => api("settings", { library: { folders } })).then(() => dispatchEvent(new Event("changed")));
    const missing = empty(
      "folder",
      "No library folder yet",
      isHere
        ? "Choose the folder your anime is in. Your files are found and matched by themselves."
        : "Choose the folder your anime is in on the computer Sabiko runs on, under Settings › Library.",
      isHere && filled("folder", "Choose a folder", () => addLibraryFolder(folders, save)),
    );
    const from = (host) => {
      source = host;
      localStorage.setItem("library-whose", host);
      update();
    };
    const isTheirs = source && source !== "here";
    const unmatched = isTheirs ? 0 : found.unmatched;
    const stray = unmatched === 1 ? "1 file isn't matched to an anime" : `${unmatched} files aren't matched to an anime`;
    fill(
      root,
      el(
        "div.content",
        null,
        el("div.title", null, el("h1", null, "Library"), whose(found.hosts, source, from)),
        found.hasFolders || found.hosts.length
          ? [
              el(
                "div.controls",
                null,
                found.anime > 0 && el("em", null, [`${found.anime} anime`, plural(found.episodes, "episode"), size(found.size)].join(" · ")),
                found.hasFolders && [
                  word("refresh", "Refresh", scan),
                  word("link", "Match everything again", scanAll),
                  el("a.word", { href: "#/tools" }, icon("wrench"), "Library tools"),
                ],
                isHere && state.status.canUpload && word("upload", "Upload", () => upload(isTheirs ? source : null)),
              ),
              unmatched > 0 && el("p.unmatched", null, icon("unmatched"), stray, el("a.word", { href: "#/tools?tab=unmatched" }, "Match them")),
              row("Recently added", found.new, newCard),
              found.anime > 0 && tabs(lists, name(found.list), (list) => choose({ list: list ? JSON.parse(list) : null })),
              el(
                "div.controls",
                null,
                search,
                (formats.length > 2 || found.format) && select(formats, found.format, (format) => choose({ format })),
                select(SORTS, look.sort, (sort) => choose({ sort })),
                word(null, look.is_list ? "Show covers" : "Show rows", () => choose({ is_list: !look.is_list })),
              ),
              grid,
            ]
          : missing,
      ),
    );
    show();
  };
  await update();
  return { update };
}

// --- the schedule ------------------------------------------------------------------------------

/** Today and the week after it. */
const DAYS = 8;
/** Whether what isn't on the user's list shows too. */
const SHOWS_ALL = "schedule-all";

/** What airs, when, and where it stands on the list. */
function airingLine({ at, episode, media }) {
  const left = at - Date.now() / 1000;
  const facts = [
    `Episode ${episode}${media.count ? ` / ${media.count}` : ""}`,
    formatName(media.format),
    media.entry && statusName(media.entry.status),
  ];
  const line = el(
    "a.line",
    { href: address(media), class: left < 0 ? "past" : "" },
    picture(media.cover),
    el("span", null, el("strong", null, media.title), el("em", null, facts.filter(Boolean).join(" · "))),
    el("span.when", null, el("strong", null, timeOfDay(at)), el("em", null, left < 0 ? "Aired" : "in " + countdown(left))),
  );
  onHold(line, (anchor) =>
    menu(anchor, [{ icon: "info", label: "Anime page", act: () => (location.hash = address(media)) }, { heading: media.title }].concat(statusItems(media))),
  );
  return line;
}

export async function schedule(root) {
  let showsAll = localStorage.getItem(SHOWS_ALL) === "yes";
  const days = Array.from({ length: DAYS + 1 }, (_, n) => {
    const date = new Date();
    date.setHours(0, 0, 0, 0);
    date.setDate(date.getDate() + n);
    return date;
  });
  const [start, end] = [days[0], days[DAYS]].map((date) => date.getTime() / 1000);
  const update = async () => {
    const airing = await api("schedule" + query({ start, end }));
    const choose = (isAll) => {
      localStorage.setItem(SHOWS_ALL, isAll ? "yes" : "no");
      showsAll = isAll;
      show();
    };
    const show = () => {
      const shown = airing.filter((one) => showsAll || one.media.entry);
      const parts = days.slice(0, DAYS).map((date, n) => {
        const [from, to] = [date.getTime() / 1000, days[n + 1].getTime() / 1000];
        const items = shown.filter((one) => one.at >= from && one.at < to);
        const name = date.toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });
        return items.length > 0 && [heading(n === 0 ? `Today · ${name}` : name), el("div.lines.wide", null, items.map(airingLine))];
      });
      const why = showsAll ? "No episodes found." : "Nothing from your list airs this week.";
      const none = empty("calendar", "Nothing scheduled", why, !showsAll && word(null, "Show all", () => choose(true)));
      const by = tabs([["mine", "My list"], ["all", "All"]], showsAll ? "all" : "mine", (chosen) => choose(chosen === "all"));
      fill(root, el("div.content", null, el("div.title", null, el("h1", null, "Schedule"), by), slot("schedule-screen-top"), shown.length ? parts : none, slot("schedule-screen-bottom")));
    };
    show();
  };
  await update();
  return { update };
}
