// Looking for torrents of an anime: to play right away, or for the torrent
// client.

import {
  ago, api, attempt, el, empty, field, fill, filled, go, iconButton, loading, menu, onHold, plural, query, select,
  signed, size, state, toast, toggle, word,
} from "./ui.js";
import { elsewhere } from "./outside.js";

const RESOLUTIONS = [["", "Any"], ["2160", "2160p"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"]];

/** What's played of an anime: a torrent is too long for an address. */
export function torrentOf(id) {
  return JSON.parse(sessionStorage.getItem("torrent-" + id) || "null");
}

export function keepTorrent(id, torrent) {
  sessionStorage.setItem("torrent-" + id, JSON.stringify(torrent));
}

export function torrents(media, known, wanted) {
  const progress = media.entry ? media.entry.progress : 0;
  const { resolution } = state.app.torrent;
  const ask = {
    provider: state.app.torrent.provider,
    episode: wanted || known.next || 1,
    // All of an anime that ended and wasn't started yet.
    batch: !wanted && media.status === "FINISHED" && progress === 0 && media.format !== "MOVIE",
    resolution: resolution === "any" ? "" : resolution,
    text: "",
  };
  let ticked = [];
  let turn = 0;
  const [controls, top, results] = [el("div.source.for-torrents"), el("div"), el("div", null, loading())];

  const find = async () => {
    const mine = (turn += 1);
    ticked = [];
    fill(top);
    fill(results, loading());
    try {
      const found = await api(`anime/${media.id}/torrents` + query(ask));
      if (mine !== turn) return;
      showControls(found.providers);
      show(found);
    } catch (e) {
      if (mine !== turn) return;
      const all = await api("settings").catch(() => ({ torrentProviders: [] }));
      showControls(all.torrentProviders);
      fill(results, empty("alert", "Couldn't search for torrents", e.message, word("refresh", "Try again", find)));
    }
  };

  const showControls = (providers) => {
    const names = [["all", `All providers${providers.length ? ` (${providers.length})` : ""}`]].concat(providers.map((one) => [one.id, one.name]));
    const episode = field("Episode", ask.episode, null, { type: "number", min: 1, title: "Episode", disabled: ask.batch });
    episode.addEventListener("input", () => (ask.episode = Math.max(1, Number(episode.value) || 1)));
    const text = field("Custom query", ask.text);
    text.addEventListener("input", () => (ask.text = text.value));
    text.addEventListener("keydown", (e) => e.key === "Enter" && find());
    fill(
      controls,
      select(names, ask.provider, (provider) => (ask.provider = provider)),
      el("span.with-sign.of-episode", null, el("small", null, "Ep"), episode),
      select(RESOLUTIONS, ask.resolution, (resolution) => (ask.resolution = resolution), { class: "short" }),
      el(
        "label.batch",
        null,
        toggle(ask.batch, "Batch", (batch) => {
          ask.batch = batch;
          episode.disabled = batch;
        }),
        "Batch",
      ),
      signed("search", text),
      filled("search", "Search", find),
    );
  };
  showControls([]);

  const send = (all) =>
    attempt(() => api(`anime/${media.id}/torrents`, all.map((one) => one.result)), `Sent ${plural(all.length, "torrent")} to the torrent client`);
  /** The ways to play one: the player finds the torrent by its anime. */
  const streams = ({ result }) => {
    const path = `/play/torrent/${media.id}/${media.format === "MOVIE" ? 1 : result.episodeNumber || ask.episode}`;
    const kept = (item) => {
      const act = () => {
        keepTorrent(media.id, { result, episodes: [] });
        item.act();
      };
      return Object.assign({}, item, { act });
    };
    return [{ icon: "play", label: "Stream", act: () => go(path) }, elsewhere(path, true, "Stream")].filter(Boolean).map(kept);
  };

  const line = (one, providers) => {
    const { result } = one;
    const name = (providers.find((provider) => provider.id === result.provider) || {}).name;
    const about = [
      ask.provider === "all" && name,
      result.releaseGroup,
      result.resolution,
      result.isBatch ? "Batch" : result.episodeNumber > 0 && `Ep ${result.episodeNumber}`,
      result.dub && "Dual audio",
      result.trusted && "Trusted",
      result.confirmed && "Confirmed",
      result.isBestRelease && "Best release",
      result.remake && "Remake",
      result.size > 0 && size(result.size),
      one.published && ago(one.published),
    ].filter(Boolean);
    const tick = el("input", { type: "checkbox", "aria-label": `Select ${result.name}` });
    const copy = async () => {
      if (await attempt(() => navigator.clipboard.writeText(one.magnet))) toast("Magnet link copied");
    };
    const items = (one.hasMagnet ? streams(one) : []).concat([
      result.link && /^https?:/.test(result.link) && { icon: "open", label: "Open page", act: () => window.open(result.link, "_blank", "noopener") },
      // Browsers only copy for pages of this computer or with https.
      one.hasMagnet && navigator.clipboard && { icon: "copy", label: "Copy magnet", act: copy },
    ]).filter(Boolean);
    const tone = result.seeders > 20 ? "good" : result.seeders > 0 ? "warning" : "bad";
    const row = el(
      "div.line",
      null,
      el(
        "label",
        null,
        tick,
        el(
          "span",
          null,
          el("strong", { title: result.name }, result.name),
          el("em", null, el("b", { class: tone }, String(result.seeders)), el("i", null, `/${result.leechers} seeding`), about.length > 0 && ` · ${about.join(" · ")}`),
        ),
      ),
      word(null, "Download", () => send([one]), { class: "small" }),
      items.length > 0 && iconButton("more", null, (e) => menu(e.currentTarget, items), { class: "small", "aria-label": `More for ${result.name}` }),
    );
    tick.addEventListener("change", () => {
      ticked = ticked.filter((other) => other !== one).concat(tick.checked ? [one] : []);
      row.classList.toggle("current", tick.checked);
      showTop();
    });
    if (items.length) onHold(row, (at) => menu(at, items));
    return row;
  };

  const showTop = () =>
    fill(
      top,
      ticked.length > 0 &&
        el("div.ticked", null, el("b", null, `${ticked.length} selected`), filled("intoTray", "Send to the torrent client", () => send(ticked), { class: "small" })),
    );
  const show = ({ found, providers }) =>
    fill(results, found.length ? el("div.lines.rows.torrents", null, found.map((one) => line(one, providers))) : empty("magnet", "No torrents found"));
  find();
  return el("div.files", null, controls, top, results);
}
