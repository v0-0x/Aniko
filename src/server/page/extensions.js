// The extensions that are installed, and the marketplace. Only the computer
// Aniko runs on can install and change them.

import {
  api, attempt, chip, confirm, el, empty, fill, filled, icon, iconButton, menu, onHold, plural, state,
  toast, toggle,
} from "./ui.js";
import { act, configure, install, installFrom, logs, path, permissions } from "./extensiondialogs.js";
import { busy, face, marketplace, website } from "./marketplace.js";

/** What an extension can be, in the order they're shown. */
const KINDS = [
  ["plugin", "Plugin", "puzzle"],
  ["onlinestream-provider", "Online streaming", "tv"],
  ["anime-torrent-provider", "Torrent", "magnet"],
  ["manga-provider", "Manga", "book"],
  ["custom-source", "Custom source", "globe"],
];

const remove = (one) =>
  confirm(`Uninstall ${one.name}?`, "Its settings and what it kept go too.", "Uninstall", () =>
    act(() => api(path(one), undefined, "DELETE"), "Uninstalled"),
  );

function row(one, newer) {
  const { isHere } = state.app;
  const hasNewer = newer && newer !== one.version;
  const isOn = one.isOn && one.isAllowed;
  const pale = isOn ? "" : "pale";
  const facts = [
    "v" + one.version,
    one.author,
    one.language === "typescript" ? "TS" : "JS",
    one.lang.toUpperCase(),
    one.isRunning && "Running",
    hasNewer && `${newer} available`,
  ];
  const items = [
    isHere && hasNewer && { icon: "raise", label: `Update to ${newer}`, act: () => install(one.address) },
    one.isPlugin && { icon: "shield", label: one.isAllowed ? "Permissions" : "Review permissions", act: () => permissions(one) },
    isHere && one.hasSettings && { icon: "settings2", label: "Configure", act: () => configure(one) },
    isHere && { icon: "file", label: "Logs", act: () => logs(one) },
    website(one.website, "Website", "open"),
    website(one.readme, "Read me", "book"),
    isHere && "line",
    isHere && { icon: "trash", label: "Uninstall", isDanger: true, act: () => remove(one) },
  ].filter(Boolean);
  const turn = (isOn) => {
    if (!isOn || one.isAllowed) return act(() => api(path(one, "on"), { isOn }));
    dispatchEvent(new Event("changed"));
    return permissions(one);
  };
  const switcher = toggle(isOn, `${one.name} enabled`, turn);
  switcher.firstChild.disabled = !isHere;
  const box = el(
    "div.line",
    null,
    face(one, !isOn),
    el(
      "span",
      null,
      el("strong", { class: pale }, one.name),
      el("em", null, facts.filter(Boolean).join(" · ")),
      one.description && el("small", { title: one.description }, one.description),
      one.problem && el("small.whole", { class: one.isAllowed ? "bad" : "warning" }, one.problem),
    ),
    el("div.acts", null, switcher, items.length > 0 && iconButton("moreVertical", "More", (e) => menu(e.currentTarget, items))),
  );
  if (items.length) onHold(box, (at) => menu(at, items));
  return box;
}

export async function extensions(root, params, asked) {
  let tab = asked.get("tab") === "marketplace" ? "marketplace" : "installed";
  let all = await api("extensions");
  let updates = {};
  const { isHere } = state.app;
  const kinds = {};
  KINDS.forEach(([id, name]) => {
    const kind = all.kinds.find((one) => one.id === id);
    kinds[id] = { name, isSupported: Boolean(kind) && kind.isSupported };
  });
  const panel = el("div");
  const buttons = el("div.buttons");
  const market = marketplace(panel, kinds);

  const installed = () => {
    if (!all.installed.length) return empty("puzzle", "No extensions installed", null, isHere && filled(null, "Browse the marketplace", () => choose("marketplace")));
    const known = KINDS.map(([id]) => id);
    const others = all.installed.filter((one) => !known.includes(one.kind));
    const part = (name, symbol, some) =>
      some.length > 0 &&
      el("section.group", null, el("p", null, icon(symbol), name), el("div.rows.tall.extensions", null, some.map((one) => row(one, updates[one.id]))));
    return KINDS.map(([id, name, symbol]) => part(name, symbol, all.installed.filter((one) => one.kind === id))).concat(part("Something else", "puzzle", others));
  };
  const choose = (chosen) => {
    tab = chosen;
    history.replaceState(null, "", "#/extensions" + (tab === "installed" ? "" : "?tab=" + tab));
    dispatchEvent(new Event("moved"));
    show();
  };
  const check = busy(async () => {
    const isDone = await attempt(async () => (updates = await api("extensions/updates")));
    if (!isDone) return;
    const count = Object.keys(updates).length;
    toast(count ? `${plural(count, "update")} available` : "Everything is up to date", false, true);
    if (count) show();
  });
  const show = () => {
    const isMine = tab === "installed";
    fill(
      buttons,
      el("div.choices", null, chip("Installed", isMine, () => choose("installed"), all.installed.length), chip("Marketplace", !isMine, () => choose("marketplace"))),
      isHere && isMine && all.installed.length > 0 && iconButton("refresh", "Check for updates", check),
      isHere && iconButton("link", "Install from URL", installFrom),
    );
    if (isMine) fill(panel, installed());
    else market(all.installed);
  };
  fill(
    root,
    el(
      "div.content",
      null,
      el("header.title.tight", null, el("h1", null, "Extensions"), buttons),
      !isHere && el("p.view-only", null, "View only. Set up extensions on the computer Aniko runs on."),
      panel,
    ),
  );
  show();
  const update = async () => {
    all = await api("extensions");
    show();
  };
  return { update };
}
