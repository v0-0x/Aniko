// The page's frame: the bar, which page is shown, and what's new on the
// server.

import {
  add, api, attempt, closeAll, closeLast, dialog, el, empty, field, fill, filled, go, icon, iconButton,
  loading, menu, picture, plural, state, toast, word,
} from "./ui.js";
import { dress, holidayIcon } from "./holiday.js";
import { chooseLook, lookIcon } from "./themes.js";
import { home } from "./home.js";
import { discover } from "./discover.js";
import { library, lists, schedule } from "./browse.js";
import { search } from "./search.js";
import { anime } from "./anime.js";
import { manga, mangaList } from "./manga.js";
import { reader } from "./reader.js";
import { downloads, news, playlist, playlists, torrentList } from "./mine.js";
import { auto } from "./auto.js";
import { stats, year } from "./stats.js";
import { profile } from "./profile.js";
import { tools } from "./tools.js";
import { settings } from "./settings.js";
import { extensions } from "./extensions.js";
import { barIcons, pluginPage, startPlugins } from "./plugins.js";
import { player } from "./player.js";
import { server } from "./server.js";
import { startRemote } from "./remote.js";
import { startShell } from "./shell.js";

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
  torrents: [torrentList, "torrents"],
  playlists: [playlists, "playlists"],
  playlist: [playlist, "playlists"],
  news: [news, "news"],
  auto: [auto, "auto"],
  stats: [stats, "stats"],
  year: [year, "stats"],
  profile: [profile, "profile"],
  tools: [tools, "library"],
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
const scrolled = {};

// --- the bar ---------------------------------------------------------------------

function pages() {
  const has = state.app;
  const { downloads = 0, torrents = 0, manga = 0, hasServer } = state.status;
  return [
    ["", "Home", "home"],
    ["search", "Search", "search"],
    ["discover", "Discover", "compass"],
    ["library", "Library", "folder"],
    ["lists", "My lists", "list"],
    ["schedule", "Schedule", "calendar"],
    has.hasManga && ["manga", "Manga", "book", manga],
    ["downloads", "Downloads", "download", downloads],
    ["torrents", "Torrents", "magnet", torrents],
    ["playlists", "Playlists", "playlist"],
    hasServer && ["server", "Server", "server"],
  ].filter(Boolean);
}

function link([path, name, symbol, count], open) {
  const isOpen = path === open;
  return el(
    "a",
    { href: "#/" + path, class: isOpen ? "on" : "", "aria-current": isOpen ? "page" : null },
    icon(symbol),
    el("span", null, name),
    count > 0 && el("b", null, String(count)),
  );
}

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

function account(anchor) {
  const { viewer, isHere, isOffline, mutesNotices } = state.app;
  const note = toSync();
  const items = [{ heading: [viewer ? viewer.name : "Not logged in", note].filter(Boolean).join(" · ") }];
  if (viewer) {
    items.push(
      { icon: "user", label: "Your profile", act: () => go("/profile") },
      { icon: "refresh", label: "Sync with AniList", act: () => attempt(() => api("anilist/sync", null), "Your lists are up to date") },
      { icon: "open", label: "Open on AniList", act: () => window.open(viewer.address, "_blank", "noopener") },
    );
  } else items.push({ icon: "login", label: "Log in with AniList", act: logIn });
  items.push({
    label: "Mute pop-ups",
    isOn: mutesNotices,
    act: () => choose({ ui: { muteNotices: !mutesNotices } }, mutesNotices ? "Pop-ups on" : "Pop-ups muted. Errors still show."),
  });
  if (isHere) {
    items.push({
      label: "Offline mode",
      isOn: isOffline,
      act: () => choose({ offline: !isOffline }, isOffline ? "Back online" : "Offline mode: Sabiko uses what it has here, and list changes wait."),
    });
  }
  if (viewer && isHere) {
    const leave = () =>
      attempt(() => api("anilist/logout", null)).then(() => dispatchEvent(new Event("changed")));
    items.push({ icon: "logout", label: "Log out", act: leave });
  }
  items.push(
    { icon: "chart", label: "Stats", act: () => go("/stats") },
    { icon: "rss", label: "Auto downloader", act: () => go("/auto") },
    { icon: "puzzle", label: "Extensions", act: () => go("/extensions") },
    { icon: "settings", label: "Settings", act: () => go("/settings") },
  );
  menu(anchor, items);
}

