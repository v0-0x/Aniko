// The show's episodes, in the player's corner: each one's picture, name and
// how far it was watched, with the one that plays lit.

import { api, el, empty, fill, icon, iconButton, filledIcon, loading, menu, onHold, picture, query, state } from "./ui.js";

/** A long show is shown this many at a time. */
const MOST = 100;

/** What there is to play of the show, and how each is asked for. */
async function found({ media }, wanted) {
  const { episodes } = await api(`anime/${media.id}/episodes`);
  if (wanted.kind !== "online") {
    return episodes.map((one) => Object.assign({}, one, { play: one.isHere && { kind: "episode", id: media.id, episode: one.number } }));
  }
  const { provider, mode } = wanted;
  const online = await api(`online/${media.id}` + query({ provider, mode }));
  return (online.episodes || []).map(({ number }) => {
    const known = episodes.find((one) => one.number === number);
    return Object.assign({}, known, { number, play: { kind: "online", id: media.id, episode: number, provider, mode } });
  });
}

function tile(one, isPlaying, share, play) {
  const { number, title } = one;
  const isSecret = state.app.blursUnwatched && !one.isWatched && !isPlaying;
  const name = isSecret || !title ? `Episode ${number}` : title;
  const canPlay = isPlaying || Boolean(one.play);
  const missing = one.hasAired === false ? "Not out yet" : "Not downloaded";
  const facts = [isPlaying ? "Playing" : name === title && `Episode ${number}`, one.runtime > 0 && `${one.runtime}m`, !canPlay && missing];
  const node = el(
    "button",
    { type: "button", class: isPlaying ? "on" : "", disabled: !canPlay, onclick: () => play(one), title: canPlay ? name : `${name}: ${missing.toLowerCase()}` },
    el(
      "span.frame",
      null,
      picture(one.image),
      isPlaying && el("span", null, filledIcon("play")),
      share > 0.01 && el("i", null, el("u", { style: { width: share * 100 + "%" } })),
    ),
    el("span", null, el("strong", null, name), el("small", null, facts.filter(Boolean).join(" · "))),
    one.isWatched && !isPlaying && icon("check"),
  );
  if (canPlay) {
    const again = { icon: isPlaying ? "previous" : "backward", label: isPlaying ? "Start over" : "Play from the beginning", act: () => play(one, 0) };
    const isBegun = one.progress > 0;
    onHold(node, (anchor) =>
      menu(anchor, isPlaying ? [again] : [{ icon: "play", label: isBegun ? "Resume" : "Play", act: () => play(one) }, isBegun && again], null, true, "on-dark"),
    );
  }
  return node;
}

/**
 * Opens it in `box`. `play` gets what's chosen, and from where if that's not
 * where it was left. Gives what closes it.
 */
export function openEpisodes(box, { info, wanted, share, play, onclose }) {
  const list = el("div.all", null, loading());
  const ranges = el("div.ranges");
  const count = el("small");
  const close = () => {
    document.removeEventListener("pointerdown", outside, true);
    panel.classList.add("leaving");
    setTimeout(() => panel.remove(), 160);
    onclose();
  };
  const panel = el(
    "section.episode-list",
    { role: "dialog", "aria-label": "Episodes" },
    el("header", null, el("h2", null, "Episodes", count), iconButton("close", "Close (e)", close)),
    ranges,
    list,
  );
  // A click anywhere else puts it away, and does what it does there.
  const outside = (e) => panel.contains(e.target) || e.target.closest(".episodes-button, .back") || close();
  document.addEventListener("pointerdown", outside, true);
  box.append(panel);

  const show = (all, from) => {
    const some = all.slice(from, from + MOST);
    const node = (one) => {
      const isPlaying = one.number === info.episode;
      return tile(one, isPlaying, isPlaying ? share : one.isWatched ? 1 : one.progress || 0, play);
    };
    fill(list, some.map(node));
    const parts = [];
    for (let i = 0; i < all.length; i += MOST) parts.push(i);
    fill(
      ranges,
      parts.length > 1 &&
        parts.map((i) => {
          const last = all[Math.min(i + MOST, all.length) - 1];
          return el("button", { class: i === from ? "on" : "", "aria-pressed": String(i === from), onclick: () => show(all, i) }, `${all[i].number}–${last.number}`);
        }),
    );
    const on = list.querySelector(".on");
    list.scrollTop = on ? on.offsetTop - list.clientHeight / 2 + on.offsetHeight / 2 : 0;
    if (on && state.isTv) on.focus({ preventScroll: true });
  };
  found(info, wanted)
    .then((all) => {
      if (!all.length) return fill(list, empty("folder", "No episodes", "None are known of this anime."));
      count.textContent = all.length;
      const at = Math.max(0, all.findIndex((one) => one.number === info.episode));
      return show(all, at - (at % MOST));
    })
    .catch((e) => fill(list, el("p", null, e.message)));
  return close;
}
