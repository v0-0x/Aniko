// An anime's page: what it is, its files, and where else to watch it.

import {
  api, attempt, clock, confirm, el, empty, filled, fill, go, grid, menu, plural, ranges, size, state, tabs, word,
} from "./ui.js";
import { addToPlaylist, episodeCard, extraCard } from "./cards.js";
import { details } from "./details.js";
import { head, overArt } from "./media.js";
import { addFiles, filesOf, ignore, match, unmatch } from "./match.js";
import { online } from "./online.js";
import { watchOrder } from "./order.js";
import { elsewhere } from "./outside.js";
import { isSaved, onThisDevice, saveButton, savingItem, whereItIs } from "./saved.js";
import { slot } from "./plugins.js";
import { torrents } from "./torrents.js";

const AFTER = ["after-anime-entry-episode-list", "after-anime-episode-list", "anime-screen-bottom"];

export async function anime(root, [id], asked) {
  let tab = asked.get("tab");
  /** For which episode torrents are looked for. */
  let wanted = Number(asked.get("episode")) || null;
  /** What a tab made: it keeps what was found there. */
  let kept = {};
  let filler = { filler: [], recap: [] };
  const library = { showsAll: false };

  const load = async (refresh) => {
    const [media, found] = await Promise.all([api(`media/${id}${refresh ? "?refresh=true" : ""}`), api(`anime/${id}/episodes`)]);
    return { media, found };
  };
  const streams = online(id);
  const tagOf = ({ number }) => (filler.filler.includes(number) ? "filler" : filler.recap.includes(number) ? "recap" : null);

  const show = ({ media, found }) => {
    document.title = media.title + " · Sabiko";
    found.episodes.forEach((episode) => (episode.tag = tagOf(episode)));
    const here = found.episodes.filter((episode) => episode.isHere).length + found.others.length;
    const { hasOnline } = state.app;
    const shown = tab || (here > 0 ? "library" : hasOnline ? "online" : "torrents");
    const next = found.episodes.find((episode) => episode.number === found.next && (episode.hasAired || episode.isHere));
    const verb = next && (next.resumeAt > 0 ? "Resume" : media.entry && media.entry.progress > 0 ? "Continue" : "Watch");
    const play = next && filled("play", `${verb} · Ep ${next.number}`, () => go(`/play/episode/${id}/${next.number}`), { class: "white tall" });
    const names = [["library", "Library", here || null], hasOnline && ["online", "Watch online"], ["torrents", "Torrents"], ["details", "Details"]];
    const panel = el("div.panel");
    const choose = (chosen) => {
      tab = chosen;
      history.replaceState(history.state, "", `#/anime/${id}?tab=${tab}`);
      dispatchEvent(new Event("moved"));
      show({ media, found });
    };
    const more = [
      {
        icon: "refresh",
        label: "Refresh metadata",
        act: () => attempt(async () => show((page = await load(true))), "Metadata refreshed"),
      },
    ];
    overArt(
      root,
      media.banner,
      head(media, play, more),
      slot("before-anime-entry-episode-list"),
      tabs(names.filter(Boolean), shown, choose),
      panel,
      AFTER.map(slot),
    );

    const make = {
      library: () => {
        library.again = () => show({ media, found });
        library.order = library.order || watchOrder(media);
        library.audio = library.audio || audioChoice(media);
        library.online = () => choose("online");
        library.torrents = (episode) => {
          wanted = episode;
          kept.torrents = null;
          choose("torrents");
        };
        return libraryTab(media, found, library);
      },
      online: () => kept.online || streams.show(media, found),
      torrents: () => kept.torrents || torrents(media, found, wanted),
      details: () => kept.details || details(media),
    }[shown];
    const inside = make();
    if (shown !== "library") kept[shown] = inside;
    fill(panel, inside);
  };
  let page = await load();
  show(page);
  api(`anime/${id}/filler`).then((found) => {
    filler = found;
    if (root.isConnected && found.filler.length + found.recap.length > 0) show(page);
  }, () => {});
  return {
    leave: () => (document.title = "Sabiko"),
    update: async () => {
      page = await load();
      kept = { torrents: kept.torrents };
      show(page);
    },
  };
}

/** The menu for all of an anime's files. */
function filesMenu(media) {
  const withFiles = (act) => async () => {
    const files = await filesOf(media);
    if (files) act(files);
  };
  const unmatchAll = (files) =>
    confirm(`Unmatch all ${plural(files.length, "file")} of ${media.title}?`, "Find them in Library tools › Unmatched.", "Unmatch", () => unmatch(files));
  return (e) =>
    menu(e.currentTarget, [
      { icon: "folderInput", label: "Add files from library…", act: () => addFiles(media) },
      { icon: "link", label: "Match to another anime…", act: withFiles(match) },
      { icon: "eyeOff", label: "Ignore its files", act: withFiles(ignore) },
      { icon: "unlink", label: "Unmatch all files", isDanger: true, act: withFiles(unmatchAll) },
      "line",
      { icon: "folderSearch", label: "Library tools", act: () => go("/tools?tab=folders") },
    ]);
}

