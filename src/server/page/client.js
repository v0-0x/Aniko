// The torrent client: what it downloads, and links to add to it.

import {
  api, attempt, chip, confirm, countdown, dialog, el, empty, field, filled, go, iconButton, menu, onHold,
  signed, size, state, word,
} from "./ui.js";
import { polled, redraw } from "./live.js";

const FILTERS = [["all", "All"], ["active", "Active"], ["done", "Completed"]];
const isIn = { all: () => true, active: (one) => one.isActive, done: (one) => one.progress >= 1 };

const speed = (bytes) => (bytes > 0 ? size(bytes) + "/s" : "—");
const total = (torrents, key) => speed(torrents.reduce((all, one) => all + one[key], 0));

/** `act` does something with it: pause, resume or remove. */
function row(one, act) {
  const facts = [
    `${Math.floor(one.progress * 100)}%`,
    size(one.size),
    `↓ ${speed(one.down)}`,
    `↑ ${speed(one.up)}`,
    `${one.seeds} seeds`,
    `${one.peers} peers`,
    one.left > 0 && one.progress < 1 && `ETA ${countdown(one.left)}`,
    `Ratio ${one.ratio.toFixed(2)}`,
  ];
  const removeAll = () =>
    confirm("Delete its files too?", one.name, "Delete", () => act("remove", true));
  const items = [
    { icon: "trash", label: "Remove torrent (keep files)", act: () => act("remove") },
    { icon: "trash", label: "Remove torrent and delete files", isDanger: true, act: removeAll },
  ];
  const [symbol, label, what] = one.isPaused ? ["play", "Resume", "resume"] : ["pause", "Pause", "pause"];
  const node = el(
    "div.line",
    null,
    el(
      "span",
      null,
      el("strong", { title: one.name }, one.name),
      el("em.whole", null, el("span", { class: { Error: "bad", Stalled: "warning" }[one.state] }, one.state), " · ", facts.filter(Boolean).join(" · ")),
      el("span.progress", { class: one.progress >= 1 ? "done" : "" }, el("u", { style: { width: one.progress * 100 + "%" } })),
    ),
    el("div.acts", null, iconButton(symbol, label, () => act(what)), iconButton("moreVertical", "More", (e) => menu(e.currentTarget, items))),
  );
  onHold(node, (at) => menu(at, items));
  return node;
}

function addLink(host, done) {
  const about = `Paste a magnet link or .torrent URL. Saves to ${host ? host + "'s" : "your"} library folder.`;
  dialog(["Add a torrent", about], (body, close) => {
    const link = field("magnet:?xt=urn:btih:…", "", null, { "aria-label": "Link" });
    const send = async () => {
      if (!link.value.trim()) return;
      add.disabled = true;
      const isAdded = await attempt(() => api("torrents/add", { link: link.value }), host ? `Sent to ${host}'s torrent client` : "Added to the torrent client");
      add.disabled = false;
      if (!isAdded) return;
      close();
      done();
    };
    const add = filled(null, "Add", send, { disabled: true });
    link.addEventListener("input", () => (add.disabled = !link.value.trim()));
    link.addEventListener("keydown", (e) => e.key === "Enter" && send());
    body.append(signed("magnet", link), el("footer", null, add));
  });
}

/** What's said of the client under the page's name. */
function describe({ client, host, version, needsLogin, error, torrents }) {
  if (!client) return "No torrent client configured";
  const on = host ? ` on ${host}` : "";
  if (needsLogin) return `${client}${on} is running but needs ${host ? "its" : "your"} login`;
  if (error) return `${client}${on} is not reachable`;
  return `${client} ${version}${on} · ↓ ${total(torrents, "down")} · ↑ ${total(torrents, "up")}`;
}

/** Why it can't be reached, or that there is none, and where that's set up. */
function problem({ client, host, needsLogin, error }) {
  const settings = () => go("/settings?tab=torrents");
  if (!client) return empty("magnet", "Connect a torrent client", "Works with qBittorrent and Transmission.", filled(null, "Open settings", settings));
  const title = needsLogin ? `${client} needs a login` : `Can't reach ${client}${host ? " on " + host : ""}`;
  return empty("alert", title, error, !host && word("settings2", "Torrent settings", settings));
}

export async function torrentClient(root) {
  let filter = "all";
  const update = async () => {
    const all = await api("torrents");
    const { client, host, error, needsLogin, torrents } = all;
    const isConnected = Boolean(client) && !error;
    const act = (one) => (what, files) =>
      attempt(() => api(`torrents/${encodeURIComponent(one.hash)}/${what}`, { files: Boolean(files) })).then(update);
    const add = () => addLink(host, update);
    const start = async (e) => {
      e.currentTarget.disabled = true;
      await attempt(() => api("torrents/start", null), "Torrent client started");
      update();
    };
    const canStart = client && error && !needsLogin && !host && state.app.isHere;
    const seen = torrents.filter(isIn[filter]);
    const choose = (value) => () => {
      filter = value;
      update();
    };
    redraw(
      root,
      el(
        "div.content",
        null,
        el(
          "header.title",
          null,
          el("div", null, el("h1", null, "Torrents"), el("p.is", null, el("i.lamp", { class: isConnected ? "on" : "bad" }), describe(all))),
          el(
            "div.buttons",
            null,
            needsLogin && !host && filled("settings2", "Fix login", () => go("/settings?tab=torrents")),
            canStart && filled("power", "Start client", start),
            isConnected ? filled("plus", "Add magnet", add) : iconButton("plus", "Add magnet", add, { disabled: !client }),
          ),
        ),
        !isConnected && problem(all),
        isConnected && [
          el("div.choices", null, FILTERS.map(([value, name]) => chip(name, value === filter, choose(value), value === "all" ? torrents.length : null))),
          seen.length ? el("div.rows.tall.torrents-here", null, seen.map((one) => row(one, act(one)))) : empty("magnet", "No torrents"),
        ],
      ),
    );
  };
  await update();
  return polled(update, 3);
}
