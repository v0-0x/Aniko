// The manga on the user's lists and those that were downloaded, and a
// manga's page with its chapters.

import {
  api, attempt, chip, confirm, dialog, el, empty, field, fill, filled, go, grid, icon, iconButton, loading, menu,
  onHold, picture, plural, query, radios, select, signed, size, state, tabs, word,
} from "./ui.js";
import { poster, posters } from "./cards.js";
import { details } from "./details.js";
import { head, overArt } from "./media.js";
import { has } from "./browse.js";
import { slot } from "./plugins.js";

const HERE = "here";

/** The downloaded manga: on this computer, then on each other one. */
function downloaded(shelves) {
  if (!shelves.length) return empty("download", "No downloaded manga", "Download chapters from a manga's page.");
  const hosts = [null].concat(Array.from(new Set(shelves.map((shelf) => shelf.host).filter(Boolean))));
  const card = (shelf) => poster(shelf, [plural(shelf.here, "chapter"), shelf.latest && `up to ${shelf.latest}`].filter(Boolean).join(" · "));
  return hosts.map((host) => {
    const all = shelves.filter((shelf) => (shelf.host || null) === host);
    if (!all.length) return null;
    return el("section.shelf", null, el("p", null, host ? [icon("drive"), `On ${host}`] : "On this device"), grid("posters.size-" + state.app.cardSize, all, card));
  });
}

export async function mangaList(root) {
  let shown = "CURRENT";
  let filter = "";
  const update = async () => {
    const [lists, here] = await Promise.all([api("lists?kind=MANGA"), api("manga")]);
    const show = () => {
      const items = shown === HERE ? here.shelves : lists.find((list) => list.status === shown).items;
      const choose = (which) => () => {
        shown = which;
        show();
      };
      const names = lists
        .map((list) => chip(list.name, list.status === shown, choose(list.status), list.items.length))
        .concat(chip("Downloaded", shown === HERE, choose(HERE), here.shelves.length || null));
      const box = el("div");
      const find = () => word("search", "Find manga", () => go("/search?type=MANGA"));
      const fillBox = () => {
        const some = items.filter(has(filter.toLowerCase().trim()));
        if (shown === HERE) return fill(box, downloaded(some));
        const none = filter.trim()
          ? empty("search", "Nothing matches", "No title on this list has that in it.")
          : empty("book", "Nothing here", "Add manga to your list from its page.", find());
        return fill(box, some.length ? posters(some) : none);
      };
      const search = field("Filter…", filter, null, { "aria-label": "Filter by title" });
      search.addEventListener("input", () => {
        filter = search.value;
        fillBox();
      });
      const surprise = () => go("/manga/" + items[Math.floor(Math.random() * items.length)].id);
      fill(
        root,
        el(
          "div.content",
          null,
          el(
            "div.title",
            null,
            el("h1", null, "Manga"),
            el("div.buttons", null, items.length > 1 && word("dice", "Surprise me", surprise), find()),
          ),
          !here.hasProvider &&
            el("div.notice", null, icon("puzzle"), el("p", null, "No manga provider installed"), filled(null, "Marketplace", () => go("/extensions?tab=marketplace"), { class: "small" })),
          el("div.which", null, el("div.choices", null, names), items.length > 1 && el("div.narrowed", null, signed("search", search))),
          here.jobs.length > 0 && jobs(here.jobs, update),
          box,
        ),
      );
      fillBox();
    };
    show();
  };
  await update();
  return { update };
}

const chapterName = (c) => c.title || (c.chapter ? `Chapter ${c.chapter}` : "Special");

const progressOf = (job) => (job.isWaiting ? "Waiting" : job.of ? `${job.page}/${job.of}` : "Starting");

/** Chapters that are being downloaded, and those that failed. */
function jobs(all, update) {
  const MOST = 6;
  const line = (job) => {
    const ask = { provider: job.provider, ids: [job.id] };
    const act = (path) => () => attempt(() => api(`manga/${job.mediaId}/${path}`, ask)).then(update);
    return el(
      "div",
      null,
      el("em", null, job.chapter ? `Ch ${job.chapter}` : chapterName(job)),
      el("span", { class: job.error ? "bad" : "" }, job.error ? `Didn't download: ${job.error}` : progressOf(job)),
      job.error && iconButton("forward", "Try again", act("downloads"), { class: "tiny" }),
      iconButton("close", job.error ? "Forget it" : "Cancel", act("cancel"), { class: "tiny" }),
    );
  };
  return el(
    "div.card.jobs",
    null,
    el("b", null, "Downloading"),
    all.slice(0, MOST).map(line),
    all.length > MOST && el("em", null, `and ${all.length - MOST} more`),
  );
}

