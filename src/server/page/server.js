// The server at home that this computer uses: whether it's on, and how it
// does.

import { api, el, empty, icon, size } from "./ui.js";
import { polled, redraw } from "./live.js";

/** The sign of each of its numbers. */
const SIGNS = {
  "Doing now": "screen",
  Downloading: "intoTray",
  CPU: "cpu",
  Memory: "memory",
  Temperature: "warmth",
  Library: "books",
  "Converts with": "cpu",
};

/** How much of something is used, in another color once it's nearly full. */
function meter(share, label) {
  const kind = share >= 0.9 ? "bad" : share >= 0.75 ? "warning" : "";
  const props = { role: "meter", "aria-label": label, "aria-valuenow": Math.round(share * 100), class: kind };
  return el("span.meter", props, el("u", { style: { width: share * 100 + "%" } }));
}

const tile = ({ name, value, facts, share, isBad }) =>
  el(
    "div.card",
    null,
    el("b", null, icon(SIGNS[name]), name),
    el("strong", null, value),
    el("small", { class: isBad ? "warning" : "" }, facts),
    share != null && meter(share, `${name} in use`),
  );

const disk = ({ path, free, total, used }) => [
  el("p", null, el("span", { title: path }, path), el("b", null, `${size(free)} free `, el("small", null, `of ${size(total)}`))),
  meter(used, `Space used on ${path}`),
];

function hub({ name, isOnline, version, computer, tiles, disks }) {
  return el(
    "section.hub",
    null,
    el(
      "header",
      null,
      el("i.lamp", { class: isOnline ? "on" : "" }),
      el("h2", null, name),
      el("span.badge", { class: isOnline ? "good" : "" }, isOnline ? "Online" : "Off or away"),
      version && el("span", null, `mediaserver ${version}`),
      computer && el("small", null, computer),
    ),
    !tiles && el("p", null, isOnline ? "It doesn't say how it's doing: it may need an update." : "It didn't answer."),
    tiles && el("div.tiles.of-hub", null, tiles.map(tile)),
    disks.length > 0 && el("div.card.storage", null, el("h3", null, icon("drive"), "Storage"), disks.map(disk)),
  );
}

export async function server(root) {
  const update = async () => {
    const hubs = await api("sharing/hubs");
    const none = () => {
      const settings = el("a", { href: "#/settings?tab=devices" }, "Settings › Devices & network");
      return empty("server", "No server yet", ["Add a mediaserver in ", settings, "."]);
    };
    redraw(root, el("div.content", null, el("h1.over-text", null, "Server"), el("p.under-title", null, "The server this device uses."), hubs.length ? hubs.map(hub) : none()));
  };
  await update();
  return polled(update, 5);
}
