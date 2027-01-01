// Putting the library in order: what its files are matched to, what's missing
// of it, and what could go.

import {
  api, attempt, el, empty, field, fill, grid, icon, iconButton, loading, menu, onHold, plural, select,
  state, tabs, word,
} from "./ui.js";
import { cleanUp } from "./cleanup.js";
import { filterField, fits, folders, unmatched } from "./foldertools.js";
import { scan, scanAll } from "./library.js";
import { restore, unmatch } from "./match.js";
import { missing } from "./missing.js";

const TABS = [
  ["folders", "Folders & matches"],
  ["unmatched", "Unmatched"],
  ["missing", "Missing episodes"],
  ["cleanup", "Clean up"],
  ["files", "All files"],
  ["ignored", "Ignored"],
];

/** Every file, with what it's taken for to put right. */
function files() {
  const filter = { text: "", kind: "" };
  const KINDS = [["main", "Episode"], ["special", "Special"], ["nc", "OP/ED"]];
  const edit = async (file, changes) => {
    if (await attempt(() => api("tools/edit", Object.assign({ path: file.path }, changes)))) Object.assign(file, changes);
  };
  const line = (file) => {
    const change = (value) => edit(file, { episode: Math.max(0, Math.round(Number(value)) || 0) });
    return el(
      "div.any-file",
      null,
      el(
        "div",
        null,
        el("strong", { title: file.path }, file.name),
        file.id ? el("a", { href: "#/anime/" + file.id }, file.anime) : el("small.warning", null, "Unmatched"),
      ),
      file.isLocked && el("span.locked", { "data-tip": "Locked. Scans won't change it" }, icon("lock")),
      select(KINDS, file.kind, (kind) => edit(file, { kind }), { class: "boxed-small" }),
      el("label", null, "Ep", field(null, file.episode, change, { type: "number", min: 0, class: "boxed-small", "aria-label": "Episode" })),
      file.id > 0 && iconButton("unlink", "Unmatch", () => unmatch([file]), { class: "small" }),
    );
  };
  return async (panel) => {
    const all = await api("tools/files");
    const count = el("p.hint");
    const list = el("div");
    const show = () => {
      const shown = all.filter((file) => (!filter.kind || file.kind === filter.kind) && fits(filter, file.name, file.anime || ""));
      count.textContent = plural(shown.length, "file");
      fill(list, shown.length > 0 && grid("card.any-files", shown, line));
    };
    const kinds = [["", "All kinds"], ["main", "Episodes"], ["special", "Specials"], ["nc", "OP / ED"]];
    const choose = (kind) => {
      filter.kind = kind;
      show();
    };
    fill(panel, el("div.finds.whole", null, filterField("Filter by file or anime…", filter, show), select(kinds, filter.kind, choose)), count, list);
    show();
  };
}

function ignored() {
  const line = (file) => {
    const back = () => restore([file]);
    const row = el(
      "div.one-file.loose",
      { title: file.path },
      icon("fileVideo"),
      el("span", null, file.name),
      word(null, "Restore", back, { class: "tiny quiet" }),
    );
    onHold(row, (at) => menu(at, [{ icon: "undo", label: "Restore", act: back }]));
    return row;
  };
  return async (panel) => {
    const all = await api("tools/ignored");
    if (!all.length) return fill(panel, empty("eyeOff", "No ignored files", "Ignored files aren't matched or shown."));
    fill(panel, word("undo", "Restore all", () => restore(all), { class: "small" }), grid("card.inside-files.ignored-files", all, line));
  };
}

export async function tools(root, params, asked) {
  let tab = asked.get("tab");
  /** Each keeps what's chosen and typed in it. */
  const parts = { folders: folders(), unmatched: unmatched(), missing: missing(), cleanup: cleanUp(), files: files(), ignored: ignored() };
  if (!parts[tab]) tab = "folders";
  const panel = el("div.panel");
  const names = el("div");
  const buttons = el("div.buttons");

  const showButtons = () => {
    const disabled = Boolean(state.status.scan) || !state.app.hasFolders;
    fill(
      buttons,
      iconButton("folderSync", "Scan for new files", scan, { disabled }),
      iconButton("refresh", "Re-match everything", scanAll, { disabled }),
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
    showButtons();
    fill(names, tabs(TABS.map(([id, name]) => [id, name, counts[id]]), tab, choose));
    const made = el("div");
    try {
      await parts[mine](made);
    } catch (e) {
      fill(made, empty("alert", "This couldn't be loaded", e.message, word("refresh", "Try again", update)));
    }
    // One that took long doesn't come over the next.
    if (mine === tab) fill(panel, made);
  };
  fill(root, el("div.content.library-tools", null, el("header.title", null, el("h1", null, "Library tools"), buttons), names, panel));
  await update();
  return { update };
}
