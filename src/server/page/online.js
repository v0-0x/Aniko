// Watching an anime online: where, in which language, and its episodes there.

import {
  api, attempt, clock, dialog, el, empty, field, fill, filled, go, grid, iconButton, menu, plural, query, select,
  signed, state, word,
} from "./ui.js";
import { addToPlaylist, episodeCard } from "./cards.js";
import { elsewhere } from "./outside.js";

const QUALITIES = [["best", "Best"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["worst", "Smallest"]];

/** Subtitled or dubbed. */
function languages(mode, onchange) {
  const one = (id, name) =>
    word(null, name, () => id !== mode && onchange(id), { class: id === mode ? "on" : "quiet", "aria-pressed": String(id === mode) });
  return el("span.languages", null, one("sub", "Sub"), one("dub", "Dub"));
}

const waiting = () => el("div.episodes", null, [1, 2, 3, 4, 5, 6].map(() => el("span.still.waiting")));

/** What's found stays while `show` is told of the anime as it's now. */
export function online(id) {
  const box = el("div.files", null, waiting());
  let [media, known] = [null, null];
  let found = null;
  let isLooking = false;
  /** Counts searches: one that took long doesn't come after the next. */
  let turn = 0;

  /** Looks where it was watched last, or where `via` says. */
  const find = async (via, refresh) => {
    const mine = (turn += 1);
    isLooking = true;
    if (found) Object.assign(found, via);
    fill(box, found && controls(), waiting());
    let failure = null;
    try {
      const all = await api(`online/${id}` + query(Object.assign({ refresh: refresh || null }, via)));
      if (mine !== turn) return;
      found = all;
    } catch (e) {
      if (mine !== turn) return;
      failure = e.message;
    }
    isLooking = false;
    if (!failure) return void draw();
    // Another place or language may do better.
    if (found) Object.assign(found, { episodes: null, title: null, isUnsure: false, error: failure });
    if (found) draw();
    else fill(box, failed(failure, via));
  };
  const failed = (text, via) => empty("alert", "Couldn't load episodes", text, word(null, "Try again", () => find(via)));
  const via = () => ({ provider: found.provider, mode: found.mode });

  const byHand = () =>
    dialog("Pick the right anime", (box, close) => {
      const list = el("div.found");
      const input = field("Search…", media.title);
      let { mode } = found;
      const choose = (choice) => async () => {
        close();
        const asks = { provider: found.provider, mode };
        const isDone = await attempt(() => api(`online/${media.id}/choose`, Object.assign({ choice }, asks)), `Now using “${choice.title}”`);
        if (isDone) await find(asks);
      };
      const line = (choice) => el("button", { onclick: choose(choice) }, el("b", null, choice.title), choice.episodes > 0 && el("em", null, `${choice.episodes} eps`));
      const say = (text) => fill(list, el("p", null, text));
      const search = async () => {
        fill(list, el("div.loading", null, el("i.spinner")));
        try {
          const all = await api(`online/${media.id}/search` + query({ provider: found.provider, mode, text: input.value }));
          if (all.length) fill(list, all.map(line));
          else say("Nothing found");
        } catch (e) {
          say(e.message);
        }
      };
      const top = el("div.one-row");
      const draw = () =>
        fill(
          top,
          signed("search", input),
          languages(mode, (chosen) => {
            mode = chosen;
            say("Search to see results");
            draw();
          }),
          filled(null, "Search", search),
        );
      input.addEventListener("keydown", (e) => e.key === "Enter" && search());
      draw();
      box.append(top, list);
      if (found.choices && found.choices.length) fill(list, found.choices.map(line));
      else say("Search to see results");
    });

  const queue = (episodes, quality) =>
    attempt(() => api("downloads", Object.assign({ id: media.id, episodes, quality }, via())), `Downloading ${plural(episodes.length, "episode")}`);

  const download = () => {
    const about = `Saved to your library folder (${found.mode}).`;
    dialog(["Download episodes", about], (box, close) => {
      const numbers = found.episodes.map((episode) => episode.number);
      const [first, last] = [Math.min(...numbers), Math.max(...numbers)];
      const progress = media.entry ? media.entry.progress : 0;
      const start = Math.min(last, Math.max(first, progress + 1));
      const number = (value, name) => field(name, value, null, { type: "number", min: first, max: last });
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
      const named = (name, control) => el("div.asked", null, el("b", null, name), control);
      box.append(
        el("div.thirds", null, named("From", from), named("To", to), named("Quality", select(QUALITIES, quality, (chosen) => (quality = chosen)))),
        el("footer", null, go, word(null, "Cancel", close, { class: "quiet" })),
      );
      count();
    });
  };

  const controls = () => {
    const providers = found.providers.map((one) => [one.id, one.id === "ani-cli" ? "ani-cli (built-in)" : one.name]);
    const has = found.episodes && found.episodes.length > 0;
    const note = found.title && `Matched ${found.title}`;
    const more = (e) =>
      menu(e.currentTarget, [
        note && { heading: note },
        note && "line",
        { icon: "refresh", label: "Refresh episode list", act: () => find(via(), true) },
        { icon: "wand", label: found.title ? "Change match" : "Find manually", act: byHand },
        { icon: "download", label: "Download episodes", isOff: !has, act: download },
      ]);
    return el(
      "div.source",
      null,
      select(providers, found.provider, (provider) => find({ provider, mode: found.mode })),
      languages(found.mode, (mode) => find({ provider: found.provider, mode })),
      el("p", null, found.isUnsure && el("b.warning", null, "Low match · "), note),
      iconButton("download", "Download episodes", download, { disabled: !has }),
      isLooking ? el("span.symbol", null, el("i.spinner")) : iconButton("more", "More", more),
    );
  };

  const card = ({ number, title }) => {
    const same = known.episodes.find((episode) => episode.number === number);
    const isWatched = media.entry ? number <= media.entry.progress : false;
    const episode = Object.assign({ number, title: "", isWatched, hasAired: true, progress: 0, resumeAt: 0 }, same);
    episode.title = episode.title || title;
    episode.image = episode.image || media.banner || media.cover;
    const address = `/play/online/${media.id}/${number}/${encodeURIComponent(found.provider)}/${found.mode}`;
    const item = (one) => Object.assign({ id: media.id, episode: one.number }, via());
    const rest = found.episodes.filter((one) => one.number >= number);
    return episodeCard(media, episode, {
      address: "#" + address,
      facts: [found.mode === "dub" ? "Dub" : "Sub", episode.resumeAt > 0 && `at ${clock(episode.resumeAt)}`],
      onDownload: () => queue([number]),
      items: [
        { icon: "play", label: episode.resumeAt > 0 ? "Resume" : "Play", act: () => go(address) },
        elsewhere(address, true),
        { icon: "listPlus", label: "Add to playlist…", act: () => addToPlaylist([item(episode)]) },
        rest.length > 1 && { icon: "listEnd", label: "Add the rest of the season…", act: () => addToPlaylist(rest.map(item)) },
        { icon: "download", label: "Download", act: () => queue([number]) },
      ],
    });
  };

  const draw = () => {
    const episodes = found.episodes || [];
    const name = (found.providers.find((one) => one.id === found.provider) || { name: found.provider }).name;
    const instead = found.error
      ? failed(found.error, via())
      : empty("search", "No match found", `Nothing on ${name}${found.mode === "dub" ? " in dub" : ""}.`, filled(null, "Search manually", byHand));
    fill(box, controls(), episodes.length ? grid("episodes", episodes, card) : instead);
  };
  return {
    show: (now, episodes) => {
      const isFirst = !media;
      [media, known] = [now, episodes];
      if (isFirst) find({});
      else if (found && !isLooking) draw();
      return box;
    },
  };
}
