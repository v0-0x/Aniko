// The parts of the settings, each about one thing, and the pages they're on.
// A page is named by its first part.

import { api, attempt, confirm, el, filled, picture, state, word } from "./ui.js";
import { group, line } from "./settingparts.js";
import { permission } from "./alerts.js";
import { appearance } from "./appearance.js";
import { conversion, discord, mpv, playback } from "./watching.js";
import { extensions, library, manga, streaming, torrents } from "./finding.js";
import { network } from "./network.js";
import { devices } from "./devices.js";
import { desktop } from "./system.js";
import { backups, kept } from "./data.js";
import { updates } from "./updates.js";
import { app } from "./shell.js";

function account(make) {
  const { viewer } = state.app;
  const leave = () =>
    confirm("Log out of AniList?", "Your list stays here, and syncs again once you log in.", "Log out", async () => {
      if (await attempt(() => api("anilist/logout", null))) {
        dispatchEvent(new Event("changed"));
        dispatchEvent(new Event("hashchange"));
      }
    });
  const login = () => dispatchEvent(new Event("login"));
  const names = (name, text) => el("span", null, el("strong", null, name), el("p", null, text));
  const who = viewer
    ? [
        picture(viewer.avatar),
        names(viewer.name, "Lists, progress and scores sync with AniList"),
        make.isHere ? word(null, "Log out", leave, { class: "small danger" }) : el("p", null, "Log out on the computer Aniko runs on."),
      ]
    : [names("Not connected", "Your list is stored locally until you log in."), filled(null, "Log in with AniList", login, { class: "small" })];
  return group(
    "AniList",
    null,
    el("div.setting.account", { "data-words": "account log in log out" }, who),
    make.isHere && make.typed("anilist", "clientId", "AniList client ID", "Change it only to use your own AniList API client.", { placeholder: "13985" }),
  );
}

/** The browser asks the user before it shows any. */
function byBrowser({ redraw }) {
  const name = "Notifications of this browser";
  const allow = () => Notification.requestPermission(() => redraw({}));
  return {
    default: () => line(name, "Show alerts when Aniko's tab is in the background.", word("bell", "Allow", allow, { class: "small" })),
    denied: () => line(name, "This browser blocks notifications. Allow them in the site's settings."),
    granted: () => null,
    unsupported: () => null,
  }[permission()]();
}

function notifications(make) {
  const { onOff } = make;
  return group(
    "Alerts",
    "Mute pop-ups, in the account's menu, quiets them.",
    onOff("notify", "newEpisodes", "New episodes", "For anime you're watching."),
    onOff("notify", "downloads", "Episodes ready to watch", "When a download finishes or new episodes reach your library."),
    byBrowser(make),
    onOff("ui", "muteNotices", "Mute pop-ups", "Alerts wait in the bell, and only what goes wrong shows."),
  );
}

/** `words` are others a part is looked for by. */
const PARTS = {
  account: { name: "Account", icon: "user", about: "Your AniList account", words: "login log in anilist sign", show: account },
  notifications: { name: "Notifications", icon: "bell", about: "Alerts for new episodes and finished downloads", words: "alerts notify", show: notifications },
  appearance: { name: "Appearance", icon: "palette", about: "Themes, colors and what's shown", words: "ui look theme color dark light titles spoilers card size", show: appearance },
  playback: { name: "Playback", icon: "clapperboard", about: "Player, progress, audio and subtitles", words: "player video subtitles audio dub sub skip", show: playback },
  discord: { name: "Discord", icon: "gamepad", about: "Show what you're watching on Discord", words: "rich presence status", show: discord, isComputers: true },
  mpv: { name: "mpv player", icon: "screen", about: "Play in mpv, a desktop media player", words: "external player", show: mpv, isTitled: true, isComputers: true },
  transcode: { name: "Video conversion", icon: "cpu", about: "Convert video the in-app player can't play", words: "transcoding direct play ffmpeg hardware gpu hevc", show: conversion, isComputers: true },
  library: { name: "Local library", icon: "books", about: "Your anime folders and how they're scanned", words: "folder files scan matching downloads", show: library },
  streaming: { name: "Online streaming", icon: "tv", about: "ani-cli and streaming extensions", words: "ani-cli anicli sub dub stream watch online download", show: streaming, isTitled: true },
  torrents: { name: "Torrents", icon: "magnet", about: "Torrent search, client and auto downloader", words: "qbittorrent transmission nyaa rss provider client", show: torrents },
  manga: { name: "Manga", icon: "book", about: "Read manga with extensions", words: "reader", show: manga, isTitled: true },
  extensions: { name: "Extensions", icon: "puzzle", about: "Where extensions come from", words: "marketplace plugins", show: extensions, isTitled: true },
  devices: { name: "Other devices", icon: "devices", about: "Share, wake and sync with your other computers and TVs", words: "share sharing tv fire library wake upload sync parental controls pin hub keep awake", show: devices },
  network: { name: "Network & web UI", icon: "wifi", about: "Use Aniko from a browser or other devices at home", words: "lan port password browser web phone offline", show: network, isHere: true },
  desktop: { name: "Desktop app & programs", icon: "window", about: "Window, tray, start at login and installed programs", words: "tray background startup login ffmpeg yt-dlp mpv install", show: desktop, isHere: true, isComputers: true },
  backup: { name: "Backup & data", icon: "backup", about: "Back up, restore and the data folder", words: "restore export import folder", show: backups, isHere: true },
  logs: { name: "Logs & cache", icon: "log", about: "What went wrong and cached data", words: "debug clear history log", show: kept },
  updates: { name: "Updates & about", icon: "refresh", about: "Version, updates and beta", words: "version beta about what's new", show: updates },
};

const PAGES = [
  ["Account", "Your AniList account and notifications", "account", "notifications"],
  ["Appearance", "Themes, colors and what's shown", "appearance"],
  ["Playback", "Player, progress, audio, subtitles and Discord", "playback", "discord"],
  ["Players & conversion", "The mpv player and video conversion", "mpv", "transcode"],
  ["Library", "Your anime folders and how they're scanned", "library"],
  ["Streaming & torrents", "ani-cli, streaming extensions, torrent search and client", "streaming", "torrents"],
  ["Manga & extensions", "Manga reader and extension sources", "manga", "extensions"],
  ["Devices & network", "Your other computers and TVs, and browser access", "devices", "network"],
  ["App & data", "Window, programs, backups, logs and cache", "desktop", "backup", "logs"],
  ["Updates & about", "Version, updates and beta", "updates"],
];

/** Names that older links have for them. */
const OLDER = { look: "appearance", online: "streaming", downloads: "streaming", data: "backup" };

/** The pages there are here, with their parts. */
export function pages() {
  const { isHere } = state.app;
  const isShown = (part) => (isHere || !part.isHere) && !(app && part.isComputers);
  const all = PAGES.map(([name, about, ...ids]) => {
    const parts = ids.map((id) => Object.assign({ id }, PARTS[id])).filter(isShown);
    return { id: ids[0], name, about, icon: PARTS[ids[0]].icon, parts };
  });
  return all.filter((page) => page.parts.length > 0);
}

/** The page a name in the address stands for, and the part on it. */
export function pageOf(all, name) {
  const id = OLDER[name] || name;
  const page = all.find((one) => one.id === id || one.parts.some((part) => part.id === id)) || all[0];
  return { page, part: page.parts.findIndex((part) => part.id === id) > 0 ? id : null };
}
