// The extensions that are installed, and the marketplace. Only the computer
// Sabiko runs on can install and change them.

import {
  api, attempt, choices, confirm, dialog, el, empty, field, fill, filled, grid, heading, icon, iconButton,
  loading, menu, onHold, picture, plural, select, state, tabs, timeOfDay, toast, toggle, word,
} from "./ui.js";

const SORTS = [
  ["stars", "Most stars first", (a, b) => b.stars - a.stars],
  ["new", "Latest changes first", (a, b) => (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : 0)],
  ["name", "By name", (a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())],
];

const changed = () => dispatchEvent(new Event("changed"));
const act = (what) => attempt(what).then((isDone) => isDone && changed());
const path = (one, what) => `extensions/${encodeURIComponent(one.id)}${what ? "/" + what : ""}`;
const website = (url, label, symbol) =>
  /^https?:\/\//.test(url) && { icon: symbol, label, act: () => window.open(url, "_blank", "noopener") };

// --- dialogs --------------------------------------------------------------------------

/** What a plugin asks for, to allow it when it isn't yet. */
async function permissions(one) {
  let asks;
  if (!(await attempt(async () => (asks = await api(path(one, "permissions")))))) return;
  const canAllow = state.app.isHere && !(one.isOn && one.isAllowed);
  const symbols = { usual: "check", login: "key", web: "globe" };
  dialog(canAllow ? `Allow ${one.name}?` : `What ${one.name} may do`, (box, close) => {
    const allow = () => {
      close();
      act(() => api(path(one, "permissions"), asks.asked));
    };
    const point = ({ topic, text, reason, isRisky }) =>
      el("p.point", { class: isRisky ? "bad" : "" }, icon(symbols[topic]), el("span", null, text, reason && el("em", null, `“${reason}”`)));
    box.append(
      el("p", null, "It asks to:"),
      el("div", null, asks.points.map(point)),
      el("div", null, asks.remarks.map((text) => el("p.note", null, text))),
      el("footer", null, canAllow ? [filled("shield", "Allow and turn on", allow), word(null, "Not now", close)] : word(null, "Close", close)),
    );
  });
}

function control(one, values) {
  const set = (value) => (values[one.name] = value);
  const name = one.label || one.name;
  if (one.type === "switch") return toggle(values[one.name] === "true", name, (isOn) => set(String(isOn)));
  if (one.type === "select") return select(one.options.map((option) => [option.value, option.label]), values[one.name], set);
  const input = field(one.default, values[one.name], null, { "aria-label": name });
  input.addEventListener("input", () => set(input.value));
  return input;
}

async function setUp(one) {
  let form;
  if (!(await attempt(async () => (form = await api(path(one, "settings")))))) return;
  const { fields, values } = form;
  dialog(`Set up ${one.name}`, (box, close) => {
    const save = () => {
      close();
      act(() => api(path(one, "settings"), values));
    };
    const line = (of) =>
      el("div.asked", null, el("strong", null, of.label || of.name), control(of, values), of.description && el("p", null, of.description));
    box.append(el("div", null, fields.map(line)), el("footer", null, filled("check", "Save", save), word(null, "Cancel", close)));
  });
}

async function log(one) {
  let lines;
  if (!(await attempt(async () => (lines = await api(path(one, "log")))))) return;
  dialog(one.name, (box) => {
    const all = el("div.log.scroll", null, lines.map((line) => el("p", { class: "is-" + line.level }, el("small", null, timeOfDay(line.at)), line.text)));
    box.append(lines.length ? all : el("p", null, "Nothing yet. It only runs once it's needed."));
    all.scrollTop = all.scrollHeight;
  });
}

function remove(one) {
  confirm(`Remove ${one.name}?`, "Its settings and what it kept go too.", "Remove", () => act(() => api(path(one), undefined, "DELETE")));
}

/** Installs one, or its latest version, and asks for what it needs. */
async function install(address) {
  let one;
  const isDone = await attempt(async () => {
    one = await api("extensions", { address });
  });
  if (!isDone) return;
  toast(`${one.name} is installed`, false, true);
  changed();
  if (one.isPlugin && !one.isAllowed) permissions(one);
}

function askAddress(title, text, value, placeholder, label, symbol, done) {
  dialog(title, (box, close) => {
    const input = field(placeholder, value, null, { type: "url", autocomplete: "off" });
    const enter = () => {
      if (!input.value.trim()) return;
      close();
      done(input.value.trim());
    };
    input.addEventListener("keydown", (e) => e.key === "Enter" && enter());
    box.append(el("p", null, text), input, el("footer", null, filled(symbol, label, enter), word(null, "Cancel", close)));
  });
}

