// The page's frame: the bar, which page is shown, and what's new on the
// server.

import {
  add, api, attempt, closeAll, closeLast, dialog, el, empty, field, fill, filled, go, icon, iconButton,
  asked, loading, menu, most, picture, plural, signed, startTips, state, toast, word,
} from "./ui.js";
import { bell } from "./bell.js";
import { logo } from "./logo.js";
import { dress, holidayIcon } from "./holiday.js";
import { chooseLook, lookIcon } from "./themes.js";
import { home } from "./home.js";
import { discover } from "./discover.js";
import { lists, schedule } from "./browse.js";
import { library } from "./library.js";
import { search } from "./search.js";
import { anime } from "./anime.js";
import { manga, mangaList } from "./manga.js";
import { reader } from "./reader.js";
import { torrentClient } from "./client.js";
import { downloads } from "./downloads.js";
import { playlist, playlists } from "./playlists.js";
import { auto } from "./auto.js";
import { stats } from "./stats.js";
import { year } from "./year.js";
import { saved } from "./saved.js";
import { profile } from "./profile.js";
import { tools } from "./tools.js";
import { settings } from "./settings.js";
import { extensions } from "./extensions.js";
import { barIcons, pluginPage, startPlugins } from "./plugins.js";
import { player } from "./player.js";
import { permission, tell } from "./alerts.js";
import { showNow } from "./outside.js";
import { turnSearch } from "./quicksearch.js";
import { sendKept } from "./unsent.js";
import { server } from "./server.js";
import { startRemote } from "./remote.js";
import { app as shell, startShell } from "./shell.js";

/** How often the server is asked whether something changed. */
const EVERY = 3000;

/** The start of an address, what shows it, and the part of the bar it's in. */
const ROUTES = {
  "": [home, ""],
  search: [search, "search"],
  discover: [discover, "discover"],
  library: [library, "library"],
  lists: [lists, "lists"],
  schedule: [schedule, "schedule"],
  anime: [anime, null],
  manga: [mangaPage, "manga"],
  read: [reader, "manga"],
  downloads: [downloads, "downloads"],
  saved: [saved, "saved"],
  torrents: [torrentClient, "torrents"],
  playlists: [playlists, "playlists"],
  playlist: [playlist, "playlists"],
  auto: [auto, "auto"],
  stats: [stats, "stats"],
  year: [year, "stats"],
  profile: [profile, "profile"],
  tools: [tools, "tools"],
  extensions: [extensions, "extensions"],
  plugin: [pluginPage, null],
  settings: [settings, "settings"],
  server: [server, "server"],
  play: [player, null],
};

function mangaPage(root, params, asked) {
  return params.length ? manga(root, params, asked) : mangaList(root);
}

const app = document.getElementById("app");
const main = el("main", { tabindex: "-1" });
let shown = null;
/** Counts pages: one that took long doesn't come after the next. */
let visit = 0;
/** How many pages there are to go back to. */
let behind = -1;
const scrolled = {};

// --- the bars --------------------------------------------------------------------

/** The app's pages, the ones of every day first: `[path, name, icon, count]`. */
function pages() {
  const { downloads = 0, torrents = 0, unmatched = 0, manga = 0, saving = 0, hasServer } = state.status;
  return [
    ["", "Home", "home"],
    ["search", "Search", "search"],
    ["discover", "Discover", "compass"],
    ["library", "Local library", "folder"],
    shell && ["saved", "Saved", "intoTray", saving],
    ["lists", "My lists", "listChecks"],
    ["schedule", "Schedule", "calendar"],
    state.app.hasManga && ["manga", "Manga", "book", manga],
    ["downloads", "Downloads", "download", downloads],
    ["torrents", "Torrents", "magnet", torrents],
    ["auto", "Auto downloader", "rss"],
    ["tools", "Library tools", "folderSearch", unmatched],
    ["extensions", "Extensions", "puzzle"],
    ["playlists", "Playlists", "playlist"],
    ["stats", "Stats", "chart"],
    hasServer && ["server", "Server", "server"],
  ].filter(Boolean);
}

