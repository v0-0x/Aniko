// What every part of the page is made with: elements, what's asked of the
// server, menus and dialogs, and how things are written.

import icons from "./icons.js";

/** What the server says of itself (`app`) and of what goes on (`status`). */
export const state = { app: null, status: {}, isTv: false };

// --- elements ---------------------------------------------------------------

/**
 * An element: `el("button.word", { onclick }, "Play")`. What's `null`,
 * `false` or `undefined` is left out.
 */
export function el(what, props, ...children) {
  const [tag, ...classes] = what.split(".");
  const node = document.createElement(tag);
  if (classes.length) node.className = classes.join(" ");
  if (tag === "button") node.type = "button";
  const all = props || {};
  Object.keys(all).forEach((name) => {
    const value = all[name];
    if (value == null || value === false) return;
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (name === "class") node.className += " " + value;
    else if (name === "style") Object.assign(node.style, value);
    else if (["value", "checked", "disabled", "muted"].includes(name)) node[name] = value;
    else node.setAttribute(name, value === true ? "" : value);
  });
  add(node, children);
  return node;
}

export function add(node, children) {
  children.forEach((child) => {
    if (Array.isArray(child)) add(node, child);
    else if (child != null && child !== false) node.append(child);
  });
  return node;
}

export function fill(node, ...children) {
  node.textContent = "";
  return add(node, children);
}

/** An SVG with this inside. */
export function drawing(view, inside, names) {
  const box = document.createElement("div");
  box.innerHTML = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${view}" class="${names}" aria-hidden="true">${inside}</svg>`;
  return box.firstChild;
}

/** The symbols that are filled in: a font has only their lines. */
const FILLED = {
  pause: "M15 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM6 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z",
  skip: "M12 6a2 2 0 0 1 3.414-1.414l6 6a2 2 0 0 1 0 2.828l-6 6A2 2 0 0 1 12 18zM2 6a2 2 0 0 1 3.414-1.414l6 6a2 2 0 0 1 0 2.828l-6 6A2 2 0 0 1 2 18z",
  heart: "M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5",
  play: "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z",
  star: "M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z",
};

export const filledIcon = (name) => drawing("0 0 24 24", `<path d="${FILLED[name]}"/>`, "icon");

export function icon(name) {
  return el("i.icon", { "aria-hidden": "true" }, icons[name] || "");
}

/** A button that's only a word, with a symbol before it if there's one. */
export function word(symbol, label, onclick, props) {
  return el("button.word", Object.assign({ onclick }, props), symbol && icon(symbol), label);
}

/** The one button of a page that's filled. */
export function filled(symbol, label, onclick, props) {
  const sign = symbol && (FILLED[symbol] ? filledIcon(symbol) : icon(symbol));
  return el("button.filled", Object.assign({ onclick }, props), sign, label);
}

/** One of several to choose from. */
export function chip(label, isOn, onclick, count) {
  const props = { class: isOn ? "chip on" : "chip", "aria-pressed": String(isOn) };
  return word(null, [label, count != null && el("small", null, String(count))], onclick, props);
}

export function iconButton(symbol, label, onclick, props) {
  const names = { onclick, title: label, "aria-label": label };
  return el("button.symbol", Object.assign(names, props), icon(symbol));
}

export function heading(text, count, ...more) {
  return el("h2", null, el("span", null, text), el("hr"), count != null && el("small", null, String(count)), more);
}

export function empty(symbol, title, text, ...more) {
  return el("div.empty", null, icon(symbol), el("h3", null, title), text && el("p", null, text), more);
}

export function loading() {
  return el("div.loading", null, el("i.spinner"));
}

/** A picture from anywhere, kept on the computer. It fades in. */
export function picture(url, props) {
  if (!url) return el("span.picture", props);
  const isHere = address(url) === url;
  const image = el("img.picture", Object.assign({ alt: "", decoding: "async" }, props));
  image.loading = "lazy";
  image.addEventListener("load", () => image.classList.add("shown"));
  image.addEventListener("error", () => {
    // Sites may give it to a browser and not to a program.
    if (!isHere && !image.src.startsWith("https://")) image.src = url.replace(/^http:/, "https:");
    else if (image.isConnected) image.replaceWith(el("span.picture", props));
  });
  image.src = address(url);
  return image;
}

export function address(url) {
  return /^(\/|data:image\/)/.test(url) ? url : "/api/picture?url=" + encodeURIComponent(url);
}

