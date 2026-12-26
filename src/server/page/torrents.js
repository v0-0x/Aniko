// Looking for torrents of an anime: to play right away, or for the torrent
// client.

import {
  ago, api, attempt, choices, el, empty, field, fill, filled, go, iconButton, loading, menu, plural, query,
  select, size, state, toast, toggle, word,
} from "./ui.js";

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
  const controls = el("div");
  const results = el("div", null, loading());
  const box = el("div", null, controls, results);

  const find = async () => {
    const mine = (turn += 1);
    ticked = [];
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
      fill(results, empty("info", "Couldn't search for torrents", e.message, word("refresh", "Try again", find)));
    }
  };
  const change = (name) => (value) => {
    ask[name] = value;
    find();
  };

  const showControls = (providers) => {
    const names = [["all", "All providers"]].concat(providers.map((p) => [p.id, p.name]));
    const episode = field("Episode", ask.episode, (n) => change("episode")(Math.max(1, Number(n) || 1)), {
      type: "number",
      min: 1,
      class: "short",
      disabled: ask.batch,
    });
    const resolutions = [["", "Any"], ["2160", "2160p"], ["1080", "1080p"], ["720", "720p"]];
    fill(
      controls,
      el(
        "div.controls",
        null,
        select(names, ask.provider, change("provider")),
        el("span", null, "Episode"),
        episode,
        el("span", null, "Batch"),
        toggle(ask.batch, "Batch", change("batch")),
        choices(resolutions, ask.resolution, change("resolution")),
      ),
      el("div.controls", null, field("Or search for something else", ask.text, change("text"), { class: "narrow" }), word("search", "Search", find)),
    );
  };

  const send = (all) =>
    attempt(
      () => api(`anime/${media.id}/torrents`, all.map((t) => t.result)),
      `Sent ${plural(all.length, "torrent")} to the torrent client`,
    );
  const play = ({ result }) => {
    const number = result.episodeNumber || ask.episode;
    const episode = media.format === "MOVIE" ? 1 : number;
    keepTorrent(media.id, { result, episodes: [] });
    go(`/play/torrent/${media.id}/${episode}`);
  };

  const line = (one, names, top) => {
    const { result } = one;
    const name = (names.find((p) => p.id === result.provider) || {}).name;
    const about = [
      `${result.seeders} seeding, ${result.leechers} getting it`,
      ask.provider === "all" && name,
      result.releaseGroup,
      result.resolution,
      result.isBatch ? "Batch" : result.episodeNumber && `Episode ${result.episodeNumber}`,
      result.dub && "Dual audio",
      result.trusted && "Trusted",
      result.confirmed && "Confirmed",
      result.isBestRelease && "Best release",
      result.remake && "Remake",
      result.size > 0 && size(result.size),
      one.published && ago(one.published),
    ];
    const tick = el("input", { type: "checkbox", "aria-label": result.name });
    tick.addEventListener("change", () => {
      ticked = ticked.filter((t) => t !== one).concat(tick.checked ? [one] : []);
      top();
    });
    const copy = async () => {
      if (await attempt(() => navigator.clipboard.writeText(one.magnet))) toast("Copied");
    };
    const more = (e) =>
      menu(
        e.currentTarget,
        [
          one.hasMagnet && { icon: "play", label: "Play without downloading", act: () => play(one) },
          { icon: "download", label: "Send to the torrent client", act: () => send([one]) },
          result.link && /^https?:/.test(result.link) && {
            icon: "open",
            label: "Open its page",
            act: () => window.open(result.link, "_blank", "noopener"),
          },
          // Browsers only copy for pages of this computer or with https.
          one.hasMagnet && navigator.clipboard && { icon: "copy", label: "Copy the magnet link", act: copy },
        ],
      );
    const seeds = result.seeders >= 20 ? "good" : result.seeders > 0 ? "some" : "none";
    return el(
      "div.line",
      null,
      el("label", null, tick, el("span", { class: "seeds " + seeds }, el("strong", null, result.name), el("em", null, about.filter(Boolean).join(" · ")))),
      one.hasMagnet && iconButton("play", "Play it", () => play(one)),
      iconButton("download", "Send to the torrent client", () => send([one])),
      iconButton("more", "More", more),
    );
  };

  const show = ({ found, providers }) => {
    if (!found.length) {
      return fill(results, empty("magnet", "No torrents found", "Try another episode, any resolution, or your own words."));
    }
    const top = el("div.controls.top");
    const showTop = () =>
      fill(
        top,
        ticked.length
          ? filled("download", `Send ${ticked.length} to the torrent client`, () => send(ticked))
          : el("em", null, `${found.length} found`),
      );
    showTop();
    return fill(results, top, el("div.lines.rows", null, found.map((one) => line(one, providers, showTop))));
  };
  find();
  return box;
}
