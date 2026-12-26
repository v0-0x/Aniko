// Putting the library in order: what its files are matched to, what's missing
// of it, and what could go.

import {
  api, attempt, choices, dialog, el, empty, field, fill, filled, go, grid, heading, icon, iconButton,
  loading, menu, onHold, picture, plural, query, ranges, select, state, tabs, word,
} from "./ui.js";
import { address } from "./cards.js";
import { cleanUp } from "./cleanup.js";
import { ignore, match, restore, unmatch } from "./match.js";

const TABS = [
  ["folders", "Folders and matches"],
  ["unmatched", "Unmatched"],
  ["missing", "Missing episodes"],
  ["cleanup", "Clean up"],
  ["files", "All files"],
  ["ignored", "Ignored"],
];

const openFolder = (path) => attempt(() => api("computer/open", { folder: path }));

const nameAndFacts = (name, facts, props) =>
  el("span", props, el("strong", null, name), el("em", null, facts));

/** A field that shows what fits as it's typed. */
function filterField(text, filter, show) {
  const input = field(text, filter.text, null, { class: "narrow" });
  input.addEventListener("input", () => {
    filter.text = input.value;
    show();
  });
  return input;
}

const fits = (filter, ...texts) => texts.join("\n").toLowerCase().includes(filter.text.trim().toLowerCase());

// --- files that can be chosen ------------------------------------------------------

/** Files with a box to tick, and what's done with those that are. */
function chosenFiles(files, chosen) {
  const buttons = el("div.controls");
  const show = () => {
    const some = files.filter((file) => chosen.has(file.path));
    const does = (act) => () => {
      some.forEach((file) => chosen.delete(file.path));
      act(some);
    };
    buttons.hidden = !some.length;
    fill(
      buttons,
      word("link", `Match ${some.length} chosen…`, does(match)),
      some.some((file) => file.id) && word("unlink", "Unmatch", does(unmatch)),
      word("eyeOff", "Ignore", does(ignore)),
    );
  };
  const line = (file) => {
    const input = el("input", { type: "checkbox", checked: chosen.has(file.path), "aria-label": file.name });
    input.addEventListener("change", () => {
      if (input.checked) chosen.add(file.path);
      else chosen.delete(file.path);
      show();
    });
    const row = el("div.line.file", { title: file.path }, el("label", null, input, nameAndFacts(file.name, file.facts)));
    onHold(row, (anchor) =>
      menu(anchor, [
        { icon: "link", label: "Match…", act: () => match([file]) },
        file.id > 0 && { icon: "unlink", label: "Unmatch", act: () => unmatch([file]) },
        { icon: "eyeOff", label: "Ignore", act: () => ignore([file]) },
      ]),
    );
    return row;
  };
  show();
  return [buttons, grid("lines", files, line)];
}

// --- folders and what they're matched to ----------------------------------------------

