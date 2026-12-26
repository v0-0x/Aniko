// Newer versions of Sabiko, and what's new in this one. They're installed
// from the computer it runs on only.

import {
  ago, api, attempt, dialog, el, fill, filled, heading, icon, iconButton, plural, state, word,
} from "./ui.js";
import { copy, waitForRestart } from "./system.js";
import { app } from "./shell.js";

/** How often it's asked how an update goes on, in milliseconds. */
const EVERY = 1500;

const SEEN = "news-seen";

// --- a newer version ---------------------------------------------------------------

/** What a newer version is, and what there's to do about it. */
function panel(all, isOnHome, look) {
  const { stage, latest } = all;
  const title = {
    idle: `Sabiko ${latest.name} is available`,
    ready: all.command || app ? `Sabiko ${latest.name} is ready to install` : `Sabiko ${latest.name} is installed`,
    failed: "Sabiko couldn't be updated",
  }[stage] || `Updating to Sabiko ${latest.name}`;
  const since = all.changeCount > 0 && `${plural(all.changeCount, "change")} since your version`;
  const text = stage !== "idle" ? all.message : (all.canInstall !== false && since) || all.how;
  const install = () => attempt(() => api("updates/install", null)).then(look);
  const restart = async () => {
    if (await attempt(() => api("updates/restart", null))) waitForRestart();
  };
  const later = () => attempt(() => api("updates/later", null)).then(look);
  const button = {
    idle: all.canInstall && filled("download", "Update", install),
    failed: all.canInstall && filled("refresh", "Try again", install),
    ready: app ? filled("download", "Install", () => app.install()) : filled("refresh", "Restart Sabiko", restart),
  }[stage];
  const { isHere } = state.app;
  const left = all.changeCount - all.changes.length;
  return el(
    "div.update",
    null,
    el(
      "div.line",
      null,
      el("span", null, el("strong", null, title), el("em", null, text || (!isHere && "It's installed on the computer Sabiko runs on."))),
      all.isInstalling ? el("i.spinner") : isHere && button,
      isHere && isOnHome && !all.isInstalling && word(null, "Later", later),
    ),
    all.isInstalling && el("span.progress", null, el("u", { style: { width: (all.progress || 0) * 100 + "%" } })),
    all.isInstalling && all.log && all.log.length > 0 && el("p.note", null, all.log[all.log.length - 1]),
    all.command && el("p.command", null, el("code", null, all.command), iconButton("copy", "Copy", () => copy(all.command))),
    stage === "idle" &&
      (all.changes.length > 0 || all.note) &&
      el(
        "details",
        null,
        el("summary", null, "What's new in it"),
        all.note && el("p.note", null, all.note),
        el("ul", null, all.changes.map((change) => el("li", null, change))),
        left > 0 && el("p.note", null, `and ${left} more`),
      ),
    stage === "failed" && all.log && all.log.length > 0 && el("details", null, el("summary", null, "What the programs printed"), el("pre.log", null, all.log.join("\n"))),
  );
}

/** Draws with what the server says, again and again while something goes on. */
function followed(box, draw) {
  const look = async () => {
    const all = await api("updates");
    // A page that was left doesn't ask any more.
    if (box.dataset.shown && !box.isConnected) return;
    box.dataset.shown = "yes";
    draw(all, look);
    if (all.isChecking || all.isInstalling) setTimeout(() => look().catch(() => {}), EVERY);
  };
  look().catch(() => {});
  return box;
}

/** On Home, for someone who can install it. */
export function updateBanner() {
  const box = el("section");
  if (!state.app.isHere) return box;
  return followed(box, (all, look) => {
    const isNews = all.latest && (all.isAvailable || all.stage !== "idle");
    fill(box, isNews && (all.isInstalling || !all.isPutOff) && panel(all, true, look));
  });
}

export function updates(make) {
  const [build, checked, found, check, more] = [el("span"), el("span"), el("strong", null, "Updates"), el("span"), el("div")];
  const box = el(
    "div",
    null,
    make.line(`Sabiko ${state.app.version}`, build, word("sparkles", "What's new", () => showNews())),
    make.isHere && make.onOff("updates", "beta", "Beta versions", "Each new version first, as soon as it's made. They can have rough edges."),
    el("div.setting", null, el("div", null, found, el("p", null, checked)), check),
    more,
  );
  return followed(box, (all, look) => {
    build.textContent = all.commit ? `Built from ${all.commit}.` : "Not built as a package.";
    checked.textContent = all.checkedAt ? `Last looked for ${ago(all.checkedAt)}, then every 6 hours.` : "Looked for after Sabiko starts, then every 6 hours.";
    const text = all.latest ? (all.isAvailable ? "There's a newer version" : "Sabiko is up to date") : all.error ? "Updates couldn't be looked for" : "Updates";
    found.textContent = all.isChecking ? "Looking for updates" : text;
    const ask = () => {
      attempt(() => api("updates/check", null)).then(look);
      fill(check, el("i.spinner"));
    };
    fill(check, all.isChecking ? el("i.spinner") : make.isHere && word("refresh", "Check for updates", ask));
    fill(
      more,
      all.error ? [el("p.bad", null, all.error.what), el("p.note", null, all.error.hint)] : all.note && el("p.note", null, all.note),
      all.latest && (all.isAvailable || all.stage !== "idle") && panel(all, false, look),
      all.latest && all.latest.page && el("a.word", { href: all.latest.page, target: "_blank", rel: "noopener" }, icon("open"), "The newest version on GitHub"),
    );
  });
}

// --- what's new ---------------------------------------------------------------------------

/** All of it, or only what came after the release `seen`. */
async function showNews(seen) {
  await attempt(async () => {
    const all = await api("releases");
    if (!all.length) return;
    const releases = all.filter((one) => one.id > (seen || 0));
    localStorage.setItem(SEEN, all[0].id);
    if (!releases.length) return;
    dialog("What's new in Sabiko", (box, close) => {
      const change = ({ title, text, page }) =>
        el("div.change", null, page ? el("a", { href: "#/" + page, onclick: close }, title) : el("strong", null, title), el("p", null, text));
      box.append(
        el("div.scroll", null, releases.map((one) => [heading(one.title), one.changes.map(change)])),
        el("footer", null, filled(null, "Got it", close)),
      );
    });
  });
}

/** Once per browser after an update. Nothing is new to who never used it. */
export async function showUnseenNews() {
  const seen = localStorage.getItem(SEEN);
  if (seen) return showNews(Number(seen));
  const all = await api("releases").catch(() => []);
  if (!all.length) return null;
  if (state.app.viewer) return showNews(all[0].id - 1);
  return localStorage.setItem(SEEN, all[0].id);
}
