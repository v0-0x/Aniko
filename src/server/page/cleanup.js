// Making room in the library: watched episodes, second copies, and the trash.
// What's on the disk is only moved by someone at the computer itself.

import {
  ago, api, attempt, dialog, el, empty, fill, filled, go, grid, heading, plural, ranges, select, size, state, toast,
  word,
} from "./ui.js";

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

const putAway = (files) => move(() => api("trash", { paths: paths(files) }), (done) => `${plural(done, "file")} moved to the trash`);

/** How much the library takes, and how full its drive is. */
function space({ size: bytes, drive, trash }) {
  const text = [
    `Your library takes ${size(bytes)}.`,
    trash.length > 0 && `The trash takes another ${size(total(trash))}.`,
    drive && `${size(drive.free)} of ${size(drive.total)} is free on its drive.`,
  ];
  const used = drive ? 1 - drive.free / drive.total : 0;
  const color = used > 0.95 ? "var(--bad)" : used > 0.85 ? "#f59e0b" : null;
  return el(
    "div.space",
    null,
    el("p", null, text.filter(Boolean).join(" ")),
    drive && el("span.progress", null, el("u", { style: { width: used * 100 + "%", background: color } })),
  );
}

/** A row that's ticked as a whole. */
function ticked(isOn, name, facts, bytes, onchange) {
  if (!state.app.isHere) {
    return el("div.line", null, el("span", null, el("strong", null, name), el("em", null, facts)), el("em", null, size(bytes)));
  }
  const input = el("input", { type: "checkbox", checked: isOn, "aria-label": name });
  input.addEventListener("change", () => onchange(input.checked));
  return el(
    "div.line",
    null,
    el("label", null, input, el("span", null, el("strong", null, name), el("em", null, facts))),
    el("em", null, size(bytes)),
  );
}

export function cleanUp() {
  let age = 30;
  /** The anime and the files that are ticked. */
  const [anime, copies] = [new Set(), new Set()];

  const mark = (set, key, show) => (isOn) => {
    if (isOn) set.add(key);
    else set.delete(key);
    show();
  };
  const mover = (files, done) => {
    const label = files.length ? `Move ${plural(files.length, "file")} (${size(total(files))}) to the trash` : "Move to the trash";
    const act = () => {
      done();
      putAway(files);
    };
    return word("trash", label, act, { disabled: !files.length });
  };

  function watched(all) {
    const box = el("section");
    const show = () => {
      const before = Date.now() / 1000 - age * DAY;
      const isOld = (file) => !age || (file.at != null && file.at < before);
      const groups = all
        .map((one) => Object.assign({}, one, { files: one.files.filter(isOld) }))
        .filter((one) => one.files.length);
      const line = ({ id, title, files }) => {
        const episodes = Array.from(new Set(files.map((file) => file.episode)));
        const facts = [`${episodes.length === 1 ? "Episode" : "Episodes"} ${ranges(episodes)}`, files.length > episodes.length && plural(files.length, "file")];
        return ticked(anime.has(id), title, facts.filter(Boolean).join(" · "), total(files), mark(anime, id, showButtons));
      };
      const buttons = el("div.controls");
      const showButtons = () => {
        const chosen = [].concat(...groups.filter((one) => anime.has(one.id)).map((one) => one.files));
        const hasAll = groups.every((one) => anime.has(one.id));
        const chooseAll = () => {
          anime.clear();
          if (!hasAll) groups.forEach((one) => anime.add(one.id));
          show();
        };
        fill(buttons, mover(chosen, () => anime.clear()), word(null, hasAll ? "Select none" : "Select all", chooseAll));
      };
      const choose = (days) => {
        age = days;
        anime.clear();
        show();
      };
      fill(
        box,
        heading("Watched episodes"),
        el("div.controls", null, el("span", null, "Watched"), select(AGES, age, choose)),
        groups.length ? grid("lines.rows", groups, line) : el("p", null, "None in your library."),
        groups.length > 0 && state.app.isHere && buttons,
      );
      if (groups.length) showButtons();
    };
    show();
    return box;
  }

  function twice(all) {
    const box = el("section");
    const files = [].concat(...all.map((one) => one.files.map((file) => ({ one, file }))));
    const show = () => {
      const buttons = el("div.controls");
      const showButtons = () => {
        const chosen = files.map(({ file }) => file).filter((file) => copies.has(file.path));
        const chooseAll = () => {
          copies.clear();
          // The biggest comes first.
          all.forEach((one) => one.files.slice(1).forEach((file) => copies.add(file.path)));
          show();
        };
        fill(buttons, mover(chosen, () => copies.clear()), word(null, "Select all but the biggest of each", chooseAll));
      };
      const line = ({ one, file }) => {
        const facts = [one.title, `Episode ${one.episode}`, file.resolution].filter(Boolean).join(" · ");
        return ticked(copies.has(file.path), file.name, facts, file.size, mark(copies, file.path, showButtons));
      };
      fill(box, heading("Episodes there twice", all.length), grid("lines.rows", files, line), state.app.isHere && buttons);
      showButtons();
    };
    show();
    return box;
  }

  function trash(items) {
    const { isHere } = state.app;
    if (!items.length) {
      const text = "What you put away stays here for 30 days, or until you empty it.";
      return [heading("Trash"), empty("trash", "The trash is empty", text)];
    }
    const bytes = size(total(items));
    const ask = () =>
      dialog("Empty the trash?", (box, close) => {
        const act = () => {
          close();
          move(() => api("trash", undefined, "DELETE"), (done, freed) => `Deleted: ${size(freed)} freed`);
        };
        box.append(
          el("p", null, `${plural(items.length, "file")} (${bytes}) will be deleted. That can't be undone.`),
          el("footer", null, filled("trash", "Delete", act), word(null, "Keep them", close)),
        );
      });
    const back = (file) => move(() => api("trash/restore", { paths: [file.path] }), (done) => `${plural(done, "file")} back in the library`);
    const line = (file) =>
      el(
        "div.line",
        { title: file.path },
        el("span", null, el("strong", null, file.name), el("em", null, `${size(file.size)} · ${ago(file.at)}`)),
        word(null, "Open anime", () => go("/anime/" + file.id), { class: "wide-only" }),
        isHere && word("undo", "Put back", () => back(file)),
      );
    return [
      heading("Trash", items.length, isHere && word("trash", `Empty the trash (${bytes})`, ask)),
      el("p.note", null, "Files stay here for 30 days, or until you empty it."),
      grid("lines.rows", items, line),
    ];
  }

  return async (panel) => {
    const all = await api("tools/cleanup");
    fill(
      panel,
      space(all),
      !state.app.isHere && el("p.note", null, "Files are only moved to the trash on the computer Sabiko runs on."),
      watched(all.watched),
      all.copies.length > 0 && twice(all.copies),
      trash(all.trash),
    );
  };
}
