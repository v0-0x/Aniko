// Sabiko's app for Android, when the page is shown in it (android/): what it
// does for the page, and what it says of the remote and of itself.

import { state, topmost } from "./ui.js";

const bridge = window.SabikoApp || null;

/** What the app wants to see: extensions' frames have its bridge too. */
let pass = "";

/** What the app can be asked for; nothing in a browser. */
export const app = bridge && {
  isTv: () => bridge.isTv(),
  hasVideo: () => bridge.hasVideo(),
  video: (json) => bridge.video(pass, json),
  videoFacts: () => bridge.videoFacts(pass),
  install: () => bridge.install(pass),
  saving: () => bridge.saving(pass),
  fillScreen: (isFull) => bridge.fillScreen(pass, isFull),
};

const OWN = "own-player";

/** The app's player, behind the page: it can be switched off on a device. */
export const ownPlayer = {
  isThere: Boolean(app && app.hasVideo()),
  isOn: () => ownPlayer.isThere && localStorage.getItem(OWN) !== "0",
  set: (isOn) => localStorage.setItem(OWN, isOn ? "1" : "0"),
};

const SYSTEMS = { linux: "Linux", macos: "macOS", windows: "Windows", android: "Android" };

/** What Aniko runs on, and whether this page is on the same computer. */
export const whereabouts = () => `${SYSTEMS[state.app.system] || state.app.system} · ${app ? "App" : state.app.isHere ? "Web UI" : "LAN"}`;

/** The page is laid out this wide on a TV, in its own pixels. */
const WIDTHS = [[1600, "Smallest"], [1440, "Small"], [1280, "Normal"], [1100, "Large"], [960, "Largest"]];
const NORMAL = 1280;

export const tvWidth = {
  all: WIDTHS,
  get: () => Number(localStorage.getItem("tv-width")) || NORMAL,
  set(width) {
    localStorage.setItem("tv-width", width);
    layOut();
  },
};

/** How wide the page is by itself, which goes away once it's told. */
const ownWidth = window.screen.width;

function layOut() {
  const width = tvWidth.get();
  const scale = (ownWidth / width).toFixed(4);
  const content = `width=${width}, initial-scale=${scale}, minimum-scale=${scale}, maximum-scale=${scale}`;
  document.querySelector("meta[name=viewport]").content = content;
}

/** Sends a key as if it was pressed. */
function press(key) {
  const at = document.activeElement || document.body;
  at.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

/** Goes back, if there's somewhere to go. */
function back() {
  const isHome = location.hash.length <= 2;
  if (isHome && !topmost()) return false;
  press("Escape");
  return true;
}

/** What's on the element that has the focus, for a remote's menu button. */
function openMenu() {
  const at = document.activeElement;
  if (!at || topmost()) return;
  const { left, top, width, height } = at.getBoundingClientRect();
  const place = { clientX: left + width / 2, clientY: top + height / 2 };
  at.dispatchEvent(new MouseEvent("contextmenu", Object.assign({ bubbles: true, cancelable: true }, place)));
}

/**
 * A button of the remote that browsers don't know, like "play": the player
 * hears it as an event of the same name.
 */
function key(name) {
  const isTaken = !dispatchEvent(new CustomEvent("remote", { detail: name, cancelable: true }));
  if (!isTaken && name === "menu") openMenu();
}

const tell = (name) => (detail) => dispatchEvent(new CustomEvent(name, { detail }));

/** Over once the app listens to the page. */
export async function startShell() {
  if (!app) return;
  window.sabiko = { back, key, video: tell("native-video"), paused: tell("app-paused"), resumed: tell("app-resumed") };
  if (state.isTv) layOut();
  await new Promise((resolve) => {
    window.sabiko.givePass = (given) => resolve((pass = given));
    bridge.askForPass();
  });
}
