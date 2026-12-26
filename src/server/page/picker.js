// "What should I watch?": an anime of the user's own, by chance.

import { api, dialog, el, fill, filled, loading, picture, plural, select, word } from "./ui.js";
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
    media.count > 0 && !isMovie(media) && plural(media.count, "episode"),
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
      el("strong", null, media.title),
      el("p", null, facts.filter(Boolean).join(" · ")),
      el("p", null, media.genres.join(", ")),
      entry && entry.progress > 0 && el("p", null, `You're at episode ${entry.progress}.`),
      here > 0 && el("p", null, `${plural(here, "episode")} in your library`),
      about,
    ),
  );
}

export function pickSomething() {
  dialog("What should I watch?", async (box, close) => {
    const [controls, shown] = [el("div.controls"), el("div", null, loading())];
    box.classList.add("wide");
    box.append(controls, shown);
    let sets = {};
    try {
      const [lists, library] = await Promise.all([api("lists"), api("library")]);
      lists.forEach((list) => (sets[list.status] = list.items));
      sets.CURRENT = sets.CURRENT.concat(sets.REPEATING);
      sets.library = library.items.filter((media) => !isOver(media));
    } catch (e) {
      return fill(shown, el("p.bad", null, e.message));
    }
    const genres = {};
    Object.keys(sets).forEach((name) => sets[name].forEach((media) => media.genres.forEach((genre) => (genres[genre] = true))));
    const names = Object.keys(genres).sort();
    let [length, genre, picked] = ["any", "", null];
    const choicesOf = (from) =>
      sets[from].filter((media) => media.status !== "NOT_YET_RELEASED" && FITS[length](media) && (!genre || media.genres.includes(genre)));
    // The first with something in it, until one is chosen.
    let from = (FROM.find(([name]) => choicesOf(name).length) || FROM[0])[0];

    const show = () => {
      const all = choicesOf(from);
      let index = all.findIndex((media) => media === picked);
      if (index < 0) index = Math.floor(Math.random() * all.length);
      picked = all[index];
      if (!picked) return fill(shown, el("p", null, "Nothing on your list fits. Try another list, length or genre."));
      const watch = () => {
        close();
        location.hash = address(picked);
      };
      // Never the same one again.
      const another = () => {
        picked = all[(index + 1 + Math.floor(Math.random() * (all.length - 1))) % all.length];
        show();
      };
      fill(
        shown,
        describe(picked),
        el("footer", null, filled("play", "Let's watch it", watch), word("dice", "Another one", another, { disabled: all.length < 2 }), el("em", null, `One of ${all.length}`)),
      );
      const next = shown.querySelectorAll("footer button")[document.activeElement === document.body ? 1 : 0];
      if (next && document.activeElement === document.body) next.focus();
    };
    const by = (options, value, change) =>
      select(options, value, (chosen) => {
        change(chosen);
        show();
      });
    fill(
      controls,
      by(FROM, from, (chosen) => (from = chosen)),
      by(LENGTHS, length, (chosen) => (length = chosen)),
      by([["", "Any genre"]].concat(names.map((name) => [name, name])), genre, (chosen) => (genre = chosen)),
    );
    show();
  });
}
