// The top of an anime's or a manga's page: its art, what it is, and where it
// is on the user's list.

import { api, attempt, countdown, el, fill, icon, menu, picture, sentence, state } from "./ui.js";
import { finished, formatName, isManga, statusItems, statusName, update } from "./cards.js";
import { mediaButtons, mediaItems } from "./plugins.js";

/** The art behind a page's top, what's over it, and the rest of the page. */
export function overArt(root, image, top, ...parts) {
  fill(
    root,
    el("div.art", null, image && picture(image), el("i.shade")),
    el("div.on-art", null, top),
    el("div.content.stack.under-art", null, parts),
  );
}

export function scoreTone(score) {
  if (score >= 80) return "good";
  if (score >= 65) return "fine";
  return score >= 50 ? "warning" : "bad";
}

function facts(media) {
  const { next, score } = media;
  const unit = isManga(media) ? "chapters" : "episodes";
  const status = media.status === "RELEASING" ? "Airing" : media.status === "NOT_YET_RELEASED" ? "Not yet aired" : sentence(media.status);
  const all = [
    score > 0 && el("b", { class: scoreTone(score) }, score + "%"),
    formatName(media.format),
    !isManga(media) && [sentence(media.season), media.year].filter(Boolean).join(" "),
    media.count > 0 && `${media.count} ${unit}`,
    next && el("b.accent", null, `Ep ${next.episode} in ${countdown(next.at - Date.now() / 1000)}`),
  ];
  return el(
    "p.facts",
    null,
    all.filter(Boolean).map((fact) => el("span", null, fact)),
    el("span.badge", { class: media.status === "RELEASING" ? "good" : "" }, status),
  );
}

/** Its first genres, as words: each opens a search. */
function genres(media) {
  const address = (genre) => `#/search?${isManga(media) ? "type=MANGA&" : ""}genre=${encodeURIComponent(genre)}`;
  return el("p.of-genres", null, media.genres.slice(0, 3).map((genre) => el("a", { href: address(genre) }, genre)));
}

function about(text) {
  const LONG = 180;
  const more = el("button", { hidden: text.length <= LONG, onclick: () => turn() }, "Read more");
  const words = el("p", null, text);
  const box = el("div.about", null, words, more);
  const turn = () => {
    more.textContent = box.classList.toggle("long") ? "Show less" : "Read more";
  };
  return box;
}

// --- the list ------------------------------------------------------------------------

function progress(media) {
  const { entry, count } = media;
  const unit = isManga(media) ? "Chapters read" : "Episodes watched";
  const input = el("input", { value: String(entry.progress), inputmode: "numeric", "aria-label": unit });
  const widen = () => (input.style.width = Math.max(2, input.value.length) + 0.25 + "ch");
  const enter = (asked) => {
    const number = Math.max(0, count > 0 ? Math.min(count, asked) : asked);
    input.value = String(number);
    widen();
    if (number === entry.progress) return;
    if (number > entry.progress) finished(media, number);
    else update(media, { progress: number });
  };
  const typed = () => enter(parseInt(input.value.replace(/\D/g, ""), 10) || 0);
  input.addEventListener("input", widen);
  input.addEventListener("focus", () => input.select());
  input.addEventListener("change", typed);
  widen();
  const step = (symbol, label, by) => el("button", { "aria-label": label, onclick: () => enter(entry.progress + by) }, icon(symbol));
  return el(
    "span.stepper",
    null,
    step("minus", "Decrease progress", -1),
    el("span", null, input, ` / ${count || "?"}`),
    step("plus", "Increase progress", 1),
  );
}

function rate(media, anchor) {
  const score = media.entry ? media.entry.score : 0;
  const give = (to) => () => {
    close();
    update(media, { score: to });
  };
  const box = el("div.scores", null, [10, 9, 8, 7, 6, 5, 4, 3, 2, 1].map((n) => el("button", { class: score === n * 10 ? "on" : "", onclick: give(n * 10) }, String(n))));
  const close = menu(anchor, [box, el("button.no-score", { onclick: give(0) }, "Clear score")], null, true);
}

function listButtons(media) {
  const { entry } = media;
  const score = entry ? entry.score : 0;
  const name = entry ? statusName(entry.status, isManga(media)) : "Add to list";
  const status = el(
    "button.word.tall",
    { onclick: () => menu(status, statusItems(media, { icon: "trash", label: "Remove from list", isDanger: true }), null, true) },
    icon(entry ? "check" : "plus"),
    name,
    icon("chevronDown"),
  );
  const rating = el(
    "button.word.tall.rate",
    { class: score ? "rated" : "", onclick: () => rate(media, rating) },
    icon("star"),
    score ? (score / 10).toFixed(score % 10 ? 1 : 0) : "Rate",
  );
  return [status, entry && progress(media), rating];
}

/** `play` is the button before those of the list, `more` its own menu items. */
export function head(media, play, more) {
  const other = media.titles.find((title) => title !== media.title);
  const site = (name, address) => ({ icon: "open", label: "View on " + name, act: () => window.open(address, "_blank", "noopener") });
  const kind = isManga(media) ? "manga" : "anime";
  const own = mediaItems(media);
  const items = [
    state.app.isHere && !isManga(media) && media.here > 0 && { icon: "folderOpen", label: "Open folder", act: () => attempt(() => api("computer/open", { id: media.id })) },
    site("AniList", `https://anilist.co/${kind}/${media.id}`),
    media.malId && site("MyAnimeList", `https://myanimelist.net/${kind}/${media.malId}`),
  ].concat(more, own.length > 0 && "line", own);
  const dots = el("button.symbol.tall", { "aria-label": "More", onclick: () => menu(dots, items, null, true) }, icon("more"));
  return el(
    "div.head",
    null,
    picture(media.cover, { class: "cover-art" }),
    el(
      "div",
      null,
      el("h1", null, media.title),
      other && el("p.other", null, other),
      facts(media),
      media.genres.length > 0 && genres(media),
      media.description && about(media.description),
      el("div.buttons", null, play, el("span.of-list", null, listButtons(media), dots), mediaButtons(media)),
    ),
  );
}