/** Many at a time only once they're scrolled to: some lists have thousands. */
export function grid(kind, items, make) {
  const STEP = 60;
  const box = el("div." + kind);
  let shown = 0;
  const more = () => {
    items.slice(shown, shown + STEP).forEach((item, i) => box.append(make(item, shown + i)));
    shown += STEP;
  };
  more();
  if (shown < items.length) {
    const end = el("div.end");
    box.append(end);
    const watch = new IntersectionObserver(
      (seen) => {
        if (!seen.some((s) => s.isIntersecting)) return;
        end.remove();
        more();
        if (shown < items.length) box.append(end);
        else watch.disconnect();
      },
      { rootMargin: "1200px" },
    );
    watch.observe(end);
  }
  return box;
}

// --- the server ----------------------------------------------------------------

export class Refused extends Error {
  constructor(text, status) {
    super(text);
    this.status = status;
  }
}

/** Asks the server for something; with a `body`, to do something. */
export async function api(path, body, method) {
  const isChange = body !== undefined || method;
  const options = { method: method || (isChange ? "POST" : "GET") };
  if (isChange) {
    options.headers = { "Content-Type": "application/json" };
    if (options.method !== "DELETE") options.body = JSON.stringify(body === undefined ? null : body);
  }
  let answer;
  try {
    answer = await fetch("/api/" + path, options);
  } catch (e) {
    throw new Refused("Aniko can't be reached. Is it still running?", 0);
  }
  const text = await answer.text();
  let said = null;
  try {
    said = JSON.parse(text);
  } catch (e) {
    if (answer.ok) throw new Refused("Aniko answered something odd.", answer.status);
  }
  if (answer.ok) return said;
  if (said && said.needsPassword) dispatchEvent(new Event("locked"));
  throw new Refused((said && said.error) || text || "That didn't work.", answer.status);
}

/** Does something, and says so if it goes wrong. Gives whether it went well. */
export async function attempt(act, done) {
  try {
    await act();
    if (done) toast(done);
    return true;
  } catch (e) {
    toast(e.message, true);
    return false;
  }
}

/** `{ a: 1, b: null }` as `?a=1`. */
export function query(values) {
  const parts = Object.keys(values)
    .filter((name) => values[name] != null && values[name] !== "")
    .map((name) => name + "=" + encodeURIComponent(values[name]));
  return parts.length ? "?" + parts.join("&") : "";
}

export function go(path) {
  location.hash = "#" + path;
}

// --- over the page ---------------------------------------------------------------

/** Muted, only what went wrong shows, and what `isAlwaysShown`. */
export function toast(text, isBad, isAlwaysShown) {
  const isMuted = state.app && state.app.mutesNotices;
  if (isMuted && !isBad && !isAlwaysShown) return;
  show(text, isBad, null, isBad ? 8000 : 4000);
}

/** Says something, with a button for a while: to undo it, most often. */
export function offer(text, label, act) {
  show(text, false, { label, act }, 12000);
}

const MOST_TOASTS = 3;

function show(text, isBad, answer, lasts) {
  let all = document.querySelector(".toasts");
  if (!all) document.body.append((all = el("div.toasts", { role: "status" })));
  const one = el("div.toast", { class: isBad ? "bad" : "" }, icon(isBad ? "wrong" : "done"), el("span", null, text));
  const accept = () => {
    one.remove();
    answer.act();
  };
  if (answer) one.append(el("button.answer", { onclick: accept }, answer.label));
  one.append(el("button.shut", { "aria-label": "Close", tabindex: "-1", onclick: () => one.remove() }, icon("close")));
  // Said again, it stays longer instead of being there twice.
  Array.from(all.children).filter((old) => old.textContent === one.textContent).forEach((old) => old.remove());
  all.prepend(one);
  Array.from(all.children).slice(MOST_TOASTS).forEach((old) => old.remove());
  setTimeout(() => one.remove(), lasts);
}

const open = [];

/** Whatever is open over the page closes, the last first. */
export function closeLast() {
  const last = open[open.length - 1];
  if (last) last.close();
  return Boolean(last);
}

export function closeAll() {
  while (closeLast());
}

/** What arrow keys stay in: the topmost of what's open. */
export function topmost() {
  const last = open[open.length - 1];
  return last && last.box;
}

