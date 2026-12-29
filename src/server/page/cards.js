// Anime, manga and episodes in rows and grids, and what's done with them.

import {
  api, attempt, clock, countdown, dialog, el, field, filled, filledIcon, grid, heading, icon, iconButton, menu,
  fill, later, loading, offer, onHold, picture, plural, sentence, signed, state,
} from "./ui.js";

import { mediaItems } from "./plugins.js";
import { elsewhere } from "./outside.js";

export const STATUSES = ["CURRENT", "REPEATING", "PLANNING", "PAUSED", "COMPLETED", "DROPPED"];

export function statusName(status, isManga) {
  const names = {
    CURRENT: isManga ? "Reading" : "Watching",
    REPEATING: isManga ? "Rereading" : "Rewatching",
  };
  return names[status] || sentence(status);
}

export function formatName(format) {
  const names = { TV_SHORT: "TV Short", ONE_SHOT: "One Shot", NOVEL: "Light Novel" };
  return names[format] || (/^(TV|OVA|ONA)$/.test(format) ? format : sentence(format));
}

export const isManga = (media) => media.kind === "MANGA";

export const address = (media) => `#/${isManga(media) ? "manga" : "anime"}/${media.id}`;

const now = () => Date.now() / 1000;

// --- the list -----------------------------------------------------------------------

/** Changes where something is on the user's list. */
export async function update(media, changes) {
  const change = Object.assign({ mediaId: media.id }, changes);
  const isDone = await attempt(() => api("entry", change));
  if (isDone) dispatchEvent(new Event("changed"));
  return isDone;
}

export async function finished(media, number) {
  const unit = isManga(media) ? "Chapter" : "Episode";
  const isDone = await attempt(
    () => api(`entry/${media.id}/finished`, { number }),
    `${unit} ${number} marked as ${isManga(media) ? "read" : "watched"}`,
  );
  if (isDone) dispatchEvent(new Event("changed"));
}

/** Puts something on a list, or off all of them. It can be undone. */
async function move(media, status) {
  const isDone = await attempt(async () => {
    const before = status ? await api("entry", { mediaId: media.id, status }) : await api("entry/" + media.id, undefined, "DELETE");
    const said = status ? `${media.title} is on your ${statusName(status, isManga(media))} list` : `Removed ${media.title} from your list`;
    const undo = () => (before ? api("entry", before) : api("entry/" + media.id, undefined, "DELETE"));
    offer(said, "Undo", () => attempt(undo).then(() => dispatchEvent(new Event("changed"))));
  });
  if (isDone) dispatchEvent(new Event("changed"));
}

/** What a menu has to put something on a list, or off it: the last of them. */
export function statusItems(media, removal) {
  const entry = media.entry;
  const items = STATUSES.map((status) => ({
    label: statusName(status, isManga(media)),
    isOn: Boolean(entry) && entry.status === status,
    act: () => move(media, status),
  }));
  const act = () => move(media, null);
  if (entry) items.push("line", Object.assign({ icon: "bookmarkX", label: "Remove from your list", act }, removal));
  return items;
}

const listLabel = ({ entry, kind }) => (entry ? `On your list: ${statusName(entry.status, kind === "MANGA")}` : "Not on your list");

/** The menu of a card, with what's only in this one's before it. */
export function mediaMenu(media, more) {
  return (anchor) => {
    const { entry } = media;
    const isPlanned = Boolean(entry) && entry.status === "PLANNING";
    const progress = entry ? entry.progress : 0;
    const next = progress + 1;
    const [unit, done] = isManga(media) ? ["chapter", "read"] : ["episode", "watched"];
    const items = [
      { heading: listLabel(media) },
      {
        icon: isPlanned ? "bookmarkCheck" : "bookmarkPlus",
        label: isPlanned ? "In Planning" : entry ? "Move to Planning" : "Add to Planning",
        isOff: isPlanned,
        act: () => move(media, "PLANNING"),
      },
      { icon: "bookmark", label: "Move to another list…", act: () => menu(anchor, [{ heading: listLabel(media) }].concat(statusItems(media))) },
      (!media.count || progress < media.count) && { icon: "check", label: `Mark ${unit} ${next} as ${done}`, act: () => finished(media, next) },
      entry && "line",
      entry && { icon: "bookmarkX", label: "Remove from your list", act: () => move(media, null) },
      !state.isTv && "line",
      !state.isTv && {
        icon: "open",
        label: "View on AniList",
        act: () => window.open(`https://anilist.co/${isManga(media) ? "manga" : "anime"}/${media.id}`, "_blank", "noopener"),
      },
    ];
    menu(anchor, (more || []).concat(items, mediaItems(media, true)));
  };
}

