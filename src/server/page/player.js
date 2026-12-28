// The player: what's over the video, its keys, and what comes after it.

import {
  api, attempt, clock, closeAll, el, fill, filled, filledIcon, icon, iconButton, later, menu, picture,
  plural, query, state, toast, topmost, word,
} from "./ui.js";
import { Plain, Styled, loadFonts, readAss, readVtt } from "./ass.js";
import { move } from "./remote.js";
import { Source, caps, unseen } from "./source.js";
import { Native } from "./native.js";
import { app, ownPlayer } from "./shell.js";
import { canPlayOutside, opening } from "./outside.js";
import { keep } from "./unsent.js";
import { openEpisodes } from "./playerepisodes.js";
import { SeekBar } from "./seekbar.js";
import { keepTorrent, torrentOf } from "./torrents.js";

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
/** Those there's a button for. */
const USUAL_SPEEDS = [0.75, 1, 1.25, 1.5, 2];

/** Whether it's used with a finger: what's pressed is larger then, and in
 * the middle. */
const isTouched = () => !state.isTv && (Boolean(app) || matchMedia("(pointer: coarse)").matches);

/** What can be played here: anything by the app's player. */
const playable = () => (ownPlayer.isOn() ? "native" : caps());

/** What's to be played, from the page's address. */
function wantedOf([kind, first, second, provider, mode]) {
  const [id, episode] = [Number(first), Number(second)];
  switch (kind) {
    case "file": return { kind, path: first };
    case "listed": return { kind, playlist: first, index: episode };
    case "online": return { kind, id, episode, provider, mode };
    case "torrent": {
      const torrent = torrentOf(id);
      if (!torrent) throw new Error("Choose the torrent again on the anime's page.");
      return Object.assign({ kind, id, episode }, torrent);
    }
    default: return { kind: "episode", id, episode };
  }
}

function addressOf(play) {
  if (play.kind === "torrent") keepTorrent(play.id, { result: play.result, episodes: play.episodes });
  const parts = {
    file: [play.path],
    listed: [play.playlist, play.index],
    online: [play.id, play.episode, play.provider, play.mode],
  }[play.kind] || [play.id, play.episode];
  return `#/play/${play.kind}/${parts.map(encodeURIComponent).join("/")}`;
}

/** The next one takes this one's place: going back leaves the player. */
function goTo(play, start) {
  const screen = new URLSearchParams(location.hash.split("?")[1]).get("screen");
  location.replace(addressOf(play) + query({ start, screen }));
}

/** The sign for 10 seconds on or back, with its 10. */
const ten = (symbol) => el("span.ten", null, icon(symbol));

/** Small buttons in a menu that stay when they're pressed: `[[label, act, isOn], …]`. */
function cells(all) {
  const box = el("div.cells");
  all.forEach(([label, act, isOn]) => {
    const button = el("button", { type: "button", class: isOn ? "on" : "" }, label);
    button.addEventListener("click", () => {
      if (isOn !== undefined) Array.from(box.children).forEach((one) => one.classList.toggle("on", one === button));
      act();
    });
    box.append(button);
  });
  return box;
}

export async function player(root, params, asked) {
  const wanted = wantedOf(params);
  const text = wanted.kind === "torrent" ? "Getting the video from other people. That may take a minute." : null;
  fill(root, el("div.player.on-dark.active.waiting", null, el("header", null, iconButton("back", "Back", () => history.back())), el("div.middle", null, el("i.spinner.big"), text && el("p", null, text))));
  const start = asked.get("start") ? Number(asked.get("start")) : null;
  const info = await api("play", { play: wanted, caps: playable(), start, screen: app ? "here" : asked.get("screen") });
  if (info.isOutside) opening();
  if (!root.isConnected) return {};
  if (info.isOutside) {
    // There's nothing to see here, and nothing to go back to from a link.
    if (history.state.behind > 0) history.back();
    else location.replace("#/");
    return {};
  }
  let theater = null;
  /** Another source of the same is another video. */
  const show = (info) => {
    const speed = theater ? theater.speed : 1;
    if (theater) theater.close();
    fill(root);
    theater = new Theater(root, info, wanted, show);
    theater.speed = speed;
  };
  show(info);
  return { leave: () => theater.close() };
}

class Theater {
  constructor(root, info, wanted, change) {
    Object.assign(this, { root, info, wanted, change });
    this.settings = state.app.playback;
    this.skips = [];
    this.skipped = new Set();
    this.subtitles = null;
    this.delay = info.delay;
    this.sub = null;
    this.ownFiles = [];
    this.hasEnded = false;
    this.isShut = false;
    this.speed = 1;
    const on = {
      change: () => this.update(),
      wait: (isWaiting) => this.wait(isWaiting),
      fail: (e) => this.fail(e),
      end: () => this.end(),
      tracks: (tracks, sub) => this.takeTracks(tracks, sub),
    };
    const native = ownPlayer.isOn() && new Native(info, on);
    this.isNative = Boolean(native);
    this.video = native ? native.video : el("video", { playsinline: true, preload: "auto" });
    this.build();
    this.source = native || new Source(this.video, info, on);
    this.listen();
    this.setVolume(Number(localStorage.getItem("volume") || 100), localStorage.getItem("muted") === "1");
    this.start();
  }

  async start() {
    const { info } = this;
    const at = info.start || 0;
    // The app's player says what's in the video once it's open.
    const chosen = !this.isNative && info.tracks.find((t) => t.kind === "sub" && t.id === info.sub);
    if (this.isNative) {
      this.source.setLook(this.settings.subtitles);
      this.source.setDelay(this.delay);
    }
    // Drawn on the picture, they're a part of how it's converted.
    if (chosen && chosen.isPicture) {
      this.source.burn = this.subIndex(chosen);
      this.source.isDirect = false;
    }
    this.source.load(at);
    if (chosen) this.setSub(chosen, true);
    if (at > 0 && !info.isChanged) this.sayResumed(at);
    if (this.settings.stats) this.showStats(true);
    this.beat = setInterval(() => this.report(false), 5000);
    this.frame = requestAnimationFrame(() => this.draw());
    this.show();
  }

