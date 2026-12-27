// Making room in the library: watched episodes, second copies, and the trash.
// What's on the disk is only moved by someone at the computer itself.

import {
  ago, api, attempt, confirm, el, fill, grid, icon, menu, onHold, plural, ranges, select, size, state,
  toast, word,
} from "./ui.js";
import { tick } from "./foldertools.js";

const DAY = 86400;

/** How long ago it was watched, in days. */
const AGES = [
  [7, "over a week ago"],
  [30, "over a month ago"],
  [90, "over 3 months ago"],
  [365, "over a year ago"],
  [0, "any time"],
];

const total = (files) => files.reduce((all, file) => all + file.size, 0);
const paths = (files) => files.map((file) => file.path);

/** Does something with files, and says what became of them. */
async function move(act, describe) {
  await attempt(async () => {
    const { done, bytes, failed, error } = await act();
    if (done > 0) toast(describe(done, bytes));
    if (error) toast(failed > 1 ? `${error} And ${plural(failed - 1, "other")}.` : error, true);
  });
  dispatchEvent(new Event("changed"));
}

const putAway = (files) => move(() => api("trash", { paths: paths(files) }), (done) => `${plural(done, "file")} moved to Aniko's trash`);

/** How much the library takes, and how full its drive is. */
function space({ size: bytes, drive, trash }) {
  const used = drive ? 1 - drive.free / drive.total : 0;
  const tone = used > 0.95 ? "bad" : used > 0.85 ? "warning" : "";
  return el(
    "section.card.space",
    null,
    el("div", null, el("b", null, icon("folder"), `Library: ${size(bytes)}`), drive && el("em", null, `${size(drive.free)} free of ${size(drive.total)} on its drive`)),
    drive && el("span.meter", { class: tone, role: "meter", "aria-label": "Drive space used", "aria-valuenow": Math.round(used * 100) }, el("u", { style: { width: used * 100 + "%" } })),
    trash.length > 0 && el("small", null, `Aniko's trash takes ${size(total(trash))} of it.`),
  );
}

/** What a part is about, and what's at the end of its row. */
const head = (symbol, title, text, ...more) =>
  el("header", null, el("div", null, el("h3", null, symbol && icon(symbol), title), el("p", null, text)), more);

/** Puts the files that are ticked away. */
function mover(files, done) {
  const label = files.length ? `Move ${plural(files.length, "file")} (${size(total(files))}) to the trash` : "Move to the trash";
  const act = () => {
    done();
    putAway(files);
  };
  return word("trash", label, act, { class: "small", disabled: !files.length });
}

/** Episodes watched a while ago, each anime's put away together. */
function watched(all, chosen) {
  let age = 30;
  const box = el("section.clean");
  const show = () => {
    const before = Date.now() / 1000 - age * DAY;
    const isOld = (file) => !age || (file.at != null && file.at < before);
    const groups = all
      .map((one) => Object.assign({}, one, { files: one.files.filter(isOld) }))
      .filter((one) => one.files.length);
    const buttons = el("div.buttons");
    const showButtons = () => {
      const files = [].concat(...groups.filter((one) => chosen.has(one.id)).map((one) => one.files));
      const hasAll = groups.every((one) => chosen.has(one.id));
      const chooseAll = () => {
        chosen.clear();
        if (!hasAll) groups.forEach((one) => chosen.add(one.id));
        show();
      };
      fill(buttons, word(null, hasAll ? "Select none" : "Select all", chooseAll, { class: "small quiet" }), mover(files, () => chosen.clear()));
    };
    const line = ({ id, title, files }) => {
      const episodes = Array.from(new Set(files.map((file) => file.episode)));
      const more = files.length > episodes.length ? ` (${files.length} files)` : "";
      return el(
        "label.group-of-files",
        null,
        tick(chosen, id, title, showButtons, { disabled: !state.app.isHere }),
        el("span", null, el("a", { href: "#/anime/" + id }, title), el("small", null, `${episodes.length === 1 ? "Episode" : "Episodes"} ${ranges(episodes)}${more}`)),
        el("em", null, size(total(files))),
      );
    };
    const choose = (days) => {
      age = days;
      chosen.clear();
      show();
    };
    const [, when] = AGES.find(([days]) => days === age);
    fill(
      box,
      head(null, "Watched episodes", "Watched to the end here, or marked watched on your list.", el("div.since", null, "Watched", select(AGES, age, choose))),
      groups.length ? grid("card.split", groups, line) : el("p.card.none-of-it", null, `No episodes watched ${when} are in the library.`),
      groups.length > 0 && state.app.isHere && buttons,
    );
    if (groups.length) showButtons();
  };
  show();
  return box;
}

