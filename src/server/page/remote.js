// The arrow keys of a TV's remote, or of a keyboard in menus: they go to
// what's nearest that way.

import { closeLast, state, topmost } from "./ui.js";
import { app } from "./shell.js";

const WAYS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
const CAN = "a[href], button, input, [tabindex='0']";
/** What has another way to it stays out of the remote's. */
const SKIPS = "[tabindex='-1']";
/** What TVs send for their back button: Samsung, LG and others. */
const BACK = [10009, 461];

function findTv() {
  if (app) return app.isTv();
  const asked = new URLSearchParams(location.search).get("tv");
  if (asked) localStorage.setItem("tv", asked);
  const kept = localStorage.getItem("tv");
  if (kept) return kept === "1";
  return /SMART-TV|SmartTV|Tizen|Web0S|WebOS|BRAVIA|GoogleTV|Android TV|AFT[A-Z]|CrKey|HbbTV|NetCast/i.test(navigator.userAgent);
}

function canBeSeen(node) {
  return !node.disabled && node.getClientRects().length > 0 && getComputedStyle(node).visibility !== "hidden";
}

/** How far `to` is from `from` that way; `Infinity` if it's another way. */
function distance(from, to, [x, y]) {
  const [low, high, side, end] = x ? ["left", "right", "top", "bottom"] : ["top", "bottom", "left", "right"];
  const isOn = x + y > 0;
  const along = isOn ? to[low] - from[high] : from[low] - to[high];
  const middle = (r, a, b) => (r[a] + r[b]) / 2;
  const isThatWay = isOn
    ? middle(to, low, high) > middle(from, low, high) + 1
    : middle(to, low, high) < middle(from, low, high) - 1;
  if (!isThatWay || along < -Math.min(from[high] - from[low], to[high] - to[low]) / 2) return Infinity;
  const across = Math.max(0, to[side] - from[end], from[side] - to[end]);
  // Sideways only along the same line.
  if (x && across > 0) return Infinity;
  // Down from something wide is to what's below its start.
  const offset = y ? Math.abs(to[side] - from[side]) : Math.abs(middle(to, side, end) - middle(from, side, end));
  return Math.max(0, along) + across * 0.6 + offset * 0.1;
}

/** Goes to what's next that way. Gives whether there was something. */
export function move(key, scope) {
  const way = WAYS[key];
  const inside = scope || topmost() || document;
  const all = Array.from(inside.querySelectorAll(CAN)).filter((node) => !node.matches(SKIPS) && canBeSeen(node));
  const at = document.activeElement;
  let next = null;
  if (!all.includes(at)) {
    // The page's own things before the bar's, and what it's for first.
    const own = all.filter((n) => {
      const { top, bottom } = n.getBoundingClientRect();
      return n.closest("main, .menu, .dialog") && bottom > 0 && top < innerHeight;
    });
    next = own.find((n) => n.classList.contains("filled")) || own.find((n) => n.matches(".episode, .poster")) || own[0] || all[0];
  } else {
    const from = at.getBoundingClientRect();
    let best = Infinity;
    all.forEach((node) => {
      if (node === at) return;
      const far = distance(from, node.getBoundingClientRect(), way);
      if (far < best) [best, next] = [far, node];
    });
  }
  if (!next) return false;
  next.focus({ preventScroll: true });
  next.scrollIntoView({ block: "center", inline: "nearest", behavior: document.body.classList.contains("calm") ? "auto" : "smooth" });
  return true;
}

function isInText(at, key) {
  if (at.tagName !== "INPUT" || /^(checkbox|button)$/.test(at.type)) return false;
  if (at.type === "range") return key === "ArrowLeft" || key === "ArrowRight";
  if (key === "ArrowUp" || key === "ArrowDown") return at.type === "number" && !state.isTv;
  const { selectionStart, value } = at;
  if (selectionStart == null) return true;
  return key === "ArrowLeft" ? selectionStart > 0 : selectionStart < value.length;
}

export function startRemote() {
  state.isTv = findTv();
  document.body.classList.toggle("tv", state.isTv);
  addEventListener("keydown", (e) => {
    const isBack = BACK.includes(e.keyCode) || e.key === "GoBack" || e.key === "BrowserBack";
    if (isBack || ((app || state.isTv) && e.key === "Escape")) {
      e.preventDefault();
      if (!closeLast() && location.hash.length > 2) history.back();
      return;
    }
    // A remote has no space bar for switches.
    if (e.key === "Enter" && e.target.type === "checkbox") return e.target.click();
    if (!WAYS[e.key] || e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey) return;
    if (!state.isTv && !topmost()) return;
    if (isInText(document.activeElement, e.key)) return;
    e.preventDefault();
    if (!move(e.key) && !topmost()) scrollBy({ top: WAYS[e.key][1] * innerHeight * 0.4, behavior: "smooth" });
  });
}
