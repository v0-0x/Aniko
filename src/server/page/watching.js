// The settings about watching: how episodes play and count, mpv, what's
// converted for browsers, and Discord.

import { api, el, fill } from "./ui.js";
import { alsoFoundBy, group, line, pickOf } from "./settingparts.js";
import { computer, there } from "./system.js";
import { app } from "./shell.js";

const LANGUAGES = [
  ["jpn,ja", "Japanese"], ["eng,en", "English"], ["spa,es", "Spanish"], ["por,pt", "Portuguese"], ["fre,fra,fr", "French"],
  ["ger,deu,de", "German"], ["ita,it", "Italian"], ["ara,ar", "Arabic"], ["rus,ru", "Russian"], ["", "File default"],
];

/** Where the window of Aniko plays. */
export const PLAYERS = [["here", "In-app player"], ["mpv", "mpv"]];

export function playback(make) {
  const { onOff, pick, now, share } = make;
  const language = (key, name) => {
    const codes = now("playback", key);
    // Those typed before there was a list stay.
    const own = LANGUAGES.some(([known]) => known === codes) ? [] : [[codes, codes]];
    return pick("playback", key, name, null, 176, LANGUAGES.concat(own));
  };
  const says = (percent) => `Count as watched at ${percent}%`;
  return [
    group(
      "Player",
      null,
      !app && pick("playback", "screen", "Default player for local files", "mpv opens in its own window. Other devices always use the in-app player.", 192, PLAYERS),
      onOff("playback", "resumePlayback", "Resume where I left off"),
      onOff("playback", "autoPlayNext", "Auto play next episode"),
      onOff("playback", "skipFiller", "Skip filler", "Up next goes past episodes MyAnimeList marks as filler"),
      onOff("playback", "skipIntroAniSkip", "Skip openings automatically", "Uses AniSkip timestamps"),
      onOff("playback", "skipOutroAniSkip", "Skip endings automatically"),
      onOff("playback", "skipRecapAniSkip", "Skip recaps and previews automatically", "Where AniSkip has them"),
      onOff("playback", "volumeBoost", "Volume up to 300%", "For quiet videos. It can sound bad."),
      onOff("playback", "stats", "Show playback details", "The size, the format and how much is loaded. Also with i."),
      !app && onOff("playback", "hardwareDecoding", "Hardware decoding", "In Aniko's window, the graphics card decodes the video. Turn it off if the picture is broken."),
    ),
    group(
      "Progress",
      null,
      onOff("playback", "autoUpdateProgress", "Update progress automatically", "Mark episodes as watched on AniList when you finish them"),
      share("playback", "completionThreshold", says, null, [50, 98, 1]),
    ),
    group(
      "Audio & subtitles",
      null,
      onOff("playback", "rememberTracks", "Remember my track choice per anime"),
      language("preferredAudioLang", "Preferred audio language"),
      language("preferredSubLang", "Preferred subtitle language"),
    ),
    subtitles(make),
  ];
}

/** How subtitles without a look of their own are shown, with a line of them. */
function subtitles(make) {
  const style = Object.assign({}, make.now("playback", "subtitles"));
  const shown = el("div.subtitle-sample", { "aria-hidden": "true" });
  const show = () => {
    shown.classList.toggle("raised", style.position === "raised");
    fill(shown, el("span", { class: `size-${style.size} on-${style.background}` }, "This is how subtitles look."));
  };
  const styled = (key, name, text, width, options) =>
    line(name, text, pickOf(width, options, style[key], (value) => {
      style[key] = value;
      show();
      make.change("playback", "subtitles", Object.assign({}, style));
    }));
  show();
  return group(
    "How subtitles look",
    "In the in-app player. Adjust timing with z and x while playing.",
    shown,
    styled("size", "Size", null, 160, [["s", "Small"], ["m", "Medium"], ["l", "Large"], ["xl", "Extra large"]]),
    styled("background", "Background", null, 192, [["none", "None (outlined text)"], ["box", "See-through box"], ["solid", "Solid box"]]),
    styled("position", "Position", "Raise them to clear a TV's edge or a video's own captions.", 160, [["bottom", "Bottom"], ["raised", "Higher up"]]),
  );
}

export function mpv({ isHere, onOff, typed }) {
  return group(
    "mpv",
    null,
    isHere && [
      line("Status", null, there("mpv", computer().then((found) => found.hasMpv))),
      typed("mpv", "path", "Executable", "Name or full path, like /usr/bin/mpv.", { placeholder: "mpv" }),
      typed("mpv", "extraArgs", "Extra arguments", "For example --profile=gpu-hq --hwdec=auto"),
    ],
    onOff("mpv", "fullscreen", "Start in fullscreen"),
  );
}

const PRESETS = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium"];

export function conversion({ isHere, all, now, pick, typed }) {
  const status = el("span.badges");
  if (isHere) {
    api("network").then(({ programs }) => {
      const sign = (name) => there(name, Promise.resolve(Boolean(programs[name])), programs[name]);
      fill(status, sign("ffmpeg"), sign("ffprobe"));
    }, () => {});
  }
  return [
    group(
      "In-app player",
      "Formats a browser can't play are converted with ffmpeg.",
      isHere && line("Status", null, status),
      pick("transcode", "mode", "Mode", null, 224, [["auto", "Automatic (recommended)"], ["direct", "Always direct play"], ["transcode", "Always transcode"]]),
      pick("transcode", "hwAccel", "Hardware acceleration", null, 224, all.hardware, true),
      isHere && now("transcode", "hwAccel") === "vaapi" && typed("transcode", "vaapiNode", "VA-API device", null, { placeholder: "/dev/dri/renderD128" }),
      pick("transcode", "preset", "x264 preset", "Faster presets use less CPU", 160, PRESETS.map((name) => [name, name])),
    ),
    isHere &&
      group(
        "Paths",
        null,
        typed("transcode", "ffmpegPath", "ffmpeg", null, { placeholder: "ffmpeg" }),
        typed("transcode", "ffprobePath", "ffprobe", null, { placeholder: "ffprobe" }),
      ),
  ];
}

export function discord({ isHere, onOff, typed }) {
  return group(
    "Rich presence",
    "Uses the Discord app on the computer Aniko runs on.",
    alsoFoundBy(onOff("discord", "richPresence", "Show what I'm watching"), "discord"),
    isHere && typed("discord", "clientId", "Discord application ID", "Create an application at discord.com/developers and paste its Application ID."),
  );
}
