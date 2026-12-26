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

export function icon(name) {
  return el("i.icon", { "aria-hidden": "true" }, icons[name] || "");
}

/** A button that's only a word, with a symbol before it if there's one. */
export function word(symbol, label, onclick, props) {
  return el("button.word", Object.assign({ onclick }, props), symbol && icon(symbol), label);
}

/** The one button of a page that's filled. */
export function filled(symbol, label, onclick, props) {
  return el("button.filled", Object.assign({ onclick }, props), symbol && icon(symbol), label);
}

export function iconButton(symbol, label, onclick, props) {
  const names = { onclick, title: label, "aria-label": label };
  return el("button.symbol", Object.assign(names, props), icon(symbol));
}

export function heading(text, count, ...more) {
  return el("h2", null, text, count != null && el("small", null, String(count)), el("hr"), more);
}

export function empty(symbol, title, text, ...more) {
  return el("div.empty", null, icon(symbol), el("h3", null, title), el("p", null, text), more);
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
    throw new Refused("Sabiko can't be reached. Is it still running?", 0);
  }
  const text = await answer.text();
  let said = null;
  try {
    said = JSON.parse(text);
  } catch (e) {
    if (answer.ok) throw new Refused("Sabiko answered something odd.", answer.status);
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
  show(el("div.toast", { class: isBad ? "bad" : "" }, text), isBad ? 7000 : 3500);
}

/** Says something, with a button for a while: to undo it, most often. */
export function offer(text, label, act) {
  const accept = () => {
    one.remove();
    act();
  };
  const one = el("div.toast.offer", null, text, word(null, label, accept));
  show(one, 12000);
}

function show(one, lasts) {
  let all = document.querySelector(".toasts");
  if (!all) document.body.append((all = el("div.toasts", { role: "status" })));
  all.append(one);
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

/** `fill` gets the dialog's box and how to close it. */
export function dialog(title, make, onclose) {
  const box = el("div.dialog", { role: "dialog", "aria-modal": "true", "aria-label": title });
  const back = el("div.back.dim", null, box);
  const close = overlay(box, back, onclose);
  const shut = iconButton("close", "Close", close);
  box.append(el("header", null, el("h2", null, title), shut));
  make(box, close);
  const first = box.querySelector("input, .filled, [autofocus]") || shut;
  first.focus({ preventScroll: true });
  return close;
}

export function confirm(title, text, label, act) {
  dialog(title, (box, close) => {
    const go = () => {
      close();
      act();
    };
    box.append(
      el("p", null, text),
      el("footer", null, filled(null, label, go), word(null, "Cancel", close)),
    );
  });
}

/**
 * A menu at `anchor`, or at the bottom of a phone. An item is
 * `{ icon, label, act, isOn }`, `{ heading }`, or an element.
 */
export function menu(anchor, items, onclose) {
  const box = el("div.menu", { role: "menu" });
  const back = el("div.back", null, box);
  const close = overlay(box, back, onclose);
  items.filter(Boolean).forEach((item) => {
    if (item instanceof Node) return box.append(item);
    if (item.heading) return box.append(el("small", null, item.heading));
    const act = () => {
      close();
      item.act();
    };
    const mark = item.isOn == null ? item.icon : item.isOn ? "check" : null;
    const one = el("button", { role: "menuitem", onclick: act }, mark ? icon(mark) : el("i.icon"));
    if (item.isOn) one.classList.add("on");
    one.append(item.label);
    if (item.detail) one.append(el("em", null, item.detail));
    box.append(one);
  });
  if (innerWidth > 640 || state.isTv) {
    const at = anchor.getBoundingClientRect();
    const all = back.getBoundingClientRect();
    // A TV's page is larger, which not all browsers measure alike.
    box.style.left = "0";
    const start = box.getBoundingClientRect().left;
    box.style.left = "100px";
    const scale = (box.getBoundingClientRect().left - start) / 100 || 1;
    box.style.maxHeight = (all.height - 16) / scale + "px";
    const { width, height } = box.getBoundingClientRect();
    const left = Math.min(at.left, all.right - width - 8);
    const isBelow = at.bottom + height + 12 < all.bottom || at.top < height + 12;
    const top = isBelow ? at.bottom + 6 : at.top - height - 6;
    box.style.left = Math.max(8, left) / scale + "px";
    box.style.top = Math.max(8, Math.min(top, all.bottom - height - 8)) / scale + "px";
  } else {
    back.classList.add("dim");
    box.classList.add("sheet");
  }
  const first = box.querySelector(".on") || box.querySelector("button");
  if (first) first.focus({ preventScroll: true });
  return close;
}

/** What's done by a right click, or by a touch that lasts. */
export function onHold(node, act) {
  let timer = 0;
  let wasHeld = false;
  // An iPhone has a menu of its own for links.
  node.style.webkitTouchCallout = "none";
  const stop = () => clearTimeout(timer);
  node.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    if (!wasHeld) act(node);
  });
  node.addEventListener(
    "touchstart",
    () => {
      wasHeld = false;
      timer = setTimeout(() => {
        wasHeld = true;
        act(node);
      }, 500);
    },
    { passive: true },
  );
  ["touchmove", "touchcancel"].forEach((name) => node.addEventListener(name, stop, { passive: true }));
  node.addEventListener("touchend", (e) => {
    stop();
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

/** Buttons of which one is chosen: `[[value, name], …]`. */
export function choices(options, value, onchange) {
  const box = el("div.choices");
  options.forEach(([option, name]) => {
    const button = word(null, name, () => {
      box.querySelectorAll(".on").forEach((b) => b.classList.remove("on"));
      button.classList.add("on");
      onchange(option);
    });
    if (option === value) button.classList.add("on");
    box.append(button);
  });
  return box;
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

/** Numbers as `1-3, 5`. */
export function ranges(numbers) {
  const parts = [];
  numbers.slice().sort((a, b) => a - b).forEach((n) => {
    const last = parts[parts.length - 1];
    if (last && last[1] === n - 1) last[1] = n;
    else parts.push([n, n]);
  });
  return parts.map(([from, to]) => (from === to ? from : `${from}-${to}`)).join(", ");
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
  const units = [
    [31536000, "year"],
    [2592000, "month"],
    [86400, "day"],
    [3600, "hour"],
    [60, "minute"],
  ];
  const unit = units.find(([length]) => seconds >= length);
  return unit ? plural(Math.floor(seconds / unit[0]), unit[1]) + " ago" : "just now";
}

export function size(bytes) {
  const [unit, name] = [
    [2 ** 40, "TB"],
    [2 ** 30, "GB"],
    [2 ** 20, "MB"],
    [1024, "KB"],
  ].find(([unit], i) => bytes >= unit || i === 3);
  return (bytes / unit).toFixed(unit >= 2 ** 30 ? 1 : 0) + " " + name;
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
