// The library's folders with what they're matched to, and the files nothing
// was found for: matched, unmatched and ignored from here.

import {
  api, attempt, el, empty, field, fill, filled, grid, icon, iconButton, loading, menu, onHold,
  picture, plural, query, signed, size, state, word,
} from "./ui.js";
import { ignore, match, unmatch } from "./match.js";

const openFolder = (path) => attempt(() => api("computer/open", { folder: path }));

/** A field that shows what fits as it's typed. `filter` keeps its text. */
export function filterField(text, filter, show) {
  const input = field(text, filter.text, null);
  input.addEventListener("input", () => {
    filter.text = input.value;
    show();
  });
  return signed("search", input);
}

export const fits = (filter, ...texts) => texts.join("\n").toLowerCase().includes(filter.text.trim().toLowerCase());

/** A box to tick. `set` has the `key` of those that are. */
export function tick(set, key, label, show, props) {
  const input = el("input", Object.assign({ type: "checkbox", checked: set.has(key), "aria-label": label }, props));
  input.addEventListener("change", () => {
    if (input.checked) set.add(key);
    else set.delete(key);
    show();
  });
  return input;
}

/** What can be done with one file by a right click. */
const fileMenu = (file) => (at) =>
  menu(at, [
    { icon: "link", label: "Match…", act: () => match([file]) },
    file.id > 0 && { icon: "unlink", label: "Unmatch", act: () => unmatch([file]) },
    "line",
    { icon: "eyeOff", label: "Ignore", act: () => ignore([file]) },
  ]);

function numberOf({ kind, episode }) {
  if (kind === "nc") return "OP/ED";
  if (kind === "special") return "Special";
  return episode ? `Ep ${episode}` : "—";
}

/** A folder's files to tick, and what's done with those that are. */
function filesInside(files, chosen) {
  const bar = el("div.chosen-files");
  const show = () => {
    const some = files.filter((file) => chosen.has(file.path));
    const does = (act) => () => {
      some.forEach((file) => chosen.delete(file.path));
      act(some);
    };
    bar.hidden = !some.length;
    fill(
      bar,
      el("span", null, `${some.length} selected`),
      filled("link", "Match selected…", does(match), { class: "tiny" }),
      word("unlink", "Unmatch", does(unmatch), { class: "tiny" }),
      word("eyeOff", "Ignore", does(ignore), { class: "tiny" }),
    );
  };
  const line = (file) => {
    const row = el(
      "label.one-file",
      { title: file.path },
      tick(chosen, file.path, file.name, show),
      el("span", null, file.name),
      el("small.of", null, file.anime || "Unmatched"),
      el("small.number", { "data-tip": file.isLocked ? "Matched by hand. Scans keep it" : "Matched automatically" }, numberOf(file)),
    );
    onHold(row, fileMenu(file));
    return row;
  };
  show();
  return [bar, grid("inside-files", files, line)];
}

/** Everything of a folder in a card, its files once they're asked for. */
function folderCard(folder, isOpen, chosen) {
  const { matches } = folder;
  const { isHere } = state.app;
  const isMatched = matches.length > 0;
  const isSettled = matches.length === 1 && !folder.unmatched && !folder.new;
  const label = isMatched ? "Change match…" : "Match…";
  const files = () => api("tools/files" + query({ folder: folder.path }));
  /** Does something with its files, which are asked for first. */
  const withFiles = (act) => () => attempt(async () => act(await files()));
  const matchAll = () => attempt(async () => match(await api("tools/look", { folders: [folder.path] })));

  const inside = el("div.inside");
  const more = iconButton("chevronDown", "Show files", () => turn(), { class: "small turns" });
  const showFiles = () => {
    const isShown = isOpen.has(folder.path);
    more.classList.toggle("up", isShown);
    more.setAttribute("aria-expanded", String(isShown));
    more.setAttribute("aria-label", isShown ? "Hide files" : "Show files");
    fill(inside, isShown && loading());
    if (isShown) files().then((all) => fill(inside, filesInside(all, chosen)), (e) => fill(inside, el("p.bad", null, e.message)));
  };
  const turn = () => {
    if (isOpen.has(folder.path)) isOpen.delete(folder.path);
    else isOpen.add(folder.path);
    showFiles();
  };
  const about = folder.files ? `${plural(folder.files, "file")} · ${size(folder.size)}` : `${plural(folder.new, "video")} · not scanned yet`;
  const [only] = matches;
  const line = el(
    "div.of-folder",
    null,
    el("button.what", { onclick: () => folder.files && turn() }, el("span.tile", null, icon("folderPlain")), el("span", null, el("strong", { title: folder.path }, folder.name), el("small", null, about))),
    el(
      "div.matched",
      null,
      !isMatched && el("span.badge.warning", null, "Unmatched"),
      matches.length === 1 && el("a", { href: "#/anime/" + only.id }, only.cover && picture(only.cover), el("span", null, only.title)),
      matches.length > 1 && matches.map((one) => el("a.badge.info", { href: "#/anime/" + one.id }, `${one.title} · ${one.files}`)),
      isMatched && folder.unmatched > 0 && el("span.badge.warning", null, `${folder.unmatched} unmatched`),
      folder.files > 0 && folder.new > 0 && el("span.badge.info", { "data-tip": "Added since the last scan" }, `${folder.new} new`),
    ),
    el(
      "div.acts",
      null,
      isSettled ? word("link", label, matchAll, { class: "small" }) : filled("link", label, matchAll, { class: "small" }),
      isMatched && iconButton("unlink", "Unmatch folder", withFiles(unmatch), { class: "small" }),
      folder.files > 0 && iconButton("eyeOff", "Ignore folder (never match or show it)", withFiles(ignore), { class: "small" }),
      isHere && iconButton("folderOpen", "Open folder", () => openFolder(folder.path), { class: "small" }),
      folder.files > 0 && more,
    ),
  );
  onHold(line, (at) =>
    menu(at, [
      { icon: "link", label, act: matchAll },
      isMatched && { icon: "unlink", label: "Unmatch folder", act: withFiles(unmatch) },
      folder.files > 0 && { icon: "list", label: isOpen.has(folder.path) ? "Hide files" : "Show files", act: turn },
      isHere && { icon: "folderOpen", label: "Open folder", act: () => openFolder(folder.path) },
      folder.files > 0 && "line",
      folder.files > 0 && { icon: "eyeOff", label: "Ignore folder", act: withFiles(ignore) },
    ]),
  );
  if (isOpen.has(folder.path)) showFiles();
  return el("div.card.folder-card", null, line, inside);
}