const fromAddress = () =>
  askAddress("Install an extension", "The address of its manifest. Only install what you trust.", "", "https://…/manifest.json", "Install", "download", install);

// --- lines ----------------------------------------------------------------------------------

/** An extension with its icon, and what there's to do with it at the end. */
function line(one, facts, isBad, items, ...more) {
  const texts = facts.concat((one.description || "").replace(/\s+/g, " ").trim()).filter(Boolean);
  const all = items.filter(Boolean);
  const box = el(
    "div.line.extension",
    { title: one.description || null },
    one.icon ? picture(one.icon) : el("span.picture.sign", null, icon("puzzle")),
    el("span", null, el("strong", null, one.name), el("em", { class: isBad ? "bad" : "" }, texts.join(" · "))),
    more,
    all.length > 0 && iconButton("more", "More", (e) => menu(e.currentTarget, all)),
  );
  if (all.length) onHold(box, (anchor) => menu(anchor, all));
  return box;
}

function installedLine(one, newer) {
  const { isHere } = state.app;
  const facts = ["v" + one.version, one.author, one.lang.toUpperCase(), one.isRunning && "Running", one.problem];
  const items = [
    isHere && one.hasSettings && { icon: "settings", label: "Set it up", act: () => setUp(one) },
    one.isPlugin && { icon: "shield", label: "What it may do", act: () => permissions(one) },
    isHere && { icon: "file", label: "What it logged", act: () => log(one) },
    website(one.website, "Its website", "open"),
    website(one.readme, "More about it", "book"),
    isHere && { icon: "trash", label: "Remove…", act: () => remove(one) },
  ];
  const turn = (isOn) => {
    if (isOn && !one.isAllowed) {
      changed();
      return permissions(one);
    }
    return act(() => api(path(one, "on"), { isOn }));
  };
  const isNewer = newer && newer !== one.version;
  return line(
    one,
    facts,
    one.problem,
    items,
    isHere && isNewer && word("raise", `Update to ${newer}`, busy(() => install(one.address))),
    isHere ? toggle(one.isOn, one.name, turn) : el("em.when", null, one.isOn ? "On" : "Off"),
  );
}

/** What a button does, which can't be pressed again meanwhile. */
const busy = (what) => async (e) => {
  const button = e.currentTarget;
  button.disabled = true;
  await what();
  button.disabled = false;
};

// --- the page ------------------------------------------------------------------------------------

