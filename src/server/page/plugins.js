// What plugins add to the page: icons in the bar with something below them,
// buttons, and web pages of their own. They're made for Seanime, whose paths
// they know.

import {
  api, el, empty, fill, go, icon, iconButton, menu, offer, picture, query,
  toast as say, word,
} from "./ui.js";
import { copy } from "./system.js";
import { drawTree } from "./tree.js";

/** How often plugins are asked what's new, and how often while they're used. */
const [EVERY, OFTEN] = [3000, 400];
/** What a plugin wants this long after it was used here is for here. */
const ANSWERS_WITHIN = 10000;
/** How many icons the bar has room for. */
const IN_BAR = 4;
/** What plugins call the menus of cards. */
const CARD = "media-card-context";

let running = [];
/** The last change that's known here. */
let known = 0;
/** When each was last used here. */
const used = {};
/** Trees that are shown: `{ draw, isThere }`. */
const views = new Set();
/** Elements that are made again when plugins change what they're made of. */
const parts = new Set();
/** Plugins' web pages that are shown. */
const frames = new Set();
/** The tray that's open. */
let tray = null;

const find = (id) => running.find((plugin) => plugin.id === id);

/** Tells a plugin what was done with something of it. */
function tell(id, event) {
  used[id] = Date.now();
  api(`plugins/${encodeURIComponent(id)}/events`, event).then(soon, () => {});
}

const teller = (id) => (event) => tell(id, event);

// --- what's new of them --------------------------------------------------------------

let timer = 0;

function soon() {
  clearTimeout(timer);
  timer = setTimeout(look, OFTEN / 2);
}

async function look() {
  clearTimeout(timer);
  if (!document.hidden) {
    try {
      const news = await api("plugins" + query({ after: known }));
      known = news.now;
      if (news.plugins) take(news.plugins);
    } catch (e) {
      // Asked again in a moment.
    }
  }
  const last = Math.max(0, ...Object.keys(used).map((id) => used[id]));
  const isUsed = tray || frames.size || Date.now() - last < ANSWERS_WITHIN;
  clearTimeout(timer);
  timer = setTimeout(look, isUsed ? OFTEN : EVERY);
}

function take(plugins) {
  const before = running;
  const bar = barWords();
  running = plugins;
  const isNew = plugins.some((plugin) => !before.some((one) => one.id === plugin.id));
  if (isNew) tellPlace();
  if (tray && !currentTray()) tray.close();
  drawModals();
  views.forEach((view) => view.draw());
  parts.forEach(drawPart);
  frames.forEach(leaveFrame);
  if (barWords() !== bar) dispatchEvent(new Event("plugins"));
  plugins.forEach((plugin) => plugin.said.forEach((said) => hear(plugin, said)));
}

function hear(plugin, { wish, message, toast }) {
  if (message) {
    frames.forEach((frame) => {
      if (frame.plugin !== plugin.id || frame.page !== message.page) return;
      frame.box.contentWindow.postMessage({ name: message.name, payload: message.payload }, "*");
    });
    return;
  }
  if (Date.now() - (used[plugin.id] || 0) > ANSWERS_WITHIN) return;
  if (toast) say(`${plugin.name}: ${toast.text}`, toast.isBad, true);
  else if (wish === "reload") dispatchEvent(new Event("hashchange"));
  else if (wish.tray) {
    const [id, isOpen] = wish.tray;
    const isIt = tray && tray.plugin === plugin.id && tray.id === id;
    if (isOpen && !isIt) openTray(plugin, id);
    else if (!isOpen && isIt) tray.close();
  } else if (wish.go) {
    if (/^https?:/.test(wish.go.path)) openSite(plugin, wish.go.path);
    else go(placeOf(wish.go));
  } else if (wish.openUrl) openSite(plugin, wish.openUrl);
  else if (wish.copy != null) copy(wish.copy);
}

