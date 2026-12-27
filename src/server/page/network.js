// Who can open the page, and where.

import { api, el, field, fill, icon, state, toast, toggle } from "./ui.js";
import { group, line, secret, stack } from "./settingparts.js";
import { copy } from "./system.js";
import { app } from "./shell.js";

/** What a system asks when others first come to the page. */
const ASKS = {
  windows: "If Windows asks whether Aniko may use private networks, allow it.",
  macos: "If macOS asks whether Aniko may find devices on your network, or accept connections, allow it.",
};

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
  if (!all.length) return el("p.row-note.warning", null, "Can't find this computer's network address. Check that it's connected to your router.");
  const link = (one) => el("button.address", { onclick: () => copy(one), title: "Copy" }, one, icon("copy"));
  const text = "Use http://, not https://. On a Mac, Chrome, Brave and Firefox need Local Network access in System Settings › Privacy & Security. A VPN on this computer can block other devices.";
  return el(
    "div.setting.addresses",
    { "data-words": "address" },
    code && dots(code),
    el("div", null, el("strong", null, "On your other devices, open"), el("div.address-list", null, all.map(link)), el("p", null, text), ASKS[state.app.system] && el("p", null, ASKS[state.app.system])),
  );
}

export function network(make) {
  const { onOff, now, change } = make;
  const offline = line(
    "Offline mode",
    "Nothing goes to the internet: Aniko uses what it has here (your list, downloads, covers seen) and list changes wait. Other devices at home still work.",
    toggle(make.all.settings.offline, "Offline mode", (isOn) => make.save({ offline: isOn })),
  );
  if (app) return group("Network", null, offline);
  const allowed = now("server", "allowLan");
  const [found, trouble] = [el("div.rows-in"), el("p.row-note.bad", { hidden: true })];
  api("network").then((all) => {
    if (allowed) fill(found, addresses(all));
    trouble.textContent = all.trouble || "";
    trouble.hidden = !all.trouble;
  }, () => {});
  const web = toggle(true, "Web UI");
  web.firstChild.disabled = true;
  return group(
    "Web UI & network",
    "Connections from the internet are always refused.",
    line("Web UI", `Open Aniko in a browser at http://127.0.0.1:${now("server", "port")}`, web),
    onOff("server", "allowLan", "Allow devices on my network", "Open Aniko in a browser on phones, TVs and other computers at home.", true),
    found,
    allowed &&
      stack(
        "Network password",
        "Asked once per device. Not needed on this computer.",
        secret("Network password", now("server", "password"), (password) => change("server", "password", password), { autocomplete: "new-password", placeholder: "Leave empty for no password" }),
      ),
    offline,
    line("Port", "The page moves there at once. No restart needed.", field("", now("server", "port"), move(make), { type: "number", min: 1024, max: 65535, "aria-label": "Port", style: { width: "112px" } })),
    trouble,
    el("p.row-note.warning", null, "The Web UI can only be turned off in Aniko's own window."),
  );
}

/** The page is only found at its new port then. */
const move = (make) => async (text) => {
  const port = Math.round(Number(text));
  if (!(port >= 1024 && port <= 65535)) return;
  if (!(await make.change("server", "port", port))) return;
  toast(`The page moves to port ${port}`, false, true);
  setTimeout(() => (location.port = String(port)), MOVES);
};
