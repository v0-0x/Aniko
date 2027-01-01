// The bar along a video: where it is, how much of it has loaded, and what's
// at the place under the pointer.

import { clock, el, fill, later } from "./ui.js";

/** How far apart two parts of the bar are, in pixels. */
const GAP = 3;

/**
 * `video` gives where it is by `at()`, `duration()` and `loaded()`, and
 * `thumb(at)` the address of its picture there, or nothing. `seek(to)` goes
 * there; `ondrag` is told while it's dragged.
 */
export class SeekBar {
  constructor(video, seek, ondrag) {
    Object.assign(this, { video, seek, ondrag, skips: [], dragged: null });
    this.line = el("span.line");
    this.knob = el("i.knob");
    this.hint = el("span.peek", { hidden: true });
    this.thumb = el("span.thumb");
    this.node = el(
      "div.seek",
      { tabindex: "0", role: "slider", "aria-label": "Where it is", "aria-valuemin": "0" },
      this.line,
      this.knob,
      this.hint,
    );
    // A picture for every place that's passed would keep ffmpeg busy.
    this.loadThumb = later((address) => {
      const image = el("img", { src: address, alt: "" });
      image.addEventListener("load", () => fill(this.thumb, image));
    }, 120);
    this.listen();
    this.cut();
  }

  listen() {
    const { node } = this;
    let isHeld = false;
    const at = (e) => {
      const line = node.getBoundingClientRect();
      return Math.min(1, Math.max(0, (e.clientX - line.left) / line.width)) * this.video.duration();
    };
    const drag = (e) => {
      this.dragged = at(e);
      this.preview(this.dragged);
      this.ondrag();
    };
    node.addEventListener("pointerdown", (e) => {
      if (e.button || !this.video.duration()) return;
      isHeld = true;
      node.setPointerCapture(e.pointerId);
      node.classList.add("held");
      drag(e);
    });
    node.addEventListener("pointermove", (e) => {
      if (isHeld) drag(e);
      else if (e.pointerType === "mouse") this.preview(at(e));
    });
    const drop = (e) => {
      if (!isHeld) return;
      isHeld = false;
      node.classList.remove("held");
      const to = this.dragged;
      this.dragged = null;
      if (e.pointerType !== "mouse") this.hint.hidden = true;
      if (e.type === "pointerup") this.seek(to);
    };
    node.addEventListener("pointerup", drop);
    node.addEventListener("pointercancel", drop);
    node.addEventListener("pointerleave", () => {
      if (!isHeld) this.hint.hidden = true;
    });
  }

  /** Openings, endings and recaps are parts of their own. */
  mark(skips) {
    this.skips = skips;
    this.cut();
  }

  cut() {
    const duration = this.video.duration();
    const edges = this.skips.reduce((all, { start, end }) => all.concat(start, end), []).filter((at) => at > 1 && at < duration - 1);
    const all = [0].concat(edges.sort((a, b) => a - b), duration).filter((at, i, all) => at !== all[i - 1]);
    this.parts = all.slice(1).map((end, i) => {
      const [ready, done] = [el("i"), el("u")];
      const gap = i === all.length - 2 ? 0 : GAP;
      const node = el("span", { style: { left: (all[i] / duration) * 100 + "%", width: `calc(${((end - all[i]) / duration) * 100}% - ${gap}px)` } }, ready, done);
      return { start: all[i], end, ready, done, node };
    });
    // Before it's known how long it is, it's one empty line.
    fill(this.line, duration > 0 ? this.parts.map((part) => part.node) : el("span", { style: { width: "100%" } }));
    this.update();
  }

  /** Where it's shown to be: where it's dragged to, or where it is. */
  at() {
    return this.dragged == null ? this.video.at() : this.dragged;
  }

  update() {
    const { node, parts } = this;
    const [at, duration, loaded] = [this.at(), this.video.duration(), this.video.loaded()];
    const share = ({ start, end }, to) => Math.min(1, Math.max(0, (to - start) / (end - start))) * 100 + "%";
    if (duration > 0) {
      parts.forEach((part) => {
        part.done.style.width = share(part, at);
        part.ready.style.width = share(part, loaded);
      });
      this.knob.style.left = Math.min(1, at / duration) * 100 + "%";
    }
    node.setAttribute("aria-valuemax", Math.floor(duration));
    node.setAttribute("aria-valuenow", Math.floor(at));
    node.setAttribute("aria-valuetext", clock(at));
  }

  preview(at) {
    const duration = this.video.duration();
    if (!duration) return;
    // A picture every 10 seconds.
    const picture = this.video.thumb(Math.floor(at / 10) * 10);
    this.hint.hidden = false;
    const width = this.node.clientWidth;
    const room = Math.min(width / 2, picture ? 104 : 32);
    this.hint.style.left = Math.min(width - room, Math.max(room, (at / duration) * width)) + "px";
    const part = this.skips.find((skip) => at >= skip.start && at < skip.end);
    fill(this.hint, picture && this.thumb, el("b", null, part && el("em", null, `${part.kind} · `), clock(at)));
    if (picture && picture !== this.pictured) this.loadThumb((this.pictured = picture));
  }
}