/** How many of them fit in the bar by its width; the rest are under More. */
const FITS = [[1240, 8], [1080, 6], [860, 4], [0, 3]];
const fitting = () => FITS.find(([width]) => innerWidth >= width)[1];

const isPhone = () => innerWidth < 640 && !state.isTv;

const count = (number) => number > 0 && el("b.count", null, most(number));

const pageItem = (open) => ([path, label, symbol, number]) => ({
  icon: symbol,
  label,
  count: number,
  isHere: path === open,
  act: () => go("/" + path),
});

/** What the dot on the account is there for. */
function toSync() {
  const { isOffline, waiting } = state.app;
  if (isOffline) return "Offline";
  return waiting > 0 && `${plural(waiting, "change")} to sync`;
}

/** Changes a setting, and says what that means. */
async function choose(changes, said) {
  if (!(await attempt(() => api("settings", changes)))) return;
  toast(said, false, true);
  dispatchEvent(new Event("changed"));
}

function muteItem() {
  const { mutesNotices } = state.app;
  const said = mutesNotices ? "Pop-ups on" : "Pop-ups muted. Errors still show.";
  return { icon: "bellOff", label: "Mute pop-ups", isOn: mutesNotices, act: () => choose({ ui: { muteNotices: !mutesNotices } }, said) };
}

function account(anchor) {
  const { viewer, isHere, isOffline } = state.app;
  const items = [{ heading: [viewer ? viewer.name : "Not logged in", toSync()].filter(Boolean).join(" · ") }];
  if (viewer) {
    items.push(
      { icon: "user", label: "Your profile", act: () => go("/profile") },
      { icon: "refresh", label: "Sync with AniList", act: () => attempt(() => api("anilist/sync", null), "Synced with AniList") },
      !state.isTv && { icon: "open", label: "Open on AniList", act: () => window.open(viewer.address, "_blank", "noopener") },
    );
  } else items.push({ icon: "login", label: "Log in with AniList", act: logIn });
  items.push("line", muteItem());
  if (isHere) {
    const said = isOffline ? "Back online" : "Offline mode: Aniko uses what it has here, and list changes wait";
    items.push({ icon: "wifiOff", label: "Offline mode", isOn: isOffline, act: () => choose({ offline: !isOffline }, said) });
  }
  if (viewer && isHere) {
    const leave = () =>
      attempt(() => api("anilist/logout", null), "Logged out of AniList").then(() => dispatchEvent(new Event("changed")));
    items.push("line", { icon: "logout", label: "Log out", isDanger: true, act: leave });
  }
  menu(anchor, items);
}

function topBar(open) {
  const { viewer, holiday } = state.app;
  const all = pages();
  const [shown, rest] = [all.slice(0, fitting()), all.slice(fitting())];
  const isOn = (path) => (path === open ? "mark-line on" : "mark-line");
  const link = ([path, name, , number]) =>
    el("a", { href: "#/" + path, class: isOn(path), "aria-current": path === open ? "page" : null }, name, count(number));
  const isInRest = rest.some(([path]) => path === open);
  const showRest = (e) => menu(e.currentTarget, rest.map(pageItem(open)), null, false, "tall-rows");
  const note = toSync();
  const face = viewer && viewer.avatar ? picture(viewer.avatar) : el("span", null, icon("user"));
  return el(
    "header.bar",
    null,
    el(
      "div.start",
      null,
      el("a.brand", { href: "#/", "aria-label": "Aniko home", tabindex: state.isTv ? "-1" : null }, el("b", null, logo(), holiday && holidayIcon(holiday)), "Aniko"),
      behind > 0 && !state.isTv && el("span.back-button", null, iconButton("back", "Back", () => history.back())),
    ),
    el(
      "nav",
      { "aria-label": "Pages" },
      shown.map(link),
      el(
        "button",
        { class: isInRest ? "mark-line on" : "mark-line", onclick: showRest },
        "More",
        count(rest.reduce((sum, [, , , number]) => sum + (number || 0), 0)),
        icon("chevronDown"),
      ),
    ),
    el(
      "div.end",
      null,
      barIcons(),
      el("button.symbol", { title: "Themes", "aria-label": "Themes", onclick: (e) => chooseLook(e.currentTarget) }, lookIcon()),
      bell(),
      el(
        "a.symbol.mark-line",
        { href: "#/settings", title: "Settings", "aria-label": "Settings", class: open === "settings" ? "on" : "" },
        icon("settings"),
      ),
      el(
        "button.face",
        { title: note || null, "aria-label": note ? `Account, ${note}` : "Account", onclick: (e) => account(e.currentTarget) },
        face,
        note && el("i.dot"),
      ),
    ),
  );
}

