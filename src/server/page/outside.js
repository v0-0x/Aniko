// An mpv with a window of its own on the computer Aniko runs on: what has it
// play something, and the bar with what plays there.

import { api, attempt, clock, el, fill, filledIcon, go, iconButton, state, toast } from "./ui.js";
import { app } from "./shell.js";

/** How often it's looked whether it opened, and for how long. */
const EVERY = 1000;
const TRIES = 30;

/** Only who's at that computer can have it play something. */
export const canPlayOutside = () => state.app.isHere && !app;

/**
 * A menu's item to play what's at `path` in the player that isn't the one in
 * the settings: there's one for files and one for streams.
 */
export function elsewhere(path, isStream, verb) {
  if (!canPlayOutside()) return null;
  const isMpv = state.app.playback[isStream ? "streamScreen" : "screen"] === "mpv";
  const label = `${verb || "Play"} in ${isMpv ? "in-app player" : "mpv"}`;
  return { icon: "screen", label, act: () => go(`${path}?screen=${isMpv ? "here" : "mpv"}`) };
}

/** Says how it goes once something was asked to play there. */
export async function opening() {
  toast("Opening mpv…");
  for (let tries = 0; tries < TRIES; tries += 1) {
    await new Promise((done) => setTimeout(done, EVERY));
    const { mpv, mpvTrouble } = await api("status").catch(() => ({}));
    if (mpvTrouble) return toast(mpvTrouble, true);
    if (mpv) {
      showNow(mpv);
      return toast("Playing in mpv");
    }
  }
  return undefined;
}

// --- the bar ----------------------------------------------------------------------

/** What plays, as it was told of at `toldAt`. */
let now = null;
let toldAt = 0;
let bar = null;

const look = () => api("status").then(({ mpv }) => showNow(mpv), () => {});

function ask(control) {
  if (control.do === "toggle") now.isPaused = !now.isPaused;
  bar.draw();
  attempt(() => api("mpv", control)).then(() => setTimeout(look, 300));
}

function makeBar() {
  const title = el("a");
  const toggle = iconButton("pause", "Play/Pause", () => ask({ do: "toggle" }), { class: "main" });
  const [from, to, line] = [el("span"), el("span"), el("u")];
  const box = el(
    "section.now-playing",
    { "aria-label": "Playing in mpv" },
    el(
      "div",
      null,
      el("div", null, el("small", null, "Playing in mpv"), title),
      iconButton("backward", "Back 10s", () => ask({ do: "seek", by: -10 })),
      toggle,
      iconButton("forward", "Skip 85s", () => ask({ do: "seek", by: 85 })),
      iconButton("stop", "Stop", () => ask({ do: "stop" })),
    ),
    el("div", null, from, el("span.progress", null, line), to),
  );
  const draw = () => {
    const since = now.isPaused || !now.duration ? 0 : (performance.now() - toldAt) / 1000;
    const at = Math.min(now.duration || now.position, now.position + since);
    title.textContent = now.title && now.episode > 0 ? `${now.title} — Episode ${now.episode}` : now.title || now.name;
    if (now.id) title.href = `#/anime/${now.id}`;
    else title.removeAttribute("href");
    fill(toggle, filledIcon(now.isPaused ? "play" : "pause"));
    from.textContent = clock(at);
    to.textContent = clock(now.duration);
    line.style.width = (now.duration > 0 ? (at / now.duration) * 100 : 0) + "%";
  };
  document.body.append(box);
  return { box, draw, ticking: setInterval(draw, 1000) };
}

/** Shows what plays there, or nothing. */
export function showNow(playing) {
  [now, toldAt] = [playing, performance.now()];
  if (now) {
    bar = bar || makeBar();
    bar.draw();
  } else if (bar) {
    clearInterval(bar.ticking);
    bar.box.remove();
    bar = null;
  }
}
