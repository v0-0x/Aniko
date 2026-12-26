// The user's anime in numbers: the lists, and what was watched by month and
// by year.

import { api, el, empty, fill, go, heading, plural, word } from "./ui.js";
import { poster, row } from "./cards.js";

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

function tiles(all) {
  return el(
    "div.tiles",
    null,
    all.map(([value, name, about]) => el("div", null, el("strong", null, value), el("span", null, name), el("em", null, about))),
  );
}

/** Columns with their month below: `[[name, title, watched], …]`. */
function months(all) {
  const most = Math.max(1, ...all.map(([, , watched]) => watched.minutes));
  return el(
    "div.columns",
    null,
    all.map(([name, title, watched]) =>
      el(
        "div",
        { title: `${title}: ${time(watched.minutes)}, ${plural(watched.episodes, "episode")}` },
        el("em", null, watched.minutes >= 1 ? time(watched.minutes) : ""),
        el("i", { style: { height: (watched.minutes / most) * 9 + "rem" } }),
        el("span", null, name),
      ),
    ),
  );
}

const nameOf = (date, month) => date.toLocaleDateString("en-US", { month });

export async function stats(root) {
  const update = async () => {
    const all = await api("stats");
    const days = all.minutes / 1440;
    const total = all.byStatus.reduce((n, [, count]) => n + count, 0);
    const columns = all.months.map(({ month, watched }) => {
      const [year, number] = month.split("-").map(Number);
      const date = new Date(year, number - 1, 1);
      return [nameOf(date, "short"), `${nameOf(date, "long")} ${year}`, watched];
    });
    const hasWatched = all.months.some((m) => m.watched.minutes > 0);
    const most = all.genres.length ? all.genres[0][1] : 1;
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "Stats"),
        el("div.controls", null, word("calendar", "Year in review", () => go("/year/" + all.thisYear))),
        !total && !hasWatched
          ? empty("chart", "Nothing to count yet", "What you watch and what's on your lists shows here.")
          : [
              tiles([
                [many(all.anime), "Anime", "Not counting planned"],
                [many(all.completed), "Completed", "On your list"],
                [many(all.episodes), "Episodes", "With rewatches"],
                [days >= 1 ? `${days.toFixed(1)} days` : time(all.minutes), "Time watched", `${many(all.minutes / 60)} hours`],
              ]),
              heading("Watched in Sabiko"),
              hasWatched ? months(columns) : el("p", null, "Nothing in the last 12 months."),
              all.genres.length > 0 && [
                heading("Top genres"),
                el(
                  "div.bars",
                  null,
                  all.genres.map(([name, count]) =>
                    el("div", null, el("span", null, name), el("i", { style: { width: (count / most) * 100 + "%" } }), el("em", null, many(count))),
                  ),
                ),
              ],
              total > 0 && [
                heading("Your list", total),
                el("div.parts", null, all.byStatus.map(([name, count]) => el("i", { title: name, style: { flexGrow: count, background: COLORS[name] } }))),
                el(
                  "p.names",
                  null,
                  all.byStatus.map(([name, count]) => el("span", null, el("i", { style: { background: COLORS[name] } }), name, el("em", null, many(count)))),
                ),
              ],
            ],
      ),
    );
  };
  await update();
  return { update };
}

export async function year(root, [asked]) {
  const shown = Number(asked) || new Date().getFullYear();
  const all = await api("stats/" + shown);
  const episode = (one) => one.media && `${one.media.title}, episode ${one.episode}`;
  const { busiest, total } = all;
  const day = busiest && new Date(busiest.date + "T12:00").toLocaleDateString([], { month: "long", day: "numeric" });
  const facts = [
    busiest && ["Busiest day", `${day}: ${time(busiest.total.minutes)}`, busiest.media],
    all.first && ["First of the year", episode(all.first), all.first.media],
    all.last && ["Latest", episode(all.last), all.last.media],
  ].filter(Boolean);
  fill(
    root,
    el(
      "div.content",
      null,
      el("h1", null, `${shown} in review`),
      el(
        "div.controls",
        null,
        all.years.map((y) => word(null, String(y), () => go("/year/" + y), { class: y === shown ? "on" : "" })),
        word("chart", "All stats", () => go("/stats")),
      ),
      !total.minutes
        ? empty("calendar", "Nothing watched that year", "What you watch in Sabiko shows here.")
        : [
            tiles([
              [time(total.minutes), "Watched", plural(all.days, "day")],
              [many(total.episodes), "Episodes", "Watched to the end"],
              [many(all.count), "Anime", "With at least one episode"],
            ]),
            heading("By month"),
            months(all.months.map((watched, i) => {
              const date = new Date(shown, i, 1);
              return [nameOf(date, "short"), nameOf(date, "long"), watched];
            })),
            el("dl.facts-list", null, facts.map(([name, text]) => el("div", null, el("dt", null, name), el("dd", null, text)))),
            row("Most watched", all.anime.filter((a) => a.media), (a) => poster(a.media, `${time(a.total.minutes)} · ${plural(a.total.episodes, "episode")}`)),
          ],
    ),
  );
  return {};
}
