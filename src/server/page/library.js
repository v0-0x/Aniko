// The anime that have files: here, and on the computers that share theirs.

import {
  ago, api, attempt, chip, confirm, el, empty, field, fill, filled, filledIcon, icon, iconButton, menu,
  onHold, picture, query, signed, size, state, word,
} from "./ui.js";
import { address, finished, formatName, mediaMenu, posters, row, statusName, update as change } from "./cards.js";
import { has } from "./browse.js";
import { addLibraryFolder } from "./folders.js";
import { whose } from "./devices.js";
import { upload } from "./upload.js";
import { elsewhere } from "./outside.js";

export const scan = () => attempt(() => api("library/scan", { full: false }), "Looking for new files");

/** Also what was matched by itself is matched anew. */
export const scanAll = () => {
  const scan = () => attempt(() => api("library/scan", { full: true }), "Matching everything again");
  confirm("Match everything again?", "What you matched by hand stays.", "Match again", scan, true);
};

const SORTS = [
  ["Added", "Recently added"],
  ["Title", "Title"],
  ["Unwatched", "Most unwatched"],
  ["Episodes", "Most episodes"],
  ["Size", "Largest on disk"],
];
const FORMATS = { Series: "TV series", Movie: "Movies", Extra: "OVAs, ONAs & specials" };

const listName = (list) => (list === "None" ? "Not on my list" : statusName(list.On));
const toPage = (media) => (location.hash = address(media));
const fileAt = (path) => "/play/file/" + encodeURIComponent(path);
const playFile = (path) => (location.hash = fileAt(path));
const isMovie = (media) => media.format === "MOVIE";

/** Episodes that came on the same day. */
function newCard({ media, episodes, isOne, added, path, isWatched }) {
  const name = isMovie(media) ? "Movie" : `${isOne ? "Episode" : "Episodes"} ${episodes}`;
  const card = el(
    "a.episode",
    { href: "#" + fileAt(path) },
    el("span.still.can", { class: isWatched ? "watched" : "" }, picture(media.banner || media.cover), el("i.go", null, filledIcon("play"))),
    el("strong", null, isWatched && icon("check"), el("span", null, media.title)),
    el("em", null, el("span", null, `${name} · added ${ago(added)}`), icon("drive")),
  );
  const show = (anchor) =>
    menu(anchor, [
      { icon: "play", label: "Play", act: () => playFile(path) },
      elsewhere(fileAt(path)),
      { icon: "info", label: "Anime page", act: () => toPage(media) },
    ]);
  onHold(card, show);
  return el(
    "div.item",
    null,
    card,
    el("div.on-still", null, iconButton("info", "Open anime page", () => toPage(media), { tabindex: "-1" })),
    iconButton("more", "More", (e) => show(e.currentTarget), { class: "about-it" }),
  );
}

/** One of an anime's files. */
function fileLine(media, file) {
  const { entry } = media;
  const isMain = file.kind === "main";
  const isWatched = Boolean(entry) && (entry.status === "COMPLETED" || (isMain && entry.progress >= file.episode));
  const label = isWatched ? "Mark as unwatched" : "Mark as watched";
  const mark = () => (isWatched ? change(media, { progress: file.episode - 1 }) : finished(media, file.episode));
  const name = isMain ? (isMovie(media) ? "Movie" : `Ep ${file.episode}`) : file.kind === "nc" ? "NC" : "Special";
  return el(
    "div.file",
    { class: isWatched ? "seen" : "" },
    el("button", { title: file.path, onclick: () => playFile(file.path) }, filledIcon("play"), el("b", null, name), el("span", null, file.name)),
    file.resolution && el("small", null, file.resolution),
    el("small.size", null, size(file.size)),
    isMain && iconButton(isWatched ? "checks" : "check", label, mark),
  );
}

