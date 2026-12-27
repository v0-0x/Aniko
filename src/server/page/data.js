// What's kept on the computer Aniko runs on: backups of it, the folder it's
// in, caches, and what went wrong.

import { ago, api, attempt, confirm, dialog, el, filled, plural, size, toggle, word } from "./ui.js";
import { group, line } from "./settingparts.js";
import { computer, copy, waitForRestart } from "./system.js";

/** Shows what's in a backup, before it's put back. */
async function askToRestore(file) {
  await attempt(async () => {
    const backup = JSON.parse(await file.text().catch(() => ""));
    const found = await api("backup/look", backup);
    dialog(["Restore this backup?", `From ${found.origin}, ${ago(found.at)}.`], (body, close) => {
      const restore = async (e) => {
        e.currentTarget.disabled = true;
        const isDone = await attempt(() => api("backup/restore", backup));
        close();
        if (isDone) waitForRestart();
      };
      body.append(
        el("ul.points", null, found.contents.map((content) => el("li", null, content))),
        el("p.remarks", null, "It's merged with what's here. Newer positions and list entries stay. The current data is saved first, and Aniko restarts after."),
        el("footer", null, filled(null, "Restore", restore), word(null, "Cancel", close, { class: "quiet" })),
      );
    });
  });
}

function backup() {
  let hasLogins = false;
  const save = () => {
    const link = el("a", { href: "/api/backup" + (hasLogins ? "?logins=true" : ""), download: "" });
    document.body.append(link);
    link.click();
    link.remove();
  };
  const file = el("input", { type: "file", accept: ".json,application/json", hidden: true, "aria-label": "A backup" });
  file.addEventListener("change", () => {
    if (file.files.length) askToRestore(file.files[0]);
    // The same one can be chosen again.
    file.value = "";
  });
  return group(
    "Backup",
    "Settings, watch history, list, auto downloader rules and extensions in one file.",
    line("Include logins and passwords", "AniList login and torrent client passwords. Keep that backup private.", toggle(false, "Include logins and passwords", (isOn) => (hasLogins = isOn))),
    line("Make a backup", null, word(null, "Download backup", save, { class: "small" })),
    line("Restore a backup", "Merged with what's here. Aniko restarts after.", file, word(null, "Choose a backup…", () => file.click(), { class: "small" })),
  );
}

export function backups() {
  const dir = el("code");
  computer().then((found) => (dir.textContent = found.dataDir), () => {});
  const open = () => attempt(() => api("computer/open", {}));
  return [backup(), group("Data", null, line("Data folder", "Database, cache and extension storage", dir, word(null, "Open", open, { class: "small quiet" })))];
}

/** The caches, the watch history and the log. */
export function kept({ isHere }) {
  const clear = (what, done) => () => attempt(() => api(what, undefined, "DELETE"), done).then(count);
  const button = (label, act) => word("trash", label, act, { class: "small danger" });
  const answers = line("Cached entries", null, button("Clear cache", clear("kept/answers", "Cache cleared")));
  const pictures = line("Artwork", "Covers, banners and episode thumbnails", button("Clear artwork", clear("kept/pictures", "Artwork cache cleared. Covers will download again.")));
  const name = (row, text) => (row.querySelector("strong").textContent = text);
  const count = () =>
    api("kept").then((kept) => {
      name(answers, `${kept.answers} cached ${kept.answers === 1 ? "entry" : "entries"}`);
      name(pictures, `Artwork: ${plural(kept.pictures, "image")} (${size(kept.bytes)})`);
    }, () => {});
  count();
  const forget = () =>
    confirm("Clear the watch history?", "What was watched here and where it stopped is gone then. Your list stays as it is.", "Clear all of it", clear("history", "The watch history is empty"));
  return [
    group(
      "Cache",
      "AniList data, episode metadata and search results.",
      answers,
      pictures,
      line("Watch history", "What was watched here and where it stopped, for Continue watching and Stats.", button("Clear history", forget)),
    ),
    isHere && log(),
  ];
}

function log() {
  const text = el("pre.log", { tabindex: "0" });
  let lines = [];
  const look = () =>
    api("log").then((all) => {
      lines = all;
      text.textContent = lines.join("\n") || "Nothing went wrong since Aniko started.";
      text.scrollTop = text.scrollHeight;
    }, (e) => (text.textContent = e.message));
  look();
  const buttons = [word(null, "Copy", () => copy(lines.join("\n")), { class: "small quiet" }), word(null, "Refresh", look, { class: "small quiet" })];
  const head = el("div.log-head", null, el("h3", null, "Logs"), buttons);
  return el("section.settings-group", null, head, el("div.settings-rows.of-log", null, el("div.setting", { "data-words": "log" }, text)));
}
