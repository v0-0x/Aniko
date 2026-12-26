// An anime's page: what it is, its episodes, and what's like it. A manga's
// has the same head.

import {
  api, attempt, choices, confirm, countdown, dialog, el, empty, fill, filled, go, grid, heading, icon,
  iconButton, loading, menu, picture, plural, ranges, sentence, state, tabs, word,
} from "./ui.js";
import {
  addToPlaylist, episodeCard, finished, formatName, isManga, poster, row, statusItems, statusName,
  update,
} from "./cards.js";
import { online } from "./online.js";
import { torrents } from "./torrents.js";
import { mediaButtons, mediaItems, slot } from "./plugins.js";
import { addFiles, filesOf, ignore, match, unmatch } from "./match.js";

/** The art behind a page's top, and what's on it. */
export function overArt(root, media, ...parts) {
  fill(root, picture(media.banner, { class: "art tall" }), el("div.content.on-art", null, parts));
}

function facts(media) {
  const isIt = isManga(media);
  const status = {
    RELEASING: isIt ? "Releasing" : "Airing",
    NOT_YET_RELEASED: "Not out yet",
  }[media.status] || sentence(media.status);
  const { next, score } = media;
  return [
    score && el("b", { class: score >= 75 ? "good" : "" }, score + "%"),
    formatName(media.format),
    [media.season && sentence(media.season), media.year].filter(Boolean).join(" "),
    media.count > 0 && plural(media.count, isIt ? "chapter" : "episode"),
    next && el("b.accent", null, `Ep ${next.episode} in ${countdown(next.at - Date.now() / 1000)}`),
    media.status === "RELEASING" ? el("b.good", null, status) : status,
  ].filter(Boolean);
}

function listButtons(media) {
  const entry = media.entry;
  const status = word(entry ? "chevronDown" : "plus", entry ? statusName(entry.status, isManga(media)) : "Add to list", (e) =>
    menu(e.currentTarget, statusItems(media)),
  );
  if (!entry) return [status];
  const unit = isManga(media) ? "chapter" : "episode";
  const { progress, score } = entry;
  const lower = iconButton("minus", `One ${unit} less`, () => update(media, { progress: progress - 1 }), {
    disabled: progress < 1,
  });
  const raise = iconButton("plus", `One ${unit} more`, () => finished(media, progress + 1), {
    disabled: media.count > 0 && progress >= media.count,
  });
  const rate = () =>
    dialog("Your score", (box, close) => {
      const shown = el("strong.score", null, score ? (score / 10).toFixed(1) : "None");
      const range = el("input", { type: "range", min: 0, max: 100, step: 5, value: score, "aria-label": "Your score" });
      range.addEventListener("input", () => {
        shown.textContent = Number(range.value) ? (range.value / 10).toFixed(1) : "None";
      });
      const save = () => {
        close();
        update(media, { score: Number(range.value) });
      };
      box.append(shown, range, el("footer", null, filled("check", "Save", save), word(null, "Cancel", close)));
      range.focus();
    });
  return [
    status,
    el("span.stepper", null, lower, el("b", null, `${progress} / ${media.count || "?"}`), raise),
    word("star", score ? (score / 10).toFixed(1) : "Score", rate),
  ];
}