/** Along the bottom of a phone: the main pages, and the rest under More. */
function phoneBar(open) {
  const { viewer } = state.app;
  const all = pages();
  const [main, rest] = [all.slice(0, 4), all.slice(4)];
  const link = ([path, name, symbol]) =>
    el(
      "a",
      { href: "#/" + path, class: path === open ? "on" : "", "aria-current": path === open ? "page" : null },
      icon(symbol),
      path === "library" ? "Library" : name,
    );
  const showRest = (e) => {
    const items = rest.map(pageItem(open)).concat([
      "line",
      { icon: "palette", label: "Themes", act: () => go("/settings?tab=look") },
      muteItem(),
      { icon: "settings", label: "Settings", isHere: open === "settings", act: () => go("/settings") },
      { icon: "user", label: viewer ? viewer.name : "Log in", isHere: open === "profile", act: () => go(viewer ? "/profile" : "/settings?tab=account") },
    ]);
    menu(e.currentTarget, items, null, false, "tall-rows");
  };
  const isMore = !main.some(([path]) => path === open);
  return el(
    "nav.phone",
    { "aria-label": "Pages" },
    main.map(link),
    el(
      "button",
      { class: isMore ? "on" : "", onclick: showRest },
      icon("more"),
      "More",
      rest.some(([, , , number]) => number > 0) && el("i.dot"),
    ),
  );
}

/** Draws the bar again, with the keyboard where it was. */
function frame() {
  const open = shown && shown.section;
  const old = app.querySelector(".bar, .phone");
  const all = (bar) => Array.from(bar.querySelectorAll("a, button"));
  const place = old ? all(old).indexOf(document.activeElement) : -1;
  if (old) old.remove();
  const bar = isPhone() ? phoneBar(open) : topBar(open);
  if (isPhone()) app.append(bar);
  else app.prepend(bar);
  const next = all(bar)[place];
  if (next) next.focus({ preventScroll: true });
  onScroll();
}

function onScroll() {
  document.body.classList.toggle("scrolled", scrollY > 8);
}

let barKind = null;

/** Another width may have room for more, or be a phone's. */
function onResize() {
  const kind = isPhone() ? "phone" : fitting();
  if (kind !== barKind) frame();
  barKind = kind;
}

// --- pages ---------------------------------------------------------------------------

