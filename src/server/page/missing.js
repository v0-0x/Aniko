// What the library lacks: gaps between episodes, and those that aired since
// the last one that's there.

import {
  api, attempt, chip, dialog, el, empty, fill, filled, go, grid, icon, iconButton, loading, menu, onHold,
  picture, plural, query, ranges, select, state, word,
} from "./ui.js";
import { address } from "./cards.js";

const QUALITIES = [["best", "Best available"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["worst", "Smallest"]];
const LANGUAGES = [["sub", "Sub"], ["dub", "Dub"]];

const episodesOf = (numbers) => (numbers.length === 1 ? "episode" : "episodes");

/** Downloads them from where the anime is watched online. */
function downloadMissing({ media, gaps, newer, coming }) {
  const make = (body, close) => {
    const wants = { gaps: true, newer: true };
    const [languages, plan] = [el("div.choices.many"), el("div.plan", { "aria-live": "polite" }, loading())];
    let quality = "best";
    let found = null;
    let wanted = [];

    const queue = async () => {
      const { provider, mode } = found;
      const isDone = await attempt(
        () => api("downloads", { id: media.id, episodes: wanted, quality, provider, mode }),
        "Downloading " + plural(wanted.length, "episode"),
      );
      if (!isDone) return;
      close();
      dispatchEvent(new Event("changed"));
    };
    const start = filled("download", "Download", queue, { disabled: true });
    const show = () => {
      const there = (found.episodes || []).map((episode) => episode.number);
      const asked = (wants.gaps ? gaps : []).concat(wants.newer ? newer : []);
      const isComing = asked.filter((n) => coming.includes(n));
      const isNew = asked.filter((n) => !coming.includes(n));
      wanted = isNew.filter((n) => there.includes(n));
      const notThere = isNew.filter((n) => !there.includes(n));
      const [called, how] = found.mode === "dub" ? ["dubbed", "dubbed"] : ["subbed", "with subtitles"];
      const byHand = el("a", { href: `#/anime/${media.id}?tab=online`, onclick: close }, "Match it by hand");
      fill(
        languages,
        LANGUAGES.map(([mode, name]) => chip(name, mode === found.mode, () => find({ provider: found.provider, mode }))),
      );
      fill(
        plan,
        found.error
          ? el("p.warning", null, `${found.error} `, byHand, " on its page, then try again.")
          : [
              !asked.length && el("p", null, "Pick which episodes to download."),
              wanted.length > 0 && el("p", null, el("b", null, ranges(wanted)), ` will be downloaded ${how}.`),
              isComing.length > 0 && el("p", null, `Already downloading: ${ranges(isComing)}.`),
              notThere.length > 0 && el("p.warning", null, `Not there ${called}: ${ranges(notThere)}. Try torrents.`),
            ],
      );
      start.lastChild.textContent = wanted.length ? `Download ${plural(wanted.length, "episode")} (${found.mode})` : "Download";
      start.disabled = !wanted.length;
    };
    const find = async (via) => {
      start.disabled = true;
      fill(plan, loading());
      try {
        found = await api(`online/${media.id}` + query(via));
        show();
      } catch (e) {
        fill(plan, el("p.bad", null, e.message));
      }
    };
    const part = (key, name, numbers) => {
      if (!numbers.length) return null;
      const input = el("input", { type: "checkbox", checked: true, "aria-label": name });
      input.addEventListener("change", () => {
        wants[key] = input.checked;
        if (found) show();
      });
      return el("label.boxed", null, input, el("span", null, el("strong", null, name), el("small", null, ranges(numbers))));
    };
    const named = (name, ...parts) => el("div.asked", null, el("b", null, name), parts);
    body.append(
      el(
        "div.fields",
        null,
        named("Version", languages),
        named("Episodes", part("gaps", `Missing ${episodesOf(gaps)}`, gaps), part("newer", "Aired since your last one", newer)),
        named("Quality", select(QUALITIES, quality, (chosen) => (quality = chosen))),
        plan,
      ),
      el("footer", null, start, word(null, "Cancel", close, { class: "quiet" })),
    );
    find({});
  };
  dialog([`Download ${media.title}`, "Saved to your library folder from where you watch it online."], make);
}

function row(one) {
  const { media, gaps, newer, coming } = one;
  const first = gaps.concat(newer)[0];
  const torrents = () => go(`/anime/${media.id}?tab=torrents&episode=${first}`);
  const download = state.app.hasOnline && (() => downloadMissing(one));
  const node = el(
    "div.line",
    null,
    el("a.shot", { href: address(media), "aria-label": media.title }, picture(media.cover)),
    el(
      "span",
      null,
      el("a", { href: address(media) }, el("strong", null, media.title)),
      gaps.length > 0 && el("em.warning.whole", null, `Missing ${gaps.length === 1 ? "episode" : `${gaps.length} episodes`}: ${ranges(gaps)}`),
      newer.length > 0 && el("em.whole", null, `Aired since your last one: ${ranges(newer)}`),
      coming.length > 0 && el("a.badge.info", { href: "#/downloads" }, `Downloading ${coming.length}`),
    ),
    el("div.acts", null, download && iconButton("download", "Download", download), iconButton("magnet", "Find torrents", torrents)),
  );
  onHold(node, (at) =>
    menu(at, [
      download && { icon: "download", label: "Download", act: download },
      { icon: "magnet", label: "Find torrents", act: torrents },
      { icon: "info", label: "Anime page", act: () => go("/anime/" + media.id) },
    ]),
  );
  return node;
}

export const missing = () => async (panel) => {
  const all = await api("tools/missing");
  fill(panel, all.length ? grid("rows.tall", all, row) : empty("done", "Nothing missing", "No gaps, and no newer episodes to get."));
};
