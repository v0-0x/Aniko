// The app's own player, mpv, in place of the browser's: it plays every kind of
// file as it is and draws the subtitles, on a surface behind the page.

import { api, later, query } from "./ui.js";
import { app } from "./shell.js";

/** How long to wait before the next try, in seconds. */
const WAITS = [1, 2, 4, 8, 15];

/** With this much left, the end came too early. */
const TOO_EARLY = 15;

/** How the settings' looks of plain subtitles are called by mpv. */
const SIZES = { s: 0.8, m: 1, l: 1.25, xl: 1.6 };
const GROUNDS = { none: "#00000000", box: "#99000000", solid: "#FF000000" };

let count = 0;

/** Says to the player what a `<video>` would, for the controls to be the same. */
function makeScreen(source) {
  const own = {
    paused: { get: () => source.isPaused },
    ended: { get: () => source.hasEnded },
    videoWidth: { get: () => source.width },
    videoHeight: { get: () => source.height },
    muted: {
      get: () => source.isMuted,
      set: (isMuted) => source.set("mute", (source.isMuted = isMuted)),
    },
    playbackRate: { set: (speed) => source.set("speed", (source.speed = speed)) },
    pause: { value: () => source.set("pause", true) },
  };
  return Object.defineProperties(document.createElement("div"), own);
}

/** The same as a `Source` (source.js), played by the app. */
export class Native {
  constructor(info, on) {
    Object.assign(this, { info, on });
    this.isNative = true;
    this.isDirect = true;
    this.shown = "direct";
    this.isPaused = false;
    this.isMuted = false;
    this.speed = 1;
    this.volume = 100;
    this.place = 0;
    this.placeAt = 0;
    this.length = info.duration || 0;
    this.loaded = 0;
    this.waits = {};
    this.audio = 0;
    this.sub = null;
    this.tries = 0;
    this.video = makeScreen(this);
    this.hear = (e) => e.detail.id === this.id && this.heard(e.detail);
    addEventListener("native-video", this.hear);
    this.tellTracks = later(() => this.chooseTracks(), 200);
    document.documentElement.classList.add("native");
  }

  path(what, asked) {
    return `video/${this.info.key}/${what}` + query(asked || {});
  }

  ask(what, more) {
    if (this.id) app.video(JSON.stringify(Object.assign({ do: what, id: this.id }, more)));
  }

  set(name, value) {
    const text = typeof value === "boolean" ? (value ? "yes" : "no") : String(value);
    this.ask("set", { name, value: text });
  }

  fire(name) {
    this.video.dispatchEvent(new Event(name));
  }

  /** It's told four times a second where it is: this goes on from there. */
  get at() {
    if (this.wanted != null) return this.wanted;
    if (this.isPaused || this.isWaiting) return this.place;
    const at = this.place + ((performance.now() - this.placeAt) / 1000) * this.speed;
    return this.length ? Math.min(at, this.length) : at;
  }

  get duration() {
    return this.length;
  }

  // --- what's asked of it -----------------------------------------------------

  load(at) {
    clearTimeout(this.again);
    this.id = count += 1;
    this.wanted = at;
    this.isLoaded = false;
    this.hasEnded = false;
    this.isPaused = false;
    this.wait("start", true);
    this.ask("open", { path: "/api/" + this.path("file"), at });
    this.set("mute", this.isMuted);
    this.set("volume", this.volume);
    this.set("speed", this.speed);
    this.on.change();
  }

  play() {
    if (this.hasEnded) this.load(0);
    else this.set("pause", false);
  }

  seek(to) {
    const end = this.length ? this.length - 0.5 : to;
    const at = Math.max(0, Math.min(to, end));
    if (this.hasEnded) return this.load(at);
    this.wanted = at;
    if (this.isLoaded) this.ask("seek", { at });
    return undefined;
  }

  setVolume(volume) {
    this.volume = volume;
    this.set("volume", volume);
  }

  setAudio(index) {
    this.audio = index;
    this.set("aid", index + 1);
  }

  setSub(id) {
    this.sub = id;
    this.set("sid", id || "no");
  }

  setDelay(seconds) {
    this.set("sub-delay", seconds);
  }

  /** How subtitles look that don't say so themselves. */
  setLook({ size, background, position }) {
    this.set("sub-scale", SIZES[size] || 1);
    this.set("sub-pos", position === "raised" ? 90 : 100);
    this.set("sub-border-style", background === "none" ? "outline-and-shadow" : "background-box");
    this.set("sub-back-color", GROUNDS[background] || GROUNDS.none);
  }

  /** Adds subtitles that aren't in the video. */
  addSubs() {
    this.info.others.forEach(({ id, label, lang, isStyled }) => {
      const path = "/api/" + this.path("subtitles/" + id, isStyled ? { styled: 1 } : {});
      this.ask("subtitles", { path, title: label, lang });
    });
  }

