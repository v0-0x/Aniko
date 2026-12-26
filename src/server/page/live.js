// Parts of pages that look again by themselves.

import { fill } from "./ui.js";

/** Asks again every `seconds` while the page is open. */
export function polled(update, seconds) {
  let isOpen = true;
  repeat(() => isOpen, update, seconds);
  return { update, leave: () => (isOpen = false) };
}

/** The same for as long as `node` is on the page. */
export const whileShown = (node, update, seconds) => repeat(() => node.isConnected, update, seconds);

function repeat(goesOn, update, seconds) {
  const again = async () => {
    if (!goesOn()) return;
    if (!document.hidden) await update().catch(() => {});
    if (goesOn()) setTimeout(again, seconds * 1000);
  };
  setTimeout(again, seconds * 1000);
}

/** What has the keyboard keeps it: these parts are drawn all the time. */
export function redraw(root, ...parts) {
  const at = document.activeElement;
  const all = () => Array.from(root.querySelectorAll("a, button, input"));
  const index = root.contains(at) ? all().indexOf(at) : -1;
  // Not while something's being typed.
  if (index >= 0 && at.tagName === "INPUT" && at.type === "text") return;
  fill(root, ...parts);
  const next = index >= 0 && all()[index];
  if (next) next.focus({ preventScroll: true });
}
