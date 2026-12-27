// The art at the top of a page, with one of a few things to choose over it.

import { el, fill, iconButton, picture, state } from "./ui.js";

const MOST_MARKS = 8;

/**
 * `words` makes what's said about an item. With `seconds`, the next one comes
 * by itself, but not while it's pointed at or has the keyboard.
 */
export function banner(items, words, seconds) {
  const box = el("div.banner", { class: seconds ? "" : "high" });
  let shown = 0;
  let soon = 0;
  const show = (index) => {
    shown = (index + items.length) % items.length;
    const item = items[shown];
    const marks = items
      .slice(0, MOST_MARKS)
      .map((_, i) => el("button.mark", { class: i === shown ? "on" : "", "aria-label": `Show ${i + 1}`, tabindex: "-1", onclick: () => show(i) }));
    const at = document.activeElement;
    const had = box.contains(at) && at.dataset.is;
    fill(
      box,
      picture((item.media || item).banner || item.image || (item.media || item).cover),
      el("i.shade"),
      el("div.words", null, words(item, shown)),
      items.length > 1 &&
        el(
          "div.marks",
          null,
          marks,
          iconButton("chevronLeft", "Previous", () => show(shown - 1), { class: "round glass", "data-is": "previous", tabindex: state.isTv ? "-1" : null }),
          iconButton("chevronRight", "Next", () => show(shown + 1), { class: "round glass", "data-is": "next", tabindex: state.isTv ? "-1" : null }),
        ),
    );
    const next = had && box.querySelector(`[data-is=${had}]`);
    if (next) next.focus({ preventScroll: true });
  };
  show(0);
  // One that's only passed by doesn't change the picture.
  box.showSoon = (index) => {
    clearTimeout(soon);
    soon = setTimeout(() => index !== shown && show(index), 350);
  };
  const turn = () => {
    if (!box.isConnected) return;
    const isHeld = box.matches(":hover") || box.contains(document.activeElement) || document.hidden;
    if (!isHeld) show(shown + 1);
    setTimeout(turn, seconds * 1000);
  };
  if (seconds && items.length > 1 && !state.app.reducesMotion) setTimeout(turn, seconds * 1000);
  return box;
}