  /** What there is only shows once it plays: the server chooses from it. */
  async chooseTracks() {
    if (!this.isLoaded || !this.found) return;
    const mine = this.id;
    const chosen = await api(this.path("tracks"), this.found).catch(() => null);
    if (!chosen || mine !== this.id) return;
    // By hand is by hand.
    if (!this.hasChosen) {
      this.hasChosen = true;
      if (chosen.audio) this.setAudio(chosen.audio - 1);
      this.setSub(chosen.sub);
    }
    this.on.tracks(chosen.tracks);
  }

  // --- what it says ------------------------------------------------------------

  wait(why, isWaiting) {
    this.waits[why] = isWaiting;
    const isAny = Object.keys(this.waits).some((name) => this.waits[name]);
    if (isAny === this.isWaiting) return;
    // It's still where it was when it stopped.
    if (isAny && this.wanted == null) this.place = this.at;
    this.isWaiting = isAny;
    this.placeAt = performance.now();
    this.on.wait(isAny);
  }

  heard({ name, value }) {
    const isNumber = typeof value === "number";
    switch (name) {
      case "loaded":
        this.isLoaded = true;
        this.tries = 0;
        this.wanted = null;
        this.wait("start", false);
        this.addSubs();
        this.tellTracks();
        this.fire("loadedmetadata");
        break;
      case "failed":
        this.failed(value);
        break;
      case "ended":
        this.ended();
        break;
      case "track-list":
        this.found = JSON.parse(value || "[]");
        this.tellTracks();
        break;
      case "time-pos":
        if (!isNumber || !this.isLoaded) break;
        this.place = value;
        this.placeAt = performance.now();
        break;
      case "duration":
        if (isNumber) this.length = value;
        break;
      case "demuxer-cache-time":
        if (isNumber) this.loaded = value;
        break;
      case "pause":
        if (value === this.isPaused) break;
        this.place = this.at;
        this.placeAt = performance.now();
        this.isPaused = value;
        this.fire(value ? "pause" : "play");
        break;
      case "paused-for-cache":
        this.wait("cache", value === true);
        break;
      case "seeking":
        this.wait("seek", value === true);
        if (value === false && this.isLoaded) this.wanted = null;
        break;
      case "dwidth":
        this.width = value || 0;
        break;
      case "dheight":
        this.height = value || 0;
        this.fire("resize");
        break;
      default:
        break;
    }
    this.on.change();
  }

  retry(error) {
    const wait = WAITS[this.tries];
    const at = this.at;
    this.tries += 1;
    if (!wait) return this.on.fail(error);
    this.wait("start", true);
    this.again = setTimeout(() => this.load(at), wait * 1000);
    return undefined;
  }

  /** mpv only knows that it couldn't: the server can say why. */
  async failed(reason) {
    const mine = this.id;
    const answer = await fetch("/api/" + this.path("file"), { headers: { Range: "bytes=0-0" } }).catch(() => null);
    if (mine !== this.id) return;
    if (!answer) return this.retry(new Error("Sabiko doesn't answer."));
    if (answer.ok) return this.on.fail(new Error("This video can't be played. " + reason));
    const said = await answer.json().catch(() => ({}));
    const error = new Error(said.error || "The video can't be reached.");
    return answer.status === 410 ? this.on.fail(error) : this.retry(error);
  }

  ended() {
    const left = this.length - this.at;
    if (this.length > 0 && left > TOO_EARLY) return this.retry(new Error("The video ended early."));
    this.hasEnded = true;
    this.isPaused = true;
    this.place = this.length;
    this.on.change();
    return this.on.end();
  }

  /** What's shown of how it plays. */
  facts() {
    const facts = JSON.parse(app.videoFacts());
    const number = (name) => Number(facts[name]) || 0;
    const dropped = number("frame-drop-count") + number("decoder-frame-drop-count");
    const decoder = facts["hwdec-current"];
    return [
      `${facts["video-codec"] || "No picture"}, ${facts["audio-codec-name"] || "no sound"}`,
      decoder && decoder !== "no" ? `Decoded by the device (${decoder})` : "Decoded by the processor",
      `Shown ${this.width}×${this.height}, at ${this.speed}×`,
      number("video-bitrate") > 0 && `${(number("video-bitrate") / 1e6).toFixed(1)} Mbit/s`,
      `Loaded ${number("demuxer-cache-duration").toFixed(0)} s ahead`,
      `${dropped} frames dropped`,
    ];
  }

  close() {
    clearTimeout(this.again);
    this.ask("close");
    this.id = null;
    removeEventListener("native-video", this.hear);
    document.documentElement.classList.remove("native");
  }
}
