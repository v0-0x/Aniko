// Searching AniList, with everything it can be narrowed to.

import {
  api, attempt, choices, dialog, el, empty, field, fill, filled, go, heading, iconButton, later,
  loading, select, sentence, state, toast, word,
} from "./ui.js";
import { posters } from "./cards.js";

const SORTS = [
  ["", "Best match"],
  ["TRENDING_DESC", "Trending"],
  ["POPULARITY_DESC", "Most popular"],
  ["SCORE_DESC", "Highest rated"],
  ["START_DATE_DESC", "Newest"],
  ["START_DATE", "Oldest"],
  ["TITLE_ROMAJI", "By title"],
];
const SEASONS = ["WINTER", "SPRING", "SUMMER", "FALL"];

let filters = null;
let tags = null;

/** The words of an address that can be there more than once. */
const MANY = ["genre", "xgenre", "tag", "xtag", "format", "status", "source"];
const ONE = ["q", "type", "season", "year", "sort", "country", "from", "to", "score", "min", "max", "list"];

export async function search(root, params, asked) {
  filters = filters || (await api("filters"));
  /** Counts searches: an answer to an earlier one isn't shown. */
  let turn = 0;
  let remember = 0;
  const has = (name) => asked.get(name) || "";
  const all = (name) => asked.getAll(name);

  const text = field("Search", has("q"), null, { class: "large", type: "search" });
  const controls = el("div.controls");
  const kept = el("div.kept");
  const results = el("div");
  fill(root, el("div.content", null, text, controls, kept, results));

  /** The same search with something changed: `""` takes it away. */
  const change = (changes) => {
    const next = new URLSearchParams();
    ONE.forEach((name) => {
      const value = name in changes ? changes[name] : has(name);
      if (value) next.set(name, value);
    });
    MANY.forEach((name) => (changes[name] || all(name)).forEach((value) => next.append(name, value)));
    if (next.toString() === asked.toString()) return;
    asked = next;
    // Going back leaves the search, not its last letter.
    history.replaceState(null, "", "#/search?" + next);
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
    const single = ["season", "year", "country", "from", "to", "score", "min", "max", "list"];
    const count = MANY.reduce((n, name) => n + all(name).length, 0) + single.filter(has).length;
    const isSearching = has("q").trim().length >= 2 || count > 0;
    text.placeholder = isManga ? "Search manga" : "Search anime";
    showControls(isManga, count, isSearching || has("sort"));
    kept.textContent = "";
    if (!isSearching) {
      api("searches").then((searches) => mine === turn && showKept(searches), () => {});
    } else {
      // It's still there after a moment: that was meant.
      const query = asked.toString();
      remember = setTimeout(() => api("searches/recent", { query }).catch(() => {}), 4000);
    }
    find(mine, isSearching);
  };

  const showControls = (isManga, count, canKeep) => {
    const years = [["", "Any year"]];
    for (let y = new Date().getFullYear() + 1; y >= filters.firstYear; y -= 1) years.push([String(y), String(y)]);
    const seasons = [["", "Any season"]].concat(SEASONS.map((s) => [s, sentence(s)]));
    const clear = {};
    ONE.concat(MANY).forEach((name) => (clear[name] = MANY.includes(name) ? [] : ""));
    ["q", "type", "sort"].forEach((name) => delete clear[name]);
    fill(
      controls,
      choices([["", "Anime"], ["MANGA", "Manga"]], has("type"), (type) => change({ type, format: [] })),
      word("filter", count ? `Filters · ${count}` : "Filters", () => showFilters({ isManga, has, all, change })),
      !isManga && select(seasons, has("season"), (season) => change({ season })),
      select(years, has("year"), (year) => change({ year })),
      select(SORTS, has("sort"), (sort) => change({ sort })),
      count > 0 && word("close", "Clear", () => change(clear)),
      canKeep && word("star", "Save this search", keep),
    );
  };

  const keep = () =>
    attempt(async () => {
      const before = (await api("searches")).saved.length;
      const now = (await api("searches", { query: asked.toString() })).saved.length;
      toast(now > before ? "Saved. It's where the search is empty." : "Not saved any more");
    });

  const showKept = (searches) => {
    const list = (name, items, more) =>
      items.length > 0 &&
      el(
        "div.controls",
        null,
        el("small", null, name),
        items.map((s) => word(null, s.name, () => go("/search?" + s.query))),
        more,
      );
    const forget = async () => showKept(await api("searches/recent", undefined, "DELETE"));
    fill(
      kept,
      list("Saved", searches.saved),
      list("Recent", searches.recent, iconButton("close", "Forget them", forget)),
    );
  };

  /** Shows what's found, and more of it at the end of the page. */
  const find = async (mine, isSearching) => {
    fill(results, loading());
    const address = asked.toString();
    const more = async (page) => {
      const found = await api(`search?${address}&page=${page}`);
      if (mine !== turn) return;
      if (page === 1) results.textContent = "";
      if (page === 1 && !found.items.length) {
        results.append(empty("search", "Nothing found", "Try another of its names, or fewer filters."));
        return;
      }
      if (page === 1 && !isSearching) results.append(heading("Trending now"));
      results.append(posters(found.items));
      if (!found.hasMore) return;
      const next = word("down", "More", () => {
        next.remove();
        more(page + 1).catch((e) => toast(e.message, true));
      }, { class: "more" });
      results.append(next);
      const watch = new IntersectionObserver((seen) => {
        if (!seen.some((s) => s.isIntersecting)) return;
        watch.disconnect();
        if (next.isConnected) next.click();
      }, { rootMargin: "800px" });
      watch.observe(next);
    };
    try {
      await more(1);
    } catch (e) {
      if (mine !== turn) return;
      fill(results, empty("info", "Couldn't search", e.message, word("refresh", "Try again", show)));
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

/** Names that can be wanted, unwanted, or neither. */
function picks(names, wanted, unwanted, onchange) {
  return names.map((name) => {
    const mark = () => (wanted.includes(name) ? "on" : unwanted.includes(name) ? "not" : "");
    const button = word(null, name, () => {
      const [was, at] = [mark(), (list) => list.indexOf(name)];
      if (was === "") wanted.push(name);
      if (was === "on") {
        wanted.splice(at(wanted), 1);
        unwanted.push(name);
      }
      if (was === "not") unwanted.splice(at(unwanted), 1);
      button.className = "word " + mark();
      onchange();
    }, { class: mark() });
    return button;
  });
}

function showFilters({ isManga, has, all, change }) {
  const chosen = {};
  MANY.forEach((name) => (chosen[name] = all(name)));
  ["country", "from", "to", "score", "min", "max", "list"].forEach((name) => (chosen[name] = has(name)));
  dialog("Filters", (box, close) => {
    box.classList.add("wide");
    const part = (name, ...more) => el("section", null, el("small", null, name), more);
    const several = (options, name) =>
      el("div.choices", null, options.map(([value, label]) => {
        const button = word(null, label, () => {
          const at = chosen[name].indexOf(value);
          if (at < 0) chosen[name].push(value);
          else chosen[name].splice(at, 1);
          button.classList.toggle("on", at < 0);
        }, { class: chosen[name].includes(value) ? "on" : "" });
        return button;
      }));
    const one = (options, name) => choices(options, chosen[name], (value) => (chosen[name] = value));
    const number = (name, hint) => {
      const input = field(hint, chosen[name], null, { type: "number", min: 1, class: "short" });
      input.addEventListener("input", () => (chosen[name] = input.value));
      return input;
    };
    const tagBox = el("div.choices");
    const showTags = (text) => {
      const find = text.trim().toLowerCase();
      const popular = filters.popularTags.concat(chosen.tag, chosen.xtag).filter((t, i, list) => list.indexOf(t) === i);
      const names = find ? (tags || []).map((t) => t.name).filter((t) => t.toLowerCase().includes(find)).slice(0, 80) : popular;
      fill(tagBox, picks(names, chosen.tag, chosen.xtag, () => {}));
    };
    const findTag = field("Find a tag", "", null, { class: "narrow" });
    findTag.addEventListener("input", async () => {
      tags = tags || (await api("tags").catch(() => []));
      showTags(findTag.value);
    });
    showTags("");
    const unit = isManga ? "chapters" : "episodes";
    const apply = () => {
      close();
      change(chosen);
    };
    box.append(
      el(
        "div.scroll",
        null,
        part("Genres: once for yes, twice for no", el("div.choices", null, picks(filters.genres, chosen.genre, chosen.xgenre, () => {}))),
        part("Format", several(isManga ? filters.mangaFormats : filters.formats, "format")),
        part("Status", several(filters.statuses, "status")),
        part("Years", el("div.controls", null, number("from", "From"), el("span", null, "to"), number("to", "To"))),
        part("Score at least", one([["", "Any"]].concat(filters.scores.map((s) => [String(s), s + "%"])), "score")),
        part("How many " + unit, el("div.controls", null, number("min", "At least"), el("span", null, "to"), number("max", "At most"))),
        part("Country", one([["", "Any"]].concat(filters.countries), "country")),
        part("Made from", several(filters.sources, "source")),
        state.app.viewer && part("Your list", one([["", "Any"], ["on", "On my list"], ["off", "Not on my list"]], "list")),
        part("Tags", findTag, tagBox),
      ),
      el("footer", null, filled("search", "Show", apply), word(null, "Cancel", close)),
    );
  });
}
