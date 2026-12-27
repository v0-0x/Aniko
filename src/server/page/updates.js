// Newer versions of Aniko, and what's new in this one. They're installed
// from the computer it runs on only.

import { ago, api, attempt, dialog, el, fill, filled, icon, plural, state, word } from "./ui.js";
import { group, line } from "./settingparts.js";
import { commandLine, waitForRestart } from "./system.js";
import { app, whereabouts } from "./shell.js";

/** How often it's asked how an update goes on, in milliseconds. */
const EVERY = 1500;

const SEEN = "news-seen";

// --- a newer version ---------------------------------------------------------------

/** What a newer version is, and what there's to do about it. */
function panel(all, isOnHome, look) {
  const { stage, latest, isInstalling } = all;
  const isReady = stage === "ready";
  const isWaiting = isReady && (all.command || app);
  const title = {
    idle: `Aniko ${latest.name} is available`,
    ready: isWaiting ? `Aniko ${latest.name} is ready to install` : `Aniko ${latest.name} is installed`,
    failed: "Aniko couldn't be updated",
  }[stage] || `Updating to Aniko ${latest.name}`;
  const since = all.changeCount > 0 && `${plural(all.changeCount, "change")} since your version`;
  const { isHere } = state.app;
  const texts = stage !== "idle" ? [all.message] : [since, isHere ? !all.canInstall && all.how : "It's installed on the computer Aniko runs on."];
  const small = { class: "small" };
  const install = () => attempt(() => api("updates/install", null)).then(look);
  const restart = async () => {
    if (await attempt(() => api("updates/restart", null))) waitForRestart();
  };
  const later = () => attempt(() => api("updates/later", null)).then(look);
  const button = {
    idle: all.canInstall && filled("download", "Update", install, small),
    failed: all.canInstall && filled("retry", "Retry", install, small),
    ready: app ? filled("download", "Install", () => app.install(), small) : filled("refresh", "Restart Aniko", restart, small),
  }[stage];
  const sign = { idle: icon("raise"), failed: icon("alert"), ready: icon(isWaiting ? "download" : "check") }[stage] || el("i.spinner");
  const hasNews = stage === "idle" && (all.changes.length > 0 || all.note);
  const left = all.changeCount - all.changes.length;
  const log = all.log || [];
  const news = hasNews && el("div.more-of-it", { hidden: true }, all.note && el("p", null, all.note), el("ul", null, all.changes.map((change) => el("li", null, change))), left > 0 && el("small", null, `and ${plural(left, "more change")}`));
  const turn = (e) => {
    news.hidden = !news.hidden;
    e.currentTarget.classList.toggle("open", !news.hidden);
  };
  return el(
    "div.card.update",
    { class: stage === "failed" ? "failed" : isReady && !isWaiting ? "installed" : "" },
    el(
      "div.update-head",
      null,
      sign,
      el("div", null, el("strong", null, title), texts.map((text) => text && el("p", null, text))),
      el(
        "span.buttons",
        null,
        hasNews && el("button.word.small.opens", { onclick: turn }, "What's new", icon("chevronDown")),
        isHere && !isInstalling && button,
        isHere && isOnHome && !isInstalling && word(null, "Later", later, { class: "small quiet" }),
      ),
    ),
    isInstalling &&
      el("div.more-of-it", null, el("span.progress", null, el("u", { style: { width: (all.progress || 0) * 100 + "%" } })), log.length > 0 && el("small.printed", null, log[log.length - 1])),
    all.command && el("div.more-of-it", null, commandLine(all.command)),
    news,
    stage === "failed" && log.length > 0 && el("details.more-of-it", null, el("summary", null, "Output"), el("pre.log", null, log.join("\n"))),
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

/** Where things stand, as a word in its tone and what's to say about it. */
function standing(all) {
  const name = all.latest && all.latest.name;
  if (all.isChecking) return ["", "Checking…"];
  if (all.isInstalling) return ["on", `Updating to ${name}`, all.message];
  if (all.stage === "ready") return ["good", `${name} installed`, all.message];
  if (all.isAvailable) return ["on", `${name} available`, all.canInstall === false && all.how];
  if (all.latest) return ["good", "Up to date", all.note];
  if (all.error) return ["warning", "Couldn't check"];
  return ["", "Not checked yet", "Checked after Aniko starts, then every 6 hours."];
}

export function updates(make) {
  const [build, newer, found] = [el("code"), el("div"), el("div.rows-in")];
  const box = el(
    "div",
    null,
    group(
      "Aniko",
      null,
      line("Version", whereabouts(), el("span", null, state.app.version), build),
      line("What's new", null, word(null, "Show", () => showNews(), { class: "small quiet" })),
    ),
    newer,
    group(
      "Updates",
      "New versions are offered here and on Home.",
      make.isHere && make.onOff("updates", "beta", "Beta updates", "Get each new version first, before the stable release. Betas can have rough edges."),
      found,
    ),
  );
  return followed(box, (all, look) => {
    build.textContent = all.commit || "";
    build.hidden = !all.commit;
    const isNews = all.latest && (all.isAvailable || all.stage !== "idle");
    fill(newer, isNews && panel(all, false, look));
    const [tone, says, text] = standing(all);
    const check = () => attempt(() => api("updates/check", null)).then(look);
    const when = all.checkedAt ? `${ago(all.checkedAt)}. Checked every 6 hours.` : "Never";
    fill(
      found,
      line("Status", text, el("span.badge", { class: tone }, says)),
      all.latest && line("Newest version", null, el("a", { href: all.latest.page, target: "_blank", rel: "noopener" }, all.latest.name)),
      line("Last check", all.isChecking ? "Checking now…" : when, make.isHere && word("refresh", "Check for updates", check, { class: "small", disabled: all.isChecking })),
      all.error && el("div.row-note", null, el("p.bad", null, all.error.what), el("p", null, all.error.hint)),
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
    const make = (body, close) => {
      const change = ({ title, text, page }) =>
        el("li", null, page ? el("a", { href: "#/" + page, onclick: close }, title) : el("strong", null, title), el("p", null, text));
      body.append(
        el("div.releases", null, releases.map((one) => el("section", null, el("h3", null, icon("sparkles"), one.title), el("ul", null, one.changes.map(change))))),
        el("footer", null, filled(null, "Got it", close)),
      );
    };
    dialog("What's new in Aniko", make, null, 640);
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