function folders() {
  const filter = { text: "" };
  const isOpen = new Set();
  const chosen = new Set();

  const filesIn = (folder) => api("tools/files" + query({ folder: folder.path }));
  /** Does something with a folder's files, which are asked for first. */
  const withFiles = (folder, act) => attempt(async () => act(await filesIn(folder)));
  const matchAll = (folder) => attempt(async () => match(await api("tools/look", { folders: [folder.path] })));

  const row = (folder) => {
    const isMatched = folder.matches.length > 0;
    const files = el("div.inside");
    const label = isMatched ? "Change match…" : "Match…";
    const { isHere } = state.app;
    const showFiles = () => {
      const isShown = isOpen.has(folder.path);
      fill(more, icon(isShown ? "up" : "down"));
      more.title = isShown ? "Hide the files" : "Show the files";
      more.setAttribute("aria-label", more.title);
      more.setAttribute("aria-expanded", String(isShown));
      fill(files, isShown && loading());
      if (!isShown) return;
      filesIn(folder).then((all) => fill(files, chosenFiles(all, chosen)), (e) => fill(files, el("p.bad", null, e.message)));
    };
    const turn = () => {
      if (isOpen.has(folder.path)) isOpen.delete(folder.path);
      else isOpen.add(folder.path);
      showFiles();
    };
    const more = iconButton("down", "Show the files", turn);
    const dots = (anchor) =>
      menu(
        anchor,
        [
          { icon: "link", label, act: () => matchAll(folder) },
          isMatched && { icon: "unlink", label: "Unmatch folder", act: () => withFiles(folder, unmatch) },
          folder.files > 0 && { icon: "eyeOff", label: "Ignore folder", act: () => withFiles(folder, ignore) },
          isHere && { icon: "folder", label: "Open folder", act: () => openFolder(folder.path) },
        ].concat(folder.matches.map((one) => ({ icon: "info", label: `Open ${one.title}`, act: () => go("/anime/" + one.id) }))),
      );
    const line = el(
      "div.line",
      { title: folder.path },
      nameAndFacts(folder.name, folder.facts, { class: isMatched ? "" : "unmatched" }),
      word("link", label, () => matchAll(folder), { class: "wide-only" }),
      iconButton("more", "More", (e) => dots(e.currentTarget)),
      folder.files > 0 && more,
    );
    onHold(line, dots);
    if (isOpen.has(folder.path)) showFiles();
    return el("div", null, line, files);
  };
  const unusable = (folder) =>
    el(
      "div.line",
      { title: folder.path },
      nameAndFacts(folder.name, folder.problem),
      state.app.isHere && iconButton("folder", "Open folder", () => openFolder(folder.path)),
    );

  return async (panel) => {
    const all = await api("tools/folders");
    if (!all.length) return fill(panel, empty("folder", "No folders yet", "Choose your library's folder under Settings › Library."));
    const list = el("div");
    const show = () => {
      const shown = all.filter((folder) => fits(filter, folder.name, ...folder.matches.map((one) => one.title)));
      const usable = shown.filter((folder) => folder.isUsable);
      const others = shown.filter((folder) => !folder.isUsable);
      fill(
        list,
        !shown.length && el("p", null, "No folder has that in its name."),
        usable.length > 0 && grid("lines.rows", usable, row),
        others.length > 0 && [heading("Nothing to match yet", others.length), grid("lines.rows", others, unusable)],
      );
    };
    fill(panel, el("p.note", null, "Scans never change what you match by hand."), el("div.controls", null, filterField("Filter by folder or anime", filter, show)), list);
    show();
  };
}

// --- what nothing was found for ------------------------------------------------------------

function unmatched() {
  const chosen = new Set();
  const folder = ({ path, title, files }) =>
    el(
      "section",
      null,
      heading(
        title || "Without a title",
        null,
        word("link", "Match all…", () => match(files)),
        word("eyeOff", "Ignore", () => ignore(files)),
      ),
      el("p.note", null, `${plural(files.length, "file")} · ${path}`),
      chosenFiles(files, chosen),
    );
  return async (panel) => {
    const all = await api("tools/unmatched");
    const none = empty("link", "Everything is matched", "Every video in your library has an anime.");
    fill(panel, all.length ? grid("unmatched-folders", all, folder) : none);
  };
}

// --- missing episodes --------------------------------------------------------------------------

