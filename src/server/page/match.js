// Which anime files are of: matching them by hand, and taking that back.

import {
  api, attempt, dialog, el, field, fill, filled, grid, icon, loading, offer, picture, plural, query,
  toast, word,
} from "./ui.js";
import { formatName, pickMedia } from "./cards.js";
import { filterField, fits, tick } from "./foldertools.js";

const paths = (files) => files.map((file) => file.path);

/** Everything about the library is out of date then. */
const changed = () => dispatchEvent(new Event("changed"));

export async function unmatch(files) {
  if (await attempt(() => api("tools/unmatch", { paths: paths(files) }), `Unmatched ${plural(files.length, "file")}`)) changed();
}

export async function restore(files) {
  if (await attempt(() => api("tools/restore", { paths: paths(files) }))) changed();
}

export async function ignore(files) {
  if (!(await attempt(() => api("tools/ignore", { paths: paths(files) })))) return;
  offer(`Ignored ${plural(files.length, "file")}`, "Undo", () => restore(files));
  changed();
}

/** Asks which anime files are of, then which episodes. `done` comes after. */
export function match(files, done) {
  const named = files.find((file) => file.title);
  const again = () => match(files, done);
  const title = [`Match ${plural(files.length, "file")} to…`, "Later scans keep this match."];
  pickMedia(title, named ? named.title : "", (media) => check(files, media, done, again));
}

/** Asks which of the library's folders have an anime's files. */
export function addFiles(media, done) {
  const make = async (body, close) => {
    fill(body, loading());
    let folders;
    try {
      folders = await api("tools/folders" + query({ id: media.id }));
    } catch (e) {
      return fill(body, el("p.bad", null, e.message));
    }
    const chosen = new Set();
    const list = el("div.pick-folders");
    const next = filled("link", "Continue", async () => {
      next.disabled = true;
      await attempt(async () => {
        const files = await api("tools/look", { folders: Array.from(chosen) });
        close();
        check(files, media, done);
      });
      next.disabled = false;
    });
    const showNext = () => {
      const files = folders.filter((folder) => chosen.has(folder.path)).reduce((all, folder) => all + folder.files + folder.new, 0);
      next.lastChild.textContent = `Continue with ${plural(files, "file")}`;
      next.disabled = !files;
    };
    const about = (folder) => {
      if (!folder.isUsable) return folder.problem || "Nothing in it can be played";
      if (!folder.files) return `${plural(folder.new, "video")} · not scanned yet`;
      return `${plural(folder.files, "file")} · ${folder.matches.map((one) => one.title).join(", ") || "unmatched"}`;
    };
    const line = (folder) =>
      el(
        "label",
        { class: folder.isUsable ? "" : "no", title: folder.path },
        tick(chosen, folder.path, folder.name, showNext, { disabled: !folder.isUsable }),
        icon(folder.isUsable ? "folderPlain" : "alert"),
        el("span", null, el("strong", null, folder.name), el("small", null, about(folder))),
        folder.files > 0 && folder.new > 0 && el("span.badge.info", null, `${folder.new} new`),
      );
    const filter = { text: "" };
    const show = () => {
      const shown = folders.filter((folder) => fits(filter, folder.name, folder.title));
      const none = filter.text.trim() ? `No folder matches “${filter.text.trim()}”.` : "No other folders in your library.";
      fill(list, shown.length ? grid("some", shown, line) : el("p.no-folder", null, none));
    };
    show();
    showNext();
    fill(body, filterField("Filter folders…", filter, show), list, el("div.end-of-it", null, next));
  };
  dialog([`Add files to ${media.title}`, "Pick the folders that hold this anime."], make, null, 720);
}

const NUMBERINGS = [
  ["names", "From the file names"],
  ["shifted", "Shift the numbers"],
  ["inOrder", "1, 2, 3… in file-name order"],
];

/** Shows which episodes files would be of `media`, to put that right first. */
function check(files, media, done, again) {
  const make = (body, close) => {
    const facts = [formatName(media.format), media.year, media.count > 0 && plural(media.count, "episode")];
    const ways = el("div");
    const warning = el("p.warning");
    const list = el("div.numbers", null, loading());
    let numbering = null;
    let asked = 0;

    const finish = async () => {
      go.disabled = true;
      const isDone = await attempt(
        () => api("tools/match", { paths: paths(files), id: media.id, numbering }),
        `Matched ${plural(files.length, "file")} to ${media.title}`,
      );
      go.disabled = false;
      if (!isDone) return;
      close();
      if (done) done();
      changed();
    };
    const go = filled("link", `Match ${plural(files.length, "file")}`, finish, { disabled: true });
    const showWays = () => {
      const now = typeof numbering === "string" ? numbering : "shifted";
      const way = ([kind, name]) => {
        const isOn = kind === now;
        const input = el("input", { type: "radio", name: "numbering", checked: isOn });
        input.addEventListener("change", () => {
          look(kind === "shifted" ? { shifted: 0 } : kind);
          showWays();
        });
        const by = isOn && kind === "shifted" && field(null, numbering.shifted, null, { type: "number", min: -9999, max: 9999, "aria-label": "By how many" });
        if (by) by.addEventListener("input", () => look({ shifted: Math.round(Number(by.value)) || 0 }));
        return el("label.boxed", { class: isOn ? "on" : "" }, input, el("span", null, name), by && el("span.by", null, "by", by));
      };
      fill(ways, NUMBERINGS.map(way));
    };
    const line = (file) => el("div.line", null, el("span", { title: file.name }, file.name), icon("arrowRight"), el("b", { class: file.isAbove ? "warning" : "" }, file.number));
    /** Asks which episodes they'd be, and with `null` also how to number them. */
    const look = async (asks) => {
      const mine = (asked += 1);
      numbering = asks;
      try {
        const found = await api("tools/numbering", { paths: paths(files), id: media.id, numbering });
        if (mine !== asked) return;
        const isFirst = !numbering;
        numbering = found.numbering;
        if (isFirst) showWays();
        const above = found.files.filter((file) => file.isAbove).length;
        warning.textContent = above ? `${above} ${above === 1 ? "file gets" : "files get"} an episode number above ${found.last}. Shift the numbers down if needed.` : "";
        fill(list, grid("some", found.files, line));
        go.disabled = false;
      } catch (e) {
        if (mine === asked) fill(list, el("p.bad", null, e.message));
      }
    };
    const back = () => {
      close();
      again();
    };
    body.append(
      el("div.match-target", null, picture(media.cover), el("div", null, el("strong", null, media.title), el("p", null, facts.filter(Boolean).join(" · ")))),
      el("div.numbering", null, el("b", null, "Episode numbers"), ways, warning),
      list,
      el("footer", null, go, again ? word(null, "Pick another anime", back, { class: "quiet" }) : ""),
    );
    look(null);
  };
  dialog(["Confirm match", "Check the episode numbers before saving."], make, null, 720);
}

/** The files of an anime, or `null` once it's said why there are none. */
export async function filesOf(media) {
  let files = null;
  await attempt(async () => {
    files = await api("tools/files" + query({ id: media.id }));
  });
  if (files && !files.length) toast("None of your files are of this anime.", true);
  return files && files.length ? files : null;
}