/** An anime with what's of it on the disk. */
function onDisk(media, opened) {
  const { entry, shelf, count } = media;
  const box = el("div.on-disk");
  const about = [
    formatName(media.format),
    media.year,
    entry ? statusName(entry.status) : "Not on your list",
    entry && count > 0 && !isMovie(media) && `watched ${entry.progress}/${count}`,
  ];
  const there = isMovie(media) ? "Movie" : `Ep ${shelf.ranges}${count > 0 ? ` (${shelf.episodes}/${count})` : ""}`;
  const extras = shelf.files.filter((file) => file.kind !== "main").length;
  const facts = [
    extras > 0 && `+${extras} extras`,
    ...shelf.resolutions.slice(0, 2),
    ...shelf.groups.slice(0, 2),
    size(shelf.size),
    `added ${ago(shelf.added)}`,
    shelf.hosts.length > 0 && "on " + shelf.hosts.join(", "),
  ];
  const { next } = shelf;
  const openFolder = state.app.isHere && shelf.isHere && (() => attempt(() => api("computer/open", { id: media.id })));
  const toggle = () => {
    if (!opened.delete(media.id)) opened.add(media.id);
    show();
  };
  const show = () => {
    const isOpen = opened.has(media.id);
    const files = isOpen ? "Hide files" : "Show files";
    const line = el(
      "div.shelved",
      null,
      el("a", { href: address(media), tabindex: "-1" }, picture(media.cover)),
      el(
        "div",
        null,
        el("a", { href: address(media) }, media.title),
        el("p", null, about.filter(Boolean).join(" · ")),
        el(
          "p.there",
          null,
          el("b", null, there),
          shelf.unwatched > 0 && el("b.accent", null, ` · ${shelf.unwatched} unwatched`),
          facts.filter(Boolean).map((fact) => ` · ${fact}`),
        ),
      ),
      el(
        "span",
        null,
        next && el("button.word.small", { onclick: () => playFile(next.path) }, filledIcon("play"), isMovie(media) ? "Play" : `Ep ${next.episode}`),
        openFolder && iconButton("folderOpen", "Open folder", openFolder, { class: "small" }),
        iconButton(isOpen ? "chevronUp" : "chevronDown", files, toggle, { class: "small" }),
      ),
    );
    const items = [
      next && { icon: "play", label: isMovie(media) ? "Play" : `Play episode ${next.episode}`, act: () => playFile(next.path) },
      { icon: "info", label: "Anime page", act: () => toPage(media) },
      { icon: "list", label: files, act: toggle },
      openFolder && { icon: "folderOpen", label: "Open folder", act: openFolder },
      "line",
    ];
    onHold(line, mediaMenu(media, items));
    fill(box, line, isOpen && el("div.files", null, shelf.files.map((file) => fileLine(media, file))));
  };
  show();
  return box;
}

