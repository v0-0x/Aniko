// "What should I watch?": an anime of the user's own, by chance.

import { api, dialog, el, fill, filled, icon, picture, plural, select, word } from "./ui.js";
import { address, formatName } from "./cards.js";

const FROM = [
  ["PLANNING", "Planning to watch"],
  ["PAUSED", "Paused"],
  ["CURRENT", "Watching"],
  ["library", "In my library"],
];
const LENGTHS = [["any", "Any length"], ["short", "Up to 13 episodes"], ["long", "Longer"], ["movie", "A movie"]];

const isMovie = (media) => media.format === "MOVIE";
const FITS = {
  any: () => true,
  short: (media) => !isMovie(media) && media.count >= 1 && media.count <= 13,
  long: (media) => !isMovie(media) && (!media.count || media.count > 13),
  movie: isMovie,
};

const isOver = (media) => Boolean(media.entry) && /^(COMPLETED|DROPPED)$/.test(media.entry.status);

function describe(media) {
  const { entry, here } = media;
  const facts = [
    formatName(media.format),
    media.count > 0 && plural(media.count, "episode"),
    media.year,
    media.score && media.score + "%",
  ];
  const about = el("p.about");
  api("media/" + media.id).then((all) => (about.textContent = all.description), () => {});
  return el(
    "div.pick",
    null,
    picture(media.cover),
    el(
      "div",
      null,
      el("h3", null, media.title),
      el("p", null, facts.filter(Boolean).join(" · ")),
      media.genres.length > 0 && el("p", null, media.genres.slice(0, 4).map((genre) => el("span.badge", null, genre))),
      entry && entry.progress > 0 && el("p", null, `You're at episode ${entry.progress}.`),
      here > 0 && el("p", null, icon("folder"), `${plural(here, "episode")} downloaded`),
      about,
    ),
  );
}

/** What there is to pick from: each list's anime, and the library's. */
async function pools() {
  const [lists, library] = await Promise.all([api("lists"), api("library")]);
  const all = {};
  lists.forEach((list) => (all[list.status] = list.items));
  all.CURRENT = all.CURRENT.concat(all.REPEATING);
  all.library = library.items.filter((media) => !isOver(media));
  return all;
}

function genresOf(pools) {
  const all = new Set();
  Object.keys(pools).forEach((name) => pools[name].forEach((media) => media.genres.forEach((genre) => all.add(genre))));
  return Array.from(all).sort();
}

export function pickSomething() {
  const make = async (body, close) => {
    const [controls, shown] = [el("div.picks"), el("div", null, el("p.no-pick", null, "Loading your list…"))];
    body.append(controls, shown);
    let all;
    try {
      all = await pools();
    } catch (e) {
      return fill(shown, el("p.no-pick.bad", null, e.message));
    }
    let [length, genre, picked] = ["any", "", null];
    const choicesOf = (from) =>
      all[from].filter((media) => media.status !== "NOT_YET_RELEASED" && FITS[length](media) && (!genre || media.genres.includes(genre)));
    // The first with something in it, until one is chosen.
    let from = (FROM.find(([name]) => choicesOf(name).length) || FROM[0])[0];

    const roll = () => {
      const fit = choicesOf(from);
      // Never the same one again.
      const others = fit.length > 1 ? fit.filter((media) => media !== picked) : fit;
      picked = others[Math.floor(Math.random() * others.length)];
      const watch = () => {
        close();
        location.hash = address(picked);
      };
      fill(
        shown,
        picked ? describe(picked) : el("p.no-pick", null, "Nothing on your list fits. Try another list, length or genre."),
        el("div.pick-acts", null, word("dice", "Another one", roll, { class: "quiet", disabled: fit.length < 2 }), filled(null, "Let's watch it", watch, { disabled: !picked })),
        fit.length > 0 && el("p.one-of", null, `One of ${fit.length}`),
      );
    };
    const by = (options, value, change) =>
      select(options, value, (chosen) => {
        change(chosen);
        roll();
      });
    fill(
      controls,
      by(FROM, from, (chosen) => (from = chosen)),
      by(LENGTHS, length, (chosen) => (length = chosen)),
      by([["", "Any genre"]].concat(genresOf(all).map((name) => [name, name])), genre, (chosen) => (genre = chosen)),
    );
    roll();
    body.querySelector(".pick-acts .filled").focus({ preventScroll: true });
  };
  dialog(["What should I watch?", "A random pick from your list."], make, null, 640);
}
