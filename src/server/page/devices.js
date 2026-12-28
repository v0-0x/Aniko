// The other computers and TVs at home: what Home says about them, and what
// each gets, which is only decided at the computer Aniko runs on.

import {
  api, attempt, chip, confirm, el, field, fill, filled, icon, iconButton, select, state, timeOfDay, toast,
  toggle, word,
} from "./ui.js";
import { redraw, whileShown } from "./live.js";
import { group, line, pickOf, stack } from "./settingparts.js";
import { controlsHere, parentalControls } from "./parental.js";
import { upload } from "./upload.js";
import { app } from "./shell.js";

/** How often they're looked at again, in seconds. */
const AGAIN = 2;

const ask = (id, act, body) => api(`sharing/devices/${encodeURIComponent(id)}${act ? "/" + act : ""}`, body === undefined ? null : body);

const wake = ({ id, name }) => attempt(() => ask(id, "wake"), `Waking ${name}…`);

// --- on Home ---------------------------------------------------------------------------

/** Those that are asleep, new, or on another version. */
export function deviceNotes() {
  const box = el("div");
  const update = async () => {
    const notes = await api("sharing/notes");
    redraw(box, notes.map((note) => noteLine(note, update)));
  };
  update().catch(() => {});
  whileShown(box, update, AGAIN * 2);
  return box;
}

function noteLine(note, update) {
  const answer = (isYes) => async () => {
    await attempt(async () => {
      const done = await ask(note.id, "answer", { question: note.question, isYes });
      if (done) toast(done);
    });
    update();
  };
  const small = { class: "small" };
  const putAway = () => attempt(() => api(`sharing/devices/${encodeURIComponent(note.id)}/note`, undefined, "DELETE")).then(update);
  const [yes, no] = { share: ["Share my library", "Not now"], use: ["Use it", "Not now"], own: ["It's mine", "No"] }[note.question] ?? [];
  // One that's asleep is a line, what's to be decided a box.
  if (!note.question && !note.isVersion) {
    return el(
      "p.asleep",
      null,
      icon("moon"),
      el("span", null, el("strong", null, note.title), ` · ${note.text}`),
      note.canWake && word(null, `Wake ${note.name}`, () => wake(note).then(update), small),
    );
  }
  return el(
    "div.home-note",
    null,
    icon(note.isVersion ? "raise" : note.isTv ? "tv" : "devices"),
    el("div", null, el("strong", null, note.title), el("p", null, note.text)),
    note.question && [
      word(null, no, answer(false), { class: "small quiet" }),
      filled(null, yes, answer(true), small),
    ],
    note.isVersion && word(null, "OK", putAway, { class: "small quiet" }),
  );
}

/** Brings what was watched on the other devices here, and the other way. */
export function syncButton() {
  const button = iconButton("sync", "Sync with your other devices", async () => {
    button.disabled = true;
    await attempt(async () => toast(await api("sharing/sync", null)));
    button.disabled = false;
  });
  return button;
}

// --- in the settings -----------------------------------------------------------------------

export function devices(make) {
  const { isHere } = make;
  const [parts, list] = [el("div.rows-in"), el("div.rows-in")];
  let [found, drawn] = [null, ""];
  /** What the settings around the list depend on. */
  const facts = () => {
    const all = found.devices.map((one) => [one.id, one.name, one.takesDownloads, one.isHub]);
    return JSON.stringify([found.isOn, found.name, found.controls, found.listsSynced, found.isKeptAwake, found.downloadTo, all]);
  };
  const update = async () => {
    found = await api("sharing");
    if (drawn !== facts()) {
      drawn = facts();
      fill(parts, around(make, found, list, update));
    }
    redraw(list, found.isOn && theList(found, isHere, update));
  };
  update().catch((e) => fill(parts, el("p.bad", null, e.message)));
  whileShown(parts, update, AGAIN);
  return parts;
}

const ABOUT =
  "Watch the libraries of Aniko on your other computers at home, and share yours. Watching updates the list of the computer you watch on.";

/** Everything but the list, which is in the middle of it. */
function around(make, found, list, update) {
  const { controls } = found;
  const here = controls && controlsHere(controls, update);
  const name = "Library sharing";
  if (!make.isHere) {
    return group(name, ABOUT, here, found.isOn ? list : el("p.row-note", null, "Library sharing is turned on at the computer Aniko runs on."));
  }
  const { onOff, now, redraw: save } = make;
  const isShared = toggle(now("sharing", "enabled"), name, (enabled) => save({ sharing: { enabled } }));
  // It stays on while someone keeps things away here.
  isShared.firstChild.disabled = Boolean(controls);
  const awake = found.isKeptAwake ? "Staying awake now. Another device is playing from it." : "While another device plays from it, and for 15 minutes after.";
  return [
    group(name, ABOUT, here, line(name, "Turn it on on both computers.", isShared), found.isOn && [settings(make, found), list, goesTo(make, found), byAddress(update)]),
    !app && group("While other devices watch", null, onOff("sharing", "keepAwake", "Keep this computer awake", awake)),
  ];
}