const QUALITIES = [["best", "Best"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["worst", "Smallest"]];

/** Downloads what's missing from where the anime is watched online. */
function downloadMissing({ media, gaps, newer, coming, gapsText, newerText }) {
  dialog(`Download ${media.title}`, (box, close) => {
    const wants = { gaps: true, newer: true };
    const [languages, plan] = [el("div"), el("div", null, el("i.spinner"))];
    let quality = "best";
    let found = null;
    let wanted = [];

    const queue = async () => {
      const { provider, mode } = found;
      const isDone = await attempt(
        () => api("downloads", { id: media.id, episodes: wanted, quality, provider, mode }),
        "Downloading " + plural(wanted.length, "episode"),
      );
      if (!isDone) return;
      close();
      dispatchEvent(new Event("changed"));
    };
    const start = filled("download", "Download", queue, { disabled: true });
    const show = () => {
      const there = (found.episodes || []).map((episode) => episode.number);
      const asked = (wants.gaps ? gaps : []).concat(wants.newer ? newer : []);
      const isComing = asked.filter((n) => coming.includes(n));
      const isNew = asked.filter((n) => !coming.includes(n));
      wanted = isNew.filter((n) => there.includes(n));
      const notThere = isNew.filter((n) => !there.includes(n));
      fill(
        plan,
        found.error && el("p", null, `${found.error} Choose what it is under Watch online on its page, then try again.`),
        isComing.length > 0 && el("p", null, `Already on their way: ${ranges(isComing)}.`),
        !found.error && notThere.length > 0 && el("p", null, `Not there: ${ranges(notThere)}. Look for torrents of them.`),
      );
      start.lastChild.textContent = "Download " + plural(wanted.length, "episode");
      start.disabled = !wanted.length;
    };
    const find = async (via) => {
      start.disabled = true;
      fill(plan, el("i.spinner"));
      try {
        found = await api(`online/${media.id}` + query(via));
        fill(languages, choices([["sub", "Subtitled"], ["dub", "Dubbed"]], found.mode, (mode) => find({ provider: found.provider, mode })));
        show();
      } catch (e) {
        fill(plan, el("p.bad", null, e.message));
      }
    };
    const part = (key, name, numbers, text) => {
      if (!numbers.length) return null;
      const input = el("input", { type: "checkbox", checked: true, "aria-label": name });
      input.addEventListener("change", () => {
        wants[key] = input.checked;
        if (found) show();
      });
      return el("div.line", null, el("label", null, input, nameAndFacts(name, text)));
    };
    box.append(
      el("p", null, "To your library, from where you watch it online."),
      languages,
      part("gaps", "Missing in between", gaps, gapsText) || "",
      part("newer", "Out since your last one", newer, newerText) || "",
      choices(QUALITIES, quality, (chosen) => (quality = chosen)),
      plan,
      el("footer", null, start, word(null, "Cancel", close)),
    );
    find({});
  });
}

function missing() {
  const line = (one) => {
    const { media, gaps, newer } = one;
    const first = gaps.concat(newer)[0];
    const facts = [
      gaps.length > 0 && `Missing ${one.gapsText}`,
      newer.length > 0 && `Out since your last one: ${one.newerText}`,
      one.coming.length > 0 && `Downloading ${one.coming.length}`,
    ];
    const torrents = () => go(`/anime/${media.id}?tab=torrents&episode=${first}`);
    const { hasOnline } = state.app;
    const row = el(
      "div.line",
      null,
      el("a", { href: address(media) }, picture(media.cover), nameAndFacts(media.title, facts.filter(Boolean).join(" · "))),
      hasOnline && word("download", "Download…", () => downloadMissing(one)),
      word("magnet", "Find torrents", torrents, { class: hasOnline ? "wide-only" : "" }),
    );
    onHold(row, (anchor) =>
      menu(anchor, [
        hasOnline && { icon: "download", label: "Download…", act: () => downloadMissing(one) },
        { icon: "magnet", label: "Find torrents", act: torrents },
        { icon: "info", label: "Anime page", act: () => go("/anime/" + media.id) },
      ]),
    );
    return row;
  };
  return async (panel) => {
    const all = await api("tools/missing");
    const none = empty("check", "Nothing missing", "No gaps, and nothing newer than what's here.");
    fill(panel, all.length ? grid("lines.rows", all, line) : none);
  };
}

// --- every file ------------------------------------------------------------------------------------

function files() {
  const filter = { text: "", kind: "" };
  const KINDS = [["main", "Episode"], ["special", "Special"], ["nc", "Extra"]];
  const edit = async (file, changes) => {
    if (await attempt(() => api("tools/edit", Object.assign({ path: file.path }, changes)))) Object.assign(file, changes);
  };
  const line = (file) => {
    const episode = field("Episode", file.episode, (value) => edit(file, { episode: Math.max(0, Math.round(Number(value)) || 0) }), {
      type: "number",
      min: 0,
      class: "short",
    });
    const facts = file.anime ? file.anime + (file.isLocked ? " · scans leave it" : "") : "Not matched";
    const words = nameAndFacts(file.name, facts, { class: file.anime ? "" : "unmatched" });
    return el(
      "div.line",
      { title: file.path },
      file.id ? el("a", { href: "#/anime/" + file.id }, words) : words,
      el("span.file-edit", null, select(KINDS, file.kind, (kind) => edit(file, { kind })), episode),
      file.id > 0 && iconButton("unlink", "Unmatch", () => unmatch([file])),
    );
  };
  return async (panel) => {
    const all = await api("tools/files");
    if (!all.length) return fill(panel, empty("play", "No files yet", "Scan your library, and its files are here."));
    const list = el("div");
    const show = () => {
      const shown = all.filter((file) => (!filter.kind || file.kind === filter.kind) && fits(filter, file.name, file.anime || ""));
      fill(list, el("p.note", null, plural(shown.length, "file")), grid("lines.rows", shown, line));
    };
    const kinds = [["", "All kinds"], ["main", "Episodes"], ["special", "Specials"], ["nc", "Extras"]];
    const choose = (kind) => {
      filter.kind = kind;
      show();
    };
    fill(panel, el("div.controls", null, filterField("Filter by file or anime", filter, show), select(kinds, filter.kind, choose)), list);
    show();
  };
}

function ignored() {
  const line = (file) =>
    el("div.line", { title: file.path }, nameAndFacts(file.name, file.folder), word("undo", "Restore", () => restore([file])));
  return async (panel) => {
    const all = await api("tools/ignored");
    const text = "Files you ignore aren't matched or shown. They stay on the disk.";
    if (!all.length) return fill(panel, empty("eyeOff", "No ignored files", text));
    fill(panel, el("div.controls", null, word("undo", "Restore all", () => restore(all))), grid("lines.rows", all, line));
  };
}

// --- the page ------------------------------------------------------------------------------------------

export async function tools(root, params, asked) {
  let tab = asked.get("tab") || "folders";
  /** Each keeps what's chosen and typed in it. */
  const parts = { folders: folders(), unmatched: unmatched(), missing: missing(), cleanup: cleanUp(), files: files(), ignored: ignored() };
  const panel = el("div.panel");
  const names = el("div");
  const bar = el("div.controls");

  const scan = (full) => () => attempt(() => api("library/scan", { full }), full ? "Matching everything again" : "Looking for new files");
  const showBar = () => {
    const isScanning = Boolean(state.status.scan);
    const disabled = isScanning || !state.app.hasFolders;
    fill(
      bar,
      word("folder", isScanning ? "Scanning…" : "Scan", scan(false), { disabled, title: "Look for new files" }),
      word("refresh", "Match everything again", scan(true), { disabled, title: "What you matched by hand stays" }),
    );
  };
  const choose = (chosen) => {
    tab = chosen;
    history.replaceState(null, "", "#/tools?tab=" + tab);
    dispatchEvent(new Event("moved"));
    fill(panel, loading());
    update();
  };
  const update = async () => {
    const mine = tab;
    const counts = await api("tools");
    showBar();
    fill(names, tabs(TABS.map(([id, name]) => [id, name, counts[id]]), tab, choose));
    const made = el("div");
    try {
      await (parts[mine] || parts.folders)(made);
    } catch (e) {
      fill(made, empty("info", "This couldn't be loaded", e.message, word("refresh", "Try again", update)));
    }
    // One that took long doesn't come over the next.
    if (mine === tab) fill(panel, made);
  };
  fill(root, el("div.content", null, el("h1", null, "Library tools"), bar, names, panel));
  await update();
  return { update };
}
