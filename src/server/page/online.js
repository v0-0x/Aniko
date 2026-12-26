// Watching an anime online: where, in which language, and its episodes there.

import {
  api, attempt, choices, dialog, el, empty, field, fill, filled, grid, loading, menu, plural, query, select,
  state, toast, word,
} from "./ui.js";
import { addToPlaylist, episodeCard } from "./cards.js";

const QUALITIES = [
  ["best", "Best"],
  ["1080", "1080p"],
  ["720", "720p"],
  ["480", "480p"],
  ["worst", "Smallest"],
];

const label = (choice) =>
  choice.episodes > 0 ? `${choice.title} (${plural(choice.episodes, "episode")})` : choice.title;

export function online(media, known) {
  const box = el("div", null, loading());
  let found = null;

  /** Looks where it was watched last, or where `via` says. */
  const find = async (via, refresh) => {
    fill(box, loading());
    try {
      found = await api(`online/${media.id}` + query(Object.assign({ refresh: refresh || null }, via)));
      show();
    } catch (e) {
      fill(box, empty("info", "Couldn't look online", e.message, word("refresh", "Try again", () => find(via))));
    }
  };
  const via = () => ({ provider: found.provider, mode: found.mode });
  const choose = (choice) =>
    attempt(async () => {
      await api(`online/${media.id}/choose`, Object.assign({ choice }, via()));
      await find(via());
    });

  const byHand = () =>
    dialog("Which one is it?", (box, close) => {
      const list = el("div.lines.tall");
      const search = async (text) => {
        fill(list, loading());
        try {
          const all = await api(`online/${media.id}/search` + query(Object.assign({ text }, via())));
          const pick = (choice) => () => {
            close();
            choose(choice);
          };
          fill(list, all.length ? all.map((c) => word(null, label(c), pick(c))) : "Nothing found.");
        } catch (e) {
          fill(list, e.message);
        }
      };
      box.append(field("A title", media.title, search), list);
      search(media.title);
    });

  const source = (e) =>
    menu(
      e.currentTarget,
      [found.choices && found.choices.length > 0 && { heading: "Found there" }]
        .concat(
          (found.choices || []).map((choice) => ({
            label: label(choice),
            isOn: choice.title === found.title,
            act: () => choose(choice),
          })),
        )
        .concat([
          { icon: "search", label: "Look for it by hand…", act: byHand },
          { icon: "refresh", label: "Look again", act: () => find(via(), true) },
        ]),
    );

  const queue = (episodes, quality) =>
    attempt(
      () => api("downloads", Object.assign({ id: media.id, episodes, quality }, via())),
      "Downloading " + plural(episodes.length, "episode"),
    );

  const download = () =>
    dialog("Download episodes", (box, close) => {
      const numbers = found.episodes.map((e) => e.number);
      const [first, last] = [Math.min(...numbers), Math.max(...numbers)];
      const progress = media.entry ? media.entry.progress : 0;
      const start = Math.min(last, Math.max(first, progress + 1));
      const number = (value, name) => field(name, value, null, { type: "number", min: first, max: last, class: "short" });
      const [from, to] = [number(start, "From"), number(last, "To")];
      let { quality } = state.app;
      const wanted = () => numbers.filter((n) => n >= Number(from.value) && n <= Number(to.value));
      const go = filled("download", "", () => {
        close();
        queue(wanted(), quality);
      });
      const count = () => {
        go.lastChild.textContent = "Download " + plural(wanted().length, "episode");
        go.disabled = !wanted().length;
      };
      go.append("");
      [from, to].forEach((input) => input.addEventListener("input", count));
      const language = found.mode === "dub" ? "dubbed" : "subtitled";
      box.append(
        el("p", null, `To your library, ${language}.`),
        el("div.controls", null, el("span", null, "From"), from, el("span", null, "to"), to),
        choices(QUALITIES, quality, (chosen) => (quality = chosen)),
        el("footer", null, go, word(null, "Cancel", close)),
      );
      count();
    });

  const show = () => {
    const providers = found.providers.map((p) => [p.id, p.name]);
    const name = (providers.find((p) => p[0] === found.provider) || ["", found.provider])[1];
    const episodes = found.episodes || [];
    const title = found.title ? found.title + (found.isUnsure ? "?" : "") : "Choose what it is";
    const controls = el(
      "div.controls",
      null,
      providers.length > 1 && select(providers, found.provider, (provider) => find({ provider, mode: found.mode })),
      choices([["sub", "Subtitled"], ["dub", "Dubbed"]], found.mode, (mode) => find({ provider: found.provider, mode })),
      !found.error && word("link", title, source),
      episodes.length > 0 && word("download", "Download…", download),
    );
    if (found.error) {
      const again = word("refresh", "Try again", () => find(via()));
      return fill(box, controls, empty("info", "Couldn't look online", found.error, again));
    }
    if (!episodes.length) {
      return fill(box, controls, empty("search", "Not found online", `${name} has nothing enough like it.`, filled("search", "Look for it by hand", byHand)));
    }
    const card = ({ number, title }) => {
      const same = known.episodes.find((e) => e.number === number);
      const isWatched = media.entry ? number <= media.entry.progress : false;
      const episode = Object.assign({ number, title: "", isWatched, hasAired: true, progress: 0 }, same);
      episode.title = episode.title || title;
      const address = `#/play/online/${media.id}/${number}/${encodeURIComponent(found.provider)}/${found.mode}`;
      const item = Object.assign({ id: media.id, episode: number }, via());
      return episodeCard(media, episode, address, [
        { icon: "download", label: "Download", act: () => queue([number]) },
        { icon: "playlist", label: "Add to a playlist", act: () => addToPlaylist([item]) },
      ]);
    };
    fill(box, controls, grid("episodes", episodes, card));
  };
  find({});
  return box;
}
