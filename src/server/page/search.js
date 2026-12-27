// Searching AniList, with everything it can be narrowed to.

import {
  api, attempt, chip, el, empty, field, fill, go, icon, iconButton, later, loading, select, sentence,
  signed, state, toast, word,
} from "./ui.js";
import { posters } from "./cards.js";
import { MANY, ONE, chosenWords, choicesFor, panel } from "./filters.js";

const SORTS = [
  ["", "Best match / trending"],
  ["TRENDING_DESC", "Trending"],
  ["POPULARITY_DESC", "Most popular"],
  ["SCORE_DESC", "Highest rated"],
  ["START_DATE_DESC", "Newest"],
  ["START_DATE", "Oldest"],
  ["TITLE_ROMAJI", "By title"],
];
const SEASONS = ["WINTER", "SPRING", "SUMMER", "FALL"];
/** What's in the address besides the panel's filters. */
const BESIDES = ["q", "type", "season", "year", "sort"];

/** How long a search stays before it counts as made. */
const MADE = 2500;

let filters = null;

export async function search(root, params, asked) {
  filters = filters || (await api("filters"));
  /** Counts searches: an answer to an earlier one isn't shown. */
  let turn = 0;
  let remember = 0;
  let details = null;
  const has = (name) => asked.get(name) || "";

  const text = field("Search by title…", has("q"), null, { class: "large", type: "search", "aria-label": "Search by title" });
  const [kinds, controls, below, results] = [el("div.kinds"), el("div.search-controls"), el("div"), el("div")];
  fill(
    root,
    el(
      "div.content",
      null,
      el("div.title", null, el("h1", null, "Search"), kinds),
      el("div.search", null, signed("search", text), controls, below),
      results,
    ),
  );

  /** The same search with something changed: `""` takes it away. */
  const change = (changes) => {
    const next = new URLSearchParams();
    BESIDES.concat(ONE).forEach((name) => {
      const value = name in changes ? changes[name] : has(name);
      if (value) next.set(name, value);
    });
    MANY.forEach((name) => (changes[name] || asked.getAll(name)).forEach((value) => next.append(name, value)));
    if (next.toString() === asked.toString()) return;
    asked = next;
    // Going back leaves the search, not its last letter.
    history.replaceState(history.state, "", "#/search?" + next);
    dispatchEvent(new Event("moved"));
    show();
  };

  const type = later(() => change({ q: text.value }), 450);
  text.addEventListener("input", type);
  text.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    text.blur();
    change({ q: text.value });
  });

  const show = () => {
    const mine = (turn += 1);
    clearTimeout(remember);
    const isManga = has("type") === "MANGA";
    const count = MANY.concat(ONE).reduce((n, name) => n + asked.getAll(name).length, 0);
    const isSearching = has("q").trim().length >= 2 || count > 0 || Boolean(has("season") || has("year"));
    const toKind = (type) => () => {
      const known = choicesFor(filters, type === "MANGA").format.map(([value]) => value);
      change({ type, format: asked.getAll("format").filter((value) => known.includes(value)) });
      if (details) details = panel(filters, type === "MANGA", () => asked, change);
      if (details) show();
    };
    fill(kinds, state.app.hasManga && [["", "Anime"], ["MANGA", "Manga"]].map(([one, name]) => chip(name, has("type") === one, toKind(one))));
    fill(below);
    showControls(count, isSearching);
    if (details) {
      details.show();
      fill(below, details.box);
    } else if (isSearching) {
      fill(below, chosenWords(filters, isManga, asked, change));
    } else {
      api("searches").then((searches) => mine === turn && showKept(searches), () => {});
    }
    // It's still there after a moment: that was meant.
    const query = asked.toString();
    if (isSearching) remember = setTimeout(() => api("searches/recent", { query }).catch(() => {}), MADE);
    find(mine);
  };

  const showControls = (count, isSearching) => {
    const years = [["", "Any year"]];
    for (let year = new Date().getFullYear() + 1; year >= filters.firstYear; year -= 1) years.push([String(year), String(year)]);
    const clear = { season: "", year: "" };
    ONE.forEach((name) => (clear[name] = ""));
    MANY.forEach((name) => (clear[name] = []));
    const by = (options, name) => select(options, has(name), (value) => change({ [name]: value }));
    const toggle = () => {
      details = details ? null : panel(filters, has("type") === "MANGA", () => asked, change);
      show();
    };
    const keep = el("span");
    fill(
      controls,
      by([["", "Any season"]].concat(SEASONS.map((season) => [season, sentence(season)])), "season"),
      by(years, "year"),
      by(SORTS, "sort"),
      el(
        "div.buttons",
        null,
        word("filter", ["Filters", count > 0 && el("b", null, String(count))], toggle, { class: details ? "on" : "", "aria-expanded": String(Boolean(details)) }),
        (count > 0 || has("season") || has("year")) && iconButton("close", "Clear filters", () => change(clear)),
        keep,
      ),
    );
    if (!isSearching) return;
    const query = asked.toString();
    const showKeep = ({ saved }) => {
      const isSaved = saved.some((one) => one.query === query);
      const act = () => attempt(async () => showKeep(await api("searches", { query })));
      const label = isSaved ? "Remove from saved searches" : "Save this search";
      if (query === asked.toString()) fill(keep, iconButton(isSaved ? "bookmarkCheck" : "bookmark", label, act, { "aria-pressed": String(isSaved) }));
    };
    api("searches").then(showKeep, () => {});
  };

  /** Before anything is looked for: the searches that are kept. */
  const showKept = (searches) => {
    const list = (name, items, remove, more) =>
      items.length > 0 &&
      el(
        "div.kept",
        null,
        el("small", null, name),
        el(
          "div",
          null,
          items.map((one) =>
            el(
              "span",
              null,
              word(null, one.name, () => go("/search?" + one.query), { class: "small" }),
              el("button.off", { "aria-label": `Remove ${one.name}`, onclick: () => attempt(async () => showKept(await remove(one))) }, icon("close")),
            ),
          ),
        ),
        more,
      );
    const forget = (query) => api("searches/recent" + (query ? "?query=" + encodeURIComponent(query) : ""), undefined, "DELETE");
    const clear = word(null, "Clear", () => attempt(async () => showKept(await forget())), { class: "small quiet" });
    fill(
      below,
      list("Saved", searches.saved, (one) => api("searches", { query: one.query })),
      list("Recent", searches.recent, (one) => forget(one.query), clear),
    );
  };

  /** Shows what's found, and more of it at the end of the page. */
  const find = async (mine) => {
    fill(results, loading());
    const address = asked.toString();
    const more = async (page) => {
      const found = await api(`search?${address}&page=${page}`);
      if (mine !== turn) return;
      if (page === 1) results.textContent = "";
      if (page === 1 && !found.items.length) {
        results.append(empty("search", "Nothing found", "Try a different title or fewer filters."));
        return;
      }
      results.append(posters(found.items));
      if (!found.hasMore) return;
      const next = el("div.more", null, word(null, "Load more", () => {
        fill(next, el("i.spinner"));
        more(page + 1).then(
          () => next.remove(),
          (e) => {
            next.remove();
            toast(e.message, true);
          },
        );
      }));
      results.append(next);
      const watch = new IntersectionObserver((seen) => {
        if (!seen.some((s) => s.isIntersecting)) return;
        watch.disconnect();
        const button = next.querySelector("button");
        if (button) button.click();
      }, { rootMargin: "800px" });
      watch.observe(next);
    };
    try {
      await more(1);
    } catch (e) {
      if (mine !== turn) return;
      fill(results, empty("cloudOff", "Couldn't search AniList", e.message, word("refresh", "Try again", show)));
    }
  };

  show();
  // A phone's keyboard would cover what's trending.
  if (!has("q") && !state.isTv && matchMedia("(hover: hover)").matches) text.focus({ preventScroll: true });
  return {
    leave: () => {
      turn += 1;
      clearTimeout(remember);
    },
  };
}