/** Episodes that are there more than once: the copies to put away are ticked. */
function twice(all, chosen) {
  const box = el("section.clean");
  const files = [].concat(...all.map((one) => one.files));
  const show = () => {
    const buttons = el("div.buttons");
    const showButtons = () => {
      const chooseAll = () => {
        chosen.clear();
        // The biggest comes first.
        all.forEach((one) => one.files.slice(1).forEach((file) => chosen.add(file.path)));
        show();
      };
      fill(
        buttons,
        word(null, "Select all but the biggest of each", chooseAll, { class: "small quiet" }),
        mover(files.filter((file) => chosen.has(file.path)), () => chosen.clear()),
      );
    };
    const copy = (file) =>
      el(
        "label",
        { title: file.path },
        tick(chosen, file.path, file.name, showButtons, { disabled: !state.app.isHere }),
        el("span", null, file.name),
        el("small", null, [file.resolution, size(file.size)].filter(Boolean).join(" · ")),
      );
    const line = (one) => el("div.copies", null, el("p", null, `${one.title} · Episode ${one.episode}`), one.files.map(copy));
    fill(box, head("copy", "Episodes there twice", "Pick the copies to put away."), grid("card.split", all, line), state.app.isHere && buttons);
    showButtons();
  };
  show();
  return box;
}

/** What was put away: back in the library, or deleted for good. */
function trash(items) {
  const { isHere } = state.app;
  const bytes = size(total(items));
  const deleteAll = () => move(() => api("trash", undefined, "DELETE"), (done, freed) => `Deleted: ${size(freed)} freed`);
  const ask = () =>
    confirm("Empty the trash?", `Delete the ${plural(items.length, "file")} for good? This frees ${bytes} and can't be undone.`, "Delete", deleteAll);
  const line = (file) => {
    const back = () => move(() => api("trash/restore", { paths: [file.path] }), () => "It's back in the library");
    const row = el(
      "div.one-file.loose",
      { title: file.path },
      el("span", null, file.name),
      el("small", null, `${size(file.size)} · ${ago(file.at)}`),
      isHere && word("undo", "Put back", back, { class: "tiny quiet" }),
    );
    if (isHere) onHold(row, (at) => menu(at, [{ icon: "undo", label: "Put back", act: back }]));
    return row;
  };
  return el(
    "section.clean",
    null,
    head(
      "trash",
      "Aniko's trash",
      "Files stay here for 30 days, or until you empty it.",
      isHere && items.length > 0 && word(null, `Empty the trash (${bytes})`, ask, { class: "small danger" }),
    ),
    items.length ? grid("card.inside-files", items, line) : el("p.card.none-of-it", null, "The trash is empty."),
  );
}

export function cleanUp() {
  /** The anime and the files that are ticked. */
  const [anime, copies] = [new Set(), new Set()];
  return async (panel) => {
    const all = await api("tools/cleanup");
    fill(
      panel,
      space(all),
      !state.app.isHere && el("p.only-here", null, "Files can only be put away on the computer Aniko runs on."),
      watched(all.watched, anime),
      all.copies.length > 0 && twice(all.copies, copies),
      trash(all.trash),
    );
  };
}
