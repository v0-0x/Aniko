// The user's anime in numbers: the lists, and what was watched by month and
// by year.

import { api, el, empty, fill, filled, go, heading, picture, plural, select, tabs, word } from "./ui.js";
import { address } from "./cards.js";

/** Always the same for a list. Told apart by everyone, in this order. */
const COLORS = {
  Watching: "#3987e5",
  Completed: "#d95926",
  Paused: "#199e70",
  Dropped: "#c98500",
  Planning: "#d55181",
  Rewatching: "#008300",
};

const many = (n) => Math.round(n).toLocaleString("en-US");

function time(minutes) {
  const all = Math.round(minutes);
  if (all < 60) return `${all}m`;
  return `${many(Math.floor(all / 60))}h${all % 60 ? ` ${all % 60}m` : ""}`;
}

const episodes = (watched) => plural(watched.episodes, "episode");

function tiles(all) {
  return el(
    "div.tiles",
    null,
    all.map(([value, name, about]) => el("div", null, el("strong", null, value), el("span", null, name), el("em", null, about))),
  );
}

/** Columns with their name below: `[{ name, title, height, value }, …]`. */
function columns(all) {
  const most = Math.max(1, ...all.map((one) => one.height));
  return el(
    "div.columns",
    null,
    all.map(({ name, title, height, value }) =>
      el(
        "div",
        { title },
        el("em", null, height > 0 ? value : ""),
        el("i", { style: { height: (height / most) * 9 + "rem" } }),
        el("span", null, name),
      ),
    ),
  );
}

/** Bars with their name before them: `[[name, count], …]`, the most first. */
function namedBars(all) {
  const most = all.length ? all[0][1] : 1;
  return el(
    "div.bars",
    null,
    all.map(([name, count]) =>
      el("div", null, el("span", null, name), el("i", { style: { width: (count / most) * 100 + "%" } }), el("em", null, many(count))),
    ),
  );
}

function table(head, rows) {
  const cells = (row, what) => el("tr", null, row.map((cell) => el(what, null, String(cell))));
  return el("table", null, head && el("thead", null, cells(head, "th")), el("tbody", null, rows.map((row) => cells(row, "td"))));
}

const nameOf = (date, month) => date.toLocaleDateString("en-US", { month });

/** The last months: how many episodes were watched in each. */
function lastMonths(months, asTables) {
  const all = months.map(({ month, watched }, i) => {
    const [year, number] = month.split("-").map(Number);
    const date = new Date(year, number - 1, 1);
    const full = `${nameOf(date, "short")} ${year}`;
    return {
      name: i === 0 || number === 1 ? full : nameOf(date, "short"),
      title: `${full}: ${episodes(watched)}, ${time(watched.minutes)}`,
      height: watched.episodes,
      value: many(watched.episodes),
      row: [full, watched.episodes, time(watched.minutes)],
    };
  });
  if (asTables) return table(["Month", "Episodes", "Time watched"], all.map((one) => one.row));
  return all.some((one) => one.height > 0) ? columns(all) : el("p", null, "Nothing watched yet.");
}

function byStatus(all) {
  return [
    el("div.parts", null, all.map(([name, count]) => el("i", { title: `${name}: ${many(count)}`, style: { flexGrow: count, background: COLORS[name] } }))),
    el("p.names", null, all.map(([name, count]) => el("span", null, el("i", { style: { background: COLORS[name] } }), name, el("em", null, many(count))))),
  ];
}

export async function stats(root) {
  let asTables = false;
  const update = async () => {
    const all = await api("stats");
    const days = all.minutes / 1440;
    const total = all.byStatus.reduce((n, [, count]) => n + count, 0);
    const none = el("p", null, "No anime yet.");
    const show = () => {
      const turn = word(asTables ? "chart" : "table", asTables ? "Charts" : "Tables", () => {
        asTables = !asTables;
        show();
      });
      fill(
        root,
        el(
          "div.content",
          null,
          el("div.title", null, el("h1", null, "Stats"), el("span.buttons", null, word("calendar", "Year in review", () => go("/year")), turn)),
          tiles([
            [many(all.anime), "Anime", "Not planned"],
            [many(all.completed), "Completed", "On your list"],
            [many(all.episodes), "Episodes", "With rewatches"],
            [days >= 1 ? `${days.toFixed(days < 10 ? 1 : 0)} days` : time(all.minutes), "Time watched", days >= 1 ? `${many(all.minutes / 60)} hours` : ""],
          ]),
          noted("Watched in Sabiko", "Episodes, last 12 months"),
          lastMonths(all.months, asTables),
          el(
            "div.halves",
            null,
            el("section", null, heading("Top genres"), all.genres.length ? (asTables ? table(null, all.genres) : namedBars(all.genres)) : none),
            el("section", null, noted("Your list", `${many(total)} anime`), total ? (asTables ? table(null, all.byStatus) : byStatus(all.byStatus)) : none.cloneNode(true)),
          ),
        ),
      );
    };
    show();
  };
  await update();
  return { update };
}