/** The button at a card's corner that opens its menu. */
function corner(show, props) {
  const button = iconButton("more", "More", (e) => show(e.currentTarget), Object.assign({ tabindex: state.isTv ? "-1" : null }, props));
  button.classList.add("corner");
  return button;
}

// --- cards ------------------------------------------------------------------------------

/** How many episodes or chapters came that weren't watched or read yet. */
function newCount(media) {
  if (media.newChapters) return media.newChapters;
  const entry = media.entry;
  if (!entry || entry.status !== "CURRENT" || isManga(media)) return 0;
  return media.status === "RELEASING" ? Math.max(0, media.aired - entry.progress) : 0;
}

function progressOf({ entry, count, kind }) {
  if (!entry) return "";
  if (count > 0) return `${entry.progress}/${count}`;
  if (!entry.progress) return "";
  return kind === "MANGA" ? `Ch. ${entry.progress}` : String(entry.progress);
}

/** With `more`, its menu has these too. */
export function poster(media, detail, more) {
  const { entry } = media;
  const fresh = newCount(media);
  const next = media.next && media.next.at > now() ? media.next : null;
  const progress = progressOf(media);
  const facts = detail || [formatName(media.format), !isManga(media) && media.year].filter(Boolean).join(" · ");
  const card = el(
    "a.poster",
    { href: address(media) },
    el(
      "span.cover",
      null,
      picture(media.cover),
      el(
        "span.signs",
        null,
        fresh > 0 && el("b.on-picture.new", null, `${fresh} new`),
        media.here > 0 && el("b.on-picture", { "aria-label": `${media.here} in your library` }, icon("drive"), String(media.here)),
      ),
      media.score > 0 && el("b.on-picture.rated", null, filledIcon("star"), media.score + "%"),
      next && el("b.on-picture.low", null, `Ep ${next.episode} in ${countdown(next.at - now())}`),
      entry && entry.progress > 0 && entry.progress < media.count && el("i.how-far", null, el("u", { style: { width: (entry.progress / media.count) * 100 + "%" } })),
    ),
    el("strong", null, media.title),
    el("em", null, entry && el("i", { class: entry.status.toLowerCase() }), el("span", null, facts), progress && el("b", null, progress)),
  );
  const show = mediaMenu(media, more);
  onHold(card, show);
  return el("div.item", null, card, corner(show));
}

export function posters(items) {
  return grid("stagger.posters.size-" + ((state.app && state.app.cardSize) || "md"), items, (media) =>
    poster(media),
  );
}

/** Cards in a row that scrolls sideways, with arrows where there's more. */
export function strip(cards) {
  const isWide = cards[0].classList.contains("large");
  const line = el("div.row.stagger", { class: isWide ? "wide" : "" }, cards);
  const by = (way) => () => {
    const step = cards[0].offsetWidth + (isWide ? 20 : 16);
    line.scrollBy({ left: way * Math.max(step, Math.floor(line.clientWidth / step) * step), behavior: "smooth" });
  };
  const arrow = (symbol, name, way) =>
    el("button.arrow", { class: way < 0 ? "back-arrow" : "on-arrow", "aria-label": name, tabindex: "-1", hidden: true, onclick: by(way) }, icon(symbol));
  const [back, on] = [arrow("chevronLeft", "Back", -1), arrow("chevronRight", "More", 1)];
  const look = () => {
    back.hidden = line.scrollLeft <= 2;
    on.hidden = line.scrollLeft + line.clientWidth >= line.scrollWidth - 2;
  };
  line.addEventListener("scroll", look, { passive: true });
  line.addEventListener("mouseenter", look);
  setTimeout(look);
  return el("div.row-box", { class: isWide ? "wide" : "" }, line, back, on);
}

/** A row with its title, with `more` at the title's end. */
export function row(title, items, make, count, more, kind) {
  if (!items.length) return null;
  return el("section", { class: kind }, title && heading(title, count, more), strip(items.map(make)));
}

/** Chips on one line, which scrolls when there are more than fit. */
export function chips(all) {
  const line = el("div.chips", null, all);
  const by = (way) => () => line.scrollBy({ left: way * line.clientWidth * 0.8, behavior: "smooth" });
  const back = iconButton("chevronLeft", "Back", by(-1), { tabindex: "-1", hidden: true });
  const on = iconButton("chevronRight", "More", by(1), { tabindex: "-1", hidden: true });
  const box = el("div.chip-row", null, back, line, on);
  const look = () => {
    const isStart = line.scrollLeft <= 2;
    const isEnd = line.scrollLeft + line.clientWidth >= line.scrollWidth - 2;
    back.hidden = isStart;
    on.hidden = isEnd;
    box.className = `chip-row${isStart ? "" : " more-left"}${isEnd ? "" : " more-right"}`;
  };
  line.addEventListener("scroll", look, { passive: true });
  setTimeout(look);
  return box;
}