export async function extensions(root, params, asked) {
  let tab = asked.get("tab") === "marketplace" ? "marketplace" : "installed";
  let { installed, kinds } = await api("extensions");
  let updates = {};
  let entries = null;
  let missing = {};
  const look = { text: "", kind: "", sort: "stars", showsBroken: false };
  const panel = el("div.panel");
  const nav = el("div");

  const mine = () => {
    if (!installed.length) {
      return empty("puzzle", "No extensions yet", "Find some in the marketplace.", state.app.isHere && filled("search", "Open the marketplace", () => choose("marketplace")));
    }
    return kinds.map((kind) => {
      const some = installed.filter((one) => one.kind === kind.id);
      return some.length > 0 && [heading(kind.name, some.length), el("div.rows", null, some.map((one) => installedLine(one, updates[one.id])))];
    });
  };

  const load = async (refresh) => {
    try {
      entries = await api("extensions/marketplace" + (refresh ? "?refresh=true" : ""));
    } catch (e) {
      const again = word("refresh", "Try again", () => load(true));
      if (tab === "marketplace") fill(panel, empty("cloudOff", "Couldn't load the marketplace", e.message, again));
      return;
    }
    show();
    try {
      missing = await api("extensions/missing");
      if (tab === "marketplace") fillMarket();
    } catch (e) {
      // It's only a note.
    }
  };

  const list = el("div");
  const marketLine = (one) => {
    const known = installed.find((e) => e.id === one.id);
    const kind = kinds.find((k) => k.id === one.type) || { name: "Something else", isSupported: false };
    const lacks = missing[one.manifestURI] || [];
    const facts = [
      kind.name,
      one.author,
      one.lang.toUpperCase(),
      one.stars > 0 && `★ ${one.stars}`,
      one.workingTag && "Works",
      one.brokenTag && "Broken",
      one.deprecatedTag && "Outdated",
      lacks.length > 0 && `Partly works: needs ${lacks.join(", ")}`,
    ];
    const items = [website(one.website, "Its website", "open"), website(one.permalink, "Its malware scan", "shield")];
    const get = busy(() => install(one.manifestURI));
    const does = () => {
      if (known && known.version === one.version) return el("em.when", null, "Installed");
      if (!kind.isSupported) return el("em.when", { title: "Sabiko can't use these, as Aniko." }, "Not supported");
      if (!state.app.isHere) return null;
      return known ? word("raise", "Update", get) : word("download", "Install", get);
    };
    return line(one, facts, one.brokenTag, items, does());
  };
  const fillMarket = () => {
    const words = look.text.trim().toLowerCase();
    const has = (one) =>
      (!look.kind || one.type === look.kind) &&
      (look.showsBroken || !(one.brokenTag || one.deprecatedTag)) &&
      [one.name, one.description, one.author].some((text) => text.toLowerCase().includes(words));
    const some = entries.filter(has).sort(SORTS.find(([id]) => id === look.sort)[2]);
    fill(list, some.length ? grid("rows", some, marketLine) : empty("puzzle", "Nothing found", "Try other words."));
  };

  const more = (e) => {
    const sorts = SORTS.map(([id, label]) => ({
      label,
      isOn: look.sort === id,
      act: () => {
        look.sort = id;
        fillMarket();
      },
    }));
    const broken = () => {
      look.showsBroken = !look.showsBroken;
      fillMarket();
    };
    const again = () => {
      entries = null;
      show();
      load(true);
    };
    menu(
      e.currentTarget,
      sorts.concat([
        { heading: "The list" },
        { label: "Show broken ones", isOn: look.showsBroken, act: broken },
        { icon: "refresh", label: "Load the list again", act: again },
        state.app.isHere && { icon: "link", label: "Another marketplace…", act: () => elsewhere(again) },
      ]),
    );
  };

  const market = () => {
    if (!entries) {
      load(false);
      return loading();
    }
    const search = field("Search", look.text, null, { class: "narrow", type: "search" });
    search.addEventListener("input", () => {
      look.text = search.value;
      fillMarket();
    });
    const number = (kind) => entries.filter((one) => one.type === kind.id).length;
    const all = [["", "All"]].concat(kinds.map((kind) => [kind.id, `${kind.name} ${number(kind)}`]));
    const by = choices(all, look.kind, (kind) => {
      look.kind = kind;
      fillMarket();
    });
    fillMarket();
    return [el("div.controls", null, search, by, iconButton("filter", "Order", more)), list];
  };

  const choose = (chosen) => {
    tab = chosen;
    history.replaceState(null, "", "#/extensions" + (tab === "installed" ? "" : "?tab=" + tab));
    dispatchEvent(new Event("moved"));
    show();
  };
  const show = () => {
    fill(nav, tabs([["installed", "Installed", installed.length], ["marketplace", "Marketplace"]], tab, choose));
    fill(panel, tab === "installed" ? mine() : market());
  };

  const lookForUpdates = busy(async () => {
    await attempt(async () => (updates = await api("extensions/updates")));
    const count = Object.keys(updates).length;
    toast(count ? `${plural(count, "extension")} can be updated` : "Everything is up to date", false, true);
    if (count) show();
  });
  const { isHere } = state.app;
  fill(
    root,
    el(
      "div.content.extensions",
      null,
      el(
        "div.title",
        null,
        el("h1", null, "Extensions"),
        isHere && el("span.buttons", null, word("link", "Install from an address", fromAddress), installed.length > 0 && word("refresh", "Look for updates", lookForUpdates)),
      ),
      el("p", null, "More places to find torrents, streams and manga, and plugins that add to Sabiko. Seanime's work here too."),
      !isHere && el("p.note", null, "They're installed and set up on the computer Sabiko runs on."),
      nav,
      panel,
    ),
  );
  show();
  const update = async () => {
    ({ installed, kinds } = await api("extensions"));
    if (tab === "installed" || !entries) show();
    else fillMarket();
  };
  return { update };
}

async function elsewhere(done) {
  let now;
  if (!(await attempt(async () => (now = await api("settings"))))) return;
  askAddress("Another marketplace", "The address of its list. Seanime's works.", now.settings.extensions.marketplaceUrl, "https://…/marketplace.json", "Use it", "check", async (marketplaceUrl) => {
    if (await attempt(() => api("settings", { extensions: { marketplaceUrl } }))) done();
  });
}