function bars(open) {
  const { viewer, newShows, newSystem, holiday } = state.app;
  const note = toSync();
  const all = pages();
  const more = (from) => (e) =>
    menu(
      e.currentTarget,
      all
        .slice(from)
        .map(([path, name, symbol, count]) => ({
          icon: symbol,
          label: name,
          detail: count > 0 ? String(count) : null,
          act: () => go("/" + path),
        }))
        .concat([
          { icon: "rss", label: "Auto downloader", act: () => go("/auto") },
          { icon: "chart", label: "Stats", act: () => go("/stats") },
          { icon: "puzzle", label: "Extensions", act: () => go("/extensions") },
          { icon: "bell", label: "News", detail: newShows + newSystem || null, act: () => go("/news") },
          { icon: "settings", label: "Settings", act: () => go("/settings") },
        ]),
    );
  const isNew = newShows + newSystem > 0;
  const face = viewer && viewer.avatar ? picture(viewer.avatar) : icon("login");
  const isBack = open == null || !all.some((p) => p[0] === open);
  const top = el(
    "header.bar",
    null,
    el("a.brand", { href: "#/" }, el("b", null, el("img", { src: "logo.png", alt: "" }), holiday && holidayIcon(holiday)), el("span", null, "Sabiko")),
    el("span.back-button", null, isBack && iconButton("back", "Back", () => history.back())),
    el("nav", null, all.map((p) => link(p, open))),
    el(
      "span.tools",
      null,
      barIcons(),
      el(
        "a.symbol",
        { href: "#/news", title: "News", "aria-label": "News", class: open === "news" ? "on" : "" },
        icon("bell"),
        isNew && el("b", null, String(newShows + newSystem)),
      ),
      el(
        "a.symbol",
        { href: "#/settings", title: "Settings", "aria-label": "Settings", class: open === "settings" ? "on" : "" },
        icon("settings"),
      ),
      el("button.symbol", { title: "Themes", "aria-label": "Themes", onclick: (e) => chooseLook(e.currentTarget) }, lookIcon()),
      el(
        "button.face",
        { title: note || (viewer ? viewer.name : "Log in"), "aria-label": "Account", onclick: (e) => account(e.currentTarget) },
        face,
        note && el("i.dot"),
      ),
    ),
  );
  const isMore = !all.slice(0, 4).some((p) => p[0] === open);
  const bottom = el(
    "nav.phone",
    null,
    all.slice(0, 4).map((p) => link(p, open)),
    el("button", { class: isMore ? "on" : "", onclick: more(4) }, icon("menu"), el("span", null, "More")),
  );
  return [top, bottom];
}

/** Draws the bars again, with the keyboard where it was. */
function frame() {
  const open = shown && shown.section;
  const at = document.activeElement;
  const from = at && at.closest && at.closest("header.bar, nav.phone");
  const place = from && Array.from(from.querySelectorAll("a, button")).indexOf(at);
  const [top, bottom] = bars(open);
  app.querySelectorAll(".bar, .phone").forEach((bar) => bar.remove());
  app.prepend(top);
  app.append(bottom);
  if (from) {
    const bar = from.classList.contains("bar") ? top : bottom;
    const next = bar.querySelectorAll("a, button")[place];
    if (next) next.focus({ preventScroll: true });
  }
  onScroll();
}