/** A folder with nothing to match, and why. */
const problemCard = (folder) =>
  el(
    "div.card.folder-card",
    null,
    el(
      "div.of-folder",
      null,
      el("div.what", null, el("span.tile.warning", null, icon("alert")), el("span", null, el("strong", { title: folder.path }, folder.name), el("small.warning", null, folder.problem || "Nothing in it can be played"))),
      state.app.isHere && iconButton("folderOpen", "Open folder", () => openFolder(folder.path), { class: "small" }),
    ),
  );

export function folders() {
  const filter = { text: "" };
  const [isOpen, chosen] = [new Set(), new Set()];
  return async (panel) => {
    const all = await api("tools/folders");
    if (!all.length) return fill(panel, empty("folderPlain", "No files in your library yet", "Set your library folder in Settings and run a scan."));
    const list = el("div");
    const show = () => {
      const shown = all.filter((folder) => fits(filter, folder.name, folder.title, ...folder.matches.map((one) => one.title)));
      const others = shown.filter((folder) => !folder.isUsable);
      fill(
        list,
        !shown.length && el("p.nobody", null, `No folder matches “${filter.text}”.`),
        grid("folder-cards", shown.filter((folder) => folder.isUsable), (folder) => folderCard(folder, isOpen, chosen)),
        others.length > 0 && el("div.unusable", null, el("h3", null, "Nothing to match yet"), el("p", null, "Nothing in these folders can be played."), grid("folder-cards", others, problemCard)),
      );
    };
    const hint = el("p.hint", null, "Wrong or missing match? Use ", el("b", null, "Match…"), " or ", el("b", null, "Change match…"), ". Later scans keep your pick.");
    fill(panel, hint, el("div.finds", null, filterField("Filter folders or anime…", filter, show)), list);
    show();
  };
}

export function unmatched() {
  const chosen = new Set();
  const card = ({ path, title, files }) => {
    const some = () => files.filter((file) => chosen.has(file.path));
    const does = (act) => () => act(some().length ? some() : files);
    const label = () => `Match ${some().length ? some().length + " selected" : "all"}`;
    const button = filled("wand", label(), does(match), { class: "small" });
    const show = () => (button.lastChild.textContent = label());
    const head = el(
      "header",
      null,
      el("div", null, el("strong", null, title || path), el("small", null, path)),
      el("div", null, button, word("eyeOff", "Ignore", does(ignore), { class: "small" })),
    );
    onHold(head, (at) =>
      menu(at, [{ icon: "wand", label: label(), act: does(match) }, "line", { icon: "eyeOff", label: "Ignore", act: does(ignore) }]),
    );
    const line = (file) => {
      const { episode, season, group } = file.nameSays;
      const row = el(
        "label.one-file.loose",
        { title: file.path },
        tick(chosen, file.path, file.name, show),
        icon("fileVideo"),
        el("span", null, file.name),
        episode >= 0 && el("span.badge", null, `Ep ${episode}`),
        season > 0 && el("span.badge", null, `S${season}`),
        group && el("span.badge.on", null, group),
        el("small.number", null, size(file.size)),
      );
      onHold(row, fileMenu(file));
      return row;
    };
    return el("section.card.unmatched-folder", null, head, grid("inside-files", files, line));
  };
  return async (panel) => {
    const all = await api("tools/unmatched");
    fill(panel, all.length ? grid("unmatched-folders", all, card) : empty("link", "Everything is matched", "Every video file has an anime."));
  };
}
