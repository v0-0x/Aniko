// The other computers and TVs at home: what Home says about them, and what
// each gets, which is only decided at the computer Sabiko runs on.

import {
  api, attempt, chip, confirm, el, field, fill, heading, icon, iconButton, select, state, timeOfDay,
  toast, toggle, word,
} from "./ui.js";
import { redraw, whileShown } from "./live.js";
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
    redraw(box, notes.length > 0 && el("div.lines.rows.notes", null, notes.map((note) => line(note, update))));
  };
  update().catch(() => {});
  whileShown(box, update, AGAIN * 2);
  return box;
}

function line(note, update) {
  const answer = (isYes) => async () => {
    await attempt(async () => {
      const done = await ask(note.id, "answer", { question: note.question, isYes });
      if (done) toast(done);
    });
    update();
  };
  const putAway = () => attempt(() => api(`sharing/devices/${encodeURIComponent(note.id)}/note`, undefined, "DELETE")).then(update);
  const symbol = note.question ? (note.isTv ? "tv" : "devices") : note.isVersion ? "raise" : "moon";
  return el(
    "div.line",
    null,
    icon(symbol),
    el("span", null, el("strong", null, note.title), el("em", null, note.text)),
    note.canWake && word(null, "Wake it", () => wake(note).then(update)),
    note.question && [
      word("check", note.question === "share" ? "Share my library" : "Use it", answer(true)),
      word(null, "Not now", answer(false)),
    ],
    note.isVersion && word(null, "OK", putAway),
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
  const [parts, list] = [el("div"), el("div")];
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

/** Everything but the list, which is in the middle of it. */
function around(make, found, list, update) {
  const { controls } = found;
  const here = controls && controlsHere(controls, update);
  if (!make.isHere) {
    return [here, found.isOn ? list : el("p.note", null, "Library sharing is turned on at the computer Aniko runs on.")];
  }
  const { onOff, line, now, redraw: save } = make;
  const isShared = toggle(now("sharing", "enabled"), "Library sharing", (enabled) => save({ sharing: { enabled } }));
  // It stays on while someone keeps things away here.
  isShared.querySelector("input").disabled = Boolean(controls);
  return [
    here,
    line("Library sharing", "Watch the libraries of your other computers with Aniko, and let them and your TV watch this one. Turn it on on each.", isShared),
    found.isOn && [settings(make, found), list, goesTo(make, found), byAddress(line, update)],
    !app && heading("While other devices watch"),
    !app && onOff(
      "sharing",
      "keepAwake",
      "Keep this computer awake",
      found.isKeptAwake ? "Staying awake: another device plays from it, or just did." : "While another device plays from it, and for 15 minutes after.",
    ),
  ];
}

function settings({ onOff, typed, now }, found) {
  const synced = found.listsSynced;
  const lists = !now("sharing", "syncLists")
    ? "Off, each device's list, watch order and playlists stay as they are."
    : "What you remove on one is removed on all. " +
      (synced ? `Last synced with ${synced.with} at ${timeOfDay(synced.at)}.` : "Not synced yet: waiting for the hub.");
  return [
    typed("sharing", "name", "Name on the network", "What the other devices call this one.", { placeholder: now("sharing", "name") ? "This computer's name" : found.name }),
    onOff("sharing", "autoSync", "Sync what you watched by itself", "When a device you share with is back on the network. The button on Home does it at once."),
    found.devices.some((one) => one.isHub) && [
      onOff("sharing", "syncPrefs", "Same theme on all my devices", "Colors, look and player settings, on devices using your AniList account."),
      onOff("sharing", "syncLists", "Same list and watch order on all my devices (experimental)", lists, true),
    ],
  ];
}

/** Where what's downloaded from here goes. */
function goesTo({ line, change }, { devices: all, downloadTo: chosen }) {
  const hosts = all.filter((one) => one.takesDownloads || one.id === chosen).map((one) => [one.id, one.name]);
  if (!hosts.length && !chosen) return null;
  if (!hosts.length) hosts.push([chosen, "A device that's gone"]);
  const [name, text, none] = app
    ? ["Downloads go to", "Episodes and torrents. That computer also plays torrents for this device.", "Nowhere"]
    : ["Downloads from this computer go to", "Episodes, torrents and what the auto downloader takes.", "This computer"];
  const choose = (id) => change("sharing", "downloadTo", id);
  return line(name, text, select([["", none]].concat(hosts), chosen, choose));
}

function byAddress(line, update) {
  const address = field("192.168.1.20:43211", "", null, { class: "narrow", "aria-label": "Address" });
  const add = async () => {
    if (!address.value.trim()) return;
    button.disabled = true;
    const isFound = await attempt(async () => toast("Found " + (await api("sharing/connect", { address: address.value.trim() }))));
    button.disabled = false;
    if (!isFound) return;
    address.value = "";
    update();
  };
  const button = word("plus", "Add", add);
  address.addEventListener("keydown", (e) => e.key === "Enter" && add());
  return line("Add by address", "For devices that don't find each other. The other one shows its address in these settings.", el("span.buttons", null, address, button));
}

function theList(found, isHere, update) {
  const { devices: all, addresses } = found;
  const refresh = word("refresh", "Refresh", () => attempt(() => api("sharing/refresh", null)).then(update));
  const none = found.isFindable
    ? "Looking for other devices. Turn on library sharing there too."
    : "Another program uses the network port that devices find each other by. Add them by their address.";
  return [
    heading("Devices on this network", all.length || null, refresh),
    el("p", null, addresses.length ? `This computer is at ${addresses.join(", ")}.` : "This computer isn't on a network."),
    all.length ? all.map((one) => device(one, found, isHere, update)) : el("p", null, none),
    !isHere && all.length > 0 && el("p.note", null, "What each of them gets is decided at the computer Aniko runs on."),
  ];
}

/** A device, and below it what goes with it. */
function device(one, found, isHere, update) {
  const act = (path, body, said) => () => attempt(() => ask(one.id, path, body), said).then(update);
  const remove = () =>
    confirm(`Remove ${one.name}?`, "What it was given is taken back. It's found again once it's on the network.", "Remove", () =>
      attempt(() => api("sharing/devices/" + encodeURIComponent(one.id), undefined, "DELETE")).then(update),
    );
  return el(
    "section.device",
    null,
    el(
      "div.line",
      null,
      el("i.lamp", { class: one.isOnline ? "on" : "", title: one.isOnline ? "On" : "Off or away" }),
      el("span", null, el("strong", null, one.name), el("em", null, one.facts)),
      one.isWaking && el("em", null, "Waking…"),
      !one.isWaking && !one.isOnline && one.canWake && word("moon", "Wake", () => wake(one).then(update)),
      isHere && [
        one.offers && word(null, "Use its library", act("answer", { question: "use", isYes: true })),
        one.takesDownloads && word("upload", "Upload", () => upload(one.id)),
        !one.isOnline && iconButton("close", "Remove", remove),
      ],
    ),
    one.versionNote && el("p.note", null, one.versionNote),
    isHere && el("div.given", null, one.isHub ? hub(one, found, act) : given(one, act, update), account(one, act)),
  );
}

const setting = (name, text, ...control) =>
  el("div.setting", null, el("div", null, el("strong", null, name), el("p", null, text)), control);

/** What a device gets. */
function given(one, act, update) {
  const grant = (what, isGiven, name, text) => setting(name, text, toggle(isGiven, name, (isOn) => act("", { what, isGiven: isOn })()));
  return [
    grant("library", one.isAllowed, "Share my library", "It can watch what's in it."),
    one.isAllowed && [
      grant("account", one.mayUseAccount, "Share my AniList account", "What it watches updates your list and progress."),
      grant("downloads", one.mayDownload, "Let it download here", "Its downloads, torrents and uploads go to this computer's library."),
      setting(
        "Parental controls",
        "Block 18+ anime, genres or titles, and see what it watched.",
        el("span.buttons", null, one.hasRules && el("em.good", null, "On"), word("shield", one.hasRules ? "Change" : "Set up", () => parentalControls(one, update))),
      ),
    ],
  ];
}

/** The AniList account a device lends. */
function account(one, act) {
  if (!one.shares || !one.sharesAccount) return null;
  return one.isAccountUsed
    ? setting(`Using the AniList account ${one.name} shares`, "Your list and progress here are that account's.", word(null, "Stop using it", act("account", { isUsed: false })))
    : setting(
        `${one.name} shares its AniList account with you`,
        "Use it here instead of this computer's own login.",
        word(null, "Use it", act("account", { isUsed: true }, `Using ${one.name}'s AniList account`)),
      );
}

function hub(one, { isLoggedIn }, act) {
  if (!one.shares) {
    const text =
      one.address && one.isOnline
        ? `On its dashboard (http://${one.address}), turn on Devices › this device › Share the library.`
        : "It's off or away.";
    return el("p.note", null, text);
  }
  if (!isLoggedIn) return el("p.note", null, "Keeps this computer in step with others on the same AniList account.");
  const send = async (e) => {
    const button = e.currentTarget;
    button.disabled = true;
    await attempt(async () => toast(await ask(one.id, "send"), false, true));
    button.disabled = false;
  };
  return [
    setting("Send it everything from this computer", "Your AniList login, theme, player settings and what you watched.", word(null, "Send", send)),
    setting("Give it my AniList login", "It can then log in the devices you choose on its dashboard, like a TV.", word(null, "Give", act("login", null, `${one.name} has your AniList login`))),
  ];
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
  return el("div.choices.whose", null, options.map(([id, name]) => chip([sign(id), name], id === known, () => onchange(id))));
}
