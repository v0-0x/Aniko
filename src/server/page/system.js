// The computer Aniko runs on: the programs there, and Aniko as one of them.

import { api, attempt, dialog, el, fill, filled, icon, iconButton, loading, query, state, toast, toggle, word } from "./ui.js";
import { group, line } from "./settingparts.js";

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
    dialog("Copy this", (body) => {
      const field = el("textarea.field", { rows: 6, readonly: true });
      field.value = text;
      body.append(field);
      field.select();
    });
  }
}

/** A command for a terminal, and a button to copy it. */
export const commandLine = (command) => el("p.command", null, el("code", null, command), word("copy", "Copy", () => copy(command), { class: "tiny quiet" }));

/** Says whether `name` is there, once that's known, and its version. */
export function there(name, isThere, version) {
  const sign = el("span.badge");
  isThere.then((is) => {
    sign.classList.add(is ? "good" : "bad");
    sign.textContent = `${name} ${is ? "found" : "not found"}`;
    if (version) sign.title = version;
  }, () => {});
  return sign;
}

/** Milliseconds between two looks at how far a program is. */
const PROGRESS = 700;

/** Asks Aniko to install a program. */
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
      fill(box, el("p", null, progress.message), el("span.progress", null, done));
      setTimeout(() => look().catch(() => {}), PROGRESS);
    } else if (canInstall) {
      const start = async () => {
        if (await install(name)) attempt(look);
      };
      fill(box, progress && el("p.bad", null, progress.message), word("download", progress ? "Try again" : "Install", start, { class: "small" }));
    } else if (command) {
      fill(box, commandLine(command));
    } else {
      fill(box, el("a.word.small", { href: page, target: "_blank", rel: "noopener" }, icon("open"), "How to install"));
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
    const running = all.filter((one) => one.progress && !one.progress.hasFailed);
    const canInstall = !running.length && all.every((one) => one.canInstall && !one.progress);
    const installAll = async () => {
      for (const one of all) await install(one.name);
      look();
    };
    const hide = () => attempt(() => api("programs/missing", undefined, "DELETE")).then(look);
    fill(
      box,
      el(
        "div.home-note.needs",
        null,
        icon("wrench"),
        el(
          "div",
          null,
          el("strong", null, running.length ? "Installing the programs Aniko uses…" : `Aniko needs ${names}`),
          all.map((one) => el("div.need", null, el("p", null, `${one.name}: ${one.about}`), howToGet(one, look))),
        ),
        canInstall && all.length > 1 && filled("download", "Install", installAll, { class: "small" }),
        iconButton("close", "Hide", hide, { class: "small" }),
      ),
    );
  };
  look();
  return box;
}

/** Aniko as a program of the desktop. */
export function desktop(make) {
  const isMac = state.app.system === "macos";
  const keeps = make.now("desktop", "keepRunning");
  const without = isMac ? "Open it again from the Dock." : "Open or quit from the tray icon.";
  const text = keeps ? "Starts in the background, without its window." : "Opens its window. Turn on the setting above to start in the background.";
  const [start, programs] = [el("span"), el("div.rows-in")];
  const name = "Start Aniko when you log in";
  computer().then((found) => {
    const turn = (isOn) => {
      computer.forget();
      attempt(() => api("computer/autostart", { isOn }));
    };
    fill(start, toggle(found.startsAtLogin, name, turn));
    fill(
      programs,
      found.programs.map((one) => {
        const sign = el("span.badge", { class: one.isInstalled ? "good" : "bad" }, one.isInstalled ? "Found" : "Not found");
        return line(one.name, one.about, !one.isInstalled && howToGet(one, () => make.redraw({})), sign);
      }),
    );
  }, (e) => fill(programs, el("p.bad", null, e.message)));
  return [
    group(
      "Desktop app",
      null,
      make.onOff("desktop", "keepRunning", "Keep running when the window is closed", `Streaming, downloads and the auto downloader keep going. ${without}`, true),
      line(name, text, start),
      make.onOff("desktop", "freeWhenLocked", "Free memory while the computer is locked", "After 5 minutes locked. Not while a video plays."),
    ),
    group("Programs", null, programs),
  ];
}

/** Waits until Aniko is there again, and starts the page anew. */
export function waitForRestart() {
  dialog("Restarting Aniko…", (body) => body.append(el("p", null, "This page reloads when Aniko is back."), loading()));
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