export async function manga(root, [id]) {
  const media = () => api("media/" + id);
  let page = await media();
  let tab = "chapters";
  let found = null;
  const panel = el("div.panel", null, loading());

  const readButton = () => {
    const next = found && found.next;
    const chapter = next && found.chapters[next.chapter];
    if (!chapter) return null;
    const isStarted = (page.entry && page.entry.progress > 0) || next.chapter > 0 || next.page > 0;
    const name = chapter.chapter ? `Ch ${chapter.chapter}` : chapterName(chapter);
    const at = next.page > 0 ? ` · p. ${next.page + 1}` : "";
    return filled("book", `${isStarted ? "Continue" : "Start"} · ${name}${at}`, () => go("/read/" + id), { class: "white tall" });
  };
  const again = async () => {
    page = await api(`media/${id}?refresh=true`);
    draw();
  };
  const draw = () => {
    document.title = page.title + " · Sabiko";
    const refresh = { icon: "refresh", label: "Refresh metadata", act: () => attempt(again, "Metadata refreshed") };
    const choose = (chosen) => {
      tab = chosen;
      draw();
    };
    const names = [["chapters", "Chapters", (found && found.chapters.length) || null], ["details", "Details"]];
    overArt(root, page.banner, head(page, readButton(), [refresh]), tabs(names, tab, choose), panel, slot("manga-entry-screen-bottom"));
    if (tab === "details") fill(panel, details(page));
    else if (found) fill(panel, chapters());
  };

  /** Counts searches: one that took long doesn't come after the next. */
  let turn = 0;
  const find = async (ask) => {
    const mine = (turn += 1);
    let all;
    try {
      all = await api(`manga/${id}/chapters` + query(ask || {}));
    } catch (e) {
      // Another provider may do better.
      const none = { providers: [], jobs: [], chapters: [], next: null, matched: null, isLocal: false };
      all = Object.assign({}, found, ask, none, { providers: (found && found.providers) || [], error: e.message });
    }
    if (mine !== turn) return;
    found = all;
    draw();
  };
  const later = () => find();

  const match = () =>
    dialog("Pick the right manga", (box, close) => {
      const list = el("div.found");
      const input = field("Search…", page.title);
      const pick = (one) => async () => {
        close();
        if (await attempt(() => api(`manga/${id}/match`, { provider: found.provider, id: one.id, title: one.title }))) find();
      };
      const line = (one) => el("button", { onclick: pick(one) }, picture(one.image), el("b", null, one.title), one.year > 0 && el("em", null, String(one.year)));
      const search = async () => {
        fill(list, loading());
        try {
          const all = await api(`manga/${id}/search` + query({ provider: found.provider, text: input.value }));
          fill(list, all.length ? all.map(line) : el("p", null, "Nothing found"));
        } catch (e) {
          fill(list, el("p", null, e.message));
        }
      };
      input.addEventListener("keydown", (e) => e.key === "Enter" && search());
      box.append(el("div.one-row", null, signed("search", input), filled(null, "Search", search)), list);
    });

  const ask = (path, all, done) =>
    attempt(() => api(`manga/${id}/${path}`, { provider: found.shownBy, ids: all.map((c) => c.id) }), done).then(later);
  const save = (all) => ask("downloads", all, `Downloading ${plural(all.length, "chapter")}`);
  const isRead = (c) => Boolean(page.entry && c.chapter && Number(c.chapter) <= page.entry.progress);

  const download = () =>
    dialog(["Download chapters", "Chapters are saved as .cbz files and read here without the provider."], (box, close) => {
      let which = "unread";
      const number = (name) => field(name, "", null, { inputmode: "decimal" });
      const [from, to] = [number("From"), number("To")];
      const range = el("div.range-of", { hidden: true }, from, el("em", null, "to"), to);
      const isUnread = (c) => c.chapter && !isRead(c);
      const isInside = (c) => c.chapter && (!from.value || Number(c.chapter) >= Number(from.value)) && (!to.value || Number(c.chapter) <= Number(to.value));
      const wanted = () => {
        const is = { unread: isUnread, all: () => true, range: isInside }[which];
        return found.chapters.filter((c) => c.pages == null && is(c));
      };
      const start = filled("download", "", () => {
        close();
        save(wanted());
      });
      start.append("");
      const count = () => {
        range.hidden = which !== "range";
        start.lastChild.textContent = "Download " + plural(wanted().length, "chapter");
        start.disabled = !wanted().length;
      };
      [from, to].forEach((input) => input.addEventListener("input", count));
      const kinds = [
        ["unread", `Unread chapters (${found.chapters.filter(isUnread).length})`],
        ["all", `All chapters (${found.chapters.length})`],
        ["range", "Chapters from… to…"],
      ];
      box.append(
        radios(kinds, which, (chosen) => {
          which = chosen;
          count();
        }),
        range,
        el("footer", null, start, word(null, "Cancel", close, { class: "quiet" })),
      );
      count();
    });

  const line = (chapter) => {
    const isHere = chapter.pages != null;
    const job = found.jobs.find((one) => one.id === chapter.id);
    const isRunning = job && !job.error;
    const address = `#/read/${id}/${encodeURIComponent(found.shownBy)}/${encodeURIComponent(chapter.id)}`;
    const about = [
      chapter.title && chapter.chapter && `Ch ${chapter.chapter}`,
      chapter.scanlator,
      chapter.language && chapter.language.toUpperCase(),
      chapter.date,
      isHere && plural(chapter.pages, "page"),
      isHere && (chapter.host ? `on ${chapter.host}` : size(chapter.size)),
      isRead(chapter) && "Read",
    ];
    const remove = () =>
      confirm(`Delete ${chapterName(chapter)}?`, "Its file is deleted from the computer.", "Delete", () => ask("delete", [chapter]));
    const name = chapter.chapter ? `chapter ${chapter.chapter}` : chapterName(chapter);
    let act = iconButton("download", `Download ${name}`, () => save([chapter]));
    if (isHere) act = el("span.good", null, icon("drive"), chapter.host ? `On ${chapter.host}` : "Downloaded");
    else if (isRunning) act = el("span", null, el("i.spinner"), progressOf(job));
    else if (job) act = iconButton("forward", `Didn't download: ${job.error}`, () => save([chapter]), { class: "bad" });
    const row = el(
      "div.chapter",
      { class: isRead(chapter) ? "past" : "" },
      el("a", { href: address }, el("strong", null, chapterName(chapter)), el("em", null, about.filter(Boolean).join(" · "))),
      act,
      isHere && !chapter.host && iconButton("trash", `Delete ${name}`, remove),
    );
    onHold(row, (anchor) =>
      menu(anchor, [
        { icon: "book", label: "Read", act: () => (location.hash = address) },
        !isHere && !isRunning && { icon: "download", label: "Download", act: () => save([chapter]) },
        isHere && !chapter.host && "line",
        isHere && !chapter.host && { icon: "trash", label: `Delete ${name}`, isDanger: true, act: remove },
      ]),
    );
    return row;
  };

  const chapters = () => {
    const providers = found.providers.map((p) => [p.id, p.name]);
    const here = found.chapters.filter((c) => c.pages != null && !c.host).length;
    const about = [here > 0 && `${here} downloaded`, found.matched && `Matched ${found.matched}`].filter(Boolean);
    const more = (e) =>
      menu(e.currentTarget, [
        { icon: "refresh", label: "Refresh chapters", act: () => find({ refresh: true }) },
        { icon: "wand", label: "Change match", act: match },
      ]);
    const missing = found.error
      ? empty("alert", "Couldn't load chapters", found.error, word(null, "Retry", () => find({ provider: found.provider })))
      : providers.length
        ? empty("search", "No match found", "This provider doesn't have it, or has it by another name.", filled(null, "Search manually", match))
        : empty("puzzle", "No manga provider installed", null, filled(null, "Marketplace", () => go("/extensions?tab=marketplace")));
    return el(
      "div.files",
      null,
      providers.length > 0 &&
        el(
          "div.source",
          null,
          select(providers, found.provider, (provider) => find({ provider })),
          word("download", "Download", download, { disabled: found.isLocal || !found.chapters.length }),
          iconButton("more", "More", more),
          el("p.said", null, about.join(" · ")),
        ),
      found.jobs.length > 0 && jobs(found.jobs, later),
      found.isLocal && found.chapters.length > 0 && el("p.label", null, "Downloaded chapters"),
      found.chapters.length ? grid("card.chapters", found.chapters.slice().reverse(), line) : missing,
    );
  };

  draw();
  find();
  return {
    leave: () => (document.title = "Sabiko"),
    update: async () => {
      page = await media();
      await find();
    },
  };
}
