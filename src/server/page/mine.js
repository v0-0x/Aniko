// Downloads, the torrent client, playlists and the news.

import {
  ago, api, attempt, choices, confirm, countdown, dialog, el, empty, field, fill, filled, go, heading,
  icon, iconButton, menu, picture, plural, size, state, word,
} from "./ui.js";

/** Asks again every `seconds` while the page is open. */
function polled(update, seconds) {
  let isOpen = true;
  const again = async () => {
    if (!isOpen) return;
    if (!document.hidden) await update().catch(() => {});
    if (isOpen) setTimeout(again, seconds * 1000);
  };
  setTimeout(again, seconds * 1000);
  return { update, leave: () => (isOpen = false) };
}

const progress = (share) => el("span.progress", null, el("u", { style: { width: share * 100 + "%" } }));

/** What has the keyboard keeps it: these pages are drawn all the time. */
function redraw(root, ...parts) {
  const at = document.activeElement;
  const all = () => Array.from(root.querySelectorAll("a, button, input"));
  const index = root.contains(at) ? all().indexOf(at) : -1;
  // Not while something's being typed.
  if (index >= 0 && at.tagName === "INPUT" && at.type === "text") return;
  fill(root, ...parts);
  const next = index >= 0 && all()[index];
  if (next) next.focus({ preventScroll: true });
}

// --- downloads --------------------------------------------------------------------

export async function downloads(root) {
  const update = async () => {
    const all = await api("downloads");
    const act = (one, what) => () => attempt(() => api(`downloads/${one.id}/${what}`, null)).then(update);
    const text = (one) =>
      ({
        queued: "Waiting",
        resolving: "Looking for the stream",
        downloading: [Math.floor(one.progress * 100) + "%", one.soFar, one.speed, one.left && one.left + " left"].filter(Boolean).join(" · "),
        completed: "In your library",
        failed: one.error,
        canceled: "Canceled",
      })[one.status];
    const line = (one) =>
      el(
        "div.line",
        null,
        el(
          "a",
          { href: `#/anime/${one.mediaId}` },
          picture(one.image),
          el(
            "span",
            null,
            el("strong", null, `${one.title} · Episode ${one.episode}`),
            el("em", { class: one.status === "failed" ? "bad" : "" }, [text(one), one.mode].join(" · ")),
            one.status === "downloading" && progress(one.progress),
          ),
        ),
        one.status === "completed" && iconButton("play", "Play it", () => go(`/play/episode/${one.mediaId}/${one.episode}`)),
        (one.status === "failed" || one.status === "canceled") && iconButton("refresh", "Try again", act(one, "retry")),
        one.isActive
          ? iconButton("close", "Cancel", act(one, "cancel"))
          : iconButton("trash", "Take off this page", act(one, "remove")),
      );
    const active = all.filter((d) => d.isActive);
    const done = all.filter((d) => !d.isActive);
    const clear = word("trash", "Clear these", () => attempt(() => api("downloads", undefined, "DELETE")).then(update));
    redraw(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "Downloads"),
        !all.length && empty("download", "Nothing downloaded", "Download episodes from an anime's page, under Watch online."),
        active.length > 0 && [heading("Under way", active.length), el("div.lines.rows", null, active.map(line))],
        done.length > 0 && [heading("Finished", done.length, clear), el("div.lines.rows", null, done.map(line))],
      ),
    );
  };
  await update();
  return polled(update, 2);
}

// --- the torrent client -----------------------------------------------------------------

