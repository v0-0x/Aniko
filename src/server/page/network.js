// Who can open the page, and how videos are converted for it.

import { api, el, field, fill, heading, state, toast, word } from "./ui.js";
import { badge, copy } from "./system.js";

/** What a system asks when others first come to the page. */
const ASKS = {
  windows: "If Windows asks whether Sabiko may use private networks, allow it.",
  macos: "If macOS asks whether Sabiko may find devices on your network, or accept connections, allow it.",
};
const PRESETS = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium"];
const SPEEDS = ["Fastest", "Very fast", "Fast", "Balanced", "Better", "Best quality"];

/** Milliseconds until the page is surely at its new port. */
const MOVES = 1500;

/** An address as dots, for a phone's camera: dark on light, with a margin. */
function dots({ size, path }) {
  const box = el("div.dots", { role: "img", "aria-label": "The first address, for a phone's camera" });
  const all = size + 6;
  box.innerHTML = `<svg viewBox="-3 -3 ${all} ${all}" shape-rendering="crispEdges"><path d="${path}"/></svg>`;
  return box;
}

/** What to type on another device. */
function addresses({ addresses: all, code }) {
  if (!all.length) return el("p.note", null, "This computer isn't on a network. Connect it to your Wi-Fi or router.");
  const text =
    "Type one with http://, not https://. On a Mac, browsers need Local Network access in the system's settings. A VPN on this computer can block other devices.";
  return el(
    "div.addresses",
    null,
    code && dots(code),
    el("div", null, all.map((one) => el("div.line", null, el("a", { href: one }, one), word("copy", "Copy", () => copy(one)))), el("p.note", null, text)),
  );
}

export function network(make) {
  const { isHere, onOff, now } = make;
  const [found, trouble, programs] = [el("div"), el("p.bad"), el("span.buttons")];
  const allowed = isHere && now("server", "allowLan");
  if (isHere) {
    api("network").then((all) => {
      if (allowed) fill(found, addresses(all));
      trouble.textContent = all.trouble || "";
      const version = (name) =>
        el("span.found-program", null, badge(Promise.resolve(Boolean(all.programs[name]))), el("em", null, `${name} ${all.programs[name] || ""}`));
      fill(programs, version("ffmpeg"), version("ffprobe"));
    }, () => {});
  }
  return [
    isHere && [
      onOff("server", "allowLan", "Allow devices on my network", "Phones, TVs and other computers at home can open this page. The internet can't.", true),
      allowed && ASKS[state.app.system] && el("p.note", null, ASKS[state.app.system]),
      found,
      allowed &&
        make.typed("server", "password", "Network password", "Asked once per device. Not needed on this computer.", { type: "password", autocomplete: "new-password", placeholder: "None" }),
      make.line("Port", "The page moves there at once.", field("Port", now("server", "port"), move(make), { type: "number", min: 1024, max: 65535, class: "short" })),
      trouble,
      el("p.note", null, "This page itself is turned on and off in Sabiko's window, under Settings › Network."),
    ],
    heading("Converting videos"),
    isHere
      ? make.line("ffmpeg", "What a browser or a TV can't play is converted by ffmpeg while it plays.", programs)
      : el("p.note", null, "What a browser can't play is converted while it plays. It's done by ffmpeg on the computer Sabiko runs on."),
    make.one("transcode", "mode", "Convert", null, [["auto", "When needed"], ["direct", "Never"], ["transcode", "Always"]]),
    make.pick("transcode", "hwAccel", "Hardware acceleration", "The graphics card converts it, if it can. It's faster and quieter.", make.all.hardware, true),
    isHere && now("transcode", "hwAccel") === "vaapi" && make.typed("transcode", "vaapiNode", "VA-API device", null, { placeholder: "/dev/dri/renderD128" }),
    make.pick("transcode", "preset", "Speed", "The faster, the less the processor has to do, and the larger the video.", PRESETS.map((name, i) => [name, SPEEDS[i]])),
    isHere && [
      make.typed("transcode", "ffmpegPath", "Path of ffmpeg", null, { placeholder: "ffmpeg" }),
      make.typed("transcode", "ffprobePath", "Path of ffprobe", null, { placeholder: "ffprobe" }),
    ],
  ];
}

/** The page is only found at its new port then. */
const move = (make) => async (text) => {
  const port = Math.round(Number(text));
  if (!(port >= 1024 && port <= 65535)) return;
  if (!(await make.change("server", "port", port))) return;
  toast(`The page moves to port ${port}`, false, true);
  setTimeout(() => (location.port = String(port)), MOVES);
};
