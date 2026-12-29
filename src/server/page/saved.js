// Episodes from a computer's library that are saved on the phone, tablet or TV
// the app is on: they play there without that computer.

import {
  api, attempt, clock, confirm, el, empty, go, iconButton, menu, onHold, picture, plural, size, state,
  toggle, word,
} from "./ui.js";
import { poster, row } from "./cards.js";
import { polled, redraw } from "./live.js";
import { group as settings, line as setting } from "./settingparts.js";
import { app, ownPlayer } from "./shell.js";

/** How many of the next ones can be saved at once. */
const NEXT = [1, 3, 5, 10];

/** An older Android only plays what a browser can, and no computer converts it then. */
const needs = "Needs Android 7 or newer";

function device() {
  if (state.isTv) return "TV";
  return Math.min(screen.width, screen.height) >= 600 ? "tablet" : "phone";
}

export const onThisDevice = () => `on this ${device()}`;

/** Whether an episode plays without the computer it's from. */
export const isSaved = ({ file }) => Boolean(app) && file.saved === "done";

const isLeft = (one) => one.status === "waiting" || one.status === "saving";
const sum = (all, name) => all.reduce((total, one) => total + one[name], 0);
const changed = () => dispatchEvent(new Event("changed"));

async function save(files) {
  const what = files.length === 1 ? "Saving it" : `Saving ${plural(files.length, "episode")}`;
  const isBegun = await attempt(() => api("saved", { paths: files.map((file) => file.path) }), `${what} ${onThisDevice()}`);
  if (!isBegun) return;
  app.saving();
  changed();
}

async function remove(files, said) {
  await attempt(() => api("saved", { paths: files.map((file) => file.path) }, "DELETE"), said);
  changed();
}

const removeAll = (files, what) =>
  confirm(
    `Remove ${files.length} ${what} from this ${device()}?`,
    "They stay where they were saved from.",
    "Remove",
    () => remove(files, `Removed ${plural(files.length, "episode")}`),
  );

/** What the menu of a file has about saving it here, if it can be. */
export function savingItem(file) {
  if (!app || !file || !file.host) return null;
  const from = `from this ${device()}`;
  return {
    waiting: { icon: "close", label: "Stop saving", act: () => remove([file], "It isn't saved") },
    saving: { icon: "close", label: "Stop saving", act: () => remove([file], "It isn't saved") },
    done: { icon: "trash", label: `Remove ${from}`, act: () => remove([file], `Removed ${from}`) },
    failed: { icon: "retry", label: "Try saving it again", act: () => save([file]) },
  }[file.saved] || { icon: "intoTray", label: `Save ${onThisDevice()}`, detail: ownPlayer.isThere ? null : needs, isOff: !ownPlayer.isThere, act: () => save([file]) };
}

/** Where a file is, next to what else is said of it. */
export function whereItIs(file) {
  const there = file.host && `on ${file.host}`;
  if (!app) return there;
  return { waiting: "Waits to be saved", saving: "Saving…", done: "On this " + device() }[file.saved] || there;
}

/** Saves some or all of an anime's episodes here. */
export function saveButton(episodes) {
  const there = episodes.filter((episode) => episode.file && episode.file.host);
  if (!app || !ownPlayer.isThere || !there.length) return null;
  const show = async (e) => {
    const anchor = e.currentTarget;
    const known = await api("saved").catch(() => ({}));
    const of = (status) => there.filter(({ file }) => file.saved === status);
    const rest = there.filter(({ file }) => !file.saved || file.saved === "failed");
    const unwatched = rest.filter((episode) => !episode.isWatched);
    const files = (all) => all.map(({ file }) => file);
    const item = (label, all) => ({ icon: "intoTray", label, detail: size(sum(files(all), "size")), act: () => save(files(all)) });
    const next = NEXT.filter((n) => n < unwatched.length).map((n) =>
      item(n === 1 ? `Episode ${unwatched[0].number}` : `Next ${n} unwatched`, unwatched.slice(0, n)),
    );
    const left = of("waiting").concat(of("saving"));
    const [done, watched] = [of("done"), of("done").filter((episode) => episode.isWatched)];
    menu(
      anchor,
      [{ heading: known.free == null ? `Save ${onThisDevice()}` : `${size(known.free)} free ${onThisDevice()}` }].concat(
        next,
        unwatched.length > 0 && item(unwatched.length === 1 ? `Episode ${unwatched[0].number}` : `All ${unwatched.length} unwatched`, unwatched),
        rest.length > unwatched.length && item(rest.length === 1 ? `Episode ${rest[0].number}` : `All ${rest.length} episodes`, rest),
        "line",
        left.length > 0 && { icon: "close", label: `Stop saving ${left.length}`, act: () => remove(files(left), "The rest isn't saved") },
        watched.length > 0 && { icon: "trash", label: `Remove ${watched.length} watched`, act: () => removeAll(files(watched), "watched") },
        done.length > watched.length && { icon: "trash", label: `Remove all ${done.length} saved`, act: () => removeAll(files(done), "saved") },
        { icon: "drive", label: "Everything saved here", act: () => go("/saved") },
      ),
    );
  };
  return word("intoTray", "Save", show, { class: "small quiet" });
}

