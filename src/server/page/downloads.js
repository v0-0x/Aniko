// The episodes that are downloaded from online providers.

import { api, attempt, el, empty, go, iconButton, menu, onHold, picture } from "./ui.js";
import { polled, redraw } from "./live.js";

const STATUSES = {
  queued: "Queued",
  resolving: "Resolving stream",
  downloading: "Downloading",
  paused: "Paused",
  completed: "Completed",
  failed: "Failed",
  canceled: "Canceled",
};
/** The computer that downloads go to keeps all it ever did. */
const MOST_FINISHED_THERE = 50;

const canRetry = (one) => one.status === "failed" || one.status === "canceled";

/** What it is and how it's going, on one line. */
function facts(one) {
  const isLoading = one.status === "downloading";
  // How long the video is may not be known.
  const pace = one.soFar ? `${one.soFar} downloaded` : `${Math.floor(one.progress * 100)}%`;
  return [
    `Episode ${one.episode}`,
    one.mode.toUpperCase(),
    one.provider,
    isLoading ? pace : STATUSES[one.status],
    isLoading && one.speed,
    isLoading && one.left && `ETA ${one.left}`,
  ].filter(Boolean).join(" · ");
}

/** `act` does something with it: pause, cancel, retry or remove. */
function row(one, isHere, act) {
  const page = `/anime/${one.mediaId}`;
  const isRunning = one.status === "downloading" || one.status === "resolving";
  const isPaused = one.status === "paused";
  const isWaiting = isPaused || one.status === "queued";
  const buttons = [
    isHere && one.status === "completed" && ["play", "Play", () => go(`/play/episode/${one.mediaId}/${one.episode}`)],
    isHere && one.isActive && ["pause", "Pause", () => act("pause")],
    isPaused && ["play", "Resume", () => act("retry")],
    !one.isFinished && ["close", "Cancel", () => act("cancel")],
    canRetry(one) && ["retry", "Retry", () => act("retry")],
    isHere && one.isFinished && ["trash", "Remove from list", () => act("remove")],
  ].filter(Boolean);
  const node = el(
    "div.line",
    null,
    el("a.shot", { href: "#" + page, "aria-label": one.title }, picture(one.image)),
    el(
      "span",
      null,
      el("strong", null, one.title),
      el("em", { class: { failed: "bad", completed: "good" }[one.status] }, facts(one)),
      one.error && el("small", { class: one.status === "failed" ? "bad" : "", title: one.error }, one.error),
      one.status === "completed" && one.path && el("small", { title: one.path }, one.path),
      (isRunning || (isWaiting && one.progress > 0)) && !one.soFar && el("span.progress", { class: one.status === "downloading" ? "" : "waits" }, el("u", { style: { width: one.progress * 100 + "%" } })),
    ),
    el("div.acts", null, buttons.map(([symbol, label, run]) => iconButton(symbol, label, run))),
  );
  onHold(node, (at) =>
    menu(at, [
      { icon: "info", label: "Anime page", act: () => go(page) },
      ...buttons.map(([symbol, label, run]) => ({ icon: symbol, label, act: run })),
    ]),
  );
  return node;
}

const group = (name, rows) => rows.length > 0 && el("section.group", null, el("p", null, name), el("div.rows.tall", null, rows));

export async function downloads(root) {
  const update = async () => {
    const { here, host, there, error, folder } = await api("downloads");
    const act = (one, isHere) => (what) =>
      attempt(() => api(`downloads/${isHere ? "" : "there/"}${encodeURIComponent(one.id)}/${what}`, null)).then(update);
    const rows = (all, isHere) => all.map((one) => row(one, isHere, act(one, isHere)));
    // On another computer, those are what's looked for here.
    const all = host ? there : here;
    const done = all.filter((one) => one.isFinished);
    const clear = () => attempt(() => api("downloads", undefined, "DELETE")).then(update);
    const nothing = [host ? `Nothing downloading on ${host}` : "No downloads yet", "Download an episode from an anime's Watch online tab."];
    redraw(
      root,
      el(
        "div.content",
        null,
        el(
          "header.title.one-row",
          null,
          el("div", null, el("h1", null, "Downloads"), el("p", null, host ? `Saved on ${host}` : `Saved to ${folder || "your library"}`)),
          !host && done.length > 0 && iconButton("trash", "Clear finished", clear),
        ),
        error ? empty("alert", "Couldn't load the host's downloads", error) : !all.length && empty("download", ...nothing),
        group("In progress", rows(all.filter((one) => !one.isFinished), !host)),
        group("History", rows(host ? done.slice(0, MOST_FINISHED_THERE) : done, !host)),
        host && group("On this device", rows(here, true)),
      ),
    );
  };
  await update();
  return polled(update, 2);
}
