// The other computers and TVs at home: what each gets from this one, what
// this one uses of theirs, and what the start page says about them.

import { api, attempt, confirm, el, field, fill, filled, heading, icon, state, toast, toggle, word } from "./ui.js";
import { app } from "./shell.js";

/** How often they're looked at again while they're shown. */
const EVERY = 2000;

/** Does something with all of them or with one, and says what came of it. */
const act = (path, wish) =>
  attempt(async () => {
    const said = await api(path, wish);
    if (said) toast(said, false, true);
  });
const withAll = (what, more) => act("devices/do", Object.assign({ what }, more));
const withOne = (id, what, more) => act(`devices/${encodeURIComponent(id)}/do`, Object.assign({ what }, more));

/**
 * Shows what `ask` gives in `box`, and again when it's something else, for as
 * long as the box is there. Returns what looks again at once.
 */
function follow(box, ask, make) {
  let [last, timer, wasThere] = ["", 0, false];
  const look = async () => {
    clearTimeout(timer);
    wasThere = wasThere || box.isConnected;
    if (wasThere && !box.isConnected) return;
    const all = await ask().catch(() => null);
    const now = JSON.stringify(all);
    if (all && now !== last) {
      last = now;
      const at = box.contains(document.activeElement) && document.activeElement.getAttribute("data-is");
      fill(box, make(all, look));
      const same = at && Array.from(box.querySelectorAll("[data-is]")).find((node) => node.getAttribute("data-is") === at);
      if (same) same.focus({ preventScroll: true });
    }
    timer = setTimeout(look, EVERY);
  };
  look();
  return look;
}

/** A device, and below it what goes with it. */
function device(make, one, look) {
  const { id, name } = one;
  const is = (what) => ({ "data-is": `${id} ${what}` });
  const wish = (what, more) => () => withOne(id, what, more).then(look);
  const line = (key, title, text, label) => make.line(title, text, word(null, label, wish(key), is(key)));
  const given = (key, isOn, title, text) => {
    const change = (isOn) => withOne(id, "give", { given: key, isOn }).then(look);
    const button = toggle(isOn, title, change);
    button.setAttribute("data-is", `${id} ${key}`);
    return make.line(title, text, button);
  };
  const forget = () => {
    const text = "What's shared with it and what came from it goes too.";
    confirm(`Remove ${name}?`, text, "Remove", wish("forget"));
  };
  return el(
    "section.device",
    null,
    el(
      "div.line",
      null,
      el("i.dot", { class: one.isOnline ? "on" : "", title: one.isOnline ? "On the network" : "Away" }),
      el("span", null, el("strong", null, name), el("em", null, one.facts)),
      one.isWaking && el("em", null, "Waking…"),
      one.canWake && word("moon", "Wake", wish("wake"), is("wake")),
      one.offers && filled(null, "Use its library", wish("use"), is("use")),
      !one.isOnline && word("close", "Remove", forget, is("forget")),
    ),
    one.versionNote && el("p.note", null, one.versionNote),
    !one.isHub && [
      given("library", one.isAllowed, "Share my library", "It can play what's on this one."),
      one.isAllowed && given("account", one.mayUseAccount, "Share my AniList account", "What it watches updates your list and progress."),
      one.isAllowed && given("downloads", one.mayDownload, "Let it download here", "Its downloads, torrents and uploads go to this one's library."),
    ],
    one.isHub && hub(one, line),
    one.sharesAccount &&
      !one.isAccountUsed &&
      line("useAccount", `${name} shares its AniList account with you`, "Use it here instead of a login of its own.", "Use it"),
    one.isAccountUsed && el("p.note", null, `Using the AniList account ${name} shares. Your list and progress here are that account's.`),
  );
}

/** What's done with a computer that keeps the devices of a home in step. */
function hub({ shares, isOnline, address }, line) {
  if (!shares) {
    const how = `On its dashboard (http://${address}), turn on Devices › this device › Share the library.`;
    return el("p.note", null, isOnline && address ? how : "It's off or away.");
  }
  if (!state.app.viewer) return el("p.note", null, "Keeps this one in step with others on the same AniList account.");
  return [
    line("sendEverything", "Send it everything from here", "Your AniList login, theme, player settings and what you watched.", "Send"),
    line("giveLogin", "Give it my AniList login", "It can then log in the devices you choose on its dashboard, like a TV.", "Give"),
  ];
}

/** That someone keeps things away here, and where their PIN goes. */
function controls({ from, text, hasPin }, look) {
  const names = from.join(" and ");
  const pin = field("PIN", "", null, { type: "password", inputmode: "numeric", autocomplete: "off", class: "short" });
  const lift = () => withAll("lift", { pin: pin.value }).then(look);
  return [
    el("p", null, el("strong", null, `Parental controls are on, set by ${names}`)),
    el("p.note", null, `${text}. Change them on ${names}.`),
    hasPin && el("p", null, pin, " ", word(null, "Lift with the PIN", lift)),
  ];
}

