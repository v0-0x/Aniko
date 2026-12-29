// The settings about where anime and manga come from: the library's folders,
// streams, torrents, and extensions.

import { api, asked, attempt, el, field, fill, icon, iconButton, toast, toggle, word } from "./ui.js";
import { alsoFoundBy, drawer, folderField, group, line, pickOf, secret, stack } from "./settingparts.js";
import { addLibraryFolder } from "./folders.js";
import { PLAYERS } from "./watching.js";
import { computer, howToGet } from "./system.js";
import { app } from "./shell.js";

const named = (list) => list.map((one) => [one.id, one.name]);
const page = (path) => el("a.word.small.quiet", { href: "#" + path }, "Open");

// --- the library --------------------------------------------------------------------

function folders(make) {
  const all = make.now("library", "folders");
  const save = (folders) => make.redraw({ library: { folders: folders.filter(Boolean) } });
  const at = (i, name) => folderField(name, all[i] || "", "/home/me/Anime", (path) => save(Object.assign(all.slice(), { [i]: path.trim() })));
  const other = (path, i) =>
    el("div.folder-line", null, at(i + 1, "Library folder"), iconButton("close", "Remove this folder", () => save(all.filter((one) => one !== path)), { class: "browse" }));
  const usual = make.all.downloadDir;
  return group(
    "Folders",
    null,
    stack("Library directory", null, at(0, "Library directory")),
    all.length > 0 &&
      stack("Additional library directories", null, all.slice(1).map(other), iconButton("plus", "Add directory", () => addLibraryFolder(all, save), { class: "round" })),
    all.length > 1 &&
      stack(
        "Downloads go to",
        "For new anime. An anime that already has a folder keeps it.",
        pickOf(null, all.map((path) => [path, path]), usual, (path) => make.change("library", "downloadDir", path)),
      ),
  );
}

export function library(make) {
  const { isHere, onOff, now } = make;
  const isOff = isHere && now("library", "off");
  const name = "A library on this computer";
  const text = isOff
    ? "Off. This computer plays only libraries shared with it. Its folders are kept."
    : "Turn off to use only shared libraries. Nothing is deleted from the disk.";
  const patterns = el("textarea.field", { rows: 4, "aria-label": "Ignore patterns", spellcheck: "false" });
  patterns.value = now("library", "ignorePatterns").join("\n");
  patterns.addEventListener("change", () => {
    const lines = patterns.value.split("\n").map((line) => line.trim());
    make.change("library", "ignorePatterns", lines.filter(Boolean));
  });
  const says = (percent) => `Matching threshold: ${percent}%`;
  return [
    isHere && group("Local library", null, line(name, text, toggle(!isOff, name, (isOn) => make.redraw({ library: { off: !isOn } })))),
    !isOff && [
      isHere && folders(make),
      group(
        "Scanning",
        null,
        onOff("library", "autoRefresh", "Automatically refresh library", "Pick up videos as they come and go, and drives as they're connected"),
        onOff("library", "refreshOnStartup", "Refresh library on startup", "Look for what changed while Aniko was closed. Only folders that did are read."),
        line("Library tools", "Match folders, find missing episodes and clean up.", page("/tools")),
      ),
    ],
    group("Library sharing", null, line("Share this library with your other computers and TVs", "Choose who gets it in Devices.", page("/settings?tab=devices"))),
    !isOff &&
      drawer(
        make.opened,
        "Advanced",
        make.share("library", "matchThreshold", says, "How similar a file name must be to an AniList title to match.", [30, 95, 5]),
        onOff("library", "matchOutsideList", "Match anime that aren't in my list", "Search all of AniList when a title isn't on your list"),
        stack("Ignore patterns", "One glob per line, for file and folder names, like *sample*.", patterns),
      ),
  ];
}

// --- streams ------------------------------------------------------------------------------

export function streaming(make) {
  const { isHere, all, onOff, pick, typed, now } = make;
  const status = el("span.badges");
  const help = el("div.setting", { hidden: true });
  if (isHere) {
    computer().then((found) => {
      const has = (name) => found.programs.some((one) => one.name === name && one.isInstalled);
      const extra = (name) => el("span.badge", { class: has(name) ? "good" : "" }, `${name} ${has(name) ? "✓" : "✗"}`);
      const program = found.programs.find((one) => one.name === "ani-cli");
      const isThere = Boolean(program && program.isInstalled);
      fill(status, el("span.badge", { class: isThere ? "good" : "bad" }, isThere ? `ani-cli ${found.aniCli || ""}` : "ani-cli not found"), extra("yt-dlp"), extra("ffmpeg"));
      if (!program || isThere) return;
      help.hidden = false;
      fill(help, el("div", null, el("strong", null, "Install ani-cli"), el("p", null, program.about)), howToGet(program, () => make.redraw({})));
    }, () => {});
  }
  const mode = now("aniCli", "defaultMode");
  const audio = [["sub", "Sub"], ["dub", "Dub"]].map(([id, name]) => word(null, name, () => make.redraw({ aniCli: { defaultMode: id } }), { class: id === mode ? "tiny on" : "tiny quiet" }));
  return [
    group(
      "Online streaming",
      null,
      onOff("onlineStream", "enabled", "Enable online streaming", null, true),
      pick("onlineStream", "defaultProvider", "Default provider", "Install more from the marketplace", 224, named(all.onlineProviders)),
      !app && pick("playback", "streamScreen", "Play streams in", "Other devices always use the in-app player", 176, PLAYERS),
    ),
    group(
      "ani-cli",
      "Finds sub and dub streams and downloads. Keep it updated.",
      isHere && [line("Status", null, status), help, typed("aniCli", "path", "Executable", null, { placeholder: "ani-cli" })],
      line("Default audio", null, audio),
      pick("aniCli", "quality", "Quality", null, 160, all.qualities),
      pick("aniCli", "downloader", "Downloader", null, 160, [["auto", "Automatic"], ["yt-dlp", "yt-dlp"], ["ffmpeg", "ffmpeg"]]),
      isHere &&
        stack(
          "Download folder",
          `Empty uses your library folder: ${all.downloadDir || "not set"}`,
          folderField("Download folder", now("aniCli", "downloadDir"), "Library folder", (downloadDir) => make.redraw({ aniCli: { downloadDir } })),
        ),
    ),
  ];
}

