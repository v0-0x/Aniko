// Discover: what's popular now, soon and always, and what's like something the
// user watched.

import { api, chip, el, empty, fill, filled, go, heading, loading, query, sentence, state, word } from "./ui.js";
import { address, formatName, isManga, poster, row } from "./cards.js";
import { banner } from "./banner.js";
import { holidayIcon } from "./holiday.js";
import { slot } from "./plugins.js";

/** How many the picture goes through, and how long each is there. */
const FEATURED = 6;
const SECONDS = 9;

function featuredWords(media, index) {
  const season = [media.season && sentence(media.season), media.year].filter(Boolean).join(" ");
  const facts = [media.score && media.score + "%", formatName(media.format), season, media.genres.slice(0, 3).join(", ")];
  const open = (tab) => () => (location.hash = address(media) + tab);
  return [
    el("small", null, `Trending #${index + 1}`),
    el("h1", null, media.title),
    el("p", null, facts.filter(Boolean).join(" · ")),
    el(
      "div.buttons",
      null,
      filled(isManga(media) ? "book" : "play", isManga(media) ? "Read" : "Watch now", open(""), { class: "white", "data-is": "play" }),
      !isManga(media) && word(null, "Details", open("?tab=details"), { class: "art-word", "data-is": "details" }),
    ),
  ];
}

/** A row whose title has a link to more of the same. */
function linked(name, items, label, href, sign) {
  const made = row(name, items, (media) => poster(media), null, label && el("a", { href }, label));
  if (made && sign) made.querySelector("h2").prepend(sign);
  return made;
}

export async function discover(root, params, asked) {
  const kind = asked.get("kind") === "MANGA" && state.app.hasManga ? "MANGA" : "ANIME";
  const picks = el("div.stack");
  const { genres } = await api("filters");
  const showPicks = async () => {
    const { because, holiday } = await api("discover/picks");
    const sign = holiday && holidayIcon(state.app.holiday);
    fill(
      picks,
      because && linked(["Because you watched ", el("a", { href: address(because.media) }, because.media.title)], because.items),
      holiday && linked(holiday.name, holiday.items, "See all", "#/search?" + holiday.address, sign),
    );
  };
  const update = async () => {
    const rows = await api("discover" + query({ kind }));
    const featured = rows[0].items.filter((media) => media.banner).slice(0, FEATURED);
    const kinds = [["ANIME", "Anime"], ["MANGA", "Manga"]].map(([one, name]) =>
      chip(name, one === kind, () => go("/discover" + (one === "MANGA" ? "?kind=MANGA" : ""))),
    );
    const type = kind === "MANGA" ? "type=MANGA&" : "";
    fill(
      root,
      featured.length > 0 && banner(featured, featuredWords, SECONDS),
      state.app.hasManga && el("div.cluster.glass.kinds", null, kinds),
      el(
        "div.content",
        { class: featured.length ? "over" : "" },
        !featured.length && el("h1", null, "Discover"),
        slot("after-discover-screen-header"),
        kind === "ANIME" && picks,
        rows.some((one) => one.items.length)
          ? rows.map((one) => linked(one.name, one.items, "See all", "#/search?" + one.address))
          : empty("compass", "Nothing to discover right now", "AniList returned nothing. Check your connection."),
        el(
          "section",
          null,
          heading("Genres"),
          el("div.choices.many", null, genres.map((genre) => el("a.word.chip", { href: `#/search?${type}genre=${encodeURIComponent(genre)}` }, genre))),
        ),
      ),
    );
  };
  fill(root, loading());
  await update();
  if (kind === "ANIME") showPicks().catch(() => {});
  return { update };
}