function onScroll() {
  document.body.classList.toggle("scrolled", scrollY > 24);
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
  document.body.classList.remove("art");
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
    document.body.classList.toggle("art", Boolean(page.isArt));
    if (before !== location.hash) scrollTo(0, scrolled[location.hash] || 0);
  } catch (e) {
    if (mine !== visit) return;
    const again = filled("refresh", "Try again", open);
    fill(root, el("div.content", null, empty("info", "This couldn't be loaded", e.message, again)));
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
  if (document.hidden) return;
  try {
    const status = await api("status");
    document.body.classList.remove("away");
    const before = state.status;
    state.status = status;
    showScan(status.scan);
    const differs = (names) => names.some((name) => (before[name] || 0) !== (status[name] || 0));
    // Other computers come and go without anything being changed.
    if ((revision !== null && status.revision !== revision) || differs(["canSync", "canUpload"])) refresh();
    else if (differs(["downloads", "torrents", "manga", "hasServer"])) frame();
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
  fill(box, el("i.spinner"), scan.message + of);
}

// --- how it looks -----------------------------------------------------------------------

function look() {
  const theme = state.app.theme;
  const style = document.documentElement.style;
  Object.keys(theme).forEach((name) => {
    if (name === "isLight") return;
    style.setProperty("--" + name.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase()), theme[name]);
  });
  const parts = [1, 3, 5].map((i) => parseInt(theme.text.slice(i, i + 2), 16)).join(",");
  const ground = [1, 3, 5].map((i) => parseInt(theme.background.slice(i, i + 2), 16)).join(",");
  style.setProperty("--ink", parts);
  style.setProperty("--ground", ground);
  document.body.classList.toggle("light", theme.isLight);
  document.body.classList.toggle("still", state.app.reducesMotion);
  document.querySelector("meta[name=theme-color]").content = theme.background;
  dress(state.app.holiday, state.app.holidayMoves);
}

// --- logging in --------------------------------------------------------------------------------

function logIn() {
  dialog("Log in with AniList", (box, close) => {
    const code = field("2. Paste it here", "", null, { autocomplete: "off" });
    const enter = async () => {
      if (!code.value.trim()) return;
      const isIn = await attempt(() => api("anilist/login", { code: code.value }), "Logged in");
      if (!isIn) return;
      close();
      dispatchEvent(new Event("changed"));
    };
    code.addEventListener("keydown", (e) => e.key === "Enter" && enter());
    add(box, [
      el("p", null, "Your lists, progress and scores stay the same everywhere."),
      el("a.word", { href: state.app.loginAddress, target: "_blank", rel: "noopener" }, icon("open"), "1. Get a code from AniList"),
      code,
      el("footer", null, filled(null, "Log in", enter), word(null, "Cancel", close)),
    ]);
  });
}

/** Asks for the password, over everything. */
function lock() {
  if (document.querySelector(".lock")) return;
  const said = el("p.said", { role: "alert" });
  const password = field("Password", "", null, { type: "password", autocomplete: "current-password" });
  const form = el(
    "form",
    null,
    el("img", { src: "logo.png", alt: "" }),
    el("h1", null, "Sabiko"),
    el("p", null, "The password is under Settings › Network on the computer Sabiko runs on."),
    password,
    said,
    el("button.filled", { type: "submit" }, "Open"),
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
    fill(app, empty("info", "Sabiko can't be reached", e.message, filled("refresh", "Try again", () => location.reload())));
    return;
  }
  look();
  fill(app, main);
  startRemote();
  startShell();
  addEventListener("hashchange", open);
  addEventListener("changed", refresh);
  addEventListener("app-resumed", refresh);
  addEventListener("plugins", frame);
  addEventListener("moved", () => shown && (shown.address = location.hash));
  addEventListener("scroll", onScroll, { passive: true });
  addEventListener("keydown", (e) => {
    if (e.key === "Escape" && closeLast()) e.stopImmediatePropagation();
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
