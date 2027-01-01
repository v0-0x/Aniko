// What else there is to know about an anime or a manga, and what's like it.

import { el, filledIcon, icon, picture } from "./ui.js";
import { formatName, isManga, poster, strip } from "./cards.js";
import { watchOrder } from "./order.js";

const ICONS = { Format: "film", Source: "info", Aired: "calendarClock", Popularity: "users", Studio: "clapperboard", "Episode length": "clock" };

const fact = ([name, value]) =>
  el("div.card.fact", null, icon(ICONS[name]), el("span", null, el("em", null, name), el("b", null, value || "—")));

/** A part with its name over it, if there's something in it. */
const part = (name, items, inside) => items.length > 0 && el("section", null, el("h3.part", null, name), inside(items));

const person = (name, detail, image, isAtEnd) =>
  el("span", { class: isAtEnd ? "at-end" : "" }, picture(image), el("span", null, el("strong", null, name), el("em", null, detail)));

const character = (one) =>
  el("div.card.character", null, person(one.name, one.role, one.image), one.voice && person(one.voice.name, "Japanese", one.voice.image, true));

const related = (media) => el("div.related", null, el("small", null, media.relation), poster(media));

function trailer({ url, image }) {
  return el(
    "a.trailer",
    { href: url, target: "_blank", rel: "noopener noreferrer" },
    picture(image),
    el("span", null, el("b", null, filledIcon("play"), "Watch trailer")),
  );
}

export function details(media) {
  const facts = [["Format", formatName(media.format)]].concat(media.facts.filter(([, value]) => value));
  return el(
    "div.stack",
    null,
    el("div.facts-list", null, facts.map(fact)),
    !isManga(media) && watchOrder(media),
    media.rankings.length > 0 && el("p.rankings", null, media.rankings.map((text) => el("span.badge", null, text))),
    part("Tags", media.tags, (all) => el("div.tags", null, all.map((tag) => el("span.card", null, tag.name, tag.rank && el("em", null, ` ${tag.rank}%`))))),
    part("Characters", media.characters, (all) => el("div.characters", null, all.map(character))),
    part("Related", media.related, (all) => strip(all.map(related))),
    part("Recommendations", media.similar, (all) => strip(all.map((one) => poster(one)))),
    media.trailer && trailer(media.trailer),
  );
}