function read() {
  const [path, asked] = location.hash.replace(/^#\/?/, "").split("?");
  const [name, ...params] = path.split("/").map(decodeURIComponent);
  return { name, params, asked: new URLSearchParams(asked || "") };
}

async function open() {
  const mine = (visit += 1);
  closeAll();
  // Kept with the browser's history, so going back counts down.
  const kept = history.state && history.state.behind;
  if (kept == null) history.replaceState({ behind: behind + 1 }, "");
  behind = kept == null ? behind + 1 : kept;
  if (shown) {
    scrolled[shown.address] = scrollY;
    if (shown.page && shown.page.leave) shown.page.leave();
  }
  const { name, params, asked } = read();
  const [show, section] = ROUTES[name] || ROUTES[""];
  const root = el("div.page", null, loading());
  const before = shown && shown.address;
  shown = { section, address: location.hash, page: null };
  const isFull = show === player || show === reader;
  document.body.classList.toggle("full", isFull);
  fill(main, root);
  frame();
  scrollTo(0, 0);
  // What it shows once it's there gets the keyboard, but not one of a phone.
  main.focus({ preventScroll: true });
  try {
    const page = (await show(root, params, asked)) || {};
    if (mine !== visit) {
      if (page.leave) page.leave();
      return;
    }
    shown.page = page;
    if (before !== location.hash) scrollTo(0, scrolled[location.hash] || 0);
  } catch (e) {
    if (mine !== visit) return;
    // There's no player or reader now, whose place the bars leave free.
    document.body.classList.remove("full");
    const back = behind > 0 && word("back", "Back", () => history.back());
    const answers = el("div.buttons", null, back, filled("refresh", "Try again", open));
    fill(root, el("div.content", null, empty("info", "This couldn't be loaded", e.message, answers)));
    answers.lastChild.focus({ preventScroll: true });
  }
}

let isUpdating = false;

/** Brings what's shown up to date. */
async function refresh() {
  if (isUpdating || document.hidden) return;
  isUpdating = true;
  try {
    state.app = await api("app");
    look();
    frame();
    const page = shown && shown.page;
    // Not under someone's fingers.
    const at = document.activeElement;
    const isTyping = at && at.tagName === "INPUT" && at.type !== "checkbox" && main.contains(at);
    if (page && page.update && !isTyping) {
      const top = scrollY;
      const place = focused();
      await page.update();
      if (shown.page === page) {
        scrollTo(0, top);
        place();
      }
    }
  } catch (e) {
    // The next look says so.
  }
  isUpdating = false;
}

/** Remembers what has the keyboard, for after the page is made anew. */
function focused() {
  const at = document.activeElement;
  if (!at || !main.contains(at) || at === main) return () => {};
  const all = () => Array.from(main.querySelectorAll("a, button, input"));
  const [index, link] = [all().indexOf(at), at.getAttribute("href")];
  return () => {
    if (at.isConnected) return;
    const now = all();
    const same = link && now.find((n) => n.getAttribute("href") === link);
    const next = same || now[index];
    if (next) next.focus({ preventScroll: true });
  };
}

let revision = null;

async function lookForNews() {
  if (document.hidden && permission() !== "granted") return;
  try {
    const status = await api("status");
    document.body.classList.remove("away");
    sendKept();
    tell(status.said);
    // The rest is for when it's seen.
    if (document.hidden) return;
    showNow(status.mpv);
    // The app goes on with it when it isn't seen.
    if (shell && status.isSaving) shell.saving();
    const before = state.status;
    state.status = status;
    showScan(status.scan);
    const differs = (names) => names.some((name) => (before[name] || 0) !== (status[name] || 0));
    // Other computers come and go without anything being changed.
    if ((revision !== null && status.revision !== revision) || differs(["canSync", "canUpload"])) refresh();
    else if (differs(["downloads", "torrents", "unmatched", "manga", "saving", "hasServer"])) frame();
    revision = status.revision;
  } catch (e) {
    if (e.status === 0) document.body.classList.add("away");
  }
}

function showScan(scan) {
  const old = document.querySelector(".scan");
  if (!scan) return old && old.remove();
  const of = scan.total ? ` ${scan.done} of ${scan.total}` : "";
  const box = old || document.body.appendChild(el("div.scan"));
  fill(
    box,
    el("div", null, el("i.spinner"), el("span", null, el("strong", null, "Scanning library"), el("em", null, scan.message + of))),
    scan.total > 0 && el("span.progress", null, el("u", { style: { width: (scan.done / scan.total) * 100 + "%" } })),
  );
}

// --- how it looks -----------------------------------------------------------------------

function look() {
  const theme = state.app.theme;
  const style = document.documentElement.style;
  Object.keys(theme).forEach((name) => {
    if (name === "isLight") return;
    style.setProperty("--" + name.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase()), theme[name]);
  });
  const parts = (color) => [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16)).join(",");
  style.setProperty("--ink", parts(theme.text));
  style.setProperty("--ground", parts(theme.background));
  style.setProperty("--hue", parts(theme.accent));
  style.setProperty("--veil", theme.isLight ? "0,0,0" : "255,255,255");
  document.body.classList.toggle("light", theme.isLight);
  document.body.classList.toggle("calm", state.app.reducesMotion);
  document.querySelector("meta[name=theme-color]").content = theme.background;
  dress(state.app.holiday, state.app.holidayMoves);
}

