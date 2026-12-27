// A year of the user's anime: what was watched in it, and what they thought
// of it.

import { api, choices, el, empty, fill, filled, go, icon, picture, plural, select } from "./ui.js";
import { address } from "./cards.js";
import { bars, column, counted, duration, many, tiles } from "./charts.js";

const episodes = (watched) => plural(watched.episodes, "episode");

/** Minutes as hours, to a tenth under ten. */
function hours(minutes) {
  const hours = minutes / 60;
  return hours < 10 ? hours.toFixed(1).replace(/\.0$/, "") : many(hours);
}

const dayOf = (date, more) => date.toLocaleDateString("en-US", Object.assign({ month: "long", day: "numeric" }, more));

/** Anime with their place before them, and a value after: `{ media, facts, value }`. */
function ranked(all) {
  const line = ({ media, facts, value }, i) =>
    el(
      "a",
      { href: address(media) },
      all.length > 1 && el("em", null, String(i + 1)),
      picture(media.cover),
      el("span", null, el("strong", null, media.title), facts && el("small", null, facts)),
      value && el("small", null, value),
    );
  return el("div.ranked", null, all.filter((one) => one.media).map(line));
}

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
  const facts = [total.episodes > 0 && episodes(total), duration(total.minutes)];
  return el(
    "section",
    null,
    counted("Longest binge", "Busiest day"),
    el("p.busiest", null, dayOf(new Date(date + "T12:00"), { weekday: "long" })),
    el("p", null, facts.filter(Boolean).join(" · ")),
    ranked([{ media, facts: "Watched most that day" }]),
  );
}

/** The hours watched in each month. The most is over its column. */
function months(year, all) {
  const most = Math.max(1, ...all.map((watched) => watched.minutes));
  const best = all.findIndex((watched) => watched.minutes === most);
  const name = (i, month) => new Date(year, i, 1).toLocaleDateString("en-US", { month });
  const columns = all.map((watched, i) => ({
    share: watched.minutes / most,
    says: duration(watched.minutes),
    facts: [name(i, "long"), episodes(watched)],
    most: i === best && (most < 60 ? `${most} min` : `${hours(most)} h`),
  }));
  return el(
    "section",
    null,
    counted("Months", "Hours in Aniko"),
    el("div.columns.of-year", null, columns.map(column)),
    el("div.under.of-year", { "aria-hidden": "true" }, all.map((_, i) => el("span", null, name(i, "narrow")))),
  );
}

function review(all, year) {
  const { total, busiest, first, last, genres, anime, scored } = all;
  const hasWatched = anime.length > 0;
  const isOne = first && last && first.at === last.at;
  const watched = anime.map((one) => ({ media: one.media, facts: one.total.episodes > 0 && episodes(one.total), value: duration(one.total.minutes) }));
  const liked = scored.map((one) => ({ media: one.media, facts: one.completed, value: String(one.score / 10) }));
  return [
    tiles(
      [
        hasWatched && [hours(total.minutes), "Hours watched", "In Aniko"],
        hasWatched && [many(total.episodes), "Episodes", "Finished in Aniko"],
        // Only a list that keeps the dates can say.
        all.completed != null && [many(all.completed), "Anime completed", "On your list"],
        hasWatched && [many(all.days), "Days watched", "In Aniko"],
      ].filter(Boolean),
    ),
    !hasWatched && el("p.unwatched", null, `Nothing watched in Aniko in ${year}.`),
    total.minutes > 0 && months(year, all.months),
    (genres.length > 0 || busiest) &&
      el(
        "div.halves",
        null,
        genres.length > 0 && el("section.thin-bars", null, counted("Top genres", "Anime watched or completed"), bars(genres)),
        busiest && binge(busiest),
      ),
    first &&
      el(
        "section",
        null,
        counted(isOne ? "First and last" : "First and last show", "In Aniko"),
        el("div.year-ends", null, isOne ? end("First and last", first) : [end("First", first), end("Last", last)]),
      ),
    el(
      "div.halves",
      null,
      hasWatched && el("section", null, counted("Most watched", "In Aniko"), ranked(watched)),
      scored.length > 0 && el("section", null, counted("Highest scored", "Your scores"), ranked(liked)),
    ),
    hasWatched && el("p.fine", null, "An episode counts on the day it was last watched."),
  ];
}

export async function year(root, [asked]) {
  const thisYear = new Date().getFullYear();
  const shown = Number(asked) || thisYear;
  const update = async () => {
    const all = await api("stats/" + shown);
    const choose = (year) => go("/year/" + year);
    const years = all.years.map((year) => [year, String(year)]);
    const pick = years.length <= 6 ? choices(years, shown, choose) : select(years, shown, choose);
    const none = empty(
      null,
      `Nothing in ${shown}${shown === thisYear ? " yet" : ""}`,
      all.other ? "" : "What you watch in Aniko and complete on your list shows here.",
      all.other && filled(null, `See ${all.other}`, () => choose(all.other)),
    );
    fill(
      root,
      el(
        "div.content.figures.of-year",
        null,
        el("a.word.back-to", { href: "#/stats" }, icon("back"), "Stats"),
        el("div.title", null, el("h1", null, "Year in review"), years.length > 1 ? pick : el("small", null, String(shown))),
        all.isEmpty ? none : review(all, shown),
      ),
    );
  };
  await update();
  return { update };
}
