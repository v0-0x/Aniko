// Home, Discover, the lists, the library and the schedule.

import {
  ago, api, attempt, confirm, el, empty, field, fill, filled, go, heading, icon, iconButton, onHold,
  picture, plural, query, select, size, state, tabs, timeOfDay, word,
} from "./ui.js";
import {
  address, continueCard, mediaMenu, pickMedia, poster, posters, row, statusName,
} from "./cards.js";

const pick = (items) => items[Math.floor(Math.random() * items.length)];

// --- home ------------------------------------------------------------------------

/** The art at the top, with what's to go on with. */
function banner(items) {
  const box = el("div.banner");
  let shown = 0;
  let timer = 0;
  const show = (index) => {
    shown = (index + items.length) % items.length;
    const { media, episode, title, left, watched } = items[shown];
    const of = media.count ? ` of ${media.count}` : "";
    const facts = [`Episode ${episode}${of}`, title, left > 0 && `${Math.ceil(left / 60)} min left`];
    const play = () => go(`/play/episode/${media.id}/${episode}`);
    const marks = items.slice(0, 8).map((_, i) =>
      el("button.mark", { class: i === shown ? "on" : "", "aria-label": `Show ${i + 1}`, tabindex: "-1", onclick: () => show(i) }),
    );
    const had = box.contains(document.activeElement) && document.activeElement.dataset.is;
    fill(
      box,
      picture(media.banner, { class: "art" }),
      el(
        "div.words",
        null,
        el("small", null, "Continue watching"),
        el("h1", null, media.title),
        el("p", null, facts.filter(Boolean).join(" · ")),
        left > 0 && el("span.progress", null, el("u", { style: { width: watched * 100 + "%" } })),
        el(
          "div.buttons",
          null,
          filled("play", left > 0 ? "Resume" : `Play episode ${episode}`, play, { "data-is": "play" }),
          word(null, "Details", () => (location.hash = address(media)), { "data-is": "details" }),
        ),
      ),
      items.length > 1 &&
        el(
          "div.marks",
          null,
          marks,
          iconButton("chevronLeft", "Previous", () => show(shown - 1), { class: "round", "data-is": "previous" }),
          iconButton("chevronRight", "Next", () => show(shown + 1), { class: "round", "data-is": "next" }),
        ),
    );
    if (had) box.querySelector(`[data-is=${had}]`).focus();
  };
  show(0);
  // One that's only passed by doesn't change the picture.
  box.showSoon = (index) => {
    clearTimeout(timer);
    timer = setTimeout(() => index !== shown && show(index), 350);
  };
  return box;
}

function welcome() {
  const app = state.app;
  const step = (symbol, name, text, isDone, label, act) =>
    el(
      "div.step",
      null,
      icon(symbol),
      el("strong", null, name),
      el("p", null, text),
      isDone ? el("em", null, "Done") : filled(null, label, act),
    );
  return el(
    "div.welcome",
    null,
    el("h1", null, "Welcome to Sabiko"),
    el("p", null, "Two quick steps, in any order."),
    el(
      "div.steps",
      null,
      step("login", "Connect AniList", "Your lists, progress and scores. Optional.", app.viewer, "Log in", () => dispatchEvent(new Event("login"))),
      step("folder", "Choose your library folder", "In Sabiko's window, under Settings. Your files are found and matched by themselves.", app.hasFolders, "Look around", () => go("/discover")),
    ),
  );
}

export async function home(root) {
  let genre = null;
  const update = async () => {
    const rows = await api("home");
    const rowOf = (kind) => rows.find((r) => r.kind === kind);
    const toContinue = (rowOf("continue") || { items: [] }).items;
    const lists = rows.filter((r) => r.kind === "list");
    const parts = [];
    if (!rows.some((r) => r.items.length)) return fill(root, welcome());
    const top = toContinue.length ? banner(toContinue) : null;
    const all = [];
    lists.forEach((list) => all.push(...list.items));
    if (genre && !all.some((m) => m.genres.includes(genre))) genre = null;
    rows.forEach((one) => {
      if (one.kind === "continue") {
        parts.push(row(null, one.items, (item, i) => continueCard(item, () => top.showSoon(i))));
      } else if (one.kind === "reading") {
        parts.push(row(one.name, one.items, (m) => poster(m), one.items.length));
      } else if (one.kind === "genres") {
        parts.push(genres(all, genre, (chosen) => {
          genre = chosen;
          update();
        }));
      } else {
        const items = one.items.filter((m) => !genre || m.genres.includes(genre));
        if (items.length) parts.push(el("section", null, heading(one.name, items.length), posters(items)));
      }
    });
    const tools = el(
      "div.tools",
      null,
      iconButton("dice", "What should I watch?", () => surprise(all)),
      iconButton("refresh", "Refresh the library", scan),
    );
    fill(root, top, tools, el("div.content", { class: top ? "over" : "" }, !top && el("h1", null, "Home"), parts));
  };
  await update();
  return { update, isArt: true };
}