// --- a year -----------------------------------------------------------------------

/** A heading with what it's about in small. */
const noted = (name, note) => heading(name, null, el("em", null, note));

/** Anime with their place before them, and a value after: `{ media, facts, value }`. */
function ranked(all) {
  const line = ({ media, facts, value }, i) =>
    el(
      "a.line",
      { href: address(media) },
      all.length > 1 && el("em.rank", null, String(i + 1)),
      picture(media.cover),
      el("span", null, el("strong", null, media.title), el("em", null, facts)),
      value && el("em", null, value),
    );
  return el("div.lines", null, all.filter((one) => one.media).map(line));
}

const dayOf = (date, more) => date.toLocaleDateString("en-US", Object.assign({ month: "long", day: "numeric" }, more));

/** The first or the last episode of the year. */
function end(label, { media, episode, at }) {
  if (!media) return null;
  return el(
    "a.year-end",
    { href: address(media) },
    picture(media.cover),
    el(
      "span",
      null,
      el("small", null, label),
      el("strong", null, media.title),
      el("em", null, `Episode ${episode}`),
      el("em", null, dayOf(new Date(at * 1000))),
    ),
  );
}

function binge({ date, total, media }) {
  const facts = [total.episodes > 0 && episodes(total), time(total.minutes)];
  return el(
    "section",
    null,
    noted("Longest binge", "Busiest day"),
    el("strong.score", null, dayOf(new Date(date + "T12:00"), { weekday: "long" })),
    el("p", null, facts.filter(Boolean).join(" · ")),
    ranked([{ media, facts: "Watched most that day" }]),
  );
}

function review(all, year) {
  const { total, busiest, first, last, genres, anime, scored } = all;
  const hasWatched = anime.length > 0;
  const hours = total.minutes / 60;
  const months = all.months.map((watched, i) => {
    const date = new Date(year, i, 1);
    return {
      name: nameOf(date, "short"),
      title: `${nameOf(date, "long")}: ${episodes(watched)}`,
      height: watched.minutes,
      value: time(watched.minutes),
    };
  });
  const isOne = first && last && first.at === last.at;
  return [
    tiles(
      [
        hasWatched && [hours < 10 ? String(Math.round(hours * 10) / 10) : many(hours), "Hours watched", "In Sabiko"],
        hasWatched && [many(total.episodes), "Episodes", "Finished in Sabiko"],
        // Only a list that keeps the dates can say.
        all.completed != null && [many(all.completed), "Anime completed", "On your list"],
        hasWatched && [many(all.days), "Days watched", "In Sabiko"],
      ].filter(Boolean),
    ),
    !hasWatched && el("p", null, `Nothing watched in Sabiko in ${year}.`),
    total.minutes > 0 && [noted("Months", "Hours in Sabiko"), columns(months)],
    el(
      "div.halves",
      null,
      genres.length > 0 && el("section", null, noted("Top genres", "Anime watched or completed"), namedBars(genres)),
      busiest && binge(busiest),
    ),
    first && [
      noted(isOne ? "First and last" : "First and last show", "In Sabiko"),
      el("div.halves", null, isOne ? end("First and last", first) : [end("First", first), end("Last", last)]),
    ],
    el(
      "div.halves",
      null,
      hasWatched &&
        el(
          "section",
          null,
          noted("Most watched", "In Sabiko"),
          ranked(anime.map((one) => ({ media: one.media, facts: one.total.episodes > 0 ? episodes(one.total) : "", value: time(one.total.minutes) }))),
        ),
      scored.length > 0 &&
        el(
          "section",
          null,
          noted("Highest scored", "Your scores"),
          ranked(scored.map((one) => ({ media: one.media, facts: one.completed, value: (one.score / 10).toFixed(1) }))),
        ),
    ),
    hasWatched && el("p.note", null, "An episode counts on the day it was last watched."),
  ];
}

export async function year(root, [asked]) {
  const thisYear = new Date().getFullYear();
  const shown = Number(asked) || thisYear;
  const update = async () => {
    const all = await api("stats/" + shown);
    const choose = (year) => go("/year/" + year);
    const years = all.years.map((year) => [year, String(year)]);
    const pick = years.length <= 6 ? tabs(years, shown, choose) : select(years, shown, choose);
    const none = empty(
      "calendar",
      `Nothing in ${shown}${shown === thisYear ? " yet" : ""}`,
      all.other ? "" : "What you watch in Sabiko and complete on your list shows here.",
      all.other && filled(null, `See ${all.other}`, () => choose(all.other)),
    );
    fill(
      root,
      el(
        "div.content",
        null,
        el("div.title", null, el("h1", null, "Year in review"), years.length > 1 && pick),
        all.isEmpty ? none : review(all, shown),
      ),
    );
  };
  await update();
  return { update };
}