function overlay(box, back, onclose) {
  const before = document.activeElement;
  const one = {
    box,
    close: () => {
      const at = open.indexOf(one);
      if (at < 0) return;
      open.splice(at, 1);
      back.remove();
      if (onclose) onclose();
      if (before && before.isConnected) before.focus({ preventScroll: true });
    },
  };
  open.push(one);
  back.addEventListener("click", (e) => e.target === back && one.close());
  // In full screen only what's in that is seen.
  (document.fullscreenElement || document.body).append(back);
  return one.close;
}

/**
 * `make` gets what's inside of the dialog and how to close it. `named` is its
 * title, or that and a sentence about it. With `kind` it's another size: the
 * name of one, or how wide it is.
 */
export function dialog(named, make, onclose, kind) {
  const [title, about] = [].concat(named);
  const box = el("div.dialog", { role: "dialog", "aria-modal": "true", "aria-label": title });
  if (typeof kind === "number") box.style.width = kind + "px";
  else if (kind) box.classList.add(kind);
  const back = el("div.back.dim", null, box);
  const close = overlay(box, back, onclose);
  const shut = iconButton("close", "Close", close, { title: null });
  const body = el("div.body");
  box.append(el("header", null, el("div", null, el("h2", null, title), about && el("p", null, about)), shut), body);
  make(body, close);
  const first = box.querySelector("input, .filled, [autofocus]") || shut;
  first.focus({ preventScroll: true });
  return close;
}

/** Asks before something that can't be taken back, or `isGentle`. */
export function confirm(title, text, label, act, isGentle) {
  const make = (body, close) => {
    const go = () => {
      close();
      act();
    };
    const accept = isGentle ? filled(null, label, go) : word(null, label, go, { class: "danger" });
    body.append(el("footer", null, accept, word(null, "Cancel", close, { autofocus: true })));
  };
  dialog([title, text], make, null, "narrow");
}

/**
 * A menu below `anchor`, at its end or with `isAtStart` at its start. An item
 * is `{ icon, label, act }`, with `isOn` if it can be chosen; `{ heading }`;
 * `"line"`; or an element.
 */
export function menu(anchor, items, onclose, isAtStart, kind) {
  const box = el("div.menu", { role: "menu", tabindex: "-1", class: kind });
  const back = el("div.back", null, box);
  const isButton = anchor instanceof Element;
  if (isButton) anchor.classList.add("open");
  const close = overlay(box, back, () => {
    if (isButton) anchor.classList.remove("open");
    if (onclose) onclose();
  });
  items.filter(Boolean).forEach((item) => {
    if (item instanceof Node) return box.append(item);
    if (item === "line") return box.append(el("hr"));
    if (item.heading) return box.append(el("small", null, item.heading));
    const act = () => {
      close();
      item.act();
    };
    const names = [item.isDanger && "danger", item.isHere && "here"].filter(Boolean).join(" ");
    const props = { role: "menuitem", onclick: act, class: names, disabled: item.isOff };
    const sign = item.icon instanceof Node ? item.icon : item.icon && icon(item.icon);
    const one = el("button", props, sign, item.label, item.detail && el("em", null, item.detail), item.count > 0 && el("b.count", null, most(item.count)));
    if (item.isOn) one.append(el("i.icon.chosen", { "aria-label": "Chosen" }, icons.check));
    box.append(one);
  });
  place(box, back, anchor, isButton && !isAtStart);
  const first = box.querySelector("button");
  if (first) first.focus({ preventScroll: true });
  return close;
}

/** Counts have room for two digits. */
export const most = (count) => (count > 99 ? "99+" : String(count));

function place(box, back, anchor, isAtEnd) {
  const at = anchor.getBoundingClientRect();
  const all = back.getBoundingClientRect();
  // A TV's page is larger, which not all browsers measure alike.
  box.style.left = "0";
  box.style.animation = "none";
  const start = box.getBoundingClientRect().left;
  box.style.left = "100px";
  const scale = (box.getBoundingClientRect().left - start) / 100 || 1;
  box.style.maxHeight = (all.height - 16) / scale + "px";
  const { width, height } = box.getBoundingClientRect();
  const left = Math.min(isAtEnd ? at.right - width : at.left, all.right - width - 8);
  const isBelow = at.bottom + height + 12 < all.bottom || at.top < height + 12;
  const top = isBelow ? at.bottom + 6 : at.top - height - 6;
  box.style.left = Math.max(8, left) / scale + "px";
  box.style.top = Math.max(8, Math.min(top, all.bottom - height - 8)) / scale + "px";
  box.style.transformOrigin = `${isAtEnd ? "right" : "left"} ${isBelow ? "top" : "bottom"}`;
  box.style.animation = "";
}