function genres(all, chosen, onchange) {
  const counts = {};
  all.forEach((m) => m.genres.forEach((g) => (counts[g] = (counts[g] || 0) + 1)));
  const names = Object.keys(counts).sort((a, b) => counts[b] - counts[a]).slice(0, 14);
  if (names.length < 2) return null;
  return el(
    "div.genres",
    null,
    names.map((name) =>
      word(null, name, () => onchange(name === chosen ? null : name), { class: name === chosen ? "on" : "" }),
    ),
  );
}

/** Something from what's planned, or else from anything on the lists. */
function surprise(all) {
  const planned = all.filter((m) => m.entry && m.entry.status === "PLANNING" && m.status !== "NOT_YET_RELEASED");
  const media = pick(planned.length ? planned : all);
  if (media) location.hash = address(media);
}

const scan = () => attempt(() => api("library/scan", { full: false }), "Looking for new files");

// --- Discover -----------------------------------------------------------------------

export async function discover(root) {
  const update = async () => {
    const rows = await api("discover");
    const top = rows[0].items[0];
    fill(
      root,
      top &&
        el(
          "div.banner.low",
          null,
          picture(top.banner, { class: "art" }),
          el(
            "div.words",
            null,
            el("small", null, "Trending now"),
            el("h1", null, top.title),
            el("div.buttons", null, filled("info", "Details", () => (location.hash = address(top)))),
          ),
        ),
      el("div.content.over", null, rows.map((r) => row(r.name, r.items, (m) => poster(m)))),
    );
  };
  await update();
  return { update, isArt: true };
}

// --- the lists ------------------------------------------------------------------------

export const has = (text) => (media) => media.titles.some((t) => t.toLowerCase().includes(text));

const ORDERS = [["activity", "Last updated"], ["title", "Title"], ["score", "Score"], ["progress", "Progress"]];

export async function lists(root) {
  let order = "activity";
  let shown = null;
  let filter = "";
  let all = [];
  const show = () => {
    const first = all.find((l) => l.items.length) || all[0];
    const list = all.find((l) => l.status === shown) || first;
    const items = list.items.filter(has(filter.toLowerCase().trim()));
    const names = all.map((l) => [l.status, l.name, l.items.length]);
    const choose = (status) => {
      shown = status;
      show();
    };
    const grid = el("div");
    const fillGrid = () => {
      const items = list.items.filter(has(filter.toLowerCase().trim()));
      fill(grid, items.length ? posters(items) : empty("list", "Nothing here", "No anime to show on this list."));
    };
    const search = field("Filter by title", filter, null, { class: "narrow" });
    search.addEventListener("input", () => {
      filter = search.value;
      fillGrid();
    });
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "My lists"),
        tabs(names, list.status, choose),
        el(
          "div.controls",
          null,
          search,
          select(ORDERS, order, (chosen) => {
            order = chosen;
            update();
          }),
          items.length > 1 && word("dice", "Surprise me", () => surprise(items)),
        ),
        grid,
      ),
    );
    fillGrid();
  };
  const update = async () => {
    all = await api("lists" + query({ order }));
    if (all.some((l) => l.items.length)) return show();
    const text = state.app.viewer
      ? "Hold an anime, or right-click it, to put it on one."
      : "Log in to see your AniList lists, or hold an anime to start one here.";
    const login = () => dispatchEvent(new Event("login"));
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "My lists"),
        empty("list", "Your lists are empty", text, !state.app.viewer && filled("login", "Log in with AniList", login)),
      ),
    );
  };
  await update();
  return { update };
}

// --- the library ---------------------------------------------------------------------------

