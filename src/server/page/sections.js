// The sections of the settings. Each gets what they're made with, and gives
// what it shows.

import {
  api, attempt, choices, confirm, el, field, fill, filled, heading, iconButton, icon, picture, select,
  state, toast, toggle, word,
} from "./ui.js";
import { looks } from "./themes.js";
import { addLibraryFolder, chooseFolder } from "./folders.js";
import { badge, computer, data, desktop, howToGet } from "./system.js";
import { updates } from "./updates.js";
import { network } from "./network.js";
import { devices } from "./devices.js";
import { app, tvWidth } from "./shell.js";

const named = (list) => list.map((one) => [one.id, one.name]);

/** A folder that has a usual place unless one is chosen. */
function folder(make, section, key, name, text, usual) {
  const dir = make.now(section, key);
  const save = (path) => make.redraw({ [section]: { [key]: path } });
  return make.line(
    name,
    text,
    el(
      "span.buttons",
      null,
      el("em", null, dir || usual),
      word("directory", "Choose", () => chooseFolder(name, save, dir || null)),
      dir && word(null, "Reset", () => save("")),
    ),
  );
}

function library(make) {
  const { isHere, onOff, now } = make;
  const isOff = isHere && now("library", "off");
  const turn = (isOn) => make.redraw({ library: { off: !isOn } });
  const switched =
    isHere &&
    make.line("A library on this computer", "Off, this computer has no anime of its own. Its folders and files stay as they are.", toggle(!isOff, "A library on this computer", turn));
  if (isOff) return switched;
  const folders = isHere ? now("library", "folders") : [];
  const save = (folders) => make.redraw({ library: { folders } });
  const patterns = el("textarea.field", { rows: 4, "aria-label": "Ignore", spellcheck: "false" });
  patterns.value = now("library", "ignorePatterns").join("\n");
  patterns.addEventListener("change", () => {
    const lines = patterns.value.split("\n").map((line) => line.trim());
    make.change("library", "ignorePatterns", lines.filter(Boolean));
  });
  return [
    switched,
    isHere && [
      make.line("Folders", "Where your anime is. Nothing in them changes unless you clean up.", filled("directory", "Add a folder", () => addLibraryFolder(folders, save))),
      folders.map((path) =>
        el("div.line.folder", null, icon("directory"), el("span", null, path), iconButton("close", "Remove", () => save(folders.filter((one) => one !== path)))),
      ),
    ],
    onOff("library", "autoRefresh", "Watch the folders", "New and removed files show up by themselves."),
    onOff("library", "refreshOnStartup", "Refresh when Sabiko starts"),
    heading("Matching", null, el("a.word", { href: "#/tools" }, "Library tools")),
    make.share("library", "matchThreshold", "Match from", "How alike a file's name and an anime's have to be. Lower finds more, and more that's wrong.", 30, 95),
    onOff("library", "matchOutsideList", "Match anime that aren't on my list", "Looks on all of AniList for what isn't on your list."),
    make.line("Ignore", "Names of files and folders to leave out, one on each line, like *sample*.", patterns),
  ];
}

const LANGUAGES = [
  ["jpn,ja", "Japanese"], ["eng,en", "English"], ["spa,es", "Spanish"], ["por,pt", "Portuguese"], ["fre,fra,fr", "French"],
  ["ger,deu,de", "German"], ["ita,it", "Italian"], ["ara,ar", "Arabic"], ["rus,ru", "Russian"], ["", "As the file has it"],
];

/** A line of subtitles as they'd look. */
function sample(style) {
  const text = el("span", { class: `size-${style.size} on-${style.background}` }, "This is how subtitles look.");
  return el("div.subtitle-sample", { class: style.position }, text);
}