/** A place for a menu: where the pointer is, or else on what's asked. */
function pointed(e, node) {
  const { left, right, top, bottom } = node.getBoundingClientRect();
  const isIn = e.clientX >= left && e.clientX <= right && e.clientY >= top && e.clientY <= bottom;
  const [x, y] = isIn ? [e.clientX, e.clientY - 4] : [(left + right) / 2, (top * 2 + bottom) / 3];
  return { getBoundingClientRect: () => ({ left: x, right: x, top: y, bottom: y }) };
}

/**
 * What's done by a right click, or by a touch that lasts. `act` gets where
 * that was.
 */
export function onHold(node, act) {
  let timer = 0;
  let wasHeld = false;
  let isTouched = false;
  // An iPhone has a menu of its own for links.
  node.style.webkitTouchCallout = "none";
  const stop = () => clearTimeout(timer);
  node.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    stop();
    if (!wasHeld) act(pointed(e, node));
    // Some browsers say so of a touch, sooner or later than the timer.
    wasHeld = isTouched;
  });
  node.addEventListener(
    "touchstart",
    (e) => {
      wasHeld = false;
      isTouched = true;
      const at = pointed(e.touches[0], node);
      timer = setTimeout(() => {
        wasHeld = true;
        act(at);
      }, 500);
    },
    { passive: true },
  );
  ["touchmove", "touchcancel"].forEach((name) => node.addEventListener(name, stop, { passive: true }));
  node.addEventListener("touchcancel", () => (isTouched = false));
  node.addEventListener("touchend", (e) => {
    stop();
    isTouched = false;
    // Or else it's a click on what's over the page now, which closes that.
    if (wasHeld) e.preventDefault();
    wasHeld = false;
  });
}

// --- things to choose with -----------------------------------------------------------

export function toggle(isOn, label, onchange) {
  const input = el("input", { type: "checkbox", checked: isOn, "aria-label": label });
  input.addEventListener("change", () => onchange(input.checked));
  return el("label.switch", null, input, el("i"));
}

/** What a button is for, a moment after it's pointed at. */
export function startTips() {
  let [tip, timer] = [null, 0];
  const hide = () => {
    clearTimeout(timer);
    if (tip) tip.remove();
    tip = null;
  };
  const show = (node) => {
    if (!node.isConnected || topmost() && !topmost().contains(node)) return;
    const { left, right, top, bottom } = node.getBoundingClientRect();
    tip = el("div.tip", { role: "tooltip" }, node.dataset.tip);
    (document.fullscreenElement || document.body).append(tip);
    const { offsetWidth: width, offsetHeight: height } = tip;
    const isBelow = node.closest(".bar") || top < height + 16;
    const middle = (left + right - width) / 2;
    tip.style.left = Math.max(8, Math.min(middle, innerWidth - width - 8)) + "px";
    tip.style.top = (isBelow ? bottom + 8 : top - height - 8) + "px";
  };
  document.addEventListener("pointerover", (e) => {
    const node = e.pointerType === "mouse" && e.target.closest("button[title], a.symbol[title], [data-tip]");
    if (tip || timer) hide();
    if (!node) return;
    if (node.title) node.dataset.tip = node.title;
    node.removeAttribute("title");
    timer = setTimeout(show, 350, node);
  });
  document.addEventListener("pointerdown", hide, true);
}

/** Buttons of which one is chosen: `[[value, name], …]`. */
export function choices(options, value, onchange) {
  const box = el("div.choices");
  options.forEach(([option, name]) => {
    const button = chip(name, option === value, () => {
      box.querySelectorAll(".on").forEach((b) => b.classList.remove("on"));
      button.classList.add("on");
      onchange(option);
    });
    box.append(button);
  });
  return box;
}

/** The same as lines with a dot before each. */
export function radios(options, value, onchange, props) {
  const group = "radio-" + Math.random();
  const line = ([option, name]) => {
    const input = el("input", { type: "radio", name: group, checked: option === value });
    input.addEventListener("change", () => onchange(option));
    return el("label", null, input, el("span", null, name));
  };
  return el("div.radios", props, options.map(line));
}

