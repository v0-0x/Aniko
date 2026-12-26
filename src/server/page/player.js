// The player: what's over the video, its keys, and what comes after it.

import {
  api, attempt, choices, clock, closeAll, dialog, el, empty, fill, filled, icon, iconButton, later, loading,
  menu, picture, plural, query, state, toast, toggle, topmost, word,
} from "./ui.js";
import { Plain, Styled, loadFonts, readVtt } from "./ass.js";
import { move } from "./remote.js";
import { Source, caps, inSoftware } from "./source.js";
import { Native } from "./native.js";
import { app, hasOwnPlayer } from "./shell.js";
import { keepTorrent, torrentOf } from "./torrents.js";

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];

/** What can be played here: anything by the app's player. */
const playable = () => (hasOwnPlayer ? "native" : caps());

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
const goTo = (play) => location.replace(addressOf(play));

export async function player(root, params, asked) {
  const wanted = wantedOf(params);
  const text = wanted.kind === "torrent" ? "Getting the video from other people. That may take a minute." : null;
  fill(root, el("div.player.active", null, iconButton("back", "Back", () => history.back()), loading(), text && el("p.said", null, text)));
  const info = await api("play", { play: wanted, caps: playable() });
  if (!root.isConnected) return {};
  if (asked.get("start")) info.start = Number(asked.get("start"));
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
    const native = hasOwnPlayer && new Native(info, on);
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
    this.spinner = el("i.spinner.big");
    this.said = el("div.said");
    this.time = el("span.time");
    this.playButton = iconButton("pause", "Play or pause", () => this.toggle(), { class: "main" });
    this.bigPlay = iconButton("pause", "Play or pause", () => this.toggle(), { class: "huge", tabindex: "-1" });
    this.buildSeekBar();
    const { previous, next } = info;
    const title = info.media ? info.media.title : info.title;
    const detail = info.media ? [`Episode ${info.episode}`, info.title].filter((t) => t && t !== title).join(" · ") : null;
    this.volume = el("input", { type: "range", min: 0, max: this.settings.volumeBoost ? 300 : 100, "aria-label": "Volume", class: "volume" });
    this.volume.addEventListener("input", () => this.setVolume(Number(this.volume.value), false));
    this.muteButton = iconButton("volume", "Mute", () => this.setVolume(null, !this.video.muted), { class: "small-out" });
    const audio = info.tracks.filter((t) => t.kind === "audio");
    this.audioButton = iconButton("audio", "Audio", (e) => this.chooseAudio(e.currentTarget), { hidden: audio.length < 2 });
    // A TV has nothing else on its screen.
    this.fullButton = iconButton("fullscreen", "Full screen", () => this.fullscreen(), { hidden: Boolean(app && state.isTv) });
    const can = this.video;
    const hasPip = !app && (document.pictureInPictureEnabled || can.webkitSupportsPresentationMode);
    this.top = el(
      "header",
      null,
      iconButton("back", "Back", () => this.back()),
      el("span.names", null, el("strong", null, title), detail && el("em", null, detail)),
    );
    this.bottom = el(
      "footer",
      null,
      this.bar,
      el(
        "div.controls",
        null,
        previous && iconButton("previous", "Previous episode", () => goTo(previous)),
        this.playButton,
        next && iconButton("next", `Next: ${next.title}`, () => goTo(next.play)),
        iconButton("backward", "10 seconds back", () => this.step(-10), { class: "small-out" }),
        iconButton("forward", "10 seconds on", () => this.step(10), { class: "small-out" }),
        this.muteButton,
        this.volume,
        this.time,
        el("span.grow"),
        this.audioButton,
        iconButton("subtitles", "Subtitles", (e) => this.chooseSub(e.currentTarget)),
        info.media && iconButton("list", "Episodes", () => this.showEpisodes()),
        iconButton("settings", "Playback", (e) => this.showOptions(e.currentTarget)),
        hasPip && iconButton("picture", "Picture in picture", () => this.pip(), { class: "small-out" }),
        this.fullButton,
      ),
    );
    this.offers = el("div.offers");
    this.stats = el("pre.stats", { hidden: true });
    this.box = el(
      "div.player.active",
      null,
      this.video,
      el("div.shade"),
      this.subBox,
      el("div.middle", null, this.spinner, this.bigPlay),
      this.said,
      this.stats,
      this.offers,
      this.top,
      this.bottom,
    );
    fill(this.root, this.box);
    document.title = [title, detail].filter(Boolean).join(" · ");
  }

  buildSeekBar() {
    this.done = el("u");
    this.ready = el("i.ready");
    this.marks = el("span.marks");
    this.hint = el("span.hint", { hidden: true });
    this.bar = el(
      "div.seek",
      { tabindex: "0", role: "slider", "aria-label": "Where it is", "aria-valuemin": "0" },
      el("span.line", null, this.ready, this.done, this.marks),
      this.hint,
    );
    let isHeld = false;
    const at = (e) => {
      const line = this.bar.getBoundingClientRect();
      return Math.min(1, Math.max(0, (e.clientX - line.left) / line.width)) * this.source.duration;
    };
    this.bar.addEventListener("pointerdown", (e) => {
      if (e.button) return;
      isHeld = true;
      this.bar.setPointerCapture(e.pointerId);
      this.dragged = at(e);
      this.preview(this.dragged);
      this.update();
    });
    this.bar.addEventListener("pointermove", (e) => {
      this.preview(at(e));
      if (!isHeld) return;
      this.dragged = at(e);
      this.show();
      this.update();
    });
    const leave = () => {
      if (!isHeld) this.hint.hidden = true;
    };
    const drop = (e) => {
      if (!isHeld) return;
      isHeld = false;
      const to = e.type === "pointerup" ? this.dragged : null;
      this.dragged = null;
      if (e.pointerType !== "mouse") this.hint.hidden = true;
      if (to != null) this.seek(to);
    };
    this.bar.addEventListener("pointerleave", leave);
    this.bar.addEventListener("pointerup", drop);
    this.bar.addEventListener("pointercancel", drop);
    // A picture for every place that's passed would keep ffmpeg busy.
    this.loadThumb = later((at) => {
      const image = el("img", { src: "/api/" + this.source.path("thumb", { at: Math.floor(at) }), alt: "" });
      image.addEventListener("load", () => {
        this.thumb.textContent = "";
        this.thumb.append(image);
      });
    }, 120);
    this.thumb = el("span.thumb");
  }

  preview(at) {
    if (!this.source.duration) return;
    const share = at / this.source.duration;
    this.hint.hidden = false;
    this.hint.style.left = `clamp(5rem, ${share * 100}%, 100% - 5rem)`;
    const part = this.skips.find((s) => at >= s.start && at < s.end);
    const hasThumbs = this.info.from === "file" && !this.isNative;
    fill(this.hint, hasThumbs && this.thumb, el("b", null, clock(at)), part && el("em", null, part.kind));
    if (hasThumbs) this.loadThumb(at);
  }

  // --- how it goes --------------------------------------------------------------------------

  update() {
    if (!this.source || this.isShut) return;
    const { source, video } = this;
    const at = this.dragged == null ? source.at : this.dragged;
    const { duration } = source;
    const share = duration ? Math.min(1, at / duration) : 0;
    this.done.style.width = share * 100 + "%";
    this.ready.style.width = (duration ? Math.min(1, source.loaded / duration) : 0) * 100 + "%";
    this.bar.setAttribute("aria-valuemax", Math.floor(duration));
    this.bar.setAttribute("aria-valuenow", Math.floor(at));
    this.bar.setAttribute("aria-valuetext", clock(at));
    this.time.textContent = `${clock(at)} / ${clock(duration)}`;
    const symbol = video.paused ? "play" : "pause";
    [this.playButton, this.bigPlay].forEach((button) => {
      if (button.dataset.shows === symbol) return;
      button.dataset.shows = symbol;
      fill(button, icon(symbol));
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
      if (how) this.say(`${plural(how.peers, "peer")} · ${(how.speed / 1048576).toFixed(1)} MB/s`);
      this.waiting = setTimeout(() => this.sayWaiting(), 2000);
    } else {
      this.say("Still loading. The start of a conversion can take a while.");
    }
  }

  say(text, ...more) {
    fill(this.said, text && el("p", null, text), more);
  }

  /** Goes on from another of the places it can be watched from. */
  async choose(source) {
    const asked = { source, at: this.source.at, caps: playable() };
    try {
      const info = await api(this.source.path("source"), asked);
      if (!this.isShut) this.change(Object.assign(info, { isChanged: true }));
    } catch (e) {
      this.sayFailed(e);
    }
  }

  fail(error) {
    const { sources, source } = this.info;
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
      this.say(null);
      this.source.tries = 0;
      this.source.load(this.source.at);
    };
    this.say(error.message, el("div.buttons", null, filled("refresh", "Try again", again), word("back", "Back", () => this.back())));
    this.said.querySelector("button").focus();
  }

  sayResumed(at) {
    const box = el("div.notice", null, `Resumed at ${clock(at)}`, word("backward", "Start over", () => {
      box.remove();
      this.seek(0);
    }));
    this.offers.append(box);
    setTimeout(() => box.remove(), 8000);
  }

  // --- what's asked of it ------------------------------------------------------------------------

  toggle() {
    if (this.video.paused) this.source.play();
    else this.video.pause();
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
    this.flash((by > 0 ? "+" : "−") + Math.abs(by) + " s");
    this.show();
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
    if (this.level > 100) this.wake();
    if (this.gain) this.gain.gain.value = Math.max(1, this.level / 100);
    fill(this.muteButton, icon(isMuted || !this.level ? "mute" : "volume"));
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

  chooseAudio(anchor) {
    const tracks = this.info.tracks.filter((t) => t.kind === "audio");
    menu(
      anchor,
      tracks.map((track) => ({
        label: track.label,
        isOn: track.id === this.source.audio + 1,
        act: () => {
          this.source.setAudio(track.id - 1);
          this.remember("audio", track.id);
        },
      })),
    );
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
    this.audioButton.hidden = tracks.filter((t) => t.kind === "audio").length < 2;
    this.sub = tracks.find((t) => t.kind === "sub" && t.id === sub) || null;
    this.lastSub = this.sub || this.lastSub;
  }

  subIndex(track) {
    return this.info.tracks.filter((t) => t.kind === "sub").indexOf(track);
  }

  chooseSub(anchor) {
    const { subtitles } = this.settings;
    const look = (key, options) =>
      choices(options, subtitles[key], (value) => {
        subtitles[key] = value;
        attempt(() => api("settings", { playback: { subtitles } }));
        if (this.isNative) this.source.setLook(subtitles);
        else if (this.sub && !this.sub.isStyled) this.setSub(this.sub, true);
      });
    const items = [{ label: "Off", isOn: !this.sub, act: () => this.setSub(null) }].concat(
      this.subs().map((track) => ({ label: track.label, isOn: track === this.sub, act: () => this.setSub(track) })),
      { icon: "folder", label: "From a file…", act: () => this.openSubs() },
    );
    if (this.sub) {
      const shown = el("b", null, this.delayText());
      const by = (step) => () => {
        this.setDelay(this.delay + step);
        shown.textContent = this.delayText();
      };
      items.push({ heading: "Timing" }, el("div.controls", null, iconButton("minus", "Earlier", by(-0.1)), shown, iconButton("plus", "Later", by(0.1))));
    }
    if (this.sub && !this.sub.isStyled && !this.sub.isPicture) {
      items.push(
        { heading: "Look" },
        look("size", [["s", "S"], ["m", "M"], ["l", "L"], ["xl", "XL"]]),
        look("background", [["none", "Plain"], ["box", "Shaded"], ["solid", "Black"]]),
        look("position", [["bottom", "Bottom"], ["raised", "Raised"]]),
      );
    }
    menu(anchor, items);
  }

  delayText() {
    return `${this.delay > 0 ? "+" : ""}${this.delay.toFixed(1)} s`;
  }

  setDelay(delay) {
    this.delay = Math.round(delay * 10) / 10;
    this.flash("Subtitles " + this.delayText());
    this.keepDelay = this.keepDelay || later(() => api(this.source.path("delay"), { seconds: this.delay }).catch(() => {}), 800);
    this.keepDelay();
    if (this.isNative) this.source.setDelay(this.delay);
    else this.showOnScreen();
  }

  async setSub(track, isFirst) {
    const before = this.sub;
    this.sub = track;
    if (track) this.lastSub = track;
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
      const text = track.text || (await this.fetchSub(track, track.isStyled));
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
    } catch (e) {
      if (this.sub === track) toast("The subtitles couldn't be loaded: " + e.message, true);
    }
  }

  async fetchSub(track, isStyled) {
    const answer = await fetch("/api/" + this.source.path("subtitles/" + track.id, isStyled ? { styled: 1 } : {}));
    if (answer.ok) return answer.text();
    const said = await answer.json().catch(() => ({}));
    throw new Error(said.error || "They couldn't be read.");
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
    if (!this.cues && !this.sub.text) this.cues = readVtt(await this.fetchSub(this.sub, false).catch(() => ""));
    this.ownTrack = this.ownTrack || video.addTextTrack("subtitles", "Subtitles");
    this.ownTrack.mode = "showing";
    const by = this.delay - this.source.base;
    (this.cues || []).forEach((cue) => {
      if (cue.end + by > 0) this.ownTrack.addCue(new VTTCue(Math.max(0, cue.start + by), cue.end + by, cue.text));
    });
  }

  // --- more -----------------------------------------------------------------------------------------------

  showOptions(anchor) {
    const { from, sources, source } = this.info;
    const canNot = from === "list" || this.source.isDirect;
    const canConvert = !this.isNative && ["file", "shared", "torrent"].includes(from) && this.source.shown !== "transcode";
    const { volumeBoost } = this.settings;
    const software = toggle(inSoftware.get(), "Convert without the graphics card", (isOn) => this.source.setSoftware(isOn));
    menu(anchor, [
      { heading: "Speed" },
      choices(SPEEDS.map((s) => [s, s + "×"]), this.speed, (speed) => this.setSpeed(speed)),
      sources.length > 1 && { heading: "Source" },
    ].concat(sources.length > 1 ? sources.map((name, i) => ({ label: name || `Source ${i + 1}`, isOn: i === source, act: () => this.choose(i) })) : [], [
      { heading: "Video" },
      { icon: "previous", label: "Start over", act: () => this.seek(0) },
      state.app.isHere && !app && { icon: "open", label: "Go on in mpv", act: () => this.goOutside() },
      { label: "Volume up to 300%", isOn: volumeBoost, act: () => this.boost(!volumeBoost) },
      { label: "How it plays", isOn: !this.stats.hidden, act: () => this.showStats(this.stats.hidden) },
      !this.isNative && { icon: "picture", label: "Save a screenshot", act: () => this.screenshot() },
      canConvert && { icon: "refresh", label: "Doesn't play right? Convert the video", act: () => this.source.convert() },
      !canNot && el("label.line", null, "Grey or no picture? Convert it without the graphics card", software),
    ]));
  }

  async boost(isOn) {
    if (!(await attempt(() => api("settings", { playback: { volumeBoost: isOn } })))) return;
    this.settings.volumeBoost = isOn;
    this.volume.max = isOn ? 300 : 100;
    this.setVolume(this.level, this.video.muted);
  }

  /** In an mpv with a window of its own, on this computer. */
  async goOutside() {
    if (await attempt(() => api(this.source.path("mpv"), { at: this.source.at }))) this.back();
  }

  showStats(isShown) {
    this.stats.hidden = !isShown;
    clearInterval(this.counting);
    if (!isShown) return;
    const count = async () => {
      const { info, source, video } = this;
      if (this.isNative) return void (this.stats.textContent = source.facts().filter(Boolean).join("\n"));
      const quality = video.getVideoPlaybackQuality ? video.getVideoPlaybackQuality() : {};
      const ways = { direct: "As it is", remux: "Packed anew", transcode: "Converted" };
      const lines = [
        ways[source.shown] + (info.reason && source.shown === info.method ? `: ${info.reason}` : ""),
        info.video && `${info.video.width}×${info.video.height} ${info.video.format}`,
        `Shown ${video.videoWidth}×${video.videoHeight}, at ${this.speed}×`,
        `Loaded ${Math.max(0, source.loaded - source.at).toFixed(0)} s ahead`,
        quality.totalVideoFrames > 0 && `${quality.droppedVideoFrames} of ${quality.totalVideoFrames} frames dropped`,
      ];
      if (info.from === "torrent") {
        const how = await api(source.path("torrent")).catch(() => null);
        if (how) lines.push(`${Math.floor(how.progress * 100)}% there, ${plural(how.peers, "peer")}, ${(how.speed / 1048576).toFixed(1)} MB/s`);
      }
      this.stats.textContent = lines.filter(Boolean).join("\n");
    };
    count();
    this.counting = setInterval(count, 1000);
  }

  showEpisodes() {
    const { media, episode } = this.info;
    dialog("Episodes", async (box, close) => {
      box.classList.add("side");
      const list = el("div.lines.tall", null, loading());
      box.append(list);
      try {
        const { episodes } = await api(`anime/${media.id}/episodes`);
        let all = episodes.filter((e) => e.isHere);
        let play = (e) => ({ kind: "episode", id: media.id, episode: e.number });
        if (this.wanted.kind === "online") {
          const { provider, mode } = this.wanted;
          const online = await api(`online/${media.id}` + query({ provider, mode }));
          const known = (n) => episodes.find((e) => e.number === n) || {};
          all = (online.episodes || []).map((e) => Object.assign({}, known(e.number), { number: e.number }));
          play = (e) => ({ kind: "online", id: media.id, episode: e.number, provider, mode });
        }
        fill(
          list,
          all.map((e) =>
            el(
              "button.line",
              {
                class: e.number === episode ? "on" : e.isWatched ? "past" : "",
                onclick: () => {
                  close();
                  goTo(play(e));
                },
              },
              picture(e.image, { class: "wide" }),
              el("span", null, el("strong", null, `Episode ${e.number}`), el("em", null, state.app.blursUnwatched && !e.isWatched ? "" : e.title)),
            ),
          ),
          !all.length && empty("folder", "No files", "None of your files are of this anime."),
        );
        const on = list.querySelector(".on");
        if (on) {
          on.scrollIntoView({ block: "center" });
          on.focus({ preventScroll: true });
        }
      } catch (e) {
        fill(list, e.message);
      }
    });
  }

  // --- openings, endings, and what's next --------------------------------------------------------------------

  async findSkips(duration) {
    this.askedSkips = true;
    this.skips = await api(this.source.path("skips", { length: duration })).catch(() => []);
    fill(
      this.marks,
      this.skips.map((s) => el("i", { style: { left: (s.start / duration) * 100 + "%", width: ((s.end - s.start) / duration) * 100 + "%" } })),
    );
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
      this.flash(`Skipped the ${skip.kind}`);
      this.seek(skip.end);
      return;
    }
    if (skip !== this.offered) {
      this.offered = skip;
      if (this.skipButton) this.skipButton.remove();
      this.skipButton = skip && filled("fast", `Skip the ${skip.kind}`, () => this.skip());
      if (skip) this.offers.append(this.skipButton);
      if (skip && state.isTv && !this.isInControls()) this.skipButton.focus();
    }
    const { next } = this.info;
    const ending = this.skips.find((s) => s.kind === "ending" && duration - s.end < 30);
    const from = ending ? ending.start + 2 : duration - 15;
    const isDue = next && duration > 60 && at >= from && this.dragged == null;
    if (isDue && !this.upNext && !this.isDismissed) this.showNext();
    if (!isDue && this.upNext) this.hideNext();
    if (!isDue) this.isDismissed = false;
  }

  showNext() {
    const { next } = this.info;
    const go = () => goTo(next.play);
    const play = filled("play", "Play now", go);
    this.upNext = el(
      "div.up-next",
      null,
      picture(next.image, { class: "wide" }),
      el("div", null, el("small", null, "Up next"), el("strong", null, next.title), el("em", null, next.detail)),
      el(
        "div.buttons",
        null,
        play,
        word(null, "Not now", () => {
          this.isDismissed = true;
          this.hideNext();
        }),
      ),
    );
    this.offers.append(this.upNext);
    if (state.isTv && !this.isInControls()) play.focus();
    if (!this.settings.autoPlayNext) return;
    let left = 10;
    const label = play.lastChild;
    const count = () => {
      label.textContent = `Plays in ${left}`;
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
    fetch("/api/" + this.source.path("progress"), { method: "POST", keepalive: true, headers, body }).catch(() => {});
  }

  // --- what's done with it ----------------------------------------------------------------------------------------------

  isInControls() {
    const at = document.activeElement;
    return this.top.contains(at) || this.bottom.contains(at) || this.offers.contains(at) || this.said.contains(at);
  }

  show(stays) {
    this.box.classList.add("active");
    clearTimeout(this.hiding);
    if (stays) return;
    this.hiding = setTimeout(() => this.hide(), state.isTv ? 4000 : 2600);
  }

  hide() {
    if (this.video.paused || topmost() || this.box.classList.contains("failed")) return;
    // Not from under the mouse.
    if (!this.wasTouched && !state.isTv && (this.bottom.matches(":hover") || this.top.matches(":hover"))) return this.show();
    this.box.classList.remove("active");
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
        play: () => this.source.play(),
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
      if (![this.video, this.subBox, this.box].includes(e.target) && !e.target.closest(".shade, .middle:not(button)")) return;
      if (e.target.closest("button")) return;
      if (!this.wasTouched) {
        this.toggle();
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
      e: () => this.info.media && this.showEpisodes(),
      c: () => this.setSub(this.sub ? null : this.lastSub || this.subs()[0] || null),
      q: () => this.back(),
      Escape: () => {
        if (this.isFull) this.fillScreen(false);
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
      play: () => this.source.play(),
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
    if (side && (!isIn || at === this.bar)) {
      // Held, it goes further each time.
      this.held = e.repeat ? (this.held || 0) + 1 : 0;
      this.step(side * (this.held > 20 ? 60 : this.held > 8 ? 30 : 10));
      return true;
    }
    if (e.key === "Enter" && (!isIn || at === this.bar)) {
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