/** `play` is the button before those of the list. */
export function head(media, play, more) {
  const other = media.titles.find((t) => t !== media.title);
  const about = el("p.about", null, media.description);
  const expand = word(null, "Read more", () => {
    const isLong = about.classList.toggle("long");
    expand.textContent = isLong ? "Show less" : "Read more";
  });
  const kind = isManga(media) ? "manga" : "anime";
  const dots = iconButton("more", "More", (e) =>
    menu(
      e.currentTarget,
      [
        { icon: "open", label: "View on AniList", act: () => window.open(`https://anilist.co/${kind}/${media.id}`, "_blank", "noopener") },
        media.malId && {
          icon: "open",
          label: "View on MyAnimeList",
          act: () => window.open(`https://myanimelist.net/${kind}/${media.malId}`, "_blank", "noopener"),
        },
      ].concat(more, mediaItems(media)),
    ),
  );
  const line = el("p.facts", null);
  facts(media).forEach((fact) => line.append(el("span", null, fact)));
  const search = (genre) => `#/search?${isManga(media) ? "type=MANGA&" : ""}genre=${encodeURIComponent(genre)}`;
  const box = el(
    "div.head",
    null,
    picture(media.cover, { class: "cover" }),
    el(
      "div",
      null,
      el("h1", null, media.title),
      other && el("p.other", null, other),
      line,
      el("p.genre-links", null, media.genres.slice(0, 5).map((g) => el("a", { href: search(g) }, g))),
      media.description && [about, expand],
      el("div.buttons", null, play, listButtons(media), mediaButtons(media), dots),
    ),
  );
  requestAnimationFrame(() => (expand.hidden = about.scrollHeight <= about.clientHeight + 2));
  return box;
}

/** What else there is to know, and what's like it. */
export function details(media) {
  const related = media.related.filter((m) => m.kind === media.kind);
  return el(
    "div",
    null,
    el("dl.facts-list", null, media.facts.map(([name, value]) => el("div", null, el("dt", null, name), el("dd", null, value)))),
    row("Related", related, (m) => poster(m, [m.relation, m.year].filter(Boolean).join(" · "))),
    row("Recommendations", media.similar, (m) => poster(m)),
    media.characters.length > 0 && [
      heading("Characters"),
      el(
        "div.lines.wide",
        null,
        media.characters.map((c) =>
          el(
            "div.line",
            null,
            picture(c.image),
            el("span", null, el("strong", null, c.name), el("em", null, [c.role, c.voice].filter(Boolean).join(" · "))),
          ),
        ),
      ),
    ],
  );
}

// --- the watch order ------------------------------------------------------------------

function watchOrder(media) {
  const box = el("div", null, loading());
  let by = "story";
  let isEditing = false;
  let order = null;

  const save = async (edit) => {
    await attempt(async () => {
      order = await api(`anime/${media.id}/order`, edit);
    });
    show();
  };
  const edit = () => ({
    order: order.story.map((e) => e.media.id),
    hidden: order.story.concat(order.extras).filter((e) => e.isHidden).map((e) => e.media.id),
  });
  const move = (index, by) => {
    const next = edit();
    next.order.splice(index + by, 0, next.order.splice(index, 1)[0]);
    save(next);
  };
  const hide = (one) => {
    const next = edit();
    const { id } = one.media;
    next.hidden = one.isHidden ? next.hidden.filter((h) => h !== id) : next.hidden.concat(id);
    save(next);
  };

  const line = (one, index, list) => {
    const { media: m } = one;
    const isCurrent = m.id === media.id;
    const about = [
      formatName(m.format),
      m.year || "TBA",
      m.count > 0 && m.format !== "MOVIE" && plural(m.count, "episode"),
      one.part,
      one.isByDate && "Placed by its release date",
      one.isUnsure && "Not sure where it goes",
      isCurrent && "You're here",
      m.entry && statusName(m.entry.status),
    ];
    const canMove = isEditing && by === "story" && list === order.story;
    return el(
      "div.line",
      { class: (isCurrent ? "on " : "") + (one.isHidden ? "past" : "") },
      el("a", { href: "#/anime/" + m.id }, picture(m.cover), el("span", null, el("strong", null, m.title), el("em", null, about.filter(Boolean).join(" · ")))),
      canMove && iconButton("up", "Earlier", () => move(index, -1), { disabled: index === 0 }),
      canMove && iconButton("down", "Later", () => move(index, 1), { disabled: index === list.length - 1 }),
      isEditing && iconButton(one.isHidden ? "eye" : "eyeOff", one.isHidden ? "Show" : "Hide", () => hide(one)),
    );
  };

  const show = () => {
    const seen = (list) => list.filter((e) => isEditing || !e.isHidden);
    const list = seen(order[by]);
    fill(
      box,
      el(
        "div.controls",
        null,
        choices([["story", "Story order"], ["release", "Release order"]], by, (chosen) => {
          by = chosen;
          show();
        }),
        word(isEditing ? "check" : "list", isEditing ? "Done" : "Change it", () => {
          isEditing = !isEditing;
          show();
        }),
        order.isEdited && word("refresh", "Back to how it was", () => save(null)),
      ),
      order.isPartial && el("p", null, "Only part of this franchise is shown."),
      list.length ? el("div.lines", null, list.map((e, i) => line(e, i, order[by]))) : empty("list", "Nothing goes with it", "There's nothing else of this story."),
      seen(order.extras).length > 0 && [heading("Not part of the story"), el("div.lines", null, seen(order.extras).map((e, i) => line(e, i, order.extras)))],
    );
  };
  api(`anime/${media.id}/order`).then(
    (found) => {
      order = found;
      show();
    },
    (e) => fill(box, empty("info", "Couldn't put it in order", e.message)),
  );
  return box;
}