// --- the page ------------------------------------------------------------------------

/** How long the rest takes, once that can be told. */
const timeLeft = (one) => one.speed > 0 && `${clock((one.size - one.soFar) / one.speed)} left`;

function facts(one) {
  const progress = `${size(one.soFar)} of ${size(one.size)}`;
  return [
    one.episode > 0 && `Episode ${one.episode}`,
    ...{
      waiting: [one.isAway ? `Waiting for ${one.host}` : "Waiting", one.soFar > 0 ? progress : size(one.size)],
      saving: [progress, one.speed > 0 && `${size(one.speed)}/s`, timeLeft(one)],
      done: [one.title, size(one.size), one.isWatched ? "Watched" : one.resumeAt > 0 && `at ${clock(one.resumeAt)}`],
      failed: ["Not saved"],
    }[one.status],
  ].filter(Boolean).join(" · ");
}

function line(one) {
  const { media } = one;
  const title = media ? media.title : one.name;
  const page = media && `/anime/${media.id}`;
  const address = one.episode > 0 && media ? `/play/episode/${media.id}/${one.episode}` : "/play/file/" + encodeURIComponent(one.path);
  const isDone = one.status === "done";
  const buttons = [
    isDone && ["play", one.resumeAt > 0 && !one.isWatched ? "Resume" : "Play", () => go(address)],
    one.status === "failed" && ["retry", "Try again", () => save([one])],
    isLeft(one) ? ["close", "Stop saving", () => remove([one], "It isn't saved")] : ["trash", "Remove", () => remove([one], `Removed from this ${device()}`)],
  ].filter(Boolean);
  const share = isDone ? !one.isWatched && one.progress : one.size > 0 ? one.soFar / one.size : 0;
  const node = el(
    "div.line",
    null,
    el("a.shot", { href: "#" + (isDone ? address : page || "/saved"), "aria-label": title }, picture(one.image || (media && (media.banner || media.cover)))),
    el(
      "span",
      null,
      el("strong", null, title),
      el("em", { class: one.status === "failed" ? "bad" : "" }, facts(one)),
      one.error && !one.isAway && el("small.bad", { title: one.error }, one.error),
      share > 0 && el("span.progress", null, el("u", { style: { width: share * 100 + "%" } })),
    ),
    el("div.acts", null, buttons.map(([symbol, label, run]) => iconButton(symbol, label, run))),
  );
  onHold(node, (at) =>
    menu(at, [page && { icon: "info", label: "Anime page", act: () => go(page) }].concat(buttons.map(([symbol, label, act]) => ({ icon: symbol, label, act })))),
  );
  return node;
}

const part = (name, rows) => rows.length > 0 && el("section.group", null, el("p", null, name), el("div.rows.tall", null, rows));

export async function saved(root) {
  const update = async () => {
    const { items, used, free, removesWatched } = await api("saved");
    const done = items.filter((one) => one.status === "done");
    const watched = done.filter((one) => one.isWatched);
    const byAnime = (a, b) => (a.media ? a.media.title : a.name).localeCompare(b.media ? b.media.title : b.name) || a.episode - b.episode;
    const room = [used > 0 && `${size(used)} used`, free != null && `${size(free)} free`].filter(Boolean).join(" · ");
    const turn = (isOn) => attempt(() => api("settings", { sharing: { removeWatched: isOn } }), isOn ? "From now on, episodes are removed after watching" : "Watched episodes stay").then(update);
    const how = `Open an anime from your computer's library and choose Save. It then plays ${onThisDevice()} without a connection.`;
    redraw(
      root,
      el(
        "div.content",
        null,
        el(
          "header.title",
          null,
          el("div", null, el("h1", null, `Saved ${onThisDevice()}`), el("p", null, room)),
          watched.length > 0 && word("trash", "Remove watched", () => removeAll(watched, "watched"), { class: "small" }),
        ),
        !items.length && empty("intoTray", "Nothing saved yet", ownPlayer.isThere ? how : `Saving episodes needs Android 7 or newer: they can't be played here without your computer.`),
        part("To be saved", items.filter((one) => one.status !== "done").map(line)),
        part("Ready to watch", done.sort(byAnime).map(line)),
        ownPlayer.isThere &&
          settings(
            "Room",
            null,
            setting(
              "Remove episodes after watching",
              "About 20 minutes after you've finished one. It stays in your computer's library.",
              toggle(removesWatched, "Remove episodes after watching", turn),
            ),
          ),
      ),
    );
  };
  await update();
  return polled(update, 1);
}

/** On Home, the anime with something saved here. */
export async function savedRow() {
  if (!app) return null;
  const { items } = await api("saved").catch(() => ({ items: [] }));
  const counts = new Map();
  const done = items.filter((one) => one.status === "done" && one.media);
  done.forEach((one) => {
    const { count = 0 } = counts.get(one.media.id) || {};
    counts.set(one.media.id, { media: one.media, count: count + 1 });
  });
  const more = word(null, "See all", () => go("/saved"), { class: "small quiet" });
  return row(`Saved ${onThisDevice()}`, Array.from(counts.values()), ({ media, count }) => poster(media, `${count} saved`), done.length, more);
}
