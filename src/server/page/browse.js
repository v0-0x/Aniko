// The user's lists and the schedule.

import {
  api, chip, choices, countdown, el, empty, field, fill, filled, iconButton, menu, onHold, picture,
  query, signed, state, timeOfDay, word,
} from "./ui.js";
import { address, formatName, mediaMenu, posters, statusName } from "./cards.js";
import { slot } from "./plugins.js";

// --- the lists ------------------------------------------------------------------------

export const has = (text) => (media) => media.titles.some((t) => t.toLowerCase().includes(text));

const ORDERS = [["activity", "Last updated"], ["title", "Title"], ["score", "Score"], ["progress", "Progress"]];

export async function lists(root, params, asked) {
  const hasManga = state.app.hasManga;
  let kind = hasManga && asked.get("kind") === "MANGA" ? "MANGA" : "ANIME";
  let shown = asked.get("list");
  let [order, filter, all] = ["activity", "", []];

  /** The address says which list it is, to come back to it. */
  const choose = (list, of) => {
    [shown, kind] = [list, of || kind];
    history.replaceState(history.state, "", "#/lists" + query({ kind: kind === "MANGA" ? kind : null, list }));
    dispatchEvent(new Event("moved"));
    if (of) update();
    else show();
  };
  const kinds = () =>
    hasManga &&
    el("div.choices", null, [["ANIME", "Anime"], ["MANGA", "Manga"]].map(([one, name]) => chip(name, one === kind, () => choose(null, one))));
  const frame = (...parts) => fill(root, el("div.content", null, el("div.title", null, el("h1", null, "My lists"), kinds()), parts));

  const show = () => {
    const first = all.find((list) => list.items.length);
    if (!first) return nothing();
    const list = all.find((one) => one.status === shown) || first;
    const grid = el("div");
    const fillGrid = () => {
      const items = list.items.filter(has(filter.toLowerCase().trim()));
      const none = filter.trim()
        ? empty("search", "Nothing matches", "No title on this list has that in it.")
        : empty("listChecks", "Nothing here yet", `Add ${kind === "MANGA" ? "manga" : "anime"} to your list from their page.`);
      fill(grid, items.length ? posters(items) : none);
    };
    const search = field("Filter…", filter, null, { "aria-label": "Filter by title" });
    search.addEventListener("input", () => {
      filter = search.value;
      fillGrid();
    });
    const sort = (e) =>
      menu(
        e.currentTarget,
        [{ heading: "Sort by" }].concat(
          ORDERS.map(([value, label]) => ({
            label,
            isOn: order === value,
            act: () => {
              order = value;
              update();
            },
          })),
        ),
      );
    const statuses = all.map((one) => chip(one.name, one === list, () => choose(one.status), one.items.length));
    const orderName = ORDERS.find(([value]) => value === order)[1];
    frame(el("div.which", null, el("div.choices", null, statuses), el("div.narrowed", null, signed("search", search), iconButton("arrange", `Sort: ${orderName}`, sort))), grid);
    return fillGrid();
  };
  const nothing = () => {
    const one = kind === "MANGA" ? "a manga" : "an anime";
    const text = state.app.viewer
      ? `Add ${one} to your list from its page.`
      : `Log in to see your AniList lists, or add ${one} from its page to start one here.`;
    const login = () => dispatchEvent(new Event("login"));
    frame(empty("listChecks", "Your lists are empty", text, !state.app.viewer && filled("login", "Log in with AniList", login)));
  };
  const update = async () => {
    all = await api("lists" + query({ order, kind }));
    show();
  };
  await update();
  return { update };
}

// --- the schedule ------------------------------------------------------------------------------

/** Yesterday, today and the week after it. */
const DAYS = 9;
/** Whether what isn't on the user's list shows too. */
const SHOWS_ALL = "schedule-all";

/** What airs, when, and where it stands on the list. */
function airingLine({ at, episode, media }) {
  const left = at - Date.now() / 1000;
  const facts = [
    `Episode ${episode}${media.count ? ` / ${media.count}` : ""}`,
    formatName(media.format),
    media.entry && statusName(media.entry.status),
  ];
  const line = el(
    "a.line",
    { href: address(media), class: left < 0 ? "aired" : "" },
    picture(media.cover),
    el("span", null, el("strong", null, media.title), el("em", null, facts.filter(Boolean).join(" · "))),
    el("span.when", null, el("strong", null, timeOfDay(at)), el("em", null, left < 0 ? "Aired" : "in " + countdown(left))),
  );
  onHold(line, mediaMenu(media, [{ icon: "info", label: "Anime page", act: () => (location.hash = address(media)) }, "line"]));
  return line;
}

export async function schedule(root) {
  let showsAll = localStorage.getItem(SHOWS_ALL) === "yes";
  const days = Array.from({ length: DAYS + 1 }, (_, n) => {
    const date = new Date();
    date.setHours(0, 0, 0, 0);
    date.setDate(date.getDate() + n - 1);
    return date;
  });
  const [start, end] = [days[0], days[DAYS]].map((date) => date.getTime() / 1000);
  const update = async () => {
    const airing = await api("schedule" + query({ start, end }));
    const choose = (isAll) => {
      localStorage.setItem(SHOWS_ALL, isAll ? "yes" : "no");
      showsAll = isAll;
      show();
    };
    const show = () => {
      const shown = airing.filter((one) => showsAll || one.media.entry);
      const parts = days.slice(0, DAYS).map((date, n) => {
        const [from, to] = [date.getTime() / 1000, days[n + 1].getTime() / 1000];
        const items = shown.filter((one) => one.at >= from && one.at < to);
        const name = date.toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });
        return items.length > 0 && el("section.day", null, el("p", null, n === 1 && el("b", null, "Today · "), name), el("div", null, items.map(airingLine)));
      });
      const why = showsAll ? "No episodes found." : "Nothing from your list airs this week.";
      const none = empty("calendar", "Nothing scheduled", why, !showsAll && word(null, "Show all", () => choose(true)));
      const by = choices([["mine", "My list"], ["all", "All"]], showsAll ? "all" : "mine", (chosen) => choose(chosen === "all"));
      fill(root, el("div.content", null, slot("schedule-screen-top"), el("div.title", null, el("h1", null, "Schedule"), by), shown.length ? parts : none, slot("schedule-screen-bottom")));
    };
    show();
  };
  await update();
  return { update };
}