// --- torrents --------------------------------------------------------------------------------

/** How a torrent client is reached. The one in use is open at first. */
function connection(make, client, name) {
  const { now, opened } = make;
  const inUse = now("torrent", "defaultClient") === client;
  if (inUse && !opened.has("client")) opened.add("client").add(`${name} connection`);
  const save = (key, read) => (value) => make.change(client, key, read ? read(value) : value);
  const text = (key, label, placeholder, more) => asked(label, field(placeholder, now(client, key), save(key), { "aria-label": label, autocomplete: "off" }), more);
  const port = field("", now(client, "port"), save("port", Number), { type: "number", min: 1, max: 65535, "aria-label": "Port" });
  const fields = el(
    "div.setting.client-fields",
    { "data-words": "address connection" },
    text("host", "Host", "127.0.0.1"),
    el("div.three", null, text("username", "Username", ""), asked("Password", secret("Password", now(client, "password"), save("password"))), asked("Port", port)),
    text("executable", "Executable", client === "qbittorrent" ? "/usr/bin/qbittorrent" : "/usr/bin/transmission-gtk"),
    text("tags", "Tags", "", "Comma separated, like aniko,anime"),
    client === "qbittorrent" && text("category", "Category", ""),
    el("label.https", null, toggle(now(client, "useHttps"), "Use HTTPS", save("useHttps")), "Use HTTPS"),
  );
  const box = drawer(opened, `${name} connection`, fields);
  box.firstChild.firstChild.replaceWith(el("span", null, icon("drive"), `${name} connection`, inUse && el("span.badge.on", null, "In use")));
  return box;
}

export function torrents(make) {
  const { isHere, all, onOff, pick, number, now } = make;
  const client = now("torrent", "defaultClient");
  const test = async (e) => {
    const button = e.currentTarget;
    button.disabled = true;
    await attempt(async () => toast(`Connected, version ${await api("torrents/try", null)}`, false, true));
    button.disabled = false;
  };
  const clients = [["qbittorrent", "qBittorrent"], ["transmission", "Transmission"], ["none", "None"]];
  return [
    group(
      "Torrent search",
      null,
      pick("torrent", "defaultProvider", "Default torrent provider", "Install more from Extensions › Marketplace", 224, [["all", "All providers"]].concat(named(all.torrentProviders))),
      pick("torrent", "preferredResolution", "Preferred resolution", null, 160, [["any", "Any"], ["2160", "2160p"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"]]),
    ),
    group(
      "Torrent client",
      "Aniko connects to the client's web interface.",
      alsoFoundBy(pick("torrent", "defaultClient", "Use", null, 176, clients, true), "default client qbittorrent transmission"),
      isHere && clients.slice(0, 2).map(([id, name]) => connection(make, id, name)),
      isHere && client !== "none" && line("Check the connection", null, word("network", "Test", test, { class: "small quiet" })),
      !isHere && el("p.row-note", null, "How to reach it is set on the computer Aniko runs on."),
    ),
    group(
      "Integration",
      null,
      onOff("torrent", "showActiveCount", "Show active torrent count", "Next to Torrents, under More."),
      onOff("torrent", "createSubfolder", "Create a folder per anime", "Inside the library"),
      onOff("torrent", "autoDownloader", "Auto downloader", "Check RSS rules periodically"),
      number("torrent", "autoDownloadMinutes", "Check every (minutes)", null, 96, 5, 1440),
    ),
  ];
}

// --- manga and extensions ------------------------------------------------------------------------

export function manga(make) {
  const { pick, onOff, now, isHere } = make;
  const providers = make.all.mangaProviders;
  const save = (dir) => make.redraw({ manga: { dir } });
  return group(
    "Manga",
    null,
    onOff("manga", "enabled", "Enable manga", null, true),
    pick("manga", "defaultProvider", "Default provider", "Install manga providers from the marketplace", 224, [["", "First installed"]].concat(named(providers))),
    isHere && line("Download folder", "One folder per manga. Empty uses Manga in your home folder.", folderField("Download folder", now("manga", "dir"), "~/Manga", save)),
    pick("manga", "readingMode", "Reading mode", null, 176, [["double", "Two pages"], ["paged", "Single page"], ["long-strip", "Long strip"]]),
    pick("manga", "direction", "Reading direction", null, 176, [["rtl", "Right to left (manga)"], ["ltr", "Left to right"]]),
  );
}

export function extensions(make) {
  const trim = (address) => address.trim();
  return [
    group(
      "Extensions",
      null,
      make.isHere && make.typed("extensions", "marketplaceUrl", "Marketplace URL", "Any compatible extension index works.", { placeholder: "https://…" }, trim),
      make.onOff("extensions", "autoUpdate", "Keep extensions up to date", "Installs newer versions when Aniko starts."),
    ),
    group(
      "Your extensions",
      null,
      alsoFoundBy(line("Installed extensions and the marketplace", "Manage them on the Extensions page.", page("/extensions")), "install update marketplace"),
    ),
  ];
}