export async function torrentList(root) {
  let filter = "all";
  const update = async () => {
    const { client, torrents, error } = await api("torrents");
    const act = (one, what, files) => () =>
      attempt(() => api(`torrents/${encodeURIComponent(one.hash)}/${what}`, { files: Boolean(files) })).then(update);
    const speed = (bytes) => size(bytes) + "/s";
    const line = (one) => {
      const about = [
        one.state,
        Math.floor(one.progress * 100) + "%",
        size(one.size),
        `↓ ${speed(one.down)}`,
        `↑ ${speed(one.up)}`,
        `${one.seeds} seeds, ${one.peers} peers`,
        one.left > 0 && one.progress < 1 && countdown(one.left) + " left",
        `ratio ${one.ratio.toFixed(2)}`,
      ];
      const remove = (e) =>
        menu(e.currentTarget, [
          { icon: "close", label: "Remove, and keep its files", act: act(one, "remove") },
          {
            icon: "trash",
            label: "Remove with its files…",
            act: () => confirm("Delete its files too?", one.name, "Delete", act(one, "remove", true)),
          },
        ]);
      return el(
        "div.line",
        null,
        el("span", null, el("strong", null, one.name), el("em", null, about.filter(Boolean).join(" · ")), one.progress < 1 && progress(one.progress)),
        one.isPaused ? iconButton("play", "Resume", act(one, "resume")) : iconButton("pause", "Pause", act(one, "pause")),
        iconButton("trash", "Remove", remove),
      );
    };
    const add = () =>
      dialog("Add a torrent", (box, close) => {
        const link = field("A magnet link, or a link to a .torrent file", "", null);
        const send = async () => {
          if (await attempt(() => api("torrents/add", { link: link.value }), "Sent to " + client)) {
            close();
            update();
          }
        };
        link.addEventListener("keydown", (e) => e.key === "Enter" && send());
        box.append(link, el("footer", null, filled("plus", "Add", send), word(null, "Cancel", close)));
      });
    const seen = torrents.filter((t) => filter === "all" || (filter === "active" ? t.isActive : t.progress >= 1));
    const start = () => attempt(() => api("torrents/start", null), `${client} is running`).then(update);
    const body = !client
      ? empty("magnet", "Connect a torrent client", "Sabiko works with qBittorrent and Transmission.", filled("settings", "Set it up", () => go("/settings?tab=torrents")))
      : error
        ? empty("magnet", `${client} doesn't answer`, error, state.app.isHere && filled("play", `Start ${client}`, start))
        : [
            el(
              "div.controls",
              null,
              choices([["all", "All"], ["active", "Active"], ["done", "Done"]], filter, (chosen) => {
                filter = chosen;
                update();
              }),
              word("plus", "Add a link", add),
              word("rss", "Auto downloader", () => go("/auto")),
            ),
            seen.length ? el("div.lines.rows", null, seen.map(line)) : empty("magnet", "No torrents", "Send one from an anime's page, under Torrents."),
          ];
    redraw(root, el("div.content", null, el("h1", null, "Torrents"), body));
  };
  await update();
  return polled(update, 3);
}

// --- playlists --------------------------------------------------------------------------------

function askName(title, value, label, act) {
  dialog(title, (box, close) => {
    const name = field("Name", value, null, { maxlength: 100 });
    const enter = () => {
      if (!name.value.trim()) return;
      close();
      act(name.value.trim());
    };
    name.addEventListener("keydown", (e) => e.key === "Enter" && enter());
    box.append(name, el("footer", null, filled("check", label, enter), word(null, "Cancel", close)));
  });
}

export async function playlists(root) {
  const update = async () => {
    const all = await api("playlists");
    const create = () =>
      askName("A new playlist", "", "Create", (name) => attempt(() => api("playlists", { name })).then(update));
    const line = (list) =>
      el(
        "a.line",
        { href: "#/playlist/" + list.id },
        picture(list.items.length ? list.items[0].image : "", { class: "wide" }),
        el("span", null, el("strong", null, list.name), el("em", null, plural(list.items.length, "episode"))),
      );
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "Playlists"),
        el("div.controls", null, word("plus", "New playlist", create)),
        all.length
          ? el("div.lines.rows", null, all.map(line))
          : empty("playlist", "No playlists yet", "Hold an episode, or right-click it, to put it in one."),
      ),
    );
  };
  await update();
  return { update };
}