  // --- what there is ---------------------------------------------------------------

  build() {
    const { info } = this;
    this.subBox = el("div.subs");
    this.said = el("p");
    this.time = el("span.time");
    this.playButton = iconButton("pause", "Pause (k)", () => this.toggle(), { class: "play" });
    this.bigPlay = iconButton("pause", "Pause", () => this.toggle(), { class: "huge", tabindex: "-1" });
    this.seekBar = new SeekBar(
      {
        at: () => (this.source ? this.source.at : 0),
        duration: () => (this.source ? this.source.duration : 0),
        loaded: () => (this.source ? this.source.loaded : 0),
        thumb: (at) => info.from === "file" && !this.isNative && "/api/" + this.source.path("thumb", { at }),
      },
      (to) => this.seek(to),
      () => {
        this.show();
        this.update();
      },
    );
    const { next } = info;
    const title = info.media ? info.media.title : info.title;
    const detail = info.media ? [`Episode ${info.episode}`, info.title].filter((t) => t && t !== title).join(" · ") : null;
    this.volume = el("input", { type: "range", min: 0, max: this.settings.volumeBoost ? 300 : 100, "aria-label": "Volume", class: "volume" });
    this.volume.addEventListener("input", () => this.setVolume(Number(this.volume.value), false));
    // The keys go back to the player.
    this.volume.addEventListener("pointerup", () => this.volume.blur());
    this.muteButton = iconButton("volume", "Mute (m)", () => this.setVolume(null, !this.video.muted), { class: "mute" });
    // A TV has nothing else on its screen.
    this.fullButton = iconButton("fullscreen", "Full screen (f)", () => this.fullscreen(), { hidden: Boolean(app && state.isTv) });
    const can = this.video;
    const hasPip = !app && (document.pictureInPictureEnabled || can.webkitSupportsPresentationMode);
    this.subButton = iconButton("subtitles", "Subtitles", (e) => this.chooseTracks(e.currentTarget));
    this.episodesButton = info.media && iconButton("playlist", "Episodes (e)", () => this.turnEpisodes(), { class: "episodes-button" });
    const step = (symbol, label, by, props) => {
      const button = iconButton(symbol, label, () => this.step(by), props);
      fill(button, ten(symbol));
      return button;
    };
    this.top = el(
      "header",
      null,
      iconButton("back", "Close player (q)", () => this.back()),
      el("div", null, el("strong", null, title), detail && el("small", null, detail)),
    );
    this.bottom = el(
      "footer",
      null,
      this.seekBar.node,
      el(
        "div",
        null,
        this.playButton,
        step("backward", "Back 10s (j)", -10, { class: "by-ten" }),
        step("forward", "Forward 10s (l)", 10, { class: "by-ten" }),
        next && iconButton("next", `Next: ${next.title} (n)`, () => goTo(next.play)),
        this.muteButton,
        this.volume,
        this.time,
        el("span.grow"),
        this.episodesButton,
        this.subButton,
        iconButton("filter", "Settings", (e) => this.showOptions(e.currentTarget)),
        hasPip && iconButton("picture", "Picture in picture", () => this.pip()),
        this.fullButton,
      ),
    );
    this.offers = el("div.offers");
    this.stats = el("pre.stats", { hidden: true });
    this.middle = el("div.middle", null, el("i.spinner.big"), this.said);
    this.thumbs = el(
      "div.thumbs",
      null,
      step("backward", "Back 10s", -10, { tabindex: "-1" }),
      this.bigPlay,
      step("forward", "Forward 10s", 10, { tabindex: "-1" }),
    );
    this.box = el(
      "div.player.on-dark.active",
      { class: isTouched() ? "touched" : "" },
      this.video,
      this.subBox,
      this.middle,
      this.stats,
      this.top,
      this.thumbs,
      this.bottom,
      this.offers,
    );
    fill(this.root, this.box);
    document.title = [title, detail].filter(Boolean).join(" · ");
  }

  // --- how it goes --------------------------------------------------------------------------

  update() {
    if (!this.source || this.isShut) return;
    const { source, video } = this;
    const at = this.seekBar.at();
    const { duration } = source;
    if (duration !== this.length) {
      this.length = duration;
      this.seekBar.cut();
    } else this.seekBar.update();
    fill(this.time, clock(at), el("span", null, ` / ${clock(duration)}`));
    const symbol = video.paused ? "play" : "pause";
    [this.playButton, this.bigPlay].forEach((button) => {
      if (button.dataset.shows === symbol) return;
      button.dataset.shows = symbol;
      const label = symbol === "play" ? "Play" : "Pause";
      button.setAttribute("aria-label", label);
      button.title = `${label} (k)`;
      fill(button, filledIcon(symbol));
    });
    this.box.classList.toggle("paused", video.paused);
    if (duration > 0 && !this.askedSkips) this.findSkips(duration);
    this.offer(at, duration);
  }

  /** Subtitles go with the picture, and nothing else needs to. */
  draw() {
    if (this.isShut) return;
    if (this.subtitles) this.subtitles.draw(this.source.at - this.delay);
    this.frame = requestAnimationFrame(() => this.draw());
  }

  wait(isWaiting) {
    clearTimeout(this.waiting);
    this.box.classList.toggle("waiting", isWaiting);
    if (isWaiting) this.waiting = setTimeout(() => this.sayWaiting(), 6000);
    else this.say(null);
  }

  /** Why it takes long. */
  async sayWaiting() {
    if (this.info.from === "torrent") {
      const how = await api(this.source.path("torrent")).catch(() => null);
      const facts = how && [plural(how.peers, "peer"), `${(how.speed / 1048576).toFixed(1)} MB/s`, `${Math.floor(how.progress * 100)}% here`];
      this.say(facts ? `Torrent · ${facts.join(" · ")}` : "Connecting to the torrent's peers…");
      this.waiting = setTimeout(() => this.sayWaiting(), 2000);
    } else {
      this.say("Still loading. The start of a conversion can take a while.");
    }
  }