/** A button that shows what's chosen, and a menu to choose from. */
export function select(options, value, onchange, props) {
  const name = (of) => (options.find((o) => o[0] === of) || ["", String(of || "")])[1];
  const label = el("span", null, name(value));
  const show = () =>
    menu(
      button,
      options.map(([option, text]) => ({
        label: text,
        isOn: option === value,
        act: () => {
          value = option;
          label.textContent = text;
          onchange(option);
        },
      })),
      null,
      true,
    );
  const button = el("button.word.select", Object.assign({ onclick: show }, props), label);
  button.append(icon("chevronDown"));
  return button;
}

/** `[[id, name, count], …]` */
export function tabs(options, shown, onchange) {
  const box = el("nav.tabs", { role: "tablist" });
  options.forEach(([id, name, count]) => {
    const isOn = id === shown;
    const tab = el("button", { role: "tab", "aria-selected": String(isOn) }, name);
    if (count != null) tab.append(el("small", null, String(count)));
    if (isOn) tab.classList.add("on");
    tab.addEventListener("click", () => {
      if (!tab.classList.contains("on")) onchange(id);
    });
    box.append(tab);
  });
  requestAnimationFrame(() => {
    const on = box.querySelector(".on");
    if (on) box.scrollLeft = on.offsetLeft - box.clientWidth / 2 + on.offsetWidth / 2;
  });
  return box;
}

/** A text field. `onenter` gets what's in it with Enter, or once it's left. */
export function field(placeholder, value, onenter, props) {
  const input = el(
    "input.field",
    Object.assign({ type: "text", placeholder, value, "aria-label": placeholder }, props),
  );
  let last = input.value;
  const enter = () => {
    if (input.value === last) return;
    last = input.value;
    onenter(input.value);
  };
  if (onenter) {
    input.addEventListener("keydown", (e) => e.key === "Enter" && enter());
    input.addEventListener("change", enter);
  }
  return input;
}

/** A field with a sign at its start. */
export const signed = (symbol, input) => el("span.with-sign", null, icon(symbol), input);

/** A field with what it's for over it, and more about it below. */
export const asked = (name, input, more) => el("label.asked", null, el("b", null, name), input, more && el("small", null, more));

/** Waits until nothing comes for a moment: a search while it's typed. */
export function later(act, wait) {
  let timer = 0;
  return (...given) => {
    clearTimeout(timer);
    timer = setTimeout(() => act(...given), wait);
  };
}

// --- how things are written ---------------------------------------------------------

export function plural(n, noun) {
  return n + " " + noun + (n === 1 ? "" : "s");
}

/** Numbers as `1–3, 5`. */
export function ranges(numbers) {
  const parts = [];
  numbers.slice().sort((a, b) => a - b).forEach((n) => {
    const last = parts[parts.length - 1];
    if (last && last[1] === n - 1) last[1] = n;
    else parts.push([n, n]);
  });
  return parts.map(([from, to]) => (from === to ? from : `${from}–${to}`)).join(", ");
}

/** Seconds until something, like `2d 4h`. */
export function countdown(seconds) {
  const minutes = Math.max(1, Math.floor(seconds / 60));
  const [d, h, m] = [Math.floor(minutes / 1440), Math.floor(minutes / 60) % 24, minutes % 60];
  if (d) return `${d}d ${h}h`;
  return h ? `${h}h ${m}m` : `${m}m`;
}

export function ago(unix) {
  const seconds = Date.now() / 1000 - unix;
  if (seconds < 60) return "just now";
  if (seconds < 3600) return Math.floor(seconds / 60) + "m ago";
  if (seconds < 86400) return Math.floor(seconds / 3600) + "h ago";
  if (seconds < 86400 * 30) return Math.floor(seconds / 86400) + "d ago";
  return new Date(unix * 1000).toLocaleDateString();
}

export function size(bytes) {
  const names = ["B", "KB", "MB", "GB", "TB"];
  const power = bytes ? Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), names.length - 1) : 0;
  return (bytes / 1024 ** power).toFixed(power ? 1 : 0) + " " + names[power];
}

/** Seconds as `1:02:03`. */
export function clock(seconds) {
  const all = Math.max(0, Math.floor(seconds || 0));
  const [h, m, s] = [Math.floor(all / 3600), Math.floor(all / 60) % 60, all % 60];
  const two = (n) => String(n).padStart(2, "0");
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

export function timeOfDay(unix) {
  return new Date(unix * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

/** AniList's `NOT_YET_RELEASED` as `Not yet released`. */
export function sentence(constant) {
  const lower = (constant || "").replace(/_/g, " ").toLowerCase();
  return lower.charAt(0).toUpperCase() + lower.slice(1);
}