function progressLine(share) {
  return share > 0 && el("i.how-far", null, el("u", { style: { width: Math.min(100, share * 100) + "%" } }));
}

const numbered = (image, number) => (image ? picture(image) : el("span.number", null, String(number)));

/** An episode to go on with. `onshow` is told when it's pointed at. */
export function continueCard(item, onshow) {
  const { media, episode, resumeAt, runtime } = item;
  const play = `/play/episode/${media.id}/${episode}`;
  const title = item.title || (media.format === "MOVIE" ? media.title : `Episode ${episode}`);
  const card = el(
    "a.episode",
    { href: "#" + play },
    el(
      "span.still.can",
      null,
      numbered(item.image, episode),
      el("i.go", null, filledIcon("play")),
      resumeAt > 0 && el("b.on-picture.resume", null, icon("clock"), clock(resumeAt)),
      progressLine(item.watched),
    ),
    el("strong", null, el("span", null, title)),
    el(
      "em",
      null,
      el("span", null, el("b", null, `Episode ${episode}`), `${media.count > 0 ? ` of ${media.count}` : ""} · ${media.title}`),
      item.isHere && icon("drive"),
      runtime > 0 && el("i", null, runtime + "m"),
    ),
  );
  const hide = async () => {
    const change = (body, method) =>
      attempt(() => api(`anime/${media.id}/hide`, body, method)).then((isDone) => isDone && dispatchEvent(new Event("changed")));
    await change({ number: episode });
    offer("Removed from Continue watching", "Undo", () => change(undefined, "DELETE"));
  };
  const toPage = () => (location.hash = address(media));
  const show = (anchor) =>
    menu(
      anchor,
      [
        { icon: "play", label: resumeAt > 0 ? "Resume" : "Play", act: () => (location.hash = play) },
        elsewhere(play, !item.isHere),
        { icon: "info", label: "Anime page", act: toPage },
        "line",
        { icon: "check", label: `Mark episode ${episode} as watched`, act: () => finished(media, episode) },
        { icon: "bookmark", label: "Move to another list…", act: () => menu(anchor, [{ heading: listLabel(media) }].concat(statusItems(media))) },
        "line",
        { icon: "minus", label: "Remove from Continue watching", act: hide },
      ].concat(mediaItems(media, true)),
    );
  onHold(card, show);
  const box = el(
    "div.item.large",
    null,
    card,
    el(
      "div.on-still.always",
      null,
      iconButton("info", "Anime page", toPage, { tabindex: "-1" }),
      iconButton("minus", "Remove from Continue watching", hide, { tabindex: "-1" }),
    ),
    iconButton("more", `More for episode ${episode}`, (e) => show(e.currentTarget), { class: "about-it" }),
  );
  if (onshow) box.addEventListener("focusin", onshow);
  if (onshow) box.addEventListener("mouseenter", onshow);
  return box;
}

/** What's under an episode: how long it is, when it aired, and `facts`. */
const factsLine = (facts) => el("em", null, el("span", null, facts.filter(Boolean).join(" · ")));

/**
 * An episode. `address` is where it can be played, if it can; `facts` and
 * `items` are what else is said of it and in its menu.
 */
export function episodeCard(media, episode, { address, facts, items, onDownload }) {
  const { number, isWatched, hasAired } = episode;
  const isMovie = media.format === "MOVIE";
  const isHidden = state.app.blursUnwatched && !isWatched;
  const name = isMovie ? media.title : isHidden ? "" : episode.title;
  const tag = { filler: "Filler", recap: "Recap" }[episode.tag];
  const mark = () => (isWatched ? update(media, { progress: number - 1 }) : finished(media, number));
  const still = el(
    "span.still",
    { class: [isHidden && "hidden", isWatched && "watched", address && "can"].filter(Boolean).join(" ") },
    numbered(episode.image, number),
    address && el("i.go", null, filledIcon("play")),
    tag && el("b.on-picture.tag", { class: episode.tag }, tag),
    progressLine(episode.progress),
  );
  const card = el(
    address ? "a.episode" : "div.episode",
    address ? { href: address } : { class: hasAired ? "" : "missing" },
    still,
    el("strong", null, isWatched && el("i.icon", { "aria-label": "Watched" }, icon("check").textContent), !isMovie && el("em", null, `Ep ${number}`), el("span", null, name)),
    factsLine([episode.runtime && episode.runtime + "m", episode.date].concat(facts)),
  );
  if (episode.summary && !isHidden) card.title = episode.summary;
  const label = isWatched ? "Mark as unwatched" : "Mark as watched";
  const all = items.concat({ icon: "checks", label: isWatched ? label : `${label} (and everything before)`, act: mark });
  const show = (anchor) => menu(anchor, all);
  onHold(card, show);
  return el(
    "div.item",
    null,
    card,
    (hasAired || address) &&
      el(
        "div.on-still",
        null,
        iconButton(isWatched ? "checks" : "check", label, mark, { class: isWatched ? "done" : "", tabindex: "-1" }),
        onDownload && iconButton("download", "Download", onDownload, { tabindex: "-1" }),
      ),
    iconButton("more", null, (e) => show(e.currentTarget), { class: "about-it", "aria-label": `More for episode ${number}` }),
  );
}

