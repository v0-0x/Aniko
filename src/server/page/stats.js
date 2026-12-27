// The user's anime in numbers: the lists, and what was watched by month.

import { api, el, fill, go, plural, word } from "./ui.js";
import { bars, column, duration, many, noted, table, tiles } from "./charts.js";

/** Always the same for a list. Told apart by everyone, in this order. */
const COLORS = {
  Watching: "#3987e5",
  Completed: "#d95926",
  Paused: "#199e70",
  Dropped: "#c98500",
  Planning: "#d55181",
  Rewatching: "#008300",
};

const short = (n) => (n >= 10000 ? (n / 1000).toFixed(1).replace(/\.0$/, "") + "K" : many(n));

function days(minutes) {
  const days = minutes / 1440;
  if (days < 1) return plural(Math.round(minutes / 60), "hour");
  return `${days.toFixed(days >= 10 ? 0 : 1)} days`;
}

/** The numbers at the side of a chart, from 0 to at least `most`: steps of
 * 1, 2, 5, 10, 20 and so on. */
function steps(most) {
  if (most <= 0) return [0, 1];
  const about = most / 3;
  const ten = 10 ** Math.floor(Math.log10(about));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * ten).find((n) => n >= about);
  const whole = Math.max(1, Math.round(step));
  const all = [0];
  while (all[all.length - 1] < most) all.push(all[all.length - 1] + whole);
  return all;
}

function monthName(month, hasYear) {
  const [year, number] = month.split("-").map(Number);
  const name = new Date(year, number - 1, 1).toLocaleDateString("en-US", { month: "short" });
  return hasYear ? `${name} ${year}` : name;
}

/** The last months: how many episodes were watched in each. */
function lastMonths(months, asTables) {
  if (asTables) {
    const rows = months.map(({ month, watched }) => [monthName(month, true), watched.episodes, duration(watched.minutes)]);
    return table(["Month", "Episodes", "Time watched"], rows);
  }
  const most = Math.max(0, ...months.map(({ watched }) => watched.episodes));
  if (!most) return el("p.none", null, "Nothing watched yet.");
  const all = steps(most);
  const top = all[all.length - 1];
  const at = (n) => ({ style: { bottom: (n / top) * 100 + "%" } });
  const columns = months.map(({ month, watched }) => ({
    share: watched.episodes / top,
    says: plural(watched.episodes, "episode"),
    facts: [monthName(month, true), duration(watched.minutes)],
  }));
  return el(
    "div.months",
    null,
    el("div.steps-of-it", null, all.map((n) => el("span", at(n), String(n)))),
    el(
      "div",
      null,
      el("div.columns", null, all.map((n) => el("hr", at(n))), columns.map(column)),
      el("div.under", null, months.map(({ month }, i) => el("span", null, monthName(month, i === 0 || month.endsWith("-01"))))),
    ),
  );
}

function byStatus(all) {
  const say = ([name, count]) => `${name}: ${many(count)}`;
  const names = all.map(([name, count]) => el("li", null, el("i", { style: { background: COLORS[name] } }), name, el("b", null, many(count))));
  const parts = all.map((one, i) => {
    const part = el("i", { title: say(one), style: { flexGrow: one[1], background: COLORS[one[0]] } });
    // Its name stays lit while the pointer is on it.
    part.addEventListener("pointerenter", () => names.forEach((name, n) => name.classList.toggle("off", n !== i)));
    part.addEventListener("pointerleave", () => names.forEach((name) => name.classList.remove("off")));
    return part;
  });
  return [el("div.parts", null, parts), el("ul.names", null, names)];
}

export async function stats(root) {
  let asTables = false;
  const update = async () => {
    const all = await api("stats");
    const total = all.byStatus.reduce((n, [, count]) => n + count, 0);
    const none = () => el("p.none", null, "No anime yet.");
    const show = () => {
      const turn = word(asTables ? "chart" : "table", asTables ? "Charts" : "Tables", () => {
        asTables = !asTables;
        show();
      });
      const genres = asTables ? table(null, all.genres) : bars(all.genres);
      const lists = asTables ? table(null, all.byStatus) : byStatus(all.byStatus);
      fill(
        root,
        el(
          "div.content.figures",
          null,
          el("div.title", null, el("h1", null, "Stats"), el("span.buttons", null, word(null, "Year in review", () => go("/year")), turn)),
          tiles([
            [many(all.anime), "Anime", "Not planned"],
            [many(all.completed), "Completed"],
            [short(all.episodes), "Episodes", "With rewatches"],
            [days(all.minutes), "Time watched", all.minutes >= 1440 && `${many(all.minutes / 60)} hours`],
          ]),
          el("section", null, noted("Watched in Aniko", "Episodes, last 12 months"), lastMonths(all.months, asTables)),
          el(
            "div.halves",
            null,
            el("section", null, noted("Top genres"), all.genres.length ? genres : none()),
            el("section", null, noted("Your list", `${many(total)} anime`), total ? lists : none()),
          ),
        ),
      );
    };
    show();
  };
  await update();
  return { update };
}