function addByAddress(look) {
  const address = field("192.168.1.20:43211", "", null, { class: "narrow", autocapitalize: "off", "aria-label": "Address" });
  const add = () => address.value.trim() && withAll("connect", { address: address.value }).then(look);
  address.addEventListener("keydown", (e) => e.key === "Enter" && add());
  return [address, word("plus", "Add", add)];
}

/** The section of the settings. */
export function devices(make) {
  const { now, onOff, typed, pick, line } = make;
  const isOn = now("sharing", "enabled");
  const [top, list, goes, more] = [el("div"), el("div"), el("div"), el("div")];
  const show = (all, look) => {
    fill(top, all.controls && controls(all.controls, look));
    fill(goes, goesTo(all.devices, now("sharing", "downloadTo"), pick));
    const isHub = all.devices.some((one) => one.isHub);
    fill(
      more,
      isHub && onOff("sharing", "syncPrefs", "Same theme on all my devices", "Colors, look and player settings, on devices using your AniList account."),
      isHub && onOff("sharing", "syncLists", "Same list and watch order on all my devices (experimental)", all.listsNote, true),
    );
    const none = all.isFindable
      ? "Looking for other devices. Turn on library sharing there too."
      : "Another program uses the network port that devices find each other by. Add them by their address.";
    const where = all.addresses.length ? `This one is ${all.name}, at ${all.addresses.join(", ")}.` : "This one isn't on a network.";
    return [
      heading("Devices on this network", null, word("refresh", "Refresh", () => withAll("refresh").then(look), { "data-is": "refresh" })),
      el("p.note", null, where),
      all.devices.length ? all.devices.map((one) => device(make, one, look)) : el("p.note", null, none),
    ];
  };
  const look = isOn ? follow(list, () => api("devices"), show) : () => {};
  return [
    top,
    onOff("sharing", "enabled", "Library sharing", "Watch the libraries of your computers with Sabiko or Aniko here, and let them watch this one. Turn it on on each.", true),
    isOn && [
      list,
      heading("This one"),
      typed("sharing", "name", "Name on the network", "What the other devices call this one."),
      onOff("sharing", "autoSync", "Sync what you watched by itself", "When a device you share with is back on the network."),
      line("Sync what you watched now", "Go on where you stopped on another device.", word("refresh", "Sync", () => withAll("sync"))),
      more,
      goes,
      line("Add by address", "For devices that don't find each other. The other one shows its address in these settings.", addByAddress(look)),
    ],
    !app && onOff("sharing", "keepAwake", "Keep this computer awake", "While another device plays from it, and for 15 minutes after."),
  ];
}

/** Where what's downloaded from here goes. */
function goesTo(all, chosen, pick) {
  const hosts = all.filter((one) => one.takesDownloads || one.id === chosen).map((one) => [one.id, one.name]);
  if (!hosts.length && !chosen) return null;
  if (chosen && !hosts.length) hosts.push([chosen, "A device that's gone"]);
  const text = app
    ? "Episodes and torrents. The computer you choose also plays torrents for this device."
    : "Episodes, torrents and what the auto downloader takes.";
  return pick("sharing", "downloadTo", "Downloads from here go to", text, [["", app ? "Nowhere" : "This computer"]].concat(hosts));
}

const SYMBOLS = { asleep: "moon", share: "devices", use: "devices", differs: "download" };

/** What the start page says: who's asleep, new, or on another version. */
export function deviceNotes() {
  const box = el("div.rows.device-notes");
  if (!state.app.isHere) return box;
  const note = ({ id, kind, title, text, canWake }, look) => {
    const button = (label, what, more, symbol) =>
      word(symbol, label, () => withOne(id, what, more).then(look).then(() => dispatchEvent(new Event("changed"))), { "data-is": `${id} ${label}` });
    return el(
      "div.line",
      null,
      icon(SYMBOLS[kind]),
      el("span", null, el("strong", null, title), el("em", null, text)),
      kind === "asleep" && canWake && button("Wake it", "wake"),
      kind === "share" && button("Share my library", "answer", { isYes: true }, "check"),
      kind === "use" && button("Use it", "answer", { isYes: true }, "check"),
      (kind === "share" || kind === "use") && button("Not now", "answer", { isYes: false }),
      kind === "differs" && button("OK", "putAway"),
    );
  };
  follow(box, () => api("devices/notes"), (all, look) => all.map((one) => note(one, look)));
  return box;
}