export async function playlist(root, [id]) {
  const update = async () => {
    const list = (await api("playlists")).find((l) => l.id === id);
    if (!list) throw new Error("The playlist is gone.");
    const change = (act) => () => attempt(act).then(update);
    const line = (item, index) =>
      el(
        "div.line",
        null,
        el(
          "a",
          { href: `#/play/listed/${id}/${index}` },
          picture(item.image, { class: "wide" }),
          el("span", null, el("strong", null, item.title), el("em", null, `Episode ${item.episode}` + (item.play.kind === "stream" ? " · Online" : ""))),
        ),
        iconButton("up", "Earlier", change(() => api(`playlists/${id}/move`, { from: index, to: index - 1 })), { disabled: index === 0 }),
        iconButton("down", "Later", change(() => api(`playlists/${id}/move`, { from: index, to: index + 1 })), { disabled: index === list.items.length - 1 }),
        iconButton("close", "Take it out", change(() => api(`playlists/${id}/items/${index}`, undefined, "DELETE"))),
      );
    const rename = () =>
      askName("Rename it", list.name, "Rename", (name) => attempt(() => api("playlists/" + id, { name })).then(update));
    const remove = () =>
      confirm(`Delete ${list.name}?`, "The episodes themselves stay.", "Delete", async () => {
        if (await attempt(() => api("playlists/" + id, undefined, "DELETE"))) go("/playlists");
      });
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, list.name),
        el(
          "div.controls",
          null,
          list.items.length > 0 && filled("play", "Play all", () => go(`/play/listed/${id}/0`)),
          word("list", "Rename", rename),
          word("trash", "Delete", remove),
        ),
        list.items.length
          ? el("div.lines.rows", null, list.items.map(line))
          : empty("playlist", "Nothing in it yet", "Hold an episode, or right-click it, to put it in."),
      ),
    );
  };
  await update();
  return { update };
}

// --- the news ---------------------------------------------------------------------------------------

/** The page a piece of news leads to. */
function pageOf({ topic, media }) {
  const pages = { downloadFailed: "downloads", scan: "library", scanFailed: "library", autoDownload: "auto", update: "settings?tab=updates" };
  if (pages[topic]) return "#/" + pages[topic];
  return media && `#/${media.isManga ? "manga" : "anime"}/${media.id}`;
}

const TOPIC_ICONS = { downloaded: "download", scan: "folder", autoDownload: "rss", update: "refresh", waiting: "cloudOff" };

export async function news(root) {
  const update = async () => {
    const all = await api("news");
    const line = (one, index, isNew) => {
      const address = pageOf(one);
      const sign = icon(TOPIC_ICONS[one.topic] || (one.isBad ? "alert" : "info"));
      return el(
        address ? "a.line" : "div.line",
        { href: address, class: isNew ? "on" : "" },
        one.image ? picture(one.image) : el("span.picture.sign", null, sign),
        el(
          "span",
          null,
          el("strong", null, one.title),
          el("em", { class: one.isBad ? "bad" : "" }, `${one.text} · ${ago(one.at)}`),
        ),
      );
    };
    const part = (name, items, count, more) =>
      items.length > 0 && [heading(name, items.length, more), el("div.lines.rows", null, items.map((n, i) => line(n, i, i < count)))];
    const clear = word("trash", "Clear these", () => attempt(() => api("news", undefined, "DELETE")).then(update));
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "News"),
        !all.shows.length && !all.system.length && empty("bell", "No news", "New episodes and chapters of what you're following show up here."),
        part("Episodes and chapters", all.shows, all.newShows),
        part("From Sabiko", all.system, all.newSystem, clear),
      ),
    );
    if (all.newShows + all.newSystem > 0) {
      await api("news/seen", null).catch(() => {});
      state.app.newShows = 0;
      state.app.newSystem = 0;
    }
  };
  await update();
  // What's new stays marked until the page is opened again.
  return {};
}