export async function library(root) {
  let filter = "";
  let source = localStorage.getItem("library-whose") || "";
  /** Those whose files are shown. */
  const opened = new Set();
  const look = Object.assign({ sort: "Added" }, JSON.parse(localStorage.getItem("library-look") || "{}"));
  const choose = (changes) => {
    localStorage.setItem("library-look", JSON.stringify(Object.assign(look, changes)));
    update();
  };
  const { isHere, folders } = state.app;

  /** The kind, the order and the view, in one menu. */
  const views = (found) => (e) => {
    const all = found.formats.reduce((sum, [, count]) => sum + count, 0);
    const kinds = [[null, "All types", all]].concat(found.formats.map(([format, count]) => [format, FORMATS[format], count]));
    menu(e.currentTarget, [
      ...(kinds.length > 2 || found.format
        ? [{ heading: "Type" }].concat(
            kinds.map(([format, label, count]) => ({ label, detail: String(count), isOn: found.format === format, act: () => choose({ format }) })),
            ["line"],
          )
        : []),
      { heading: "Sort by" },
      ...SORTS.map(([sort, label]) => ({ label, isOn: look.sort === sort, act: () => choose({ sort }) })),
      "line",
      { heading: "View" },
      { icon: "grid", label: "Grid", isOn: !look.is_list, act: () => choose({ is_list: false }) },
      { icon: "list", label: "List", isOn: Boolean(look.is_list), act: () => choose({ is_list: true }) },
      "line",
      { icon: "refresh", label: "Full rescan (re-match everything)", act: scanAll },
    ]);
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
    const newest = el("div", null, row("Recently added", found.new, newCard, null, null, "list additions"));
    const show = () => {
      const items = found.items.filter(has(filter.toLowerCase().trim()));
      newest.hidden = Boolean(filter.trim());
      if (!items.length) fill(grid, empty("search", "Nothing matches", "Try another filter or search."));
      else fill(grid, look.is_list ? el("div.rows", null, items.map((media) => onDisk(media, opened))) : posters(items));
    };
    const name = (list) => (list ? JSON.stringify(list) : "");
    const lists = [["", "All"]].concat(found.lists.map(([list]) => [name(list), listName(list)]));
    const search = field("Filter by title…", filter, null, { "aria-label": "Filter by title" });
    search.addEventListener("input", () => {
      filter = search.value;
      show();
    });
    const save = (folders) => attempt(() => api("settings", { library: { folders } })).then(() => dispatchEvent(new Event("changed")));
    const missing = () =>
      empty(
        "drive",
        "Choose your library folder",
        isHere ? "Pick the folder your anime is in." : "Pick the folder your anime is in on the computer Aniko runs on, under Settings › Library.",
        isHere && filled(null, "Choose a folder", () => addLibraryFolder(folders, save)),
      );
    const none = () => empty("drive", "No downloaded anime yet", "Download episodes, or copy video files to your library folder.", word("folderSync", "Scan now", scan));
    const from = (host) => {
      source = host;
      localStorage.setItem("library-whose", host);
      update();
    };
    const isTheirs = source && source !== "here";
    const unmatched = isTheirs ? 0 : found.unmatched;
    const isScanning = Boolean(state.status.scan);
    const hasMine = found.hasFolders && !isTheirs;
    fill(
      root,
      el(
        "div.content",
        null,
        el(
          "div.title.library-title",
          null,
          el("h1", null, "Local library"),
          el(
            "div.buttons",
            null,
            isHere && state.status.canUpload && iconButton("upload", "Upload", () => upload(isTheirs ? source : null)),
            hasMine && isHere && folders.length === 1 && iconButton("folderOpen", "Open library folder", () => attempt(() => api("computer/open", { folder: folders[0] }))),
            hasMine && filled("folderSync", isScanning ? "Scanning…" : "Scan", scan, { disabled: isScanning, title: "Scan for new files" }),
          ),
        ),
        (found.anime > 0 || unmatched > 0) &&
          el(
            "div.summary",
            null,
            found.anime > 0 && el("p", null, [`${found.anime} anime`, `${found.episodes} ${found.episodes === 1 ? "episode" : "episodes"}`, size(found.size)].join(" · ")),
            unmatched > 0 && el("a.warning", { href: "#/tools?tab=unmatched" }, icon("folderSearch"), `${unmatched} unmatched ${unmatched === 1 ? "file" : "files"}`),
          ),
        whose(found.hosts, source, from),
        !found.hasFolders && !found.hosts.length
          ? missing()
          : !found.anime
            ? none()
            : [
                newest,
                el(
                  "div.which",
                  null,
                  el("div.choices", null, lists.map(([value, label]) => chip(label, value === name(found.list), () => choose({ list: value ? JSON.parse(value) : null })))),
                  el("div.narrowed", null, signed("search", search), iconButton("filter", "Type, sort and view", views(found), { class: found.format ? "on" : "" })),
                ),
                grid,
              ],
      ),
    );
    show();
  };
  await update();
  return { update };
}