// --- the page ----------------------------------------------------------------------------

export async function anime(root, [id], asked) {
  let tab = asked.get("tab");
  let showsAll = false;
  /** For which episode torrents are looked for. */
  let wanted = Number(asked.get("episode")) || null;
  /** What a tab made: it keeps what was found there. */
  let kept = {};
  let filler = { filler: [], recap: [] };

  const load = async (refresh) => {
    const media = await api(`media/${id}${refresh ? "?refresh=true" : ""}`);
    const found = await api(`anime/${id}/episodes`);
    return { media, found };
  };
  const tagged = (episode) =>
    Object.assign(episode, {
      tag: filler.filler.includes(episode.number) ? "filler" : filler.recap.includes(episode.number) ? "recap" : null,
    });

  const show = ({ media, found }) => {
    document.title = media.title + " · Sabiko";
    found.episodes.forEach(tagged);
    const here = found.episodes.filter((e) => e.isHere).length + found.others.length;
    const { hasOnline } = state.app;
    const first = here > 0 || !hasOnline ? "library" : "online";
    const shown = tab || first;
    const next = found.episodes.find((e) => e.number === found.next && (e.hasAired || e.isHere));
    const verb = next && (next.progress > 0 ? "Resume" : media.entry && media.entry.progress > 0 ? "Continue" : "Watch");
    const play = next && filled("play", `${verb} · Ep ${next.number}`, () => go(`/play/episode/${id}/${next.number}`));
    const names = [
      ["library", "Library", here || null],
      hasOnline && ["online", "Watch online"],
      ["torrents", "Torrents"],
      ["order", "Watch order"],
      ["details", "Details"],
    ].filter(Boolean);
    const panel = el("div.panel");
    const choose = (chosen) => {
      tab = chosen;
      history.replaceState(null, "", `#/anime/${id}?tab=${tab}`);
      dispatchEvent(new Event("moved"));
      show({ media, found });
    };
    const more = {
      icon: "refresh",
      label: "Refresh details",
      act: () => attempt(async () => show(await load(true))),
    };
    const after = ["after-anime-entry-episode-list", "after-anime-episode-list", "anime-screen-bottom"];
    const top = [head(media, play, [more]), slot("before-anime-entry-episode-list"), tabs(names, shown, choose), panel, after.map(slot)];
    overArt(root, media, top);

    if (shown === "library") {
      kept.audio = kept.audio || audioChoice(media);
      const act = {
        showAll: () => {
          showsAll = !showsAll;
          show({ media, found });
        },
        torrents: (episode) => {
          wanted = episode;
          kept.torrents = null;
          choose("torrents");
        },
        online: () => choose("online"),
      };
      fill(panel, libraryTab(media, found, kept.audio, showsAll, act));
    } else if (shown === "details") {
      fill(panel, details(media));
    } else {
      const make = {
        online: () => online(media, found),
        torrents: () => torrents(media, found, wanted),
        order: () => watchOrder(media),
      }[shown];
      kept[shown] = kept[shown] || make();
      fill(panel, kept[shown]);
    }
  };
  let page = await load();
  show(page);
  api(`anime/${id}/filler`).then((found) => {
    filler = found;
    if (root.isConnected && found.filler.length + found.recap.length > 0) show(page);
  }, () => {});
  return {
    isArt: true,
    leave: () => (document.title = "Sabiko"),
    update: async () => {
      page = await load();
      kept.online = null;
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
    confirm(
      `Unmatch ${plural(files.length, "file")} of ${media.title}?`,
      "They stay on the disk, and are under Library tools › Unmatched.",
      "Unmatch",
      () => unmatch(files),
    );
  return (e) =>
    menu(e.currentTarget, [
      { icon: "folder", label: "Add files from the library…", act: () => addFiles(media) },
      { icon: "link", label: "Match to another anime…", act: withFiles(match) },
      { icon: "unlink", label: "Unmatch all files…", act: withFiles(unmatchAll) },
      { icon: "eyeOff", label: "Ignore its files", act: withFiles(ignore) },
      state.app.isHere && { icon: "folder", label: "Open folder", act: () => attempt(() => api("computer/open", { id: media.id })) },
      { icon: "wrench", label: "Library tools", act: () => go("/tools") },
    ]);
}

/** The original audio or the dub, for files that have both. */
function audioChoice(media) {
  const box = el("span.buttons");
  const show = async () => {
    const found = await api(`anime/${media.id}/audio`);
    if (!found) return;
    const [original, dub] = found.names;
    const one = (mode, name, title) =>
      word(null, name, () => attempt(() => api(`anime/${media.id}/audio`, { mode })).then(show), { title, class: mode === found.chosen ? "on" : "" });
    fill(box, one("sub", "Sub", `${original}, with subtitles`), one("dub", "Dub", `${dub}, with only signs and songs translated`));
  };
  show().catch(() => {});
  return box;
}

function libraryTab(media, found, audio, showsAll, act) {
  const { episodes, others, gaps, where } = found;
  const here = episodes.filter((episode) => episode.isHere);
  if (!here.length && !others.length) {
    return empty(
      "folder",
      "No files yet",
      "None of your files are of this anime.",
      el(
        "div.buttons",
        null,
        state.app.hasOnline && filled("globe", "Watch online", act.online),
        word("magnet", "Find torrents", () => act.torrents(null)),
        state.app.hasFolders && word("folder", "Add from library", () => addFiles(media)),
      ),
    );
  }
  const card = (episode) => {
    const more = [
      { icon: "playlist", label: "Add to a playlist", act: () => addToPlaylist([{ id: media.id, episode: episode.number }]) },
      { icon: "magnet", label: "Find a torrent", act: () => act.torrents(episode.number) },
    ];
    return episodeCard(media, episode, episode.isHere && `#/play/episode/${media.id}/${episode.number}`, more);
  };
  return [
    el(
      "div.controls",
      null,
      el("em", null, `${here.length} of ${episodes.length} ${where}`),
      gaps.length > 0 && word("magnet", `Missing ${ranges(gaps)}`, () => act.torrents(gaps[0]), { title: "Find torrents" }),
      audio,
      episodes.length > here.length && word(null, showsAll ? "Only those here" : "All episodes", act.showAll),
      found.hasOwn && word("folder", "Files", filesMenu(media)),
    ),
    grid("episodes", showsAll ? episodes : here, card),
    others.length > 0 && [
      heading("Specials and extras", others.length),
      el("div.lines", null, others.map((file) => word("play", file.name, () => go("/play/file/" + encodeURIComponent(file.path))))),
    ],
  ];
}
