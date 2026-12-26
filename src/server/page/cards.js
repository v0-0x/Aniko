// Anime, manga and episodes in rows and grids, and what's done with them.

import {
  api, attempt, countdown, dialog, el, field, filled, grid, heading, icon, iconButton, menu, offer, onHold,
  picture, plural, sentence, state, toast, word,
} from "./ui.js";

import { mediaItems } from "./plugins.js";

export const STATUSES = ["CURRENT", "REPEATING", "PLANNING", "PAUSED", "COMPLETED", "DROPPED"];

export function statusName(status, isManga) {
  const names = {
    CURRENT: isManga ? "Reading" : "Watching",
    REPEATING: isManga ? "Rereading" : "Rewatching",
  };
  return names[status] || sentence(status);
}

export function formatName(format) {
  const names = { TV_SHORT: "TV short", ONE_SHOT: "One shot", NOVEL: "Light novel" };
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

/** What a menu has to put something on a list. */
export function statusItems(media) {
  const entry = media.entry;
  const items = STATUSES.map((status) => ({
    label: statusName(status, isManga(media)),
    isOn: Boolean(entry) && entry.status === status,
    act: () => move(media, status),
  }));
  if (entry) items.push({ icon: "trash", label: "Take off my list", act: () => move(media, null) });
  return items;
}

/** The menu of a card. */
export function mediaMenu(media, more) {
  return (anchor) => {
    const items = (more || []).slice();
    const progress = media.entry ? media.entry.progress : 0;
    if (!media.count || progress < media.count) {
      items.push({
        icon: "check",
        label: `Mark ${isManga(media) ? "chapter" : "episode"} ${progress + 1} as ${isManga(media) ? "read" : "watched"}`,
        act: () => finished(media, progress + 1),
      });
    }
    menu(anchor, items.concat([{ heading: media.title }], statusItems(media), mediaItems(media, true)));
  };
}

// --- cards ------------------------------------------------------------------------------

function facts(media) {
  const entry = media.entry;
  if (entry && (entry.status === "CURRENT" || entry.status === "REPEATING")) {
    return `${entry.progress} / ${media.count || "?"}`;
  }
  return [formatName(media.format), media.year].filter(Boolean).join(" · ");
}

/** How many episodes or chapters came that weren't watched or read yet. */
function newCount(media) {
  if (media.newChapters) return media.newChapters;
  const entry = media.entry;
  if (!entry || entry.status !== "CURRENT" || isManga(media)) return 0;
  return Math.max(0, media.aired - entry.progress);
}

export function poster(media, detail) {
  const count = newCount(media);
  const next = media.next && media.next.at > now() ? media.next : null;
  const card = el(
    "a.poster",
    { href: address(media), title: media.title },
    el(
      "span.cover",
      null,
      picture(media.cover),
      count > 0 && el("b.new", null, String(count)),
      media.here > 0 && el("i.here", { title: "In your library" }),
      next && el("small", null, `Ep ${next.episode} in ${countdown(next.at - now())}`),
    ),
    el("strong", null, media.title),
    el("em", null, detail || facts(media)),
  );
  onHold(card, mediaMenu(media));
  return card;
}

export function posters(items) {
  return grid("posters.size-" + ((state.app && state.app.cardSize) || "md"), items, (media) =>
    poster(media),
  );
}

/** A row that scrolls sideways, with arrows for a mouse. */
export function row(title, items, make, count) {
  if (!items.length) return null;
  const cards = items.map(make);
  const line = el("div.row", { class: cards[0].classList.contains("episode") ? "wide" : "" }, cards);
  const by = (way) => () =>
    line.scrollBy({ left: way * line.clientWidth * 0.85, behavior: "smooth" });
  const arrows = el(
    "span.arrows",
    null,
    iconButton("chevronLeft", "Back", by(-1), { tabindex: "-1" }),
    iconButton("chevronRight", "On", by(1), { tabindex: "-1" }),
  );
  return el("section", null, title && heading(title, count, arrows), line);
}

export function continueCard(item, onshow) {
  const { media, episode } = item;
  const left = item.left > 0 ? `${Math.ceil(item.left / 60)} min left` : null;
  const card = el(
    "a.episode",
    { href: `#/play/episode/${media.id}/${episode}` },
    el(
      "span.still",
      null,
      picture(item.image),
      el("i.go", null, icon("play")),
      left && el("small", null, left),
      item.watched > 0 && el("u", { style: { width: item.watched * 100 + "%" } }),
    ),
    el("strong", null, `Episode ${episode}`),
    el("em", null, media.title),
  );
  if (onshow) card.addEventListener("focus", onshow);
  if (onshow) card.addEventListener("mouseenter", onshow);
  const hide = async () => {
    const change = (body, method) =>
      attempt(() => api(`anime/${media.id}/hide`, body, method)).then((isDone) => isDone && dispatchEvent(new Event("changed")));
    await change({ number: episode });
    offer(`${media.title} is hidden from Continue watching`, "Undo", () => change(undefined, "DELETE"));
  };
  onHold(
    card,
    mediaMenu(media, [
      { icon: "info", label: "Details", act: () => (location.hash = address(media)) },
      { icon: "eyeOff", label: "Hide from here", act: hide },
    ]),
  );
  return card;
}

/**
 * An episode. `play` is its address in the page if it can be played, and
 * `more` what else its menu has.
 */
export function episodeCard(media, episode, play, more) {
  const isHidden = state.app.blursUnwatched && !episode.isWatched;
  const name = isHidden || !episode.title ? `Episode ${episode.number}` : episode.title;
  const tag = { filler: "Filler", recap: "Recap" }[episode.tag];
  const when = episode.date && !episode.hasAired ? "Airs " + episode.date : episode.date;
  const length = episode.runtime ? episode.runtime + " min" : null;
  const still = el(
    "span.still",
    { class: isHidden ? "hidden" : "" },
    picture(episode.image),
    play && el("i.go", null, icon("play")),
    episode.isWatched && el("b.done", { title: "Watched" }, icon("check")),
    tag && el("small", null, tag),
    episode.progress > 0 && el("u", { style: { width: episode.progress * 100 + "%" } }),
  );
  const card = el(
    play ? "a.episode" : "div.episode",
    play ? { href: play } : { class: "missing" },
    still,
    el("strong", null, name),
    el("em", null, [`Episode ${episode.number}`, length, when].filter(Boolean).join(" · ")),
  );
  if (episode.summary && !isHidden) card.title = episode.summary;
  const items = [
    episode.isWatched
      ? {
          icon: "eyeOff",
          label: "Not watched",
          act: () => update(media, { progress: episode.number - 1 }),
        }
      : { icon: "check", label: "Watched up to here", act: () => finished(media, episode.number) },
  ];
  const show = (anchor) => menu(anchor, items.concat(more || []));
  onHold(card, show);
  const dots = iconButton("more", "More", (e) => {
    e.preventDefault();
    e.stopPropagation();
    show(e.currentTarget);
  });
  return el("div.item", null, card, dots);
}

// --- playlists --------------------------------------------------------------------------------

/** Asks for the playlist to put episodes in: `[{ id, episode, provider, mode }]`. */
export function addToPlaylist(episodes) {
  dialog("Add to a playlist", async (box, close) => {
    const list = el("div.lines", null, el("i.spinner"));
    const name = field("A new playlist", "", null, { maxlength: 100 });
    const finish = async (act, to) => {
      if (await attempt(act, `Added ${plural(episodes.length, "episode")} to ${to}`)) close();
    };
    const create = () => {
      const text = name.value.trim();
      if (text) finish(() => api("playlists", { name: text, episodes }), text);
    };
    name.addEventListener("keydown", (e) => e.key === "Enter" && create());
    box.append(list, el("footer", null, name, filled("plus", "Create", create)));
    try {
      const all = await api("playlists");
      list.textContent = "";
      all.forEach((one) =>
        list.append(
          word("playlist", `${one.name} · ${one.items.length}`, () =>
            finish(() => api(`playlists/${one.id}/items`, episodes), one.name),
          ),
        ),
      );
    } catch (e) {
      list.textContent = "";
      toast(e.message, true);
    }
  });
}

/** Looks for an anime by its title. `act` gets the one that's chosen. */
export function pickMedia(title, text, act) {
  dialog(title, (box, close) => {
    const list = el("div.lines.tall");
    const search = async (text) => {
      list.textContent = "";
      if (text.trim().length < 2) return;
      list.append(el("i.spinner"));
      try {
        const found = await api("search?q=" + encodeURIComponent(text.trim()));
        list.textContent = "";
        if (!found.items.length) list.append(el("p", null, "Nothing found. Try another of its names."));
        found.items.forEach((media) =>
          list.append(
            el(
              "button.line",
              {
                onclick: () => {
                  close();
                  act(media);
                },
              },
              picture(media.cover),
              el(
                "span",
                null,
                el("strong", null, media.title),
                el(
                  "em",
                  null,
                  [formatName(media.format), media.year, media.count && plural(media.count, "episode")]
                    .filter(Boolean)
                    .join(" · "),
                ),
              ),
            ),
          ),
        );
      } catch (e) {
        list.textContent = e.message;
      }
    };
    box.append(field("Search anime", text, search), list);
    if (text) search(text);
  });
}
