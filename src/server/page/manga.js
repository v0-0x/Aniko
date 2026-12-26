// The manga on the user's lists and those that were downloaded, and a
// manga's page with its chapters.

import {
  api, attempt, choices, confirm, dialog, el, empty, field, fill, filled, go, grid, heading, iconButton,
  loading, menu, onHold, picture, plural, query, select, size, state, tabs, word,
} from "./ui.js";
import { poster } from "./cards.js";
import { details, head, overArt } from "./anime.js";
import { has } from "./browse.js";
import { slot } from "./plugins.js";

export async function mangaList(root) {
  let shown = null;
  let filter = "";
  const update = async () => {
    const [lists, here] = await Promise.all([api("lists?kind=MANGA"), api("manga")]);
    const show = () => {
      const first = lists.find((l) => l.items.length);
      const tab = shown || (first ? first.status : here.shelves.length ? "here" : "CURRENT");
      const items = tab === "here" ? here.shelves : lists.find((l) => l.status === tab).items;
      const names = lists.map((l) => [l.status, l.name, l.items.length]).concat([["here", "Downloaded", here.shelves.length]]);
      const box = el("div");
      const fillBox = () => {
        const some = items.filter(has(filter.toLowerCase().trim()));
        const make = (m) => poster(m, tab === "here" ? [plural(m.here, "chapter"), m.latest && `up to ${m.latest}`, m.host && `on ${m.host}`].filter(Boolean).join(" · ") : null);
        const none = empty("book", "Nothing here", tab === "here" ? "Chapters you download are kept here." : "No manga to show on this list.");
        fill(box, some.length ? grid("posters.size-" + state.app.cardSize, some, make) : none);
      };
      const search = field("Filter by title", filter, null, { class: "narrow" });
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
          el("h1", null, "Manga"),
          !here.hasProvider && el("p", null, "Chapters come from ", el("a.link", { href: "#/extensions" }, "extensions"), ". Install one first."),
          tabs(names, tab, (chosen) => {
            shown = chosen;
            show();
          }),
          el(
            "div.controls",
            null,
            search,
            word("search", "Find manga", () => go("/search?type=MANGA")),
            items.length > 1 && word("dice", "Surprise me", surprise),
          ),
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

/** Chapters that are being downloaded, and those that failed. */
function jobs(all, update) {
  const line = (job) => {
    const ask = { provider: job.provider, ids: [job.id] };
    const text = job.error
      ? `Didn't download: ${job.error}`
      : job.isWaiting ? "Waiting" : job.of ? `${job.page} of ${job.of} pages` : "Starting";
    const act = (path) => () => attempt(() => api(`manga/${job.mediaId}/${path}`, ask)).then(update);
    return el(
      "div.line",
      null,
      el("span", null, el("strong", null, chapterName(job)), el("em", { class: job.error ? "bad" : "" }, text)),
      job.error && iconButton("refresh", "Try again", act("downloads")),
      iconButton("close", "Cancel", act("cancel")),
    );
  };
  return el(
    "section",
    null,
    heading("Downloading", all.length),
    el("div.lines", null, all.slice(0, 6).map(line)),
    all.length > 6 && el("p", null, `and ${all.length - 6} more`),
  );
}

export async function manga(root, [id]) {
  const media = () => api("media/" + id);
  let page = await media();
  let tab = "chapters";
  let found = null;
  const panel = el("div.panel", null, loading());

  const draw = () => {
    document.title = page.title + " · Sabiko";
    const next = found && found.next;
    const chapter = next && found.chapters[next.chapter];
    let read = null;
    if (chapter) {
      const isStarted = (page.entry && page.entry.progress > 0) || next.chapter > 0 || next.page > 0;
      const name = chapter.chapter ? `Ch ${chapter.chapter}` : chapterName(chapter);
      const at = next.page > 0 ? ` · p. ${next.page + 1}` : "";
      read = filled("book", `${isStarted ? "Continue" : "Start"} · ${name}${at}`, () => go("/read/" + id));
    }
    const refresh = {
      icon: "refresh",
      label: "Refresh details",
      act: () =>
        attempt(async () => {
          page = await api(`media/${id}?refresh=true`);
          draw();
        }),
    };
    const choose = (chosen) => {
      tab = chosen;
      draw();
    };
    const names = [["chapters", "Chapters", found && found.chapters.length], ["details", "Details"]];
    overArt(root, page, head(page, read, [refresh]), tabs(names, tab, choose), panel, slot("manga-entry-screen-bottom"));
    if (tab === "details") fill(panel, details(page));
    else if (found) fill(panel, chapters());
  };

  const find = async (ask) => {
    try {
      found = await api(`manga/${id}/chapters` + query(ask || {}));
      draw();
    } catch (e) {
      fill(panel, empty("info", "Couldn't load chapters", e.message, word("refresh", "Try again", () => find(ask))));
    }
  };
  const later = () => find();

  const match = () =>
    dialog("Pick the right manga", (box, close) => {
      const list = el("div.lines.tall");
      const search = async (text) => {
        fill(list, loading());
        try {
          const all = await api(`manga/${id}/search` + query({ provider: found.provider, text }));
          const pick = (one) => async () => {
            close();
            const chosen = { provider: found.provider, id: one.id, title: one.title };
            if (await attempt(() => api(`manga/${id}/match`, chosen))) find();
          };
          fill(
            list,
            all.length
              ? all.map((one) => el("button.line", { onclick: pick(one) }, picture(one.image), el("span", null, el("strong", null, one.title), el("em", null, one.year || ""))))
              : "Nothing found.",
          );
        } catch (e) {
          fill(list, e.message);
        }
      };
      box.append(field("A title", page.title, search), list);
      search(page.title);
    });

  const ask = (path, all, done) =>
    attempt(() => api(`manga/${id}/${path}`, { provider: found.shownBy, ids: all.map((c) => c.id) }), done).then(later);
  const save = (all) => ask("downloads", all, "Downloading " + plural(all.length, "chapter"));
  const isRead = (c) => page.entry && c.chapter && Number(c.chapter) <= page.entry.progress;

  const download = () =>
    dialog("Download chapters", (box, close) => {
      let which = "unread";
      const [from, to] = [field("First", "", null, { class: "short" }), field("Last", "", null, { class: "short" })];
      const range = el("div.controls", { hidden: true }, from, el("span", null, "to"), to);
      const wanted = () => {
        const inside = (c) =>
          c.chapter && (!from.value || Number(c.chapter) >= Number(from.value)) && (!to.value || Number(c.chapter) <= Number(to.value));
        const is = { unread: (c) => c.chapter && !isRead(c), all: () => true, range: inside }[which];
        return found.chapters.filter((c) => c.pages == null && is(c));
      };
      const go = filled("download", "", () => {
        close();
        save(wanted());
      });
      go.append("");
      const count = () => {
        range.hidden = which !== "range";
        go.lastChild.textContent = "Download " + plural(wanted().length, "chapter");
        go.disabled = !wanted().length;
      };
      [from, to].forEach((input) => input.addEventListener("input", count));
      box.append(
        el("p", null, "Kept as .cbz files on the computer Sabiko runs on, and read without the provider."),
        choices([["unread", "Unread"], ["all", "All"], ["range", "From… to…"]], which, (chosen) => {
          which = chosen;
          count();
        }),
        range,
        el("footer", null, go, word(null, "Cancel", close)),
      );
      count();
    });

  const line = (chapter) => {
    const isHere = chapter.pages != null;
    const job = found.jobs.find((j) => j.id === chapter.id && !j.error);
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
    const act = isHere
      ? !chapter.host && iconButton("trash", "Delete the file", remove)
      : job ? el("em", null, job.of ? `${job.page} of ${job.of}` : "Waiting") : iconButton("download", "Download", () => save([chapter]));
    const link = el(
      "a",
      { href: address },
      el("span", null, el("strong", null, chapterName(chapter)), el("em", null, about.filter(Boolean).join(" · "))),
    );
    onHold(link, (anchor) =>
      menu(anchor, [
        { icon: "book", label: "Read", act: () => (location.hash = address) },
        isHere ? !chapter.host && { icon: "trash", label: "Delete the file…", act: remove } : { icon: "download", label: "Download", act: () => save([chapter]) },
      ]),
    );
    return el("div.line", { class: isRead(chapter) ? "past" : "" }, link, act);
  };

  const chapters = () => {
    const providers = found.providers.map((p) => [p.id, p.name]);
    const here = found.chapters.filter((c) => c.pages != null && !c.host).length;
    const about = [here > 0 && `${here} downloaded`, found.matched && `Matched ${found.matched}`];
    const more = (e) =>
      menu(e.currentTarget, [
        { icon: "refresh", label: "Refresh chapters", act: () => find({ refresh: true }) },
        { icon: "link", label: "Change match", act: match },
      ]);
    const missing = found.error
      ? empty("info", "Couldn't load chapters", found.error)
      : providers.length
        ? empty("book", "No chapters found", "This provider doesn't have it, or has it by another name.", filled("link", "Change match", match))
        : empty("book", "No manga provider installed", "Chapters come from extensions. Install one first.", filled("puzzle", "Open Extensions", () => go("/extensions")));
    return [
      el(
        "div.controls",
        null,
        providers.length > 0 && select(providers, found.provider, (provider) => find({ provider })),
        !found.isLocal && word("download", "Download", download),
        providers.length > 0 && iconButton("more", "More", more),
        el("em", null, about.filter(Boolean).join(" · ")),
      ),
      found.jobs.length > 0 && jobs(found.jobs, later),
      found.chapters.length ? grid("lines.rows", found.chapters.slice().reverse(), line) : missing,
    ];
  };

  draw();
  find();
  return {
    isArt: true,
    leave: () => (document.title = "Sabiko"),
    update: async () => {
      page = await media();
      await find();
    },
  };
}
