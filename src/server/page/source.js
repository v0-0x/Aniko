// How a video gets to this browser: as it is, packed anew, or converted. One
// that's converted starts where it's asked for, so its times are its own.

import { Refused, api, query } from "./ui.js";

const ua = navigator.userAgent;
// iPads say they're Macs; touch gives them away.
const isAppleMobile = /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
const isChromium = /Chrome\/|Chromium\//.test(ua) && !isAppleMobile;
/** Safari only plays what it can ask for in parts. */
const needsParts = isAppleMobile || (/AppleWebKit\//.test(ua) && !isChromium);

const FORMATS = [
  ["h264-10", "avc1.6E0028"],
  ["hevc", "hvc1.1.6.L120.90"],
  ["hevc-10", "hvc1.2.4.L120.90"],
  ["av1", "av01.0.08M.08"],
  ["av1-10", "av01.0.08M.10"],
  ["vp9", "vp09.00.40.08"],
  ["vp9-10", "vp09.02.40.10"],
];

/** Formats this device said it plays, and then showed nothing of until they
 * were converted. */
export const unseen = {
  get: () => JSON.parse(localStorage.getItem("unseen-formats") || "[]"),
  add: (format) => localStorage.setItem("unseen-formats", JSON.stringify(unseen.get().concat(format))),
  forget: () => localStorage.removeItem("unseen-formats"),
};

export const inSoftware = {
  get: () => localStorage.getItem("convert-in-software") === "1",
  set: (isOn) => localStorage.setItem("convert-in-software", isOn ? "1" : "0"),
};

// They were set by videos that failed for other reasons too.
["no-picture", "software-video"].forEach((name) => localStorage.removeItem(name));

/** What this browser plays, for the server to know what to convert. */
export function caps() {
  const video = document.createElement("video");
  const isAndroid = /Android/.test(ua);
  const can = ([name, codec]) =>
    // Android says so of 10-bit H.264, and only plays its sound.
    !(isAndroid && name === "h264-10") &&
    !unseen.get().includes(name) &&
    video.canPlayType(`video/mp4; codecs="${codec}"`) !== "";
  const names = ["h264"].concat(FORMATS.filter(can).map(([name]) => name));
  if (isChromium && !isAndroid) names.push("mkv");
  return names.join(",");
}

/** How much further on it's looked for a place to start, in seconds. */
const STEP = 4;

/** How long to wait before the next try, in seconds. */
const WAITS = [1, 2, 4, 8, 15];

/**
 * What a `<video>` plays. `info` is what the server says of the video, and
 * `on.change`, `on.wait` and `on.fail` hear how it goes.
 */
export class Source {
  constructor(video, info, on) {
    Object.assign(this, { video, info, on });
    this.audio = info.audio ? info.audio - 1 : 0;
    this.burn = null;
    /** What the server is asked for, once the first way didn't work. */
    this.method = null;
    /** Whether all of it is to be converted, and whether it is now. */
    this.isFull = false;
    this.isConverted = false;
    this.isDirect = this.playsDirectly();
    this.isSoftware = inSoftware.get();
    /** What's only known for other videos once it's seen to help this one. */
    this.guess = {};
    /** The way it last played. */
    this.worked = this.way;
    /** Whether it's to stay paused when it's loaded again. */
    this.isPaused = false;
    /** Where in the video what's played now starts. */
    this.base = 0;
    this.length = info.duration || 0;
    this.shown = info.method;
    this.tries = 0;
    this.turn = 0;
    this.parts = null;
    this.client = Math.random().toString(36).slice(2) + Date.now().toString(36);
    this.listeners = {
      error: () => this.failed(),
      ended: () => this.ended(),
      // It's paused by an error too: that's not to stay.
      pause: () => (this.isPaused = !this.video.error),
      play: () => (this.isPaused = false),
      playing: () => {
        this.worked = this.way;
        this.watch();
      },
    };
    Object.keys(this.listeners).forEach((name) => video.addEventListener(name, this.listeners[name]));
  }

  /** How it's played now. */
  get way() {
    const { isDirect, method, isFull, isSoftware } = this;
    return { isDirect, method, isFull, isSoftware };
  }

  path(what, asked) {
    return `video/${this.info.key}/${what}` + query(asked || {});
  }

  playsDirectly() {
    const { from, method } = this.info;
    if (from === "list") return this.video.canPlayType("application/vnd.apple.mpegurl") !== "";
    return from === "web" || method === "direct";
  }

  get at() {
    return this.wanted == null ? this.base + (this.video.currentTime || 0) : this.wanted;
  }

  get duration() {
    const own = this.video.duration;
    return this.isDirect && Number.isFinite(own) && own > 0 ? own : this.length;
  }

  /** The part that's loaded around where it plays: its end. */
  get loaded() {
    const { buffered, currentTime } = this.video;
    for (let i = 0; i < buffered.length; i += 1) {
      if (buffered.start(i) <= currentTime + 0.5 && buffered.end(i) >= currentTime) return this.base + buffered.end(i);
    }
    return this.at;
  }

  /**
   * Plays from `at` seconds. What's copied only starts at some places before:
   * going on from `before`, it has to be one after that.
   */
  async load(at, before) {
    const mine = (this.turn += 1);
    const isPaused = this.isPaused && !this.video.ended;
    this.wanted = at;
    clearTimeout(this.again);
    clearTimeout(this.watching);
    this.on.wait(true);
    if (this.isDirect) {
      this.base = 0;
      this.shown = "direct";
      this.isConverted = false;
      this.video.src = "/api/" + this.path("file");
      this.whenReady(mine, () => {
        if (at > 0) this.video.currentTime = at;
      });
    } else {
      const asked = { at, audio: this.audio, burn: this.burn, caps: caps(), method: this.method, full: this.isFull };
      try {
        const start = needsParts ? await this.openParts(asked, mine) : await this.openStream(asked, before);
        if (mine !== this.turn) return;
        this.base = start.start;
        this.shown = start.method;
        this.isConverted = start.full;
        this.length = start.duration || this.length;
        this.video.src = start.address;
        this.whenReady(mine, () => {
          const ahead = at - start.start;
          if (ahead > 0.3 && this.canSeek(ahead)) this.video.currentTime = ahead;
        });
      } catch (e) {
        if (mine !== this.turn) return;
        if (e instanceof Refused && e.status === 0) this.retry(e);
        else this.on.fail(e);
        return;
      }
    }
    if (!isPaused) this.play();
    this.on.change();
  }

  /** Loads it once more, the way it last played. */
  reload(at) {
    Object.assign(this, this.worked, { tries: 0, guess: {} });
    this.isDirect = this.isDirect && this.burn == null && this.audio === 0;
    return this.load(at);
  }

  play() {
    const started = this.video.play();
    // Not before a click, in some browsers: the button is there for that.
    if (started) started.catch(() => this.on.change());
  }

  whenReady(mine, act) {
    const ready = () => {
      this.video.removeEventListener("loadedmetadata", ready);
      if (mine !== this.turn) return;
      act();
      this.wanted = null;
      this.on.change();
    };
    this.video.addEventListener("loadedmetadata", ready);
  }

  /** Whether it can go there without being asked for again. */
  canSeek(own) {
    const { seekable } = this.video;
    return seekable.length > 0 && own >= seekable.start(0) && own < seekable.end(seekable.length - 1) - 0.5;
  }

  async openStream(asked, before) {
    if (this.isSoftware) asked.software = 1;
    asked.full = asked.full ? 1 : null;
    let start = await api(this.path("start", asked));
    while (before != null && start.start <= before + 1 && asked.at < start.duration - STEP) {
      asked.at += STEP;
      start = await api(this.path("start", asked));
    }
    // The server says how it's to be; it may have had to choose again.
    Object.assign(asked, { at: start.start, method: start.method, full: start.full ? 1 : null });
    return Object.assign({ address: "/api/" + this.path("stream", asked) }, start);
  }

  async openParts(asked, mine) {
    this.closeParts();
    const how = Object.assign({}, asked, { client: this.client, software: this.isSoftware });
    const parts = await api(this.path("parts"), how);
    if (mine !== this.turn) {
      api(this.path("parts/" + parts.id), undefined, "DELETE").catch(() => {});
    } else {
      this.parts = parts.id;
    }
    return parts;
  }

  closeParts() {
    if (!this.parts) return;
    // Also while the page is closed.
    const headers = { "Content-Type": "application/json" };
    fetch("/api/" + this.path("parts/" + this.parts), { method: "DELETE", keepalive: true, headers }).catch(() => {});
    this.parts = null;
  }

  seek(to) {
    const end = this.duration ? this.duration - 0.5 : to;
    const at = Math.max(0, Math.min(to, end));
    if (this.isDirect) {
      if (this.wanted == null) this.video.currentTime = at;
      else this.load(at);
      return;
    }
    if (this.wanted == null && this.canSeek(at - this.base)) {
      const isBack = this.parts && at < this.at;
      this.video.currentTime = at - this.base;
      if (isBack) this.checkParts(at);
      return;
    }
    // Holding a key asks for many places: only the last one is converted.
    if (this.wanted == null) this.from = this.at;
    const before = at > this.from ? this.from : null;
    this.wanted = at;
    this.on.wait(true);
    clearTimeout(this.again);
    this.again = setTimeout(() => this.load(at, before), 300);
  }

  /** Of a long video, the first parts go: it's started anew from there then. */
  async checkParts(at) {
    const mine = this.turn;
    const first = await api(this.path("parts/" + this.parts)).catch(() => 0);
    if (mine === this.turn && at - this.base < first) this.load(at);
  }

  setAudio(index) {
    this.audio = index;
    this.isDirect = false;
    this.load(this.at);
  }

  setBurn(index) {
    if (index === this.burn) return;
    this.burn = index;
    this.isDirect = index == null && this.method == null && this.audio === 0 && this.playsDirectly();
    this.load(this.at);
  }

  setSoftware(isOn) {
    inSoftware.set(isOn);
    this.isSoftware = isOn;
    this.guess = {};
    this.isDirect = this.isDirect && !isOn;
    this.load(this.at);
  }

  // --- what goes wrong ---

  /** Tries the next way: packed anew, then converted, then by the processor. */
  nextWay() {
    if (this.isDirect) {
      this.isDirect = false;
      this.method = this.info.method === "direct" ? "remux" : null;
      return true;
    }
    if (!this.isConverted) {
      this.method = "transcode";
      this.isFull = true;
      return true;
    }
    if (this.isSoftware) return false;
    this.isSoftware = true;
    this.guess = { isSoftware: true };
    return true;
  }

  /** Converts it all, for a video that plays but not right. */
  convert() {
    const { at } = this;
    this.isDirect = false;
    this.method = "transcode";
    this.isFull = true;
    this.load(at);
  }

  failed() {
    const error = this.video.error;
    if (!error || !this.video.getAttribute("src")) return;
    const at = this.at;
    // The connection went, or a computer that slept: the same way again.
    if (error.code === MediaError.MEDIA_ERR_NETWORK) {
      this.retry(new Error("The video stopped coming."));
    } else if (this.nextWay()) {
      this.load(at);
    } else {
      this.on.fail(new Error("This browser can't play the video, not even converted."));
    }
  }

  retry(error) {
    const wait = WAITS[this.tries];
    const at = this.at;
    this.tries += 1;
    if (!wait) return this.on.fail(error);
    this.on.wait(true);
    this.again = setTimeout(() => this.load(at), wait * 1000);
    return undefined;
  }

  ended() {
    const left = this.duration - this.at;
    // The conversion ended early: that isn't the end.
    if (!this.isDirect && this.duration > 0 && left > 15 && this.tries < WAITS.length) {
      this.retry(new Error("The video ended early."));
      return;
    }
    this.on.end();
  }

  /** Looks whether there's a picture, a while after it started. */
  watch() {
    clearTimeout(this.watching);
    const mine = this.turn;
    const start = this.video.currentTime;
    this.watching = setTimeout(() => {
      if (mine !== this.turn || this.video.paused || document.hidden) return;
      if (this.video.currentTime - start < 2) return;
      this.tries = 0;
      const quality = this.video.getVideoPlaybackQuality ? this.video.getVideoPlaybackQuality() : null;
      const hasNone = !this.video.videoWidth || (quality && quality.totalVideoFrames === 0);
      if (!hasNone && !isGrey(this.video)) return void this.learn();
      if (!hasNone && this.isDirect) return;
      const at = this.at;
      const format = this.info.video && this.info.video.format;
      if (!this.isConverted && format && format !== "h264") {
        this.guess = { unseen: format };
        this.isFull = true;
        this.isDirect = false;
        this.method = "transcode";
        this.load(at);
      } else {
        // It's as grey converted.
        this.guess = {};
        if (this.nextWay()) this.load(at);
      }
    }, 4000);
  }

  /** There's a picture: what brought it helps the next videos too. */
  learn() {
    const { unseen: format, isSoftware } = this.guess;
    if (format) unseen.add(format);
    if (isSoftware) inSoftware.set(true);
    this.guess = {};
  }

  close() {
    this.turn += 1;
    clearTimeout(this.again);
    clearTimeout(this.watching);
    Object.keys(this.listeners).forEach((name) => this.video.removeEventListener(name, this.listeners[name]));
    this.closeParts();
    this.video.removeAttribute("src");
    this.video.load();
  }
}

/** Whether a video shows one flat grey: what a decoder has without a start. */
function isGrey(video) {
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [32, 18];
  const paint = canvas.getContext("2d");
  paint.drawImage(video, 0, 0, 32, 18);
  const pixels = paint.getImageData(0, 0, 32, 18).data;
  const first = pixels[0];
  if (first < 60 || first > 200) return false;
  for (let i = 0; i < pixels.length; i += 1) {
    if (i % 4 !== 3 && Math.abs(pixels[i] - first) > 8) return false;
  }
  return true;
}
