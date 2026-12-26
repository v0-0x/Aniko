// The computer Sabiko runs on: the programs there, and what's kept on its
// disk.

import {
  ago, api, attempt, confirm, dialog, el, fill, filled, heading, icon, iconButton, plural, query, size, state,
  toast, toggle, word,
} from "./ui.js";

// --- the computer -----------------------------------------------------------------

let known = null;

/** What there is on it. It's asked once, as long as nothing changes that. */
export function computer() {
  known = known || api("computer").catch((e) => {
    known = null;
    throw e;
  });
  return known;
}

computer.forget = () => (known = null);

/** A computer without a clipboard for pages gets the text to copy by hand. */
export async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    toast("Copied");
  } catch (e) {
    dialog("Copy this", (box) => {
      const field = el("textarea.field", { rows: 6, readonly: true });
      field.value = text;
      box.append(field);
      field.select();
    });
  }
}

/** Says whether something is there, once that's known. */
export function badge(isThere) {
  const sign = el("span.badge");
  isThere.then((is) => {
    sign.classList.add(is ? "good" : "bad");
    fill(sign, icon(is ? "check" : "close"), is ? "Found" : "Not found");
  }, () => {});
  return sign;
}

/** Milliseconds between two looks at how far a program is. */
const PROGRESS = 700;

/** Asks Sabiko to install a program. */
const install = (name) => attempt(() => api("programs/install", { name }));

/**
 * Installs a program, or has the command for that, or the page that says how.
 * Once it's there, `done` is called.
 */
export function howToGet(program, done) {
  const box = el("div.how");
  const look = async () => {
    const now = await api("programs/install" + query({ name: program.name }));
    if (!box.isConnected) return;
    if (now.isInstalled) {
      computer.forget();
      done();
    } else draw(now);
  };
  const draw = ({ command, page, canInstall, progress, name }) => {
    if (progress && !progress.hasFailed) {
      const done = el("u", { style: { width: (progress.done || 0) * 100 + "%" } });
      fill(box, el("p.note", null, progress.message), el("span.progress", null, done));
      setTimeout(() => look().catch(() => {}), PROGRESS);
    } else if (canInstall) {
      const start = async () => {
        if (await install(name)) attempt(look);
      };
      fill(box, progress && el("p.bad", null, progress.message), word("download", progress ? "Try again" : "Install", start));
    } else if (command) {
      fill(box, el("p.command", null, el("code", null, command), iconButton("copy", "Copy the command", () => copy(command))));
    } else {
      fill(box, el("a.word", { href: page, target: "_blank", rel: "noopener" }, icon("open"), "How to install"));
    }
  };
  draw(program);
  return box;
}

/** Says on Home that programs aren't installed, until that's hidden. */
export function missingPrograms() {
  const box = el("section");
  if (!state.app.isHere || !state.app.hasOnline) return box;
  const look = async () => {
    const all = await api("programs/missing").catch(() => []);
    if (!all.length) return fill(box);
    const names = all.map((one) => one.name).join(" and ");
    const canInstall = all.length > 1 && all.every((one) => one.canInstall && !one.progress);
    const installAll = async () => {
      for (const one of all) await install(one.name);
      look();
    };
    const hide = () => attempt(() => api("programs/missing", undefined, "DELETE")).then(look);
    fill(
      box,
      el(
        "div.controls",
        null,
        icon("tools"),
        el("strong", null, `${names} ${all.length === 1 ? "isn't" : "aren't"} installed`),
        canInstall && filled("download", "Install missing programs", installAll),
        word("refresh", "Check again", look),
        iconButton("close", "Don't show this again", hide),
      ),
      all.map((one) => [el("p.note", null, `${one.name}: ${one.about}`), howToGet(one, look)]),
    );
  };
  look();
  return box;
}

/** Sabiko as a program of the desktop. */
export function desktop(make) {
  const keeps = make.now("desktop", "keepRunning");
  const isMac = state.app.system === "macos";
  const without = isMac ? "Sabiko stays in the Dock: a click opens its window again." : "An icon in the tray opens and quits Sabiko.";
  const text = keeps ? `In the ${isMac ? "Dock" : "tray"}, without its window.` : "With its window, unless it keeps running when closed.";
  const [start, programs] = [el("span"), el("div")];
  computer().then((found) => {
    const turn = (isOn) => {
      computer.forget();
      attempt(() => api("computer/autostart", { isOn }));
    };
    fill(start, toggle(found.startsAtLogin, "Start when I log in", turn));
    fill(
      programs,
      found.programs.map((one) =>
        make.line(one.name, one.about, el("span.program", null, badge(Promise.resolve(one.isInstalled)), !one.isInstalled && howToGet(one, () => make.redraw({})))),
      ),
    );
  }, (e) => fill(programs, el("p.bad", null, e.message)));
  return [
    make.onOff("desktop", "keepRunning", "Keep running when closed", "Downloads and the auto downloader go on without the window, and so does this page. " + without, true),
    make.line("Start when I log in", text, start),
    make.onOff("desktop", "freeWhenLocked", "Free memory while the computer is locked", "After 5 minutes locked. Not while a video plays."),
    heading("Programs"),
    el("p.note", null, "What Sabiko uses of what's on this computer."),
    programs,
  ];
}