/** Browsers may not let a page open another by itself. */
function openSite(plugin, url) {
  const site = window.open(url);
  if (site) site.opener = null;
  else offer(`${plugin.name} opens ${new URL(url).hostname}`, "Open", () => window.open(url, "_blank", "noopener"));
}

// --- where the page is, as Seanime has it ------------------------------------------------

const PATHS = [
  ["", "/"],
  ["search", "/search"],
  ["discover", "/discover"],
  ["library", "/library"],
  ["lists", "/lists"],
  ["schedule", "/schedule"],
  ["settings", "/settings"],
  ["downloads", "/downloads"],
  ["torrents", "/torrent-list"],
  ["auto", "/auto-downloader"],
  ["extensions", "/extensions"],
  ["playlists", "/playlists"],
  ["stats", "/stats"],
  ["profile", "/profile"],
  ["year", "/year"],
  ["manga", "/manga"],
  ["library", "/local"],
  ["lists", "/anilist"],
];

/** The path of the page that's open, and what's asked for there. */
function place() {
  const [name, id, other] = location.hash.replace(/^#\/?/, "").split("?")[0].split("/").map(decodeURIComponent);
  if (name === "plugin") return ["/webview", { plugin: id, id: other }];
  if (name === "anime" || name === "play") return ["/entry", { id: name === "play" ? other : id }];
  if (name === "manga" && id) return ["/manga/entry", { id }];
  if (name === "read") return ["/manga/read", { id }];
  const found = PATHS.find(([page]) => page === name);
  return [found ? found[1] : "/", {}];
}

/** The page here that a path leads to: Home, when there's none like it. */
function placeOf({ path, query: asked }) {
  const [plain, inPath] = path.split("?");
  const all = new URLSearchParams(inPath || "");
  const get = (name) => encodeURIComponent(all.get(name) || (asked && asked[name]) || "");
  const clean = plain.replace(/\/+$/, "") || "/";
  if (clean === "/entry") return get("id") ? "/anime/" + get("id") : "/";
  if (clean === "/manga/entry" || clean === "/manga/read") return get("id") ? "/manga/" + get("id") : "/manga";
  if (clean === "/webview") return `/plugin/${get("plugin")}/${get("id")}`;
  const found = PATHS.find(([, known]) => known === clean);
  return "/" + (found ? found[0] : "");
}

function tellPlace() {
  if (!running.length) return;
  const [pathname, searchParams] = place();
  const now = Date.now();
  running.forEach((plugin) => (used[plugin.id] = now));
  api("plugins/events", { kind: "navigated", pathname, searchParams }).then(soon, () => {});
}

// --- in the bar --------------------------------------------------------------------------------

/** Everything plugins have in the bar. */
function spots() {
  const pages = [];
  const trays = [];
  running.forEach((plugin) => {
    plugin.pages.filter((page) => page.inBar != null && !page.isHidden).forEach((page) =>
      pages.push({
        name: page.inBar || plugin.name,
        icon: plugin.icon,
        isOpen: () => location.hash === `#/plugin/${encodeURIComponent(plugin.id)}/${encodeURIComponent(page.id)}`,
        act: () => go(`/plugin/${encodeURIComponent(plugin.id)}/${encodeURIComponent(page.id)}`),
      }),
    );
    plugin.trays.forEach((one) =>
      trays.push({
        name: one.hint || plugin.name,
        icon: one.icon,
        badge: one.badge,
        isOpen: () => false,
        act: () => {
          tell(plugin.id, { kind: "trayClicked", id: one.id });
          openTray(plugin, one.id);
        },
      }),
    );
  });
  return pages.concat(trays);
}

const barWords = () => JSON.stringify(spots());

function sign(url) {
  return url ? picture(url, { class: "plugin-icon" }) : icon("puzzle");
}

/** The icons for the bar; one for all of them where there's little room. */
export function barIcons() {
  const all = spots();
  if (!all.length) return null;
  const one = (spot) =>
    el(
      "button.symbol",
      { title: spot.name, "aria-label": spot.name, class: spot.isOpen() ? "on" : "", onclick: spot.act },
      sign(spot.icon),
      spot.badge && el("b", null, spot.badge),
    );
  const more = (from, label) => (e) =>
    menu(e.currentTarget, [{ heading: label }].concat(all.slice(from).map((spot) => ({ icon: "puzzle", label: spot.name, detail: spot.badge, act: spot.act }))));
  const fitting = all.length > IN_BAR ? IN_BAR - 1 : IN_BAR;
  return [
    el("span.plugin-icons", null, all.slice(0, fitting).map(one), all.length > fitting && iconButton("more", "More plugins", more(fitting, "Plugins"))),
    iconButton("puzzle", "Plugins", more(0, "Plugins"), { class: "all-plugins" }),
  ];
}

const currentTray = () => {
  const plugin = tray && find(tray.plugin);
  return plugin && plugin.trays.find((one) => one.id === tray.id);
};

/** Shows what's below a plugin's icon. */
function openTray(plugin, id) {
  const shown = plugin.trays.find((one) => one.id === id);
  if (!shown || !shown.hasContent) return;
  if (tray) tray.close();
  const inside = el("div.plugin-tree");
  const memory = new Map();
  const box = el(
    "div.tray",
    { style: { width: Math.max(160, shown.width) + "px", minHeight: shown.minHeight + "px" } },
    el("header", null, sign(shown.icon), el("strong", null, plugin.name)),
    inside,
  );
  const view = {
    draw: () => {
      const now = currentTray();
      if (now) drawTree(inside, now.tree, teller(plugin.id), memory);
    },
  };
  const bar = document.querySelector(".bar .end");
  tray = { plugin: plugin.id, id, close: () => {} };
  view.draw();
  tray.close = menu(bar, [box], () => {
    drawTree(inside, null, teller(plugin.id), memory);
    views.delete(view);
    tray = null;
    tell(plugin.id, { kind: "trayClosed", id });
  });
  views.add(view);
  tell(plugin.id, { kind: "trayOpened", id });
}

/** The dialogs that plugins opened by themselves. */
const modals = new Map();

function drawModals() {
  running.forEach((plugin) => {
    const known = modals.get(plugin.id) || new Map();
    modals.set(plugin.id, known);
    plugin.modals.forEach(([id, tree]) => {
      if (!known.has(id)) known.set(id, { box: el("div"), memory: new Map() });
      const { box, memory } = known.get(id);
      // Only those of the device that uses it.
      const isHere = memory.size || Date.now() - (used[plugin.id] || 0) < ANSWERS_WITHIN;
      if (isHere) drawTree(box, tree, teller(plugin.id), memory);
    });
  });
  modals.forEach((known, id) => {
    const plugin = find(id);
    known.forEach(({ box, memory }, modal) => {
      if (plugin && plugin.modals.some(([one]) => one === modal)) return;
      drawTree(box, null, teller(id), memory);
      known.delete(modal);
    });
  });
}

// --- on the pages -----------------------------------------------------------------------------------

/** An element with what `make` makes of what `look` finds, while it's there. */
function part(what, look, make) {
  const one = { box: el(what), look, make, words: null };
  drawPart(one);
  parts.add(one);
  return one.box;
}

function drawPart(one) {
  if (one.box.isConnected) one.wasThere = true;
  else if (one.wasThere) return parts.delete(one);
  const found = one.look();
  const words = JSON.stringify(found);
  if (words === one.words) return null;
  one.words = words;
  return fill(one.box, one.make(found));
}

const each = (choose) =>
  [].concat(...running.map((plugin) => choose(plugin).map((one) => ({ plugin: plugin.id, one }))));

/** The buttons plugins have for a place, for an anime or manga. */
function buttonsFor(media, where) {
  const [kind, other] = media.kind === "MANGA" ? ["manga", "anime"] : ["anime", "manga"];
  const isHere = ({ place, onlyFor }) =>
    where === CARD ? place === CARD && onlyFor !== other : place === `${kind}-${where}`;
  return each((plugin) => plugin.buttons.filter(isHere));
}

const press = (plugin, one, media) => () => tell(plugin, { kind: "action", id: one.id, media: media.id });

/** Their buttons on the page of an anime or manga. */
export function mediaButtons(media) {
  return part("span.plugin-buttons", () => buttonsFor(media, "page-button"), (all) =>
    all.map(({ plugin, one }) =>
      word(one.isLoading ? "refresh" : null, one.label, press(plugin, one, media), { title: one.hint || null, disabled: one.isDisabled || one.isLoading }),
    ),
  );
}

/** What they have in the menu there, or in that of a card. */
export function mediaItems(media, isCard) {
  return buttonsFor(media, isCard ? CARD : "page-dropdown")
    .filter(({ one }) => !one.isDisabled)
    .map(({ plugin, one }) => ({ icon: "puzzle", label: one.label, act: press(plugin, one, media) }));
}

/** Their web pages for a part of a page, as Seanime calls it. */
export function slot(name) {
  const find = () => each((plugin) => plugin.pages.filter((page) => page.slot === name && !page.isHidden && page.tag));
  return part("div.plugin-slot", find, (all) =>
    all.map(({ plugin, one }) => webPage(plugin, one, { height: one.height + "px", maxWidth: one.maxWidth ? one.maxWidth + "px" : "" })),
  );
}

// --- web pages of their own -------------------------------------------------------------------------

/** A plugin's web page, which can't reach this one. */
function webPage(plugin, page, style) {
  const [of, id] = [plugin, page.id].map(encodeURIComponent);
  const box = el("iframe.plugin-page", {
    title: `A page of ${(find(plugin) || {}).name}`,
    sandbox: "allow-scripts allow-forms",
    src: `/api/plugins/${of}/pages/${id}?tag=${page.tag}`,
    style,
  });
  frames.add({ box, plugin, page: page.id });
  return box;
}

function leaveFrame(frame) {
  if (frame.box.isConnected) frame.wasThere = true;
  else if (frame.wasThere) {
    frames.delete(frame);
    tell(frame.plugin, { kind: "pageClosed", id: frame.page });
  }
}

/** What a plugin's page sends is for the plugin. */
function pass(event) {
  const frame = Array.from(frames).find((one) => one.box.contentWindow === event.source);
  if (!frame || typeof event.data !== "string") return;
  let said;
  try {
    said = JSON.parse(event.data);
  } catch (e) {
    return;
  }
  if (!said) return;
  const id = frame.page;
  const ask = (what, url) => api(`plugins/${encodeURIComponent(frame.plugin)}/${what}`, { url });
  if (typeof said.blocked === "string") ask("blocked", said.blocked).catch(() => {});
  else if (typeof said.open === "string") {
    ask("link", said.open).then(
      () => openSite(find(frame.plugin), said.open),
      (e) => say(`${find(frame.plugin).name}: ${e.message}`, true, true),
    );
  } else if (said.loaded) tell(frame.plugin, { kind: "pageLoaded", id });
  else if (typeof said.name === "string") tell(frame.plugin, { kind: "pageSent", id, name: said.name, payload: said.payload == null ? null : said.payload });
}

/** A page that's a plugin's own. */
export async function pluginPage(root, [plugin, id]) {
  if (!known) await look();
  const find = () => each((one) => (one.id === plugin ? one.pages.filter((page) => page.id === id) : []));
  const box = part("div.plugin-full", find, ([found]) =>
    found
      ? webPage(plugin, found.one, null)
      : el("div.content", null, empty("puzzle", "This page isn't available", "Its plugin is turned off, or doesn't have it anymore.")),
  );
  fill(root, box);
  return {};
}

export function startPlugins() {
  addEventListener("message", pass);
  addEventListener("hashchange", tellPlace);
  document.addEventListener("visibilitychange", soon);
  look();
}