function settings({ onOff, typed }, found) {
  const synced = found.listsSynced;
  const lists = "What you remove on one device is removed on all. Turning this off leaves each device's list as it is.";
  const when = synced ? ` Last synced with ${synced.with} at ${timeOfDay(synced.at)}.` : "";
  return [
    typed("sharing", "name", "Name on the network", "Shown to the other Aniko apps.", { placeholder: found.name || "This computer's name" }),
    onOff("sharing", "autoSync", "Sync watch history by itself", "When a paired device comes back on the network. Sync on Home does it at once."),
    found.devices.some((one) => one.isHub) && [
      onOff("sharing", "syncPrefs", "Same theme on all my devices", "Colors, look and player settings, on devices using your AniList account."),
      onOff("sharing", "syncLists", "Same list and watch order on all my devices (experimental)", lists + when, true),
    ],
  ];
}

/** Where what's downloaded from here goes. */
function goesTo({ change }, { devices: all, downloadTo: chosen }) {
  const hosts = all.filter((one) => one.takesDownloads || one.id === chosen).map((one) => [one.id, one.name]);
  if (!hosts.length && !chosen) return null;
  if (!hosts.length) hosts.push([chosen, "A device that's gone"]);
  const none = app ? "Nowhere" : "This device";
  const text = app ? "That computer also plays torrents for this device." : null;
  const choose = (id) => change("sharing", "downloadTo", id);
  return line("Downloads from this device go to", text, pickOf(192, [["", none]].concat(hosts), chosen, choose));
}

function byAddress(update) {
  const address = field("192.168.1.20:43211", "", null, { "aria-label": "Address" });
  const add = async () => {
    if (!address.value.trim()) return;
    button.disabled = true;
    const isFound = await attempt(async () => toast("Found " + (await api("sharing/connect", { address: address.value.trim() }))));
    button.disabled = false;
    if (!isFound) return;
    address.value = "";
    update();
  };
  const button = word(null, "Add", add);
  address.addEventListener("keydown", (e) => e.key === "Enter" && add());
  const text = "For computers that don't find each other. The address is in the other computer's settings.";
  return stack("Add by address", text, el("div.with-button", null, address, button));
}

function theList(found, isHere, update) {
  const { devices: all, addresses } = found;
  const refresh = word("refresh", "Refresh", () => attempt(() => api("sharing/refresh", null)).then(update), { class: "small quiet" });
  const none = found.isFindable
    ? "Looking for Aniko apps… Turn on library sharing on the other computer too."
    : "Another program uses the network port. Add the others by address below.";
  const about = isHere
    ? ["Turn on ", el("b", null, "Share my library"), " for those that may watch this computer's anime."]
    : ["What each of them gets is decided at the computer Aniko runs on."];
  return [
    el(
      "div.setting.on-network",
      null,
      el("div", null, el("strong", null, "Aniko apps on this network"), el("p", null, about, addresses.length > 0 && ` This computer is at ${addresses.join(", ")}.`)),
      refresh,
    ),
    all.length ? all.map((one) => device(one, found, isHere, update)) : el("p.row-note.quiet", null, none),
  ];
}

/** A device, and below it what goes with it. */
function device(one, found, isHere, update) {
  const act = (path, body, said) => () => attempt(() => ask(one.id, path, body), said).then(update);
  const remove = () =>
    confirm(`Remove ${one.name} from the list?`, "What it was given is taken back. Parental controls it set here stay on. It shows up again when it's back on the network.", "Remove", () =>
      attempt(() => api("sharing/devices/" + encodeURIComponent(one.id), undefined, "DELETE")).then(update),
    );
  const quiet = { class: "small quiet" };
  const share = toggle(one.isAllowed, `Share my library with ${one.name}`, (isOn) => act("", { what: "library", isGiven: isOn })());
  return el(
    "div.setting.device",
    null,
    el(
      "div.device-head",
      null,
      el(
        "div",
        null,
        el("strong", null, el("i.lamp", { class: one.isOnline ? "on" : "", title: one.isOnline ? "On" : "Off or away" }), one.name, one.isHub && el("span.badge.on", null, "mediaserver")),
        el("p", null, one.facts),
        one.versionNote && el("p.warning", null, one.versionNote),
      ),
      el(
        "div.set",
        null,
        isHere && one.takesDownloads && word("upload", "Upload", () => upload(one.id), quiet),
        isHere && one.offers && word(null, "Use its library", act("answer", { question: "use", isYes: true }), quiet),
        !one.isOnline && one.canWake && word("moon", one.isWaking ? "Waking…" : "Wake", () => wake(one).then(update), { class: "small quiet", disabled: one.isWaking }),
        isHere && !one.isHub && [el("small", null, "Share my library"), share],
        isHere && !one.isOnline && iconButton("close", `Remove ${one.name}`, remove, { class: "small" }),
      ),
    ),
    isHere && [one.isOnMyAccount && own(one, act), one.isHub ? hub(one, found, act) : one.isAllowed && given(one, act, update), account(one, act)],
  );
}