/** The original audio or the dub, for files that have both. */
function audioChoice(media) {
  const box = el("span.audio");
  const show = async () => {
    const found = await api(`anime/${media.id}/audio`);
    if (!found) return;
    const [original, dub] = found.names;
    const one = (mode, name, title) =>
      word(null, name, () => attempt(() => api(`anime/${media.id}/audio`, { mode }), `Switched to ${mode}`).then(show), {
        title,
        class: mode === found.chosen ? "tiny on" : "tiny quiet",
      });
    fill(
      box,
      el("small", null, "Audio"),
      one("sub", "Sub", `Original audio (${original}) with full subtitles`),
      one("dub", "Dub", `English audio (${dub}), signs & songs subtitles`),
    );
  };
  show().catch(() => {});
  return box;
}

const factsOfFile = (file) => (file ? [size(file.size), file.resolution, whereItIs(file)] : []);

/** Where the episodes are: here, on other computers, or both. */
function whereabouts(here) {
  const hosts = Array.from(new Set(here.map((episode) => episode.file.host).filter(Boolean)));
  const hasOwn = here.some((episode) => !episode.file.host);
  const saved = here.filter(isSaved).length;
  if (saved && saved === here.length) return onThisDevice();
  return (hasOwn ? "downloaded" : "available") + (hosts.length ? ` · ${hasOwn ? "some " : ""}on ${hosts.join(", ")}` : "") + (saved ? ` · ${saved} ${onThisDevice()}` : "");
}

function nothingHere(media, library) {
  return [
    empty(
      "drive",
      "No files yet",
      null,
      el(
        "div.buttons",
        null,
        state.app.hasOnline && filled("tv", "Watch online", library.online),
        word("magnet", "Find torrents", () => library.torrents(null)),
        state.app.hasFolders && word("folderInput", "Add from library", () => addFiles(media)),
      ),
    ),
    library.order,
  ];
}

function libraryTab(media, found, library) {
  const { episodes, others, gaps } = found;
  const here = episodes.filter((episode) => episode.isHere);
  if (!here.length && !others.length) return nothingHere(media, library);
  const last = here.length ? here[here.length - 1].number : 0;
  const card = (episode) => {
    const { number, file, resumeAt, hasAired } = episode;
    const address = `/play/episode/${media.id}/${number}`;
    const item = (one) => ({ id: media.id, episode: one.number });
    const facts = factsOfFile(file).concat(resumeAt > 0 && `at ${clock(resumeAt)}`, !hasAired && !file && "Not aired");
    const items = [
      file && { heading: file.name },
      file
        ? { icon: "play", label: resumeAt > 0 ? "Resume" : "Play", act: () => go(address) }
        : hasAired && state.app.hasOnline && { icon: "play", label: "Watch online", act: library.online },
      file && resumeAt > 0 && { icon: "retry", label: "Play from the beginning", act: () => go(address + "?start=0") },
      file && elsewhere(address),
      savingItem(file),
      !file && { icon: "magnet", label: "Find torrents", act: () => library.torrents(number) },
      file && { icon: "listPlus", label: "Add to playlist…", act: () => addToPlaylist([item(episode)]) },
      file && number < last && {
        icon: "listEnd",
        label: "Add the rest of the season…",
        act: () => addToPlaylist(here.filter((one) => one.number >= number).map(item)),
      },
    ];
    return episodeCard(media, episode, { address: file && "#" + address, items, facts });
  };
  const turn = () => {
    library.showsAll = !library.showsAll;
    library.again();
  };
  return el(
    "div.files",
    null,
    el(
      "div.about-files",
      null,
      el("p", null, `${here.length} of ${episodes.length || "?"} ${whereabouts(here)}`),
      // With only what's saved here, the computer that may have them is away.
      gaps.length > 0 && !here.every(isSaved) && el("button.warning", { title: "Find torrents", onclick: () => library.torrents(gaps[0]) }, `Missing ${ranges(gaps)}`),
      el(
        "div",
        null,
        library.audio,
        episodes.length > here.length &&
          el("button.quiet", { "aria-pressed": String(library.showsAll), onclick: turn }, library.showsAll ? "Downloaded only" : "All episodes"),
        saveButton(episodes),
        found.hasOwn && word("settings2", "Manage files", filesMenu(media), { class: "small quiet" }),
      ),
    ),
    grid("episodes", library.showsAll ? episodes : here, card),
    others.length > 0 && [el("h3.part", null, "Specials & extras"), el("div.episodes", null, others.map((file) => extraCard(media, file, factsOfFile(file), savingItem(file))))],
    library.order,
  );
}
