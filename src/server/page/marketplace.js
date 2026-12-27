// The marketplace: extensions that can be installed.

import {
  address, api, asked, attempt, el, empty, field, fill, grid, icon, iconButton, loading, menu, onHold, select,
  signed, state, toggle, word,
} from "./ui.js";
import { install } from "./extensiondialogs.js";

const SORTS = [
  ["stars", "Most starred", (a, b) => b.stars - a.stars],
  ["new", "Recently updated", (a, b) => (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : 0)],
  ["name", "Name", (a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())],
];

/** What an extension's row begins with. */
export const face = (one, isPale) =>
  el("span.face-of", { class: isPale ? "pale" : "" }, one.icon ? el("img", { src: address(one.icon), alt: "", onerror: (e) => e.target.replaceWith(icon("puzzle")) }) : icon("puzzle"));

export const website = (url, label, symbol) =>
  /^https?:\/\//.test(url) && { icon: symbol, label, act: () => window.open(url, "_blank", "noopener") };

/** What a button does, which can't be pressed again meanwhile. */
export const busy = (what) => async (e) => {
  const button = e.currentTarget;
  button.disabled = true;
  await what();
  button.disabled = false;
};

/** `kinds` are those an extension can be of, by their ids. */
export function marketplace(panel, kinds) {
  let installed = [];
  let entries = null;
  let missing = {};
  const look = { text: "", kind: "", sort: "stars", hidesBroken: true };
  const list = el("div");

  const row = (one) => {
    const known = installed.find((e) => e.id === one.id);
    const kind = kinds[one.type];
    const lacks = missing[one.manifestURI] || [];
    const facts = [
      kind ? kind.name : one.type,
      one.version && "v" + one.version,
      one.author,
      one.lang.toUpperCase(),
      one.stars > 0 && `★ ${one.stars}`,
      one.workingTag && "Working",
      one.brokenTag && "Broken",
      one.deprecatedTag && "Deprecated",
    ];
    const items = [website(one.website, "Website", "open"), website(one.permalink, "VirusTotal scan", "shield")].filter(Boolean);
    const get = busy(() => install(one.manifestURI));
    const isSupported = Boolean(kind) && kind.isSupported;
    const does = () => {
      if (known && known.version === one.version) return el("span.badge.good", null, icon("done"), el("span", null, "Installed"));
      if (!isSupported || !state.app.isHere) return null;
      return known
        ? word("raise", "Update", get, { class: "small", title: `Update to ${one.version}` })
        : word("download", "Install", get, { class: "small" });
    };
    const box = el(
      "div.line",
      null,
      face(one, one.brokenTag),
      el(
        "span",
        null,
        el("strong", { class: one.brokenTag ? "pale" : "" }, one.name),
        el("em", { class: one.brokenTag ? "bad" : one.deprecatedTag ? "warning" : "" }, facts.filter(Boolean).join(" · ")),
        one.description && el("small", { title: one.description }, one.description),
        (!isSupported || lacks.length > 0) &&
          el(
            "span.lacks",
            null,
            !isSupported && el("span.badge.warning", null, "Not supported"),
            lacks.length > 0 && el("span.badge.warning", { title: `Aniko doesn't support ${lacks.join(", ")}. Parts of this plugin won't work.` }, icon("alert"), `Needs ${lacks.join(", ")}`),
          ),
      ),
      el("div.acts", null, does(), items.length > 0 && iconButton("moreVertical", "More", (e) => menu(e.currentTarget, items))),
    );
    if (items.length) onHold(box, (at) => menu(at, items));
    return box;
  };

  const showList = () => {
    const words = look.text.trim().toLowerCase();
    const has = (one) =>
      (!look.kind || one.type === look.kind) &&
      (!look.hidesBroken || !(one.brokenTag || one.deprecatedTag)) &&
      [one.name, one.description, one.author].some((text) => text.toLowerCase().includes(words));
    const some = entries.filter(has).sort(SORTS.find(([id]) => id === look.sort)[2]);
    fill(list, some.length ? grid("rows.tall.extensions", some, row) : empty("search", "Nothing found"));
  };

  const load = async (refresh) => {
    try {
      entries = await api("extensions/marketplace" + (refresh ? "?refresh=true" : ""));
    } catch (e) {
      const again = word(null, "Retry", () => load(true));
      return panel.contains(list) && fill(list, empty("alert", "Couldn't load the marketplace", e.message, again));
    }
    if (panel.contains(list)) show(installed);
    // It's only a note, and takes long.
    missing = await api("extensions/missing").catch(() => ({}));
    if (panel.contains(list)) showList();
  };
  const reload = () => {
    entries = null;
    show(installed);
    load(true);
  };

  /** The order, and where the list is from. */
  const options = async (e) => {
    const anchor = e.currentTarget;
    const box = el("div.popover-form", null, loading());
    const sort = select(SORTS.map(([id, name]) => [id, name]), look.sort, (id) => {
      look.sort = id;
      showList();
    });
    const broken = toggle(look.hidesBroken, "Hide broken", (isOn) => {
      look.hidesBroken = isOn;
      showList();
    });
    const source = field("https://…/marketplace.json", "", async (marketplaceUrl) => {
      if (await attempt(() => api("settings", { extensions: { marketplaceUrl } }))) reload();
    });
    fill(
      box,
      asked("Sort", sort),
      el("label.apart", null, "Hide broken", broken),
      state.app.isHere && el("div.asked", null, el("b", null, "Source"), el("div.pair", null, signed("globe", source), iconButton("refresh", "Reload", reload))),
    );
    menu(anchor, [box], null, false, "popover");
    if (state.app.isHere) await attempt(async () => (source.value = (await api("settings")).settings.extensions.marketplaceUrl));
  };

  /** Draws it, with what's `known` to be installed. */
  function show(known) {
    installed = known;
    const search = field("Search…", look.text, null, { type: "search", "aria-label": "Search extensions" });
    search.addEventListener("input", () => {
      look.text = search.value;
      if (entries) showList();
    });
    const count = (id) => (entries || []).filter((one) => !id || one.type === id).length;
    const names = [["", `All types (${count()})`]].concat(Object.keys(kinds).map((id) => [id, `${kinds[id].name} (${count(id)})`]));
    const by = select(names, look.kind, (id) => {
      look.kind = id;
      if (entries) showList();
    });
    fill(panel, el("div.market-controls", null, signed("search", search), by, iconButton("filter", "Sort and source", options)), list);
    if (entries) return showList();
    fill(list, loading());
    load(false);
  }
  return show;
}
