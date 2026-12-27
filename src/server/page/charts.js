// Numbers as they're shown on the pages about them: tiles, bars and columns.

import { el } from "./ui.js";

export const many = (n) => Math.round(n).toLocaleString("en-US");

/** Minutes in words: "3 h 20 min". */
export function duration(minutes) {
  const [hours, rest] = [Math.floor(minutes / 60), Math.round(minutes % 60)];
  if (!hours) return `${rest} min`;
  return rest ? `${many(hours)} h ${rest} min` : `${many(hours)} h`;
}

/** Each a card: `[[value, name, about], …]`. */
export function tiles(all) {
  return el(
    "div.tiles",
    null,
    all.map(([value, name, about]) => el("div.card", null, el("strong", null, value), el("b", null, name), about && el("small", null, about))),
  );
}

/** A heading with what it counts in small, at the end of its line or right
 * after it. */
export const counted = (name, note) => el("h2", null, el("span", null, name), el("hr"), el("small", null, note));
export const noted = (name, note) => el("h2", null, el("span", null, name), note && el("small", null, note));

/**
 * One column of a chart, `share` of 1 high. What it says shows over it under
 * the pointer, and where the keyboard or a remote is; `most` is over the
 * highest until then.
 */
export function column({ share, says, facts, most }, i, all) {
  const place = i < 2 ? "at-start" : i > all.length - 3 ? "at-end" : "";
  const height = share * 100 + "%";
  return el(
    "button",
    { type: "button", "aria-label": `${facts.join(", ")}: ${says}` },
    el("i", { style: { height } }),
    most && el("em", { style: { bottom: height } }, most),
    el("span", { class: place, style: { bottom: height } }, el("b", null, says), facts.join(" · ")),
  );
}

/** Bars after their names: `[[name, count, address], …]`, the most first. */
export function bars(all) {
  const most = Math.max(1, ...all.map(([, count]) => count));
  const line = ([name, count, address]) =>
    el(
      address ? "a" : "div",
      { href: address, title: `${name}: ${many(count)} anime` },
      el("span", null, name),
      el("i", { style: { width: (count / most) * 85 + "%" } }),
      el("em", null, many(count)),
    );
  return el("div.bars", null, all.map(line));
}

/** The first of a row's cells says what it's about, the rest are numbers. */
export function table(head, rows) {
  const cells = (row, what) => el("tr", null, row.map((cell) => el(what, null, String(cell))));
  return el("table", null, head && el("thead", null, cells(head, "th")), el("tbody", null, rows.map((row) => cells(row, "td"))));
}