  say(text) {
    this.said.textContent = text || "";
  }

  /** The same video, opened anew. */
  async reopen(start) {
    const caps = playable();
    const { source } = this.info;
    const info = await api("play", { play: this.wanted, caps, start, screen: "here" });
    if (source == null || info.source === source || source >= info.sources.length) return info;
    return api(`video/${info.key}/source`, { source, at: start, caps });
  }

  /** Goes on with it after Aniko forgot it: it was started anew since, or
   * has played many others. */
  async comeBack() {
    const { at } = this.source;
    this.cameBackAt = Date.now();
    this.info.key = (await this.reopen(at)).key;
    if (!this.isShut) this.source.reload(at);
  }

  /** Has it done about the video, which may have been forgotten. */
  async ask(what, body) {
    try {
      return await api(this.source.path(what), body);
    } catch (e) {
      if (e.status !== 410) throw e;
    }
    this.info.key = (await this.reopen(this.source.at)).key;
    return api(this.source.path(what), body);
  }

  /** Goes on from another of the places it can be watched from. */
  async choose(source) {
    const asked = { source, at: this.source.at, caps: playable() };
    try {
      const info = await this.ask("source", asked);
      if (!this.isShut) this.change(Object.assign(info, { isChanged: true }));
    } catch (e) {
      this.sayFailed(e);
    }
  }

  fail(error) {
    const { from, sources, source } = this.info;
    if (error.status === 410) {
      // Another device's torrent isn't taken back unasked.
      const isRecent = Date.now() - (this.cameBackAt || 0) < 30000;
      if (from === "torrent" || isRecent) return this.sayFailed(error);
      return this.comeBack().catch((e) => this.sayFailed(e));
    }
    const next = source == null ? null : sources[source + 1];
    if (next == null) return this.sayFailed(error);
    toast(`That source doesn't work. Trying ${next || "the next"}…`, true);
    return this.choose(source + 1);
  }

  sayFailed(error) {
    this.wait(false);
    this.box.classList.add("active", "failed");
    const again = () => {
      this.box.classList.remove("failed");
      this.failure.remove();
      this.wait(true);
      if (error.status === 410) this.comeBack().catch((e) => this.sayFailed(e));
      else this.source.reload(this.source.at);
    };
    const buttons = [
      word(null, "Close", () => this.back()),
      canPlayOutside() && word(null, "Open in mpv", () => this.goOutside()),
      filled(null, "Try again", again),
    ];
    if (this.failure) this.failure.remove();
    this.failure = el(
      "div.failure",
      null,
      el("div", null, el("h2", null, "Playback failed"), el("p", null, error.message), el("div.buttons", null, buttons)),
    );
    this.box.append(this.failure);
    this.failure.querySelector(".filled").focus();
  }

  sayResumed(at) {
    const over = el("button", { type: "button" }, icon("previous"), "Start over");
    const box = el("div.resumed", null, `Resumed at ${clock(at)}`, over);
    over.addEventListener("click", () => {
      box.remove();
      this.seek(0);
    });
    this.box.append(box);
    setTimeout(() => box.remove(), 8000);
  }

  // --- what's asked of it ------------------------------------------------------------------------

  /** Goes on, or starts over once it ended. */
  play() {
    if (this.hasEnded) this.seek(0);
    // What has to be loaded for that plays by itself.
    if (!this.hasEnded || this.source.wanted == null) this.source.play();
  }

  toggle() {
    if (this.video.paused) this.play();
    else this.video.pause();
    if (!isTouched()) this.mark(filledIcon(this.video.paused ? "pause" : "play"));
    this.wake();
    this.show();
  }

  seek(to) {
    this.hasEnded = false;
    this.source.seek(to);
    this.update();
  }

  step(by) {
    this.seek(this.source.at + by);
    if (Math.abs(by) === 10) this.mark(ten(by > 0 ? "forward" : "backward"), by > 0 ? "on" : "back");
    else this.flash((by > 0 ? "+" : "−") + Math.abs(by) + "s");
    this.show();
  }

  /** A sign over the picture for a moment, at the side it's about. */
  mark(sign, side) {
    if (this.marked) this.marked.remove();
    this.marked = el("div.mark-of-it", { class: side, "aria-hidden": "true" }, el("span", null, sign));
    this.marked.addEventListener("animationend", (e) => e.currentTarget.remove());
    this.box.append(this.marked);
  }

  flash(text) {
    clearTimeout(this.flashing);
    if (!this.flashBox) this.box.append((this.flashBox = el("div.flash", { role: "status" })));
    this.flashBox.textContent = text;
    this.flashBox.hidden = false;
    this.flashing = setTimeout(() => (this.flashBox.hidden = true), 900);
  }

  setVolume(volume, isMuted) {
    if (volume != null) {
      this.level = Math.min(Number(this.volume.max), Math.max(0, volume));
      localStorage.setItem("volume", this.level);
    }
    localStorage.setItem("muted", isMuted ? "1" : "0");
    if (this.isNative) this.source.setVolume(this.level);
    else this.video.volume = Math.min(1, this.level / 100);
    this.video.muted = isMuted;
    this.volume.value = isMuted ? 0 : this.level;
    this.volume.style.setProperty("--at", (this.volume.value / this.volume.max) * 100 + "%");
    if (this.level > 100) this.wake();
    if (this.gain) this.gain.gain.value = Math.max(1, this.level / 100);
    fill(this.muteButton, icon(isMuted || !this.level ? "mute" : this.level < 50 ? "volumeLow" : "volume"));
    this.muteButton.title = isMuted ? "Unmute (m)" : "Mute (m)";
  }

  /** Louder than it is only goes through an amplifier, made on a click. */
  wake() {
    const Context = window.AudioContext || window.webkitAudioContext;
    if (this.sound) this.sound.resume();
    if (this.isNative || this.gain || this.level <= 100 || !Context) return;
    this.sound = new Context();
    this.gain = this.sound.createGain();
    this.sound.createMediaElementSource(this.video).connect(this.gain);
    this.gain.connect(this.sound.destination);
    this.gain.gain.value = this.level / 100;
  }

