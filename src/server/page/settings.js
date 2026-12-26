// The settings that make sense in a browser. Another device doesn't get those
// about how this computer is set up.

import {
  api, attempt, choices, el, field, fill, heading, select, state, tabs, toast, toggle, word,
} from "./ui.js";

export async function settings(root, params, asked) {
  const all = await api("settings");
  let { settings } = all;
  let tab = asked.get("tab") || "look";

  const change = async (section, key, value) => {
    const isDone = await attempt(async () => {
      settings = await api("settings", { [section]: { [key]: value } });
    });
    if (isDone) dispatchEvent(new Event("changed"));
    else show();
  };
  const line = (name, text, control) =>
    el("div.setting", null, el("div", null, el("strong", null, name), text && el("p", null, text)), control);
  const onOff = (section, key, name, text) =>
    line(name, text, toggle(settings[section][key], name, (value) => change(section, key, value)));
  const one = (section, key, name, text, options) =>
    line(name, text, choices(options, settings[section][key], (value) => change(section, key, value)));
  const pick = (section, key, name, text, options) =>
    line(name, text, select(options, settings[section][key], (value) => change(section, key, value)));
  const typed = (section, key, name, text, props, read) =>
    line(name, text, field(name, settings[section][key], (value) => change(section, key, read ? read(value) : value), props));
  const named = (list) => list.map((p) => [p.id, p.name]);

  const PAGES = {
    look: () => [
      pick("ui", "theme", "Theme", "For Sabiko's window too.", named(all.themes)),
      one("ui", "titleLanguage", "Titles", null, [["english", "English"], ["romaji", "Romaji"]]),
      one("ui", "cardSize", "Covers", null, [["sm", "Small"], ["md", "Medium"], ["lg", "Large"]]),
      onOff("ui", "blurUnwatched", "Hide what's not watched", "The pictures and names of episodes you haven't seen yet."),
      onOff("ui", "hideAdult", "Hide adult anime", "On Discover, in searches and on the schedule."),
      onOff("ui", "reducedMotion", "Less motion", "Nothing moves that doesn't have to."),
    ],
    playback: () => {
      const { subtitles } = settings.playback;
      const style = (key, value) => change("playback", "subtitles", Object.assign({}, subtitles, { [key]: value }));
      return [
        onOff("playback", "autoUpdateProgress", "Keep your list up to date", "Episodes count as watched once you've seen enough of them."),
        line("Counts as watched", "How much of an episode that is.", select(
          [50, 60, 70, 75, 80, 85, 90, 95].map((n) => [n, n + "%"]),
          Math.round(settings.playback.completionThreshold * 100),
          (value) => change("playback", "completionThreshold", value / 100),
        )),
        onOff("playback", "resumePlayback", "Resume where you stopped"),
        onOff("playback", "autoPlayNext", "Play the next episode by itself"),
        onOff("playback", "skipFiller", "Skip filler", "Go from one episode to the next that isn't filler."),
        onOff("playback", "skipIntroAniSkip", "Skip openings by themselves"),
        onOff("playback", "skipOutroAniSkip", "Skip endings by themselves"),
        onOff("playback", "skipRecapAniSkip", "Skip recaps and previews by themselves"),
        onOff("playback", "rememberTracks", "Remember audio and subtitles", "What you choose for an anime is used for its next episodes."),
        typed("playback", "preferredAudioLang", "Audio language", "Codes, the most wanted first.", { class: "narrow", placeholder: "jpn,ja" }),
        typed("playback", "preferredSubLang", "Subtitle language", "Codes, the most wanted first.", { class: "narrow", placeholder: "eng,en" }),
        onOff("playback", "volumeBoost", "Louder than the video is", "Up to 300%."),
        onOff("playback", "stats", "Show how it plays", "The size, the format and how much is loaded."),
        heading("Subtitles"),
        line("Size", null, choices([["s", "Small"], ["m", "Medium"], ["l", "Large"], ["xl", "Very large"]], subtitles.size, (v) => style("size", v))),
        line("Behind them", null, choices([["none", "Nothing"], ["box", "See-through"], ["solid", "Black"]], subtitles.background, (v) => style("background", v))),
        line("Position", null, choices([["bottom", "Bottom"], ["raised", "Raised"]], subtitles.position, (v) => style("position", v))),
      ];
    },
    online: () => [
      onOff("onlineStream", "enabled", "Watch online"),
      pick("onlineStream", "defaultProvider", "Provider", "Unless another is chosen for an anime.", named(all.onlineProviders)),
      one("aniCli", "defaultMode", "Language", null, [["sub", "Subtitled"], ["dub", "Dubbed"]]),
      one("aniCli", "quality", "Quality", null, [["best", "Best"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["worst", "Smallest"]]),
    ],
    torrents: () => [
      pick("torrent", "defaultProvider", "Provider", null, [["all", "All providers"]].concat(named(all.torrentProviders))),
      one("torrent", "preferredResolution", "Resolution", null, [["any", "Any"], ["2160", "2160p"], ["1080", "1080p"], ["720", "720p"]]),
      onOff("torrent", "createSubfolder", "A folder for each anime"),
      onOff("torrent", "autoDownloader", "Auto downloader", "New episodes by the rules in Sabiko's window."),
    ],
    manga: () => [
      onOff("manga", "enabled", "Manga", "Its page and its place on Home."),
      all.mangaProviders.length > 0 && pick("manga", "defaultProvider", "Provider", "Unless another is chosen for a manga.", [["", "The first"]].concat(named(all.mangaProviders))),
      one("manga", "readingMode", "Reading mode", "A chapter that comes in strips is always one long strip.", [["long-strip", "Long strip"], ["paged", "Single page"], ["double", "Two pages"]]),
      one("manga", "direction", "Reading direction", null, [["ltr", "Left to right"], ["rtl", "Right to left"]]),
    ],
    news: () => [
      onOff("notify", "newEpisodes", "New episodes", "Said on the computer Sabiko runs on."),
      onOff("notify", "downloads", "Downloads", "When one is done, or didn't work."),
    ],
    library: () => [
      onOff("library", "autoRefresh", "Notice new files", "The library is refreshed when something changes in its folders."),
      onOff("library", "refreshOnStartup", "Refresh when Sabiko starts"),
    ],
    network,
  };
  const names = [
    ["look", "Appearance"],
    ["playback", "Playback"],
    ["online", "Watching online"],
    ["torrents", "Torrents"],
    ["manga", "Manga"],
    ["library", "Library"],
    ["news", "Notifications"],
    ["network", "Network"],
  ];

  function network() {
    const { isHere } = state.app;
    const addresses = el("div.lines");
    const programs = el("p.programs");
    if (isHere) {
      api("network").then((found) => {
        const copy = (text) => async () => {
          if (navigator.clipboard && (await attempt(() => navigator.clipboard.writeText(text)))) toast("Copied");
        };
        const { allowLan } = settings.server;
        fill(
          addresses,
          allowLan && found.addresses.map((a) => el("div.line", null, el("a", { href: a }, a), word("copy", "Copy", copy(a)))),
          allowLan && !found.addresses.length && el("p", null, "This computer isn't on a network other devices could reach it on."),
          found.trouble && el("p.bad", null, found.trouble),
        );
        const { ffmpeg, ffprobe } = found.programs;
        fill(programs, `ffmpeg: ${ffmpeg || "not found"} · ffprobe: ${ffprobe || "not found"}`);
      }, () => {});
    }
    const hardware = [
      ["", "None"],
      ["vaapi", "VA-API (Intel, AMD)"],
      ["nvenc", "NVENC (Nvidia)"],
      ["qsv", "Quick Sync (Intel)"],
      ["amf", "AMF (AMD, on Windows)"],
      ["videotoolbox", "VideoToolbox (Mac)"],
      ["v4l2m2m", "V4L2 (Raspberry Pi)"],
    ];
    const presets = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium"];
    const speeds = ["Fastest", "Very fast", "Fast", "Balanced", "Better", "Best quality"];
    return [
      isHere && [
        onOff("server", "allowLan", "Other devices at home", "Phones, tablets and TVs on your network can open this page. Nobody on the internet can."),
        addresses,
        typed("server", "password", "Password", "Asked once per device. Not needed on this computer.", { type: "password", class: "narrow", autocomplete: "new-password", placeholder: "None" }),
        typed("server", "port", "Port", "This page moves there.", { type: "number", min: 1024, max: 65535, class: "short" }, Number),
        el("p", null, "This page itself is turned on and off in Sabiko's window, under Settings › Network."),
      ],
      heading("Converting videos"),
      el("p", null, "What a browser can't play is converted while it plays. It's done by ffmpeg on the computer Sabiko runs on."),
      isHere && programs,
      one("transcode", "mode", "When", null, [["auto", "When needed"], ["direct", "Never"], ["transcode", "Always"]]),
      pick("transcode", "hwAccel", "With the graphics card", "Faster, if the computer can.", hardware),
      pick("transcode", "preset", "Speed", "Slower ones look better, but need a fast computer.", presets.map((p, i) => [p, speeds[i]])),
      isHere && [
        settings.transcode.hwAccel === "vaapi" && typed("transcode", "vaapiNode", "VA-API device", null, { class: "narrow" }),
        typed("transcode", "ffmpegPath", "Where ffmpeg is", null, { class: "narrow" }),
        typed("transcode", "ffprobePath", "Where ffprobe is", null, { class: "narrow" }),
      ],
    ];
  }

  const show = () => {
    const choose = (chosen) => {
      tab = chosen;
      history.replaceState(null, "", "#/settings?tab=" + tab);
      dispatchEvent(new Event("moved"));
      show();
    };
    fill(
      root,
      el(
        "div.content.settings",
        null,
        el("h1", null, "Settings"),
        tabs(names, tab, choose),
        el("div.panel", null, (PAGES[tab] || PAGES.look)()),
        !state.app.isHere && el("p.note", null, "Folders, programs, accounts and the network are set up in Sabiko's window, on the computer it runs on."),
      ),
    );
  };
  show();
  return {};
}