/** Something that goes with a device. */
const part = (name, text, control) => el("div.part", null, el("div", null, el("strong", null, name), el("p", null, text)), control);

/** Whether a device that's on the same account is the user's. */
function own(one, act) {
  const name = "This is my device";
  const set = toggle(one.isOwn, name, (isGiven) => act("", { what: "own", isGiven })());
  return el("div.given", null, part(name, "It says it uses your AniList account. What you watch is kept in step with it when it's yours.", set));
}

/** What a device gets with the library. */
function given(one, act, update) {
  const grant = (what, isGiven, name, text) => part(name, text, toggle(isGiven, name, (isOn) => act("", { what, isGiven: isOn })()));
  return el(
    "div.given",
    null,
    grant("account", one.mayUseAccount, "Share my AniList account", "What it watches updates your list and progress."),
    grant("downloads", one.mayDownload, "Let it download here", "Its downloads, torrents and uploads go to this computer's library."),
    part(
      ["Parental controls", one.hasRules && el("span.badge.good", null, "On")],
      "Block 18+ anime, genres or titles, and see what it watched.",
      word("shield", one.hasRules ? "Change" : "Set up", () => parentalControls(one, update), { class: "small" }),
    ),
  );
}

/** The AniList account a device lends. */
function account(one, act) {
  if (!one.shares || !one.sharesAccount) return null;
  const { name, isHub, isAccountUsed: isUsed } = one;
  const title = isUsed
    ? isHub ? `Using the AniList login ${name} gives this device` : `Using ${name}'s AniList account`
    : isHub ? `${name} gives this device an AniList login` : `${name} shares its AniList account with you`;
  const text = isUsed ? "Your list and progress here are that account's." : "Use it here instead of this device's own login.";
  const button = isUsed
    ? word(null, "Stop using it", act("account", { isUsed: false }), { class: "small quiet" })
    : filled(null, "Use it", act("account", { isUsed: true }), { class: "small" });
  return el("div.given", null, part(title, text, button));
}

function hub(one, { isLoggedIn }, act) {
  const note = (...text) => el("div.given", null, el("p", null, text));
  if (!one.shares) {
    return one.address && one.isOnline
      ? note(`On its dashboard (http://${one.address}), turn on Devices › this device › Share the library.`)
      : note(`${one.name} is off or away.`);
  }
  if (!isLoggedIn) return note("Keeps this device in sync with others on the same AniList account.");
  const send = async (e) => {
    const button = e.currentTarget;
    button.disabled = true;
    await attempt(async () => toast(await ask(one.id, "send"), false, true));
    button.disabled = false;
  };
  const small = { class: "small" };
  return el(
    "div.given",
    null,
    part("Send it everything from this device", "Your AniList login, theme, player settings and watch positions.", filled(null, "Send", send, small)),
    part("Give it my AniList login", "Lets it log in devices you choose on its dashboard, like a TV.", word(null, "Give", act("login", null, `${one.name} has your AniList login`), small)),
  );
}

// --- in the library ----------------------------------------------------------------------------

/** Everyone's files, or only those of one computer. */
export function whose(hosts, chosen, onchange) {
  if (!hosts.length) return null;
  const own = state.app.hasLibrary ? [["here", state.app.isHere ? "This computer" : "Aniko's computer"]] : [];
  const options = [["", "Every library"]].concat(own, hosts.map((host) => [host.id, host.name]));
  const known = options.some(([id]) => id === chosen) ? chosen : "";
  if (options.length > 4) return el("div.controls", null, select(options, known, onchange));
  const sign = (id) => id !== "" && icon(id === "here" ? "drive" : "share");
  return el("div.choices.many.whose", null, options.map(([id, name]) => chip([sign(id), name], id === known, () => onchange(id))));
}
