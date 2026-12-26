// The server at home that Sabiko uses: whether it's on, and how it does.

import { api, el, empty, filled, go, heading, size } from "./ui.js";
import { polled, redraw } from "./live.js";

const bar = (share) => el("span.progress", null, el("u", { style: { width: share * 100 + "%" } }));

const tile = ({ name, value, facts, share, isBad }) =>
  el("div", null, el("span", null, name), el("strong", null, value), el("em", { class: isBad ? "bad" : "" }, facts), share != null && bar(share));

const disk = ({ path, free, total, used }) =>
  el("div.line", null, el("span", null, el("strong", null, path), el("em", null, `${size(free)} free of ${size(total)}`), bar(used)));

function hub({ name, isOnline, about, tiles, disks }) {
  const silent = isOnline ? "It doesn't say how it's doing: it may need an update." : "It's off or away.";
  return el(
    "section",
    null,
    heading(name),
    el("p", null, about || silent),
    tiles && el("div.tiles", null, tiles.map(tile)),
    disks.length > 0 && [heading("Storage"), el("div.lines", null, disks.map(disk))],
  );
}

export async function server(root) {
  const update = async () => {
    const hubs = await api("sharing/hubs");
    const none = () =>
      empty(
        "server",
        "No server yet",
        "Turn on library sharing, and allow this computer on the server's dashboard.",
        filled(null, "Open the settings", () => go("/settings?tab=devices")),
      );
    redraw(
      root,
      el("div.content", null, el("h1", null, "Server"), el("p", null, "The server at home that Sabiko uses."), hubs.length ? hubs.map(hub) : none()),
    );
  };
  await update();
  return polled(update, 5);
}