/** A special, an opening or the like, with another `item` in its menu. */
export function extraCard(media, file, facts, item) {
  const address = "/play/file/" + encodeURIComponent(file.path);
  const card = el(
    "a.episode",
    { href: "#" + address },
    el("span.still.can", null, numbered(media.banner || media.cover, 0), el("i.go", null, filledIcon("play"))),
    el("strong", null, el("span", null, file.name.replace(/\.[^.]+$/, ""))),
    factsLine([file.isExtra ? "Opening / ending" : "Special"].concat(facts)),
  );
  const show = (anchor) => menu(anchor, [{ heading: file.name }, { icon: "play", label: "Play", act: () => (location.hash = address) }, elsewhere(address), item]);
  onHold(card, show);
  return el("div.item", null, card, iconButton("more", null, (e) => show(e.currentTarget), { class: "about-it", "aria-label": "More" }));
}

// --- playlists --------------------------------------------------------------------------------

/** Asks for the playlist to put episodes in: `[{ id, episode, provider, mode }]`. */
export function addToPlaylist(episodes) {
  const what = episodes.length === 1 ? `Episode ${episodes[0].episode}` : plural(episodes.length, "episode");
  const make = (box, close) => {
    const list = el("div.found", null, el("p", null, "Loading…"));
    const name = field("New playlist", "", null, { maxlength: 100 });
    const finish = async (act, to) => {
      if (await attempt(act, `Added ${what} to ${to}`)) close();
    };
    const create = () => {
      const text = name.value.trim();
      if (text) finish(() => api("playlists", { name: text, episodes }), text);
    };
    const go = filled("listPlus", "Create", create, { disabled: true });
    name.addEventListener("input", () => (go.disabled = !name.value.trim()));
    name.addEventListener("keydown", (e) => e.key === "Enter" && create());
    box.append(list, el("div.one-row.last", null, name, go));
    const line = (one) =>
      el(
        "button",
        { onclick: () => finish(() => api(`playlists/${one.id}/items`, episodes), one.name) },
        icon("playlist"),
        el("b", null, one.name),
        el("em", null, plural(one.items.length, "episode")),
      );
    api("playlists").then(
      (all) => fill(list, all.map(line)),
      (e) => fill(list, el("p.bad", null, e.message)),
    );
  };
  dialog(["Add to playlist", what], make, null, "narrow");
}

/** Looks for an anime by its title. `act` gets the one that's chosen. */
export function pickMedia(title, text, act) {
  const make = (body, close) => {
    const list = el("div.found-media");
    const line = (media) => {
      const facts = [formatName(media.format), media.year, media.count && `${media.count} eps`];
      const choose = () => {
        close();
        act(media);
      };
      return el(
        "button",
        { onclick: choose },
        picture(media.cover),
        el("span", null, el("strong", null, media.title), el("em", null, facts.filter(Boolean).join(" · "))),
        media.entry && el("small", null, "In your list"),
      );
    };
    const search = async (typed) => {
      const text = typed.trim();
      fill(list);
      if (text.length < 2) return;
      fill(list, loading());
      try {
        const { items } = await api("search?q=" + encodeURIComponent(text));
        if (input.value.trim() !== text) return;
        // The user's own come first.
        const own = items.filter((media) => media.entry);
        const all = own.concat(items.filter((media) => !media.entry));
        fill(list, all.length ? all.map(line) : el("p", null, "No results"));
      } catch (e) {
        fill(list, el("p.bad", null, e.message));
      }
    };
    const input = field("Search AniList…", text, null);
    input.addEventListener("input", later(() => search(input.value), 300));
    body.append(signed("search", input), list);
    if (text) search(text);
  };
  dialog(title, make, null, 680);
}