function playback(make) {
  const { isHere, onOff, now } = make;
  const language = (key, name) => {
    const codes = now("playback", key);
    // Those typed before there was a list stay.
    const own = LANGUAGES.some(([known]) => known === codes) ? [] : [[codes, codes]];
    return make.pick("playback", key, name, null, LANGUAGES.concat(own));
  };
  const style = Object.assign({}, now("playback", "subtitles"));
  const shown = el("div", null, sample(style));
  const styled = (key, name, text, options) =>
    make.line(name, text, choices(options, style[key], (value) => {
      style[key] = value;
      fill(shown, sample(style));
      make.change("playback", "subtitles", Object.assign({}, style));
    }));
  const screens = [["here", "Sabiko"], ["mpv", "mpv"]];
  return [
    onOff("playback", "resumePlayback", "Go on where I stopped"),
    onOff("playback", "autoPlayNext", "Play the next episode by itself"),
    onOff("playback", "skipFiller", "Skip filler", "The next episode is the next that isn't filler."),
    onOff("playback", "skipIntroAniSkip", "Skip openings", "Without it, a button to skip shows."),
    onOff("playback", "skipOutroAniSkip", "Skip endings"),
    onOff("playback", "skipRecapAniSkip", "Skip recaps and previews"),
    heading("Progress"),
    onOff("playback", "autoUpdateProgress", "Update my progress", "An episode you've watched counts on your list."),
    make.share("playback", "completionThreshold", "Counts as watched after", null, 50, 98),
    heading("Audio and subtitles"),
    onOff("playback", "rememberTracks", "Remember audio and subtitles", "For each anime: the audio and subtitles you chose last."),
    language("preferredAudioLang", "Audio language"),
    language("preferredSubLang", "Subtitle language"),
    styled("size", "Subtitle size", "For subtitles without a look of their own.", [["s", "Small"], ["m", "Medium"], ["l", "Large"], ["xl", "Huge"]]),
    styled("background", "Behind subtitles", null, [["none", "Nothing"], ["box", "See-through"], ["solid", "Black"]]),
    styled("position", "Where subtitles are", null, [["bottom", "At the bottom"], ["raised", "Higher"]]),
    shown,
    heading("The player"),
    onOff("playback", "volumeBoost", "Volume up to 300 %", "For quiet videos. It can sound bad."),
    onOff("playback", "stats", "Show how it plays", "The size, the format and how much is loaded. Also with i."),
    heading("In Sabiko's window"),
    make.one("playback", "screen", "Play my files in", "In the window, or in an mpv of its own with your mpv's settings and keys.", screens),
    make.one("playback", "streamScreen", "Play streams in", "What's played from a torrent always plays in the window.", screens),
    onOff("playback", "hardwareDecoding", "Hardware decoding", "The graphics card decodes the video. Turn it off if the picture is broken."),
    isHere && make.line("mpv", "The command, or where it is.", badge(computer().then((found) => found.hasMpv)), typedField(make, "mpv", "path", "mpv")),
    isHere && make.typed("mpv", "extraArgs", "Extra arguments", "For example --profile=gpu-hq --hwdec=auto"),
    onOff("mpv", "fullscreen", "Start mpv in fullscreen"),
    heading("Discord"),
    onOff("discord", "richPresence", "Show what I'm watching on Discord", "On your Discord profile, if Discord runs on the computer Sabiko runs on."),
    isHere && make.typed("discord", "clientId", "Discord application ID", "Make an application at discord.com/developers and paste its ID."),
  ];
}

/** Where a program is. What's known of it is looked up again after. */
function typedField(make, section, key, usual) {
  const save = (value) => {
    computer.forget();
    make.redraw({ [section]: { [key]: value } });
  };
  return field(usual, make.now(section, key), save, { class: "narrow" });
}

function online(make) {
  const { isHere, all, onOff, now } = make;
  const enabled = onOff("onlineStream", "enabled", "Watch online", "Anime have a tab for it, and what isn't in your library plays from there.", true);
  if (!now("onlineStream", "enabled")) return enabled;
  const version = el("em");
  const help = el("div");
  if (isHere) {
    computer().then((found) => {
      version.textContent = found.aniCli || "";
      const program = found.programs.find((one) => one.name === "ani-cli");
      if (program && !program.isInstalled) fill(help, howToGet(program, () => make.redraw({})));
    }, () => {});
  }
  return [
    enabled,
    make.pick("onlineStream", "defaultProvider", "Watch from", "Unless another is chosen for an anime. Extensions can add more.", named(all.onlineProviders)),
    make.one("aniCli", "defaultMode", "Language", "For anime you haven't chosen one for.", [["sub", "Subtitled"], ["dub", "Dubbed"]]),
    make.pick("aniCli", "quality", "Quality", null, all.qualities),
    isHere && [
      heading("ani-cli"),
      make.line("ani-cli", "The command, or where it is. Keep it up to date: sites change.", version, typedField(make, "aniCli", "path", "ani-cli")),
      help,
    ],
  ];
}