// --- logging in --------------------------------------------------------------------------------

function logIn() {
  dialog("Log in with AniList", (box, close) => {
    const code = field("eyJ0eXAiOiJKV1QiLCJhbGciOiJSUzI1NiJ9…", "", null, { autocomplete: "off" });
    const enter = async () => {
      if (!code.value.trim()) return;
      const isIn = await attempt(() => api("anilist/login", { code: code.value }), "Logged in");
      if (!isIn) return;
      close();
      dispatchEvent(new Event("changed"));
    };
    const send = word(null, "Log in", enter, { disabled: true, class: "whole" });
    code.addEventListener("input", () => (send.disabled = !code.value.trim()));
    code.addEventListener("keydown", (e) => e.key === "Enter" && enter());
    const get = el("a.filled.whole", { href: state.app.loginAddress, target: "_blank", rel: "noopener" }, icon("open"), "Open AniList");
    add(box, [
      el("p", null, "Sync your lists, progress and scores with your AniList account."),
      el("p.apart", null, "Authorize Aniko on AniList, then paste the token below."),
      get,
      asked("Access token", signed("key", code), "Or paste the whole URL you were sent to."),
      send,
    ]);
  });
}

/** Asks for the password, over everything. */
function lock() {
  if (document.querySelector(".lock")) return;
  const said = el("p.said", { role: "alert" });
  const password = field("Password", "", null, { type: "password", autocomplete: "current-password" });
  const form = el(
    "form.card",
    null,
    logo(),
    el("h1", null, "Aniko"),
    el("p", null, "This server is password protected."),
    signed("lock", password),
    said,
    el("button.filled", { type: "submit" }, "Unlock"),
    el("p.where", null, "The password is under Settings › Devices & network on the computer Aniko runs on."),
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    said.textContent = "";
    try {
      await api("login", { password: password.value });
      location.reload();
    } catch (e) {
      said.textContent = e.message;
      password.select();
    }
  });
  document.body.append(el("div.lock", null, form));
  password.focus();
}

// --- starting ----------------------------------------------------------------------------------------

async function start() {
  addEventListener("locked", lock);
  addEventListener("login", logIn);
  try {
    state.app = await api("app");
  } catch (e) {
    if (e.status === 401) return;
    fill(app, empty("info", "Aniko can't be reached", e.message, filled("refresh", "Try again", () => location.reload())));
    return;
  }
  look();
  fill(app, main);
  startTips();
  startRemote();
  await startShell();
  addEventListener("hashchange", open);
  addEventListener("changed", refresh);
  addEventListener("app-resumed", refresh);
  addEventListener("plugins", frame);
  addEventListener("news", frame);
  addEventListener("resize", onResize);
  addEventListener("moved", () => shown && (shown.address = location.hash));
  addEventListener("scroll", onScroll, { passive: true });
  addEventListener("keydown", (e) => {
    if (e.key === "Escape" && closeLast()) e.stopImmediatePropagation();
    // Before the player's own keys: it has a K too.
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k" && !document.querySelector(".lock")) {
      e.preventDefault();
      e.stopImmediatePropagation();
      turnSearch();
      return;
    }
    const isTyping = /^(INPUT|TEXTAREA)$/.test(document.activeElement.tagName);
    if (e.key === "/" && !isTyping && !document.body.classList.contains("full")) {
      e.preventDefault();
      go("/search");
    }
  }, true);
  document.addEventListener("visibilitychange", lookForNews);
  setInterval(lookForNews, EVERY);
  lookForNews();
  open();
  startPlugins();
}

start();