// --- backups ---------------------------------------------------------------------------

/** Waits until Sabiko is there again, and starts the page anew. */
export function waitForRestart() {
  dialog("Sabiko starts again", (box) => box.append(el("p", null, "This page comes back by itself."), el("i.spinner")));
  const again = async () => {
    try {
      await api("status");
      location.reload();
    } catch (e) {
      setTimeout(again, 1000);
    }
  };
  // It's still the one before at first.
  setTimeout(again, 3000);
}

/** Shows what's in a backup, before it's put back. */
async function askToRestore(file) {
  await attempt(async () => {
    const backup = JSON.parse(await file.text().catch(() => ""));
    const found = await api("backup/look", backup);
    dialog("Put this backup back?", (box, close) => {
      const restore = async (e) => {
        e.currentTarget.disabled = true;
        if (await attempt(() => api("backup/restore", backup))) {
          close();
          waitForRestart();
        } else close();
      };
      box.append(
        el("p", null, `From ${found.origin}, ${ago(found.at)}.`),
        el("ul", null, found.contents.map((content) => el("li", null, content))),
        el("p", null, "Sabiko starts again after. What's here now is kept too."),
        el("footer", null, filled(null, "Put it back", restore), word(null, "Cancel", close)),
      );
    });
  });
}

function backups(make) {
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
  return [
    make.line(
      "Make a backup",
      "Your settings, watch history, list, playlists, extensions and rules in one file. Not your videos.",
      filled("save", "Save a backup", save),
    ),
    make.line(
      "With your logins",
      "Your AniList login and the torrent clients' passwords. Keep the file to yourself then.",
      toggle(false, "With your logins", (isOn) => (hasLogins = isOn)),
    ),
    make.line(
      "Put one back",
      "One of Sabiko's or Aniko's. It's merged with what's here: what you did later stays.",
      file,
      word("directory", "Choose a backup…", () => file.click()),
    ),
  ];
}

// --- what's on the disk ---------------------------------------------------------------------

function log(box) {
  api("log").then((lines) => {
    if (!lines.length) return fill(box, el("p.note", null, "Nothing went wrong since Sabiko started."));
    const text = el("pre.log", { tabindex: "0" }, lines.join("\n"));
    fill(box, word("copy", "Copy", () => copy(lines.join("\n"))), text);
    text.scrollTop = text.scrollHeight;
  }, (e) => fill(box, el("p.bad", null, e.message)));
  return box;
}

export function data(make) {
  const [answers, pictures, dir] = [el("span", null, "Answers"), el("span", null, "Pictures"), el("em.path")];
  const count = () =>
    api("kept").then((kept) => {
      answers.textContent = plural(kept.answers, "answer");
      pictures.textContent = `${plural(kept.pictures, "picture")}, ${size(kept.bytes)}`;
    }, () => {});
  count();
  if (make.isHere) computer().then((found) => (dir.textContent = found.dataDir), () => {});
  const clear = (what, done) => () => attempt(() => api(what, undefined, "DELETE"), done).then(count);
  const forget = () =>
    confirm("Clear the watch history?", "What was watched here and where it stopped is gone then. Your list stays as it is.", "Clear all of it", clear("history", "The watch history is empty"));
  return [
    make.isHere && backups(make),
    heading("On the disk"),
    make.isHere &&
      make.line("Data folder", "Your list, history, settings and extensions.", dir, word("directory", "Open", () => attempt(() => api("computer/open", {})))),
    make.line("Watch history", "What was watched here and where it stopped, for Continue watching and Stats. Your list stays as it is.", word("trash", "Clear", forget)),
    make.line("Cache", [answers, " from AniList and others, to be there at once and offline."], word("trash", "Clear", clear("kept/answers", "The cache is empty"))),
    make.line("Pictures", [pictures, ": covers, banners and episodes."], word("trash", "Delete", clear("kept/pictures", "The pictures are gone. They come back as they're needed."))),
    make.isHere && [heading("Log"), log(el("div"))],
  ];
}