function unmatched(files) {
  const folders = {};
  files.forEach((file) => (folders[file.folder] = folders[file.folder] || []).push(file));
  const match = (all) =>
    pickMedia(`Match ${plural(all.length, "file")}`, all[0].title, (media) =>
      attempt(
        () => api("library/match", { paths: all.map((f) => f.path), id: media.id }),
        `Matched to ${media.title}`,
      ),
    );
  const ignore = (all) => attempt(() => api("library/ignore", { paths: all.map((f) => f.path) }));
  return el(
    "section",
    null,
    heading("Not recognised", files.length),
    Object.keys(folders).map((name) =>
      el(
        "div.controls",
        null,
        el("strong", { title: folders[name].map((f) => f.name).join("\n") }, name),
        el("em", null, plural(folders[name].length, "file")),
        word("link", "Match", () => match(folders[name])),
        word("eyeOff", "Ignore", () => ignore(folders[name])),
      ),
    ),
  );
}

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
  const { size: bytes, unwatched: left, resolutions, groups } = media.shelf;
  const facts = [plural(media.here, "episode"), left > 0 && `${left} unwatched`, size(bytes), ...resolutions, ...groups];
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
  const look = Object.assign({ sort: "Added" }, JSON.parse(localStorage.getItem("library-look") || "{}"));
  const choose = (changes) => {
    localStorage.setItem("library-look", JSON.stringify(Object.assign(look, changes)));
    update();
  };
  const update = async () => {
    const found = await api("library" + query({ look: JSON.stringify(look) }));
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
    const again = () =>
      confirm("Match everything again?", "What you matched by hand stays.", "Match again", () =>
        attempt(() => api("library/scan", { full: true }), "Matching everything again"),
      );
    const missing = empty(
      "folder",
      "No library folder yet",
      "Choose the folder your anime is in on the computer Sabiko runs on, under Settings › Library.",
    );
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "Library"),
        found.hasFolders
          ? [
              el(
                "div.controls",
                null,
                found.anime > 0 && el("em", null, [`${found.anime} anime`, plural(found.episodes, "episode"), size(found.size)].join(" · ")),
                word("refresh", "Refresh", scan),
                word("link", "Match everything again", again),
              ),
              found.unmatched.length > 0 && unmatched(found.unmatched),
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

export async function schedule(root) {
  const DAY = 86400;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  let isMine = false;
  let shown = 0;
  const update = async () => {
    const start = today.getTime() / 1000 - DAY;
    const airing = await api(`schedule?start=${start}&end=${start + 8 * DAY}`);
    const show = () => {
      const days = [-1, 0, 1, 2, 3, 4, 5, 6].map((n) => {
        const date = new Date(today);
        date.setDate(date.getDate() + n);
        const [from, to] = [date.getTime() / 1000, new Date(date).setDate(date.getDate() + 1) / 1000];
        const items = airing.filter((a) => a.at >= from && a.at < to && (!isMine || a.media.entry));
        const names = { "-1": "Yesterday", 0: "Today", 1: "Tomorrow" };
        const name = names[n] || date.toLocaleDateString([], { weekday: "long" });
        return { n, name, items };
      });
      const day = days.find((d) => d.n === shown);
      const line = (one) => {
        const hasAired = one.at < Date.now() / 1000;
        const when = hasAired ? `aired at ${timeOfDay(one.at)}` : timeOfDay(one.at);
        const link = el(
          "a.line",
          { href: address(one.media), class: hasAired ? "past" : "" },
          picture(one.media.cover),
          el("span", null, el("strong", null, one.media.title), el("em", null, `Episode ${one.episode} · ${when}`)),
        );
        return link;
      };
      const mine = word(isMine ? "check" : null, "On my list", () => {
        isMine = !isMine;
        show();
      }, { class: isMine ? "on" : "" });
      fill(
        root,
        el(
          "div.content",
          null,
          el("h1", null, "Schedule"),
          tabs(days.map((d) => [d.n, d.name, d.items.length]), shown, (n) => {
            shown = n;
            show();
          }),
          el("div.controls", null, mine),
          day.items.length
            ? el("div.lines.wide", null, day.items.map(line))
            : empty("calendar", "Nothing airs", isMine ? "Nothing on your list airs this day." : "No episodes come out this day."),
        ),
      );
    };
    show();
  };
  await update();
  return { update };
}