  fullscreen() {
    const root = document.documentElement;
    if (app) this.fillScreen(!this.isFull);
    else if (document.fullscreenElement) document.exitFullscreen();
    else if (root.requestFullscreen) root.requestFullscreen().catch(() => {});
    else if (root.webkitRequestFullscreen) root.webkitRequestFullscreen();
    // An iPhone only has its own player for that.
    else if (this.video.webkitEnterFullscreen) this.video.webkitEnterFullscreen();
  }

  /** The app makes room for it, and turns a phone on its side. */
  fillScreen(isFull) {
    this.isFull = isFull;
    app.fillScreen(isFull);
    fill(this.fullButton, icon(isFull ? "windowed" : "fullscreen"));
  }

  pip() {
    if (document.pictureInPictureElement) document.exitPictureInPicture();
    else if (this.video.requestPictureInPicture) attempt(() => this.video.requestPictureInPicture());
    else this.video.webkitSetPresentationMode("picture-in-picture");
  }

  setSpeed(speed) {
    this.speed = speed;
    this.video.playbackRate = speed;
    this.video.defaultPlaybackRate = speed;
  }

  screenshot() {
    const canvas = el("canvas", { width: this.video.videoWidth, height: this.video.videoHeight });
    canvas.getContext("2d").drawImage(this.video, 0, 0);
    const name = `${document.title} ${clock(this.source.at).replace(/:/g, ".")}.png`;
    canvas.toBlob((picture) => {
      const link = el("a", { href: URL.createObjectURL(picture), download: name });
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 10000);
    });
    this.flash("Screenshot saved");
  }

  back() {
    if (document.fullscreenElement) document.exitFullscreen();
    history.back();
  }

  // --- tracks -----------------------------------------------------------------------------------------

  audioItems() {
    const tracks = this.info.tracks.filter((t) => t.kind === "audio");
    if (tracks.length < 2) return [];
    const items = tracks.map((track) => ({
      label: track.label,
      isOn: track.id === this.source.audio + 1,
      act: () => {
        this.source.setAudio(track.id - 1);
        this.remember("audio", track.id);
      },
    }));
    return [{ heading: "Audio" }].concat(items, "line");
  }

  remember(kind, id) {
    api(this.source.path("track"), { kind, id }).catch(() => {});
  }

  subs() {
    return this.info.tracks.filter((t) => t.kind === "sub").concat(this.ownFiles);
  }

  /** What the app's player found in the video, and which subtitles it shows. */
  takeTracks(tracks, sub) {
    this.info.tracks = tracks;
    this.sub = tracks.find((t) => t.kind === "sub" && t.id === sub) || null;
    this.lastSub = this.sub || this.lastSub;
    this.lightSubs();
  }

  /** The button has a line under it while they show. */
  lightSubs() {
    const label = this.info.tracks.filter((t) => t.kind === "audio").length > 1 ? "Subtitles and audio" : "Subtitles";
    this.subButton.classList.toggle("lit", Boolean(this.sub));
    this.subButton.title = label;
    this.subButton.setAttribute("aria-label", label);
  }

  subIndex(track) {
    return this.info.tracks.filter((t) => t.kind === "sub").indexOf(track);
  }

  chooseTracks(anchor) {
    const { subtitles } = this.settings;
    const set = (key, value) => {
      subtitles[key] = value;
      attempt(() => api("settings", { playback: { subtitles } }));
      if (this.isNative) this.source.setLook(subtitles);
      else if (this.sub && !this.sub.isStyled) this.setSub(this.sub, true);
    };
    const look = (key, options) =>
      cells(options.map(([value, label]) => [label, () => set(key, value), subtitles[key] === value]));
    const items = this.audioItems().concat(
      { heading: "Subtitles" },
      { label: "Off", isOn: !this.sub, act: () => this.setSub(null) },
      this.subs().map((track) => ({ label: track.label, isOn: track === this.sub, act: () => this.setSub(track) })),
      state.isTv ? [] : { label: "Load file…", act: () => this.openSubs() },
    );
    if (this.sub) {
      const shown = el("small");
      const tell = () => (shown.textContent = `Timing: ${this.delayText()}`);
      const by = (step) => [
        `${step > 0 ? "+" : "−"}${Math.abs(step)}s`,
        () => {
          this.setDelay(this.delay + step);
          tell();
        },
      ];
      tell();
      items.push("line", shown, cells([-0.5, -0.1, 0.1, 0.5].map(by)));
      if (this.delay) items.push({ label: "Reset timing", act: () => this.setDelay(0) });
    }
    if (this.sub && !this.sub.isStyled && !this.sub.isPicture) {
      items.push(
        "line",
        { heading: "Size" },
        look("size", [["s", "S"], ["m", "M"], ["l", "L"], ["xl", "XL"]]),
        { heading: "Background" },
        look("background", [["none", "Shadow"], ["box", "Box"], ["solid", "Solid"]]),
        { heading: "Position" },
        look("position", [["bottom", "Bottom"], ["raised", "Raised"]]),
      );
    }
    menu(anchor, items, null, false, "on-dark for-player");
  }

  delayText() {
    return `${this.delay > 0 ? "+" : ""}${this.delay}s`;
  }

  setDelay(delay) {
    this.delay = Math.round(delay * 10) / 10;
    const way = this.delay ? ` (${this.delay > 0 ? "later" : "earlier"})` : "";
    this.flash(`Subtitle timing: ${this.delayText()}${way}`);
    this.keepDelay = this.keepDelay || later(() => api(this.source.path("delay"), { seconds: this.delay }).catch(() => {}), 800);
    this.keepDelay();
    if (this.isNative) this.source.setDelay(this.delay);
    else this.showOnScreen();
  }

  async setSub(track, isFirst) {
    const before = this.sub;
    this.sub = track;
    if (track) this.lastSub = track;
    this.lightSubs();
    if (this.subtitles) this.subtitles.close();
    this.subtitles = null;
    this.cues = null;
    if (!isFirst && (!track || !track.text)) this.remember("sub", track ? track.id : null);
    if (this.isNative) return this.source.setSub(track);
    if (track && track.isPicture) {
      if (!isFirst) this.source.setBurn(this.subIndex(track));
      return;
    }
    if (before && before.isPicture) this.source.setBurn(null);
    if (!track) return;
    try {
      const part = track.text ? track : await this.fetchSub(track, track.isStyled);
      const { text } = part;
      if (this.sub !== track || this.isShut) return;
      if (this.subtitles) this.subtitles.close();
      if (track.isStyled) {
        this.subtitles = new Styled(this.subBox, text);
        this.loadFonts();
      } else {
        this.cues = readVtt(text);
        this.subtitles = new Plain(this.subBox, this.cues, this.settings.subtitles);
      }
      this.fit();
      this.showOnScreen();
      this.readOn(track, part);
    } catch (e) {
      if (this.sub === track) toast("The subtitles couldn't be loaded: " + e.message, true);
    }
  }

  /** Those in the video come as that's read: there may only be some of them. */
  async fetchSub(track, isStyled) {
    const asked = { styled: isStyled ? 1 : 0, at: Math.floor(this.source.at) };
    const answer = await fetch("/api/" + this.source.path("subtitles/" + track.id, asked));
    const number = (name) => Number(answer.headers.get(name));
    if (answer.ok) return { text: await answer.text(), from: number("x-sabiko-from"), hasMore: number("x-sabiko-more") > 0 };
    const said = await answer.json().catch(() => ({}));
    throw new Error(said.error || "They couldn't be read.");
  }

  /** Asks for the lines that weren't there yet, and for earlier ones after going back. */
  readOn(track, part) {
    clearTimeout(this.reading);
    if (!part.hasMore && !part.from) return;
    this.reading = setTimeout(async () => {
      const isOver = () => this.sub !== track || this.isShut;
      if (isOver()) return;
      let now = part;
      if (part.hasMore || this.source.at < part.from) now = await this.fetchSub(track, track.isStyled).catch(() => part);
      if (isOver()) return;
      if (now.text !== part.text) {
        this.cues = track.isStyled ? null : readVtt(now.text);
        if (track.isStyled) this.subtitles.script = readAss(now.text);
        else this.subtitles.cues = this.cues;
        this.showOnScreen();
      }
      this.readOn(track, now);
    }, 2000);
  }

  async loadFonts() {
    if (this.hasFonts || !this.info.hasFonts) return;
    this.hasFonts = true;
    const names = await api(this.source.path("fonts")).catch(() => []);
    await loadFonts(names.map((name) => "/api/" + this.source.path("fonts/" + name)));
    // What's shown was measured without them.
    if (this.subtitles && this.subtitles.shown) {
      this.subtitles.shown.forEach((made) => made.holder.remove());
      this.subtitles.shown.clear();
    }
  }

  openSubs() {
    const input = el("input", { type: "file", accept: ".srt,.vtt,.ass,.ssa" });
    input.addEventListener("change", async () => {
      const file = input.files[0];
      if (!file || file.size > 20 * 1048576) return;
      const text = await file.text();
      const isStyled = /\.(ass|ssa)$/i.test(file.name);
      const track = { label: file.name, isStyled, text };
      // The app's player lists it with the others.
      if (!this.isNative) this.ownFiles.push(track);
      this.setSub(track);
    });
    input.click();
  }

  /** Where the picture itself is, for subtitles to be on it. */
  fit() {
    const { clientWidth, clientHeight } = this.box;
    const [w, h] = [this.video.videoWidth || 16, this.video.videoHeight || 9];
    const scale = Math.min(clientWidth / w, clientHeight / h);
    const [width, height] = [w * scale, h * scale];
    const [left, top] = [(clientWidth - width) / 2, (clientHeight - height) / 2];
    if (this.subtitles) this.subtitles.resize({ left, top, width, height, bottom: top });
  }

  /** Outside the page the browser has to show them itself. */
  async showOnScreen() {
    const { video } = this;
    const isAway = document.pictureInPictureElement === video || video.webkitDisplayingFullscreen;
    if (this.ownTrack) {
      this.ownTrack.mode = "disabled";
      Array.from(this.ownTrack.cues || []).forEach((cue) => this.ownTrack.removeCue(cue));
    }
    if (!isAway || !this.sub || this.sub.isPicture) return;
    if (!this.cues && !this.sub.text) this.cues = readVtt((await this.fetchSub(this.sub, false).catch(() => ({ text: "" }))).text);
    this.ownTrack = this.ownTrack || video.addTextTrack("subtitles", "Subtitles");
    this.ownTrack.mode = "showing";
    const by = this.delay - this.source.base;
    (this.cues || []).forEach((cue) => {
      if (cue.end + by > 0) this.ownTrack.addCue(new VTTCue(Math.max(0, cue.start + by), cue.end + by, cue.text));
    });
  }

  // --- more -----------------------------------------------------------------------------------------------

  showOptions(anchor) {
    const { from, sources, source, previous } = this.info;
    const isFree = from !== "list" && !this.source.isDirect;
    const canConvert = !this.isNative && ["file", "shared", "torrent"].includes(from) && !this.source.isConverted;
    const { volumeBoost } = this.settings;
    const { isSoftware } = this.source;
    const speeds = USUAL_SPEEDS.map((speed) => [speed + "×", () => this.setSpeed(speed), speed === this.speed]);
    const others = sources.map((name, i) => ({ label: name || `Source ${i + 1}`, isOn: i === source, act: () => this.choose(i) }));
    menu(
      anchor,
      [{ heading: "Speed" }, cells(speeds)].concat(
        sources.length > 1 ? ["line", { heading: "Source" }].concat(others) : [],
        "line",
        { icon: "previous", label: "Start over", act: () => this.seek(0) },
        previous ? { icon: "backward", label: "Previous episode", act: () => goTo(previous) } : [],
        canPlayOutside() ? { icon: "screen", label: "Continue in mpv", act: () => this.goOutside() } : [],
        this.isNative ? [] : { icon: "camera", label: "Screenshot", act: () => this.screenshot() },
        { icon: "volume", label: "Volume boost", isOn: volumeBoost, act: () => this.boost(!volumeBoost) },
        { icon: "numbers", label: "Stats", isOn: !this.stats.hidden, act: () => this.showStats(this.stats.hidden) },
        canConvert || isFree || ownPlayer.isThere ? ["line", { heading: "If it won't play right" }] : [],
        ownPlayer.isThere ? { label: "Android's video player", isOn: this.isNative, act: () => this.turnOwnPlayer() } : [],
        canConvert ? { label: "Convert the video", act: () => this.source.convert() } : [],
        isFree ? { label: "Convert in software", isOn: isSoftware, act: () => this.source.setSoftware(!isSoftware) } : [],
      ),
      null,
      false,
      "on-dark for-player",
    );
  }

  async boost(isOn) {
    if (!(await attempt(() => api("settings", { playback: { volumeBoost: isOn } })))) return;
    this.settings.volumeBoost = isOn;
    this.volume.max = isOn ? 300 : 100;
    this.setVolume(this.level, this.video.muted);
  }

  /** In an mpv with a window of its own, on this computer. */
  async goOutside() {
    if (!(await attempt(() => this.ask("mpv", { at: this.source.at })))) return;
    this.back();
    opening();
  }

  /** The app's own player or the browser's, from now on. What the browser
   * didn't show is forgotten once it needn't. */
  async turnOwnPlayer() {
    const isOn = !this.isNative;
    const { at } = this.source;
    ownPlayer.set(isOn);
    if (isOn) unseen.forget();
    toast(`Android's video player turned ${isOn ? "on" : "off"} on this device`);
    try {
      const info = await this.reopen(at);
      if (!this.isShut) this.change(Object.assign(info, { isChanged: true }));
    } catch (e) {
      this.sayFailed(e);
    }
  }

  showStats(isShown) {
    this.stats.hidden = !isShown;
    clearInterval(this.counting);
    if (!isShown) return;
    const count = async () => {
      const { info, source, video } = this;
      if (this.isNative) return void (this.stats.textContent = source.facts().filter(Boolean).join("\n"));
      const quality = video.getVideoPlaybackQuality ? video.getVideoPlaybackQuality() : {};
      const ways = { direct: "Direct play", remux: "Converted (remux)", transcode: "Converted (transcode)" };
      const lines = [
        ["Play", ways[source.shown] + (info.reason && source.shown === info.method ? `: ${info.reason}` : "")],
        info.video && ["Source", `${info.video.width}×${info.video.height} ${info.video.format}`],
        ["Size", video.videoWidth ? `${video.videoWidth}×${video.videoHeight}` : "–"],
        ["Dropped", quality.totalVideoFrames != null ? `${quality.droppedVideoFrames} / ${quality.totalVideoFrames}` : "–"],
        ["Buffer", `${Math.max(0, source.loaded - source.at).toFixed(1)}s`],
        ["Speed", `${this.speed}×`],
        this.level > 100 && ["Volume", `${Math.round(this.level)}%`],
      ];
      if (info.from === "torrent") {
        const how = await api(source.path("torrent")).catch(() => null);
        if (how) lines.push(["Torrent", `${Math.floor(how.progress * 100)}% here, ${plural(how.peers, "peer")}, ${(how.speed / 1048576).toFixed(1)} MB/s`]);
      }
      fill(this.stats, lines.filter(Boolean).map(([name, value]) => el("div", null, el("span", null, name.padEnd(8)), value)));
    };
    count();
    this.counting = setInterval(count, 1000);
  }

  /** Opens the list of episodes, or puts it away. */
  turnEpisodes() {
    if (this.closeEpisodes) return this.closeEpisodes();
    const { source, info, wanted } = this;
    const play = (one, start) => {
      this.closeEpisodes();
      if (one.number !== info.episode) goTo(one.play, start);
      else if (start != null) this.seek(start);
    };
    this.episodesButton.classList.add("lit");
    this.closeEpisodes = openEpisodes(this.box, {
      info,
      wanted,
      share: source.duration ? source.at / source.duration : 0,
      play,
      onclose: () => {
        this.closeEpisodes = null;
        this.episodesButton.classList.remove("lit");
      },
    });
    return undefined;
  }

  // --- openings, endings, and what's next --------------------------------------------------------------------

  async findSkips(duration) {
    this.askedSkips = true;
    this.skips = await api(this.source.path("skips", { length: duration })).catch(() => []);
    this.seekBar.mark(this.skips);
  }

  skipNow() {
    const { at } = this.source;
    return this.skips.find((s) => at >= s.start && at < s.end - 1);
  }

  skip() {
    const skip = this.skipNow();
    if (skip) this.seek(skip.end);
    // Openings are about that long.
    else this.step(85);
  }

  offer(at, duration) {
    const skip = this.skipNow();
    if (skip && skip.isAutomatic && !this.skipped.has(skip) && !this.video.paused) {
      this.skipped.add(skip);
      this.flash(`Skipped ${skip.kind}`);
      this.seek(skip.end);
      return;
    }
    if (skip !== this.offered) {
      this.offered = skip;
      if (this.skipButton) this.skipButton.remove();
      this.skipButton = skip && el("button.skip", { type: "button", onclick: () => this.skip() }, filledIcon("skip"), `Skip ${skip.kind}`);
      if (skip) this.offers.append(this.skipButton);
      if (skip && state.isTv && !this.isInControls()) this.skipButton.focus();
    }
    const { next } = this.info;
    const ending = this.skips.find((s) => s.kind === "ending" && duration - s.end < 30);
    const from = ending ? ending.start + 2 : duration - 15;
    const isDue = next && duration > 60 && at >= from && this.seekBar.dragged == null;
    if (isDue && !this.upNext && !this.isDismissed) this.showNext();
    if (!isDue && this.upNext) this.hideNext();
    if (!isDue) this.isDismissed = false;
  }

  showNext() {
    const { next } = this.info;
    const go = () => goTo(next.play);
    const plays = this.settings.autoPlayNext;
    const when = el("small", null, "Up next");
    const play = el("button.play-now", { type: "button", onclick: go }, filledIcon("play"), "Play now");
    const away = () => {
      this.isDismissed = true;
      this.hideNext();
    };
    this.upNext = el(
      "div.up-next",
      null,
      el("div", null, next.image && picture(next.image), el("div", null, when, el("strong", null, next.title), next.detail && el("em", null, next.detail))),
      el("div", null, play, el("button", { type: "button", onclick: away }, plays ? "Cancel" : "Hide")),
    );
    this.offers.append(this.upNext);
    if (state.isTv && !this.isInControls()) play.focus();
    if (!plays) return;
    let left = 10;
    const count = () => {
      when.textContent = `Next in ${left}s`;
      if (left <= 0) go();
      else if (!this.video.paused || this.hasEnded) left -= 1;
    };
    count();
    this.counted = setInterval(count, 1000);
  }

  hideNext() {
    clearInterval(this.counted);
    if (this.upNext) this.upNext.remove();
    this.upNext = null;
  }

  end() {
    this.hasEnded = true;
    this.report(true, true);
    const { next } = this.info;
    if (next && this.settings.autoPlayNext && !this.isDismissed) goTo(next.play);
    else if (next && !this.upNext) this.showNext();
    this.show(true);
  }

  // --- how far it was watched ----------------------------------------------------------------------------------------

  report(isStopped, hasEnded) {
    const { at, duration } = this.source;
    if (!duration || this.source.wanted != null || (!isStopped && this.video.paused)) return;
    // It's been said that it ended.
    if (this.hasEnded && !hasEnded) return;
    const body = JSON.stringify({ position: at, duration, is_stopped: isStopped, has_ended: Boolean(hasEnded) });
    const headers = { "Content-Type": "application/json" };
    // Kept until it's surely there: Aniko may be away, or have forgotten it.
    const forget = keep(this.info, hasEnded ? duration : at, duration);
    fetch("/api/" + this.source.path("progress"), { method: "POST", keepalive: true, headers, body })
      .then((answer) => answer.ok && forget(), () => {});
  }

  // --- what's done with it ----------------------------------------------------------------------------------------------

  isInControls() {
    const at = document.activeElement;
    return this.top.contains(at) || this.bottom.contains(at) || this.offers.contains(at) || Boolean(at.closest(".failure, .episode-list"));
  }

  show(stays) {
    this.box.classList.add("active");
    this.cover();
    clearTimeout(this.hiding);
    if (stays) return;
    this.hiding = setTimeout(() => this.hide(), state.isTv ? 4000 : 2600);
  }

  /** The app's own player draws subtitles itself: it's told what's over them. */
  cover() {
    if (!this.isNative || !this.source) return;
    const { top, height } = this.box.getBoundingClientRect();
    const controls = this.bottom.firstElementChild.getBoundingClientRect().top - top;
    this.source.cover(this.box.classList.contains("active") && height ? 1 - controls / height : 0);
  }

  hide() {
    if (this.video.paused || topmost() || this.closeEpisodes || this.box.classList.contains("failed")) return;
    // Not from under the mouse.
    if (!this.wasTouched && !state.isTv && (this.bottom.matches(":hover") || this.top.matches(":hover"))) return this.show();
    this.box.classList.remove("active");
    this.cover();
    if (this.bottom.contains(document.activeElement) || this.top.contains(document.activeElement)) document.activeElement.blur();
  }

  listen() {
    const { video } = this;
    const on = (name, act) => video.addEventListener(name, act);
    on("timeupdate", () => this.update());
    on("progress", () => this.update());
    on("waiting", () => this.wait(true));
    on("stalled", () => this.update());
    ["playing", "canplay", "seeked"].forEach((name) => on(name, () => this.wait(false)));
    on("play", () => {
      this.update();
      this.show();
    });
    on("pause", () => {
      this.update();
      this.show(true);
      if (!video.ended) this.report(true);
    });
    on("loadedmetadata", () => {
      this.setSpeed(this.speed);
      this.fit();
      this.showOnScreen();
    });
    ["resize", "enterpictureinpicture", "leavepictureinpicture", "webkitbeginfullscreen", "webkitendfullscreen"].forEach((name) =>
      on(name, () => {
        this.fit();
        this.showOnScreen();
      }),
    );
    this.events = [
      [window, "resize", () => this.fit()],
      [window, "keydown", (e) => this.key(e), true],
      [window, "pagehide", () => this.report(true)],
      [window, "app-paused", () => this.report(true)],
      [window, "remote", (e) => this.press(e)],
      [document, "visibilitychange", () => document.hidden && this.report(true)],
      [document, "fullscreenchange", () => fill(this.fullButton, icon(document.fullscreenElement ? "windowed" : "fullscreen"))],
    ];
    this.events.forEach(([where, name, act, isFirst]) => where.addEventListener(name, act, isFirst));
    // Phones say a mouse moved before each tap.
    this.box.addEventListener("mousemove", () => this.wasTouched || this.show());
    this.box.addEventListener("focusin", () => this.show());
    this.box.addEventListener("wheel", (e) => {
      if (!topmost()) this.setVolume(this.level + (e.deltaY < 0 ? 5 : -5), false);
      this.flash(`Volume ${Math.round(this.level)}%`);
    }, { passive: true });
    this.touch();
    const session = navigator.mediaSession;
    if (session && window.MediaMetadata) {
      const { media, episode, title } = this.info;
      session.metadata = new MediaMetadata({ title: media ? `Episode ${episode}` : title, artist: media ? media.title : "" });
      const acts = {
        play: () => this.play(),
        pause: () => video.pause(),
        seekbackward: () => this.step(-10),
        seekforward: () => this.step(10),
        previoustrack: this.info.previous && (() => goTo(this.info.previous)),
        nexttrack: this.info.next && (() => goTo(this.info.next.play)),
      };
      this.session = Object.keys(acts);
      this.session.forEach((name) => session.setActionHandler(name, acts[name] || null));
    }
  }

  /** A click plays or pauses; a touch shows the buttons, two at a side seek. */
  touch() {
    let last = 0;
    this.box.addEventListener("pointerdown", (e) => (this.wasTouched = e.pointerType === "touch"));
    this.box.addEventListener("click", (e) => {
      if (![this.video, this.subBox, this.box].includes(e.target) && !e.target.closest(".middle, .thumbs, .mark-of-it")) return;
      if (e.target.closest("button")) return;
      if (!this.wasTouched) {
        // The list was put away by it.
        if (!this.closeEpisodes) this.toggle();
        return;
      }
      const now = Date.now();
      const side = e.clientX / innerWidth;
      if (now - last < 320 && (side < 0.35 || side > 0.65)) {
        this.step(side < 0.5 ? -10 : 10);
        last = now;
        return;
      }
      last = now;
      if (this.box.classList.contains("active") && !this.video.paused) this.hide();
      else this.show();
    });
    this.box.addEventListener("dblclick", (e) => {
      if (!this.wasTouched && !e.target.closest("button, footer, .offers")) this.fullscreen();
    });
  }

  key(e) {
    if (topmost() || e.ctrlKey || e.metaKey || e.altKey) return;
    const isIn = this.isInControls();
    const at = document.activeElement;
    const { key } = e;
    const done = () => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    if (state.isTv && this.remoteKey(e, isIn, at)) return done();
    if (/^Arrow/.test(key) && at.closest(".episode-list")) {
      move(key, at.closest(".episode-list"));
      return done();
    }
    // A button that has the keyboard is pressed by these.
    if ((key === " " || key === "Enter") && isIn && at.tagName === "BUTTON") return undefined;
    const acts = {
      " ": () => this.toggle(),
      k: () => this.toggle(),
      ArrowLeft: () => this.step(-5),
      ArrowRight: () => this.step(5),
      j: () => this.step(-10),
      l: () => this.step(10),
      ArrowUp: () => this.louder(5),
      ArrowDown: () => this.louder(-5),
      f: () => this.fullscreen(),
      m: () => this.setVolume(null, !this.video.muted),
      s: () => this.skip(),
      S: () => this.isNative || this.screenshot(),
      i: () => this.showStats(this.stats.hidden),
      z: () => this.setDelay(this.delay - 0.1),
      x: () => this.setDelay(this.delay + 0.1),
      n: () => this.info.next && goTo(this.info.next.play),
      p: () => this.info.previous && goTo(this.info.previous),
      e: () => this.info.media && this.turnEpisodes(),
      c: () => this.setSub(this.sub ? null : this.lastSub || this.subs()[0] || null),
      q: () => this.back(),
      Escape: () => {
        if (this.closeEpisodes) this.closeEpisodes();
        else if (this.isFull) this.fillScreen(false);
        else if (document.fullscreenElement) document.exitFullscreen();
        else this.back();
      },
      "<": () => this.faster(-1),
      ">": () => this.faster(1),
    };
    if (/^[0-9]$/.test(key)) {
      this.seek((this.source.duration * Number(key)) / 10);
      this.show();
      return done();
    }
    if (!acts[key]) return undefined;
    acts[key]();
    return done();
  }

  louder(by) {
    this.setVolume(this.level + by, false);
    this.flash(`Volume ${Math.round(this.level)}%`);
  }

  faster(way) {
    const at = SPEEDS.indexOf(this.speed) + way;
    if (!SPEEDS[at]) return;
    this.setSpeed(SPEEDS[at]);
    this.flash(`${this.speed}×`);
  }

  /** A button of the remote, or of headphones, that the app heard. */
  press(e) {
    const { next, previous } = this.info;
    const act = {
      toggle: () => this.toggle(),
      play: () => this.play(),
      pause: () => this.video.pause(),
      stop: () => this.back(),
      next: () => next && goTo(next.play),
      previous: () => previous && goTo(previous),
      rewind: () => this.step(-10),
      forward: () => this.step(10),
      subtitles: () => this.setSub(this.sub ? null : this.lastSub || this.subs()[0] || null),
      menu: () => topmost() || this.showOptions(this.playButton),
    }[e.detail];
    if (!act) return;
    e.preventDefault();
    act();
    this.show();
  }

  /** A remote has arrows and one button: gives whether it's done with one. */
  remoteKey(e, isIn, at) {
    const side = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (e.key === "MediaPlayPause" || e.keyCode === 10252) {
      this.toggle();
      return true;
    }
    if (side && (!isIn || at === this.seekBar.node)) {
      // Held, it goes further each time.
      this.held = e.repeat ? (this.held || 0) + 1 : 0;
      this.step(side * (this.held > 20 ? 60 : this.held > 8 ? 30 : 10));
      return true;
    }
    if (e.key === "Enter" && (!isIn || at === this.seekBar.node)) {
      this.toggle();
      this.playButton.focus();
      return true;
    }
    if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !isIn) {
      this.show();
      this.playButton.focus();
      return true;
    }
    if (/^Arrow/.test(e.key)) {
      this.show();
      move(e.key, this.box);
      return true;
    }
    if (e.key === "Escape" && this.closeEpisodes) {
      this.closeEpisodes();
      return true;
    }
    if (e.key === "Escape" && this.box.classList.contains("active") && !this.video.paused) {
      this.hide();
      return true;
    }
    return false;
  }

  close() {
    this.report(true);
    this.isShut = true;
    clearInterval(this.beat);
    clearInterval(this.counting);
    clearInterval(this.counted);
    clearTimeout(this.waiting);
    clearTimeout(this.hiding);
    cancelAnimationFrame(this.frame);
    this.events.forEach(([where, name, act, isFirst]) => where.removeEventListener(name, act, isFirst));
    if (this.session) this.session.forEach((name) => navigator.mediaSession.setActionHandler(name, null));
    this.source.close();
    if (this.isFull) app.fillScreen(false);
    if (this.sound) this.sound.close();
    document.title = "Sabiko";
    closeAll();
    // The next page shows what was just watched.
    setTimeout(() => dispatchEvent(new Event("changed")), 400);
  }
}