function downloads(make) {
  const { isHere, all, now } = make;
  const folders = isHere ? now("library", "folders") : [];
  const text = "New anime get a folder of their own there. More episodes go where the others are.";
  const save = (path) => make.change("library", "downloadDir", path);
  const missing = el("div");
  if (isHere) {
    computer().then(({ programs }) => {
      const has = (name) => programs.some((one) => one.name === name && one.isInstalled);
      if (!has("ffmpeg") && !has("yt-dlp")) fill(missing, el("p.note", null, "Neither is installed here: downloading needs one of them."));
    }, () => {});
  }
  return [
    isHere &&
      (all.downloadDir
        ? make.line("Download to", text, select(folders.map((path) => [path, path]), all.downloadDir, save))
        : el("p.note", null, "Add a library folder first: downloads go there.")),
    isHere && folder(make, "aniCli", "downloadDir", "Streams go to", "Streams can go somewhere else than torrents.", "The library"),
    make.one("aniCli", "downloader", "Download with", "What saves streams. By itself, it's yt-dlp if that's installed, or else ffmpeg.", [["auto", "What there is"], ["yt-dlp", "yt-dlp"], ["ffmpeg", "ffmpeg"]]),
    missing,
  ];
}

function torrents(make) {
  const { isHere, all, onOff, now } = make;
  const client = now("torrent", "defaultClient");
  const test = async (e) => {
    const button = e.currentTarget;
    button.disabled = true;
    await attempt(async () => toast(`Connected, version ${await api("torrents/try", null)}`, false, true));
    button.disabled = false;
  };
  const secret = { type: "password", autocomplete: "off" };
  return [
    make.pick("torrent", "defaultClient", "Torrent client", "The program that downloads torrents. Sabiko talks to its web interface.", [["qbittorrent", "qBittorrent"], ["transmission", "Transmission"], ["none", "None"]], true),
    client === "none" && el("p.note", null, "Torrents can still be played without one."),
    client !== "none" && isHere && [
      make.typed(client, "host", "Address", "Of its web interface.", { placeholder: "127.0.0.1" }),
      make.number(client, "port", "Port", null, 1, 65535),
      make.typed(client, "username", "User name", null, { autocomplete: "off" }),
      make.typed(client, "password", "Password", null, secret),
      onOff(client, "useHttps", "Use HTTPS"),
      make.typed(client, "executable", "Starts with", "The command that starts it when it isn't running."),
      make.typed(client, "tags", "Tags", "For what Sabiko adds, with commas."),
      client === "qbittorrent" && make.typed(client, "category", "Category"),
      make.line("Connection", null, word("plug", "Try it", test)),
    ],
    client !== "none" && !isHere && el("p.note", null, "How to reach it is set on the computer Sabiko runs on."),
    heading("Searching"),
    make.pick("torrent", "defaultProvider", "Search with", "Extensions can add more.", [["all", "All providers"]].concat(named(all.torrentProviders))),
    make.one("torrent", "preferredResolution", "Resolution", null, [["any", "Any"], ["2160", "2160p"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"]]),
    heading("Downloading"),
    onOff("torrent", "createSubfolder", "A folder for each anime", "In the library, next to its other episodes when there are some."),
    onOff("torrent", "showActiveCount", "Show the number", "How many are downloading, next to Torrents."),
    onOff("torrent", "autoDownloader", "Auto downloader", "Downloads new episodes by the rules on its page."),
    make.number("torrent", "autoDownloadMinutes", "Check every", "Minutes between two looks for new episodes.", 5, 1440),
  ];
}

function manga(make) {
  const enabled = make.onOff("manga", "enabled", "Manga", "Its page and its place on Home.", true);
  if (!make.now("manga", "enabled")) return enabled;
  const providers = make.all.mangaProviders;
  const text = "Where chapters come from, unless another is chosen for a manga.";
  return [
    enabled,
    make.one("manga", "readingMode", "Reading mode", "A chapter that comes in strips is always one long strip.", [["long-strip", "Long strip"], ["paged", "Single page"], ["double", "Two pages"]]),
    make.one("manga", "direction", "Reading direction", "Which way pages are turned.", [["ltr", "Left to right"], ["rtl", "Right to left"]]),
    providers.length
      ? make.pick("manga", "defaultProvider", "Provider", text, [["", "The first"]].concat(named(providers)))
      : make.line("Provider", text, el("a.word", { href: "#/extensions" }, icon("puzzle"), "Install one")),
    make.isHere && folder(make, "manga", "dir", "Folder", "Downloaded chapters go here, as .cbz files other readers open too.", "~/Manga"),
  ];
}

function extensions(make) {
  return [
    make.isHere && make.typed("extensions", "marketplaceUrl", "Marketplace", "The address of the list of extensions. Seanime's works.", { placeholder: "https://…" }, (address) => address.trim()),
    make.onOff("extensions", "autoUpdate", "Keep extensions up to date", "Installs newer versions when Sabiko starts."),
    make.line("Your extensions", "And the marketplace's.", el("a.word", { href: "#/extensions" }, icon("puzzle"), "Open")),
  ];
}

// --- how it looks --------------------------------------------------------------------

/** Which rows Home has, and in which order. */
function homeRows(make) {
  const rows = make.all.homeRows;
  const hidden = make.now("ui", "homeHidden");
  const move = (from, to) => () => {
    const order = rows.map((row) => row.id);
    order.splice(to, 0, order.splice(from, 1)[0]);
    make.redraw({ ui: { homeOrder: order } });
  };
  return rows.map(({ id, name }, i) => {
    const show = (isOn) => make.redraw({ ui: { homeHidden: isOn ? hidden.filter((one) => one !== id) : hidden.concat(id) } });
    return el(
      "div.setting.row-of-home",
      null,
      el("div", null, el("strong", null, name)),
      el(
        "span.buttons",
        null,
        iconButton("up", "Move up", move(i, i - 1), { disabled: i === 0 }),
        iconButton("down", "Move down", move(i, i + 1), { disabled: i === rows.length - 1 }),
        toggle(!hidden.includes(id), name, show),
      ),
    );
  });
}

function accents(make, all) {
  const chosen = (make.now("ui", "accent") || "").slice(0, 7).toLowerCase();
  const save = (accent) => make.redraw({ ui: { accent } });
  const dot = ({ color, name }) =>
    el("button.accent-dot", { class: color === chosen ? "on" : "", title: name, "aria-label": name, "aria-pressed": String(color === chosen), style: { background: color }, onclick: () => save(color) });
  const any = el("input", { type: "color", value: chosen || state.app.theme.accent, title: "Any other", "aria-label": "Any other color" });
  any.addEventListener("change", () => save(any.value));
  return el("span.buttons.accents", null, word(null, "The theme's", () => save(""), { class: chosen ? "" : "on" }), all.accents.map(dot), any);
}

function appearance(make) {
  const { onOff } = make;
  const [colors, accent, holidays] = [el("div"), el("div"), el("div")];
  api("themes").then((all) => {
    const ui = make.all.settings.ui;
    const made = looks(all, ui, (changes) => make.redraw({ ui: changes }));
    const isOn = ui.holiday !== "off";
    const worn = all.holidays.find((one) => one.id === (ui.holiday === "auto" ? all.today : ui.holiday));
    const text = worn && `While the ${worn.name} theme is on, its color is used instead.`;
    fill(colors, made.colors);
    fill(accent, make.line("Accent color", text, accents(make, all)));
    fill(
      holidays,
      made.holidays,
      isOn && onOff("ui", "holidayEffects", "Holiday animations", `${worn ? worn.effect : "Snow, bats, hearts"} over the pages. The page is drawn all the time then, which takes power. Off with less motion.`),
    );
  }, (e) => fill(colors, el("p.bad", null, e.message)));
  return [
    heading("Theme"),
    colors,
    accent,
    make.one("ui", "cardSize", "Covers", null, [["sm", "Small"], ["md", "Medium"], ["lg", "Large"]]),
    app && state.isTv && make.line("Size on the TV", "How large everything is.", select(tvWidth.all, tvWidth.get(), (width) => tvWidth.set(Number(width)))),
    onOff("ui", "reducedMotion", "Less motion"),
    heading("Holiday themes"),
    holidays,
    heading("What's shown"),
    make.one("ui", "titleLanguage", "Titles", null, [["english", "English"], ["romaji", "Romaji"]]),
    onOff("ui", "blurUnwatched", "Hide spoilers", "Pictures and names of episodes show once you've watched them."),
    onOff("ui", "hideAdult", "Hide adult anime"),
    heading("Home"),
    homeRows(make),
  ];
}

// --- the account -------------------------------------------------------------------------

function account(make) {
  const { viewer } = state.app;
  const leave = () =>
    confirm("Log out of AniList?", "Your list stays here, and syncs again once you log in.", "Log out", async () => {
      if (await attempt(() => api("anilist/logout", null))) {
        dispatchEvent(new Event("changed"));
        dispatchEvent(new Event("hashchange"));
      }
    });
  const login = () => dispatchEvent(new Event("login"));
  return [
    viewer
      ? make.line(viewer.name, "Lists, progress and scores sync with AniList.", picture(viewer.avatar, { class: "face-picture" }), make.isHere && word("logout", "Log out", leave))
      : make.line("Not connected", "Your list is stored on the computer Sabiko runs on until you log in to AniList.", filled("login", "Log in with AniList", login)),
    make.isHere && [
      make.line(
        "Offline mode",
        "Nothing goes to the internet: what's on this computer still plays, and your progress goes to AniList later.",
        toggle(make.all.settings.offline, "Offline mode", (offline) => make.save({ offline })),
      ),
      make.typed("anilist", "clientId", "AniList client ID", "Change it only to use an AniList API client of your own.", { class: "short", placeholder: "13985" }),
    ],
    heading("Alerts"),
    make.onOff("notify", "newEpisodes", "New episodes", "For anime you're watching. On the desktop of the computer Sabiko runs on too."),
    make.onOff("notify", "downloads", "Episodes ready to watch", "When a download finishes or new episodes reach your library."),
    make.onOff("ui", "muteNotices", "Mute pop-ups", "Alerts wait in the bell, and only what goes wrong shows. Also in the account's menu."),
  ];
}

/** `about` has other words a section is looked for by. */
export const SECTIONS = [
  { id: "library", name: "Library", about: "scan files", show: library },
  { id: "playback", name: "Playback", about: "player video", show: playback },
  { id: "online", name: "Watching online", about: "streaming ani-cli", show: online },
  { id: "downloads", name: "Downloads", show: downloads },
  { id: "torrents", name: "Torrents", about: "qbittorrent transmission nyaa rss", show: torrents },
  { id: "manga", name: "Manga", about: "reader", show: manga },
  { id: "extensions", name: "Extensions", about: "marketplace plugins", show: extensions },
  { id: "look", name: "Appearance", about: "ui look", show: appearance },
  { id: "desktop", name: "Desktop app", about: "programs install", show: desktop, isHere: true, isComputers: true },
  { id: "network", name: "Network", about: "web page browser phone tv transcoding ffmpeg", show: network, isComputers: true },
  { id: "devices", name: "Devices", about: "other computers tv sharing share library wake upload parental controls pin hub sync keep awake", show: devices },
  { id: "account", name: "Account", about: "anilist login notifications alerts", show: account },
  { id: "data", name: "Data", about: "backup cache logs", show: data },
  { id: "updates", name: "Updates", about: "version about beta", show: updates },
];
