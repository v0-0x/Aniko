// What's in the air on a holiday: snow, petals, hearts, bats, fireflies and
// fireworks. Where each thing is follows from the time alone.

import { el } from "./ui.js";

/** A heart, 32 large. */
export const HEART = "M16 28C14 26 3 19 3 11a6.5 6.5 0 0 1 13-1 6.5 6.5 0 0 1 13 1c0 8-11 15-13 17Z";

const TURN = Math.PI * 2;
const { abs, cos, exp, floor, max, min, sin } = Math;

/** Milliseconds between two pictures: enough for something that drifts. */
const FRAME = 33;

// --- the things ------------------------------------------------------------------

/**
 * What's always the same of the `number`th thing: all from 0 to 1, but for
 * the phase, which is an angle.
 */
function thing(number) {
  const share = (salt) => {
    let mixed = Math.imul(number * 5 + salt, 0x9e3779b9);
    mixed = Math.imul(mixed ^ (mixed >>> 15), 0x85ebca6b);
    return ((mixed ^ (mixed >>> 13)) & 0xffff) / 0xffff;
  };
  return { x: share(0), y: share(1), size: share(2), speed: share(3), phase: share(4) * TURN };
}

const things = [];
const kept = (number) => (things[number] = things[number] || thing(number));

/** So many points a second, and somewhere else at the top once it's past the bottom. */
function falling(one, { width, height }, time, speed) {
  const all = height + 40;
  const way = one.y * all + time * speed;
  return [((one.x + floor(way / all) * 0.618) % 1) * width, (way % all) - 20];
}

/** How far the wind has blown by now: back and forth, unevenly. */
function blown(time) {
  const gust = (strength, speed, phase) => (-strength / speed) * (cos(time * speed + phase) - cos(phase));
  return gust(0.6, 0.13, 0) + gust(0.3, 0.37, 1.3) + gust(0.4, 0.071, 4);
}

/** Back in at the other side once it's out of the window. */
function around(width, x) {
  const all = width + 90;
  return ((((x + 45) % all) + all) % all) - 45;
}

// --- drawing them -------------------------------------------------------------------

let drawings = {};

/** A drawing that's made once, `size` points large. */
function drawing(name, size, draw) {
  if (!drawings[name]) {
    const scale = min(devicePixelRatio || 1, 2);
    const canvas = el("canvas", { width: size * scale, height: size * scale });
    const paper = canvas.getContext("2d");
    paper.scale(scale, scale);
    draw(paper);
    drawings[name] = canvas;
  }
  return drawings[name];
}

function stamp(air, drawing, x, y, width, height, turn, strength) {
  air.globalAlpha = max(0, min(1, strength));
  air.save();
  air.translate(x, y);
  if (turn) air.rotate(turn);
  air.drawImage(drawing, -width / 2, -height / 2, width, height);
  air.restore();
}

function fill(paper, path, color) {
  paper.fillStyle = color;
  paper.fill(new Path2D(path));
}

function stroke(paper, path, width, color) {
  Object.assign(paper, { strokeStyle: color, lineWidth: width, lineCap: "round" });
  paper.stroke(new Path2D(path));
}

function fade(paper, height, ...colors) {
  const all = paper.createLinearGradient(0, 0, 0, height);
  colors.forEach((color, i) => all.addColorStop(i / (colors.length - 1), color));
  return all;
}

/** A soft light, brightest in the middle. */
const light = (color) =>
  drawing("light" + color, 64, (paper) => {
    const glow = paper.createRadialGradient(32, 32, 0, 32, 32, 32);
    glow.addColorStop(0, color);
    glow.addColorStop(1, color + "00");
    paper.fillStyle = glow;
    paper.fillRect(0, 0, 64, 64);
  });

const crystal = () =>
  drawing("crystal", 32, (paper) => {
    paper.translate(16, 16);
    for (let arm = 0; arm < 6; arm += 1) {
      stroke(paper, "M0 0V-13M0-6.7L-3.8-10.5M0-6.7L3.8-10.5M0-10.2L-2.7-13M0-10.2L2.7-13", 1.4, "#fff");
      paper.rotate(TURN / 6);
    }
  });

const petal = (pale, deep) =>
  drawing("petal" + deep, 32, (paper) => {
    paper.translate(16, 1.6);
    const color = fade(paper, 28.8, pale, deep);
    paper.fillStyle = color;
    paper.fill(new Path2D("M0 28.8C-13.7 19.4-8.6 2.2-2.3 1.2L0 4.9L2.3 1.2C8.6 2.2 13.7 19.4 0 28.8Z"));
    stroke(paper, "M0 25.9Q.9 14.4 0 6.5", 0.7, "rgba(255,255,255,.35)");
  });

const blossom = () =>
  drawing("blossom", 48, (paper) => {
    paper.translate(24, 24);
    const color = fade(paper, -22, "#f472b6", "#fdf2f8");
    for (let n = 0; n < 5; n += 1) {
      paper.fillStyle = color;
      paper.fill(new Path2D("M0 0C-12.1-6.6-9.9-22-2.2-22L0-18L2.2-22C9.9-22 12.1-6.6 0 0Z"));
      paper.rotate(TURN / 5);
    }
    fill(paper, "M-3.5 0a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0", "#fde047");
  });

const heart = (pale, deep) =>
  drawing("heart" + deep, 48, (paper) => {
    // Room around it for its glow.
    paper.translate(6, 6);
    paper.scale(1.125, 1.125);
    Object.assign(paper, { shadowColor: deep, shadowBlur: 8 });
    paper.fillStyle = fade(paper, 28, pale, deep);
    paper.fill(new Path2D(HEART));
    paper.shadowBlur = 0;
    paper.translate(9, 10);
    paper.rotate(-0.6);
    fill(paper, "M-3.4 0a3.4 1.9 0 1 0 6.8 0a3.4 1.9 0 1 0-6.8 0", "rgba(255,255,255,.45)");
  });

const sparkle = () =>
  drawing("sparkle", 16, (paper) => fill(paper, "M8 1.5Q8 8 14.5 8Q8 8 8 14.5Q8 8 1.5 8Q8 8 8 1.5Z", "#fff"));

/** `lift` is how far its wings' tips are up, from -1 to 1. */
const bat = (pose, lift) =>
  drawing("bat" + pose, 64, (paper) => {
    // Half its span, which reaches to the drawing's edge.
    const S = 32;
    paper.translate(S, S);
    [-1, 1].forEach((side) => {
      const tip = [side * S * (0.95 - abs(lift) * 0.12), -lift * S * 0.55];
      paper.beginPath();
      paper.moveTo(side * S * 0.1, -S * 0.12);
      paper.bezierCurveTo(side * S * 0.35, -S * 0.2 + tip[1] * 0.6, side * S * 0.7, tip[1] - S * 0.18, tip[0], tip[1]);
      // Three scallops back to the body.
      let last = tip;
      [1, 2, 3].forEach((n) => {
        const share = n / 3;
        const x = side * S * (0.95 - share * 0.85) * (1 - abs(lift) * 0.1);
        const next = [x, tip[1] * (1 - share) + S * 0.12 * share];
        const dent = S * (0.05 + 0.1 * (1 - abs(lift)));
        paper.quadraticCurveTo((last[0] + next[0]) / 2, (last[1] + next[1]) / 2 - dent, next[0], next[1]);
        last = next;
      });
      paper.fillStyle = "#7d6a9c";
      paper.fill();
    });
    fill(paper, "M-4.5 .6a4.5 8.3 0 1 0 9 0a4.5 8.3 0 1 0-9 0", "#5e4f78");
    fill(paper, "M-3.2-5.8L-2.6-11.5L-.6-7.7H.6L2.6-11.5L3.2-5.8Z", "#5e4f78");
    // Its eyes catch the light.
    fill(paper, "M-2.1-5.8a.7 .7 0 1 0 1.4 0a.7 .7 0 1 0-1.4 0M.7-5.8a.7 .7 0 1 0 1.4 0a.7 .7 0 1 0-1.4 0", "#fdba74");
  });

// --- each holiday's ---------------------------------------------------------------------

/** A large window gets more of them, but not without end. */
const many = ({ width, height }, most) => max(4, floor(most * min(1.2, (width * height) / (1920 * 1080))));

/** Far flakes are small, slow and faint. Of the near ones some are crystals. */
function snow(air, page, time) {
  const wind = blown(time);
  for (let n = 0; n < many(page, 150); n += 1) {
    const flake = kept(n);
    const depth = n % 20 < 10 ? 0 : n % 20 < 17 ? 1 : 2;
    const isCrystal = n % 20 === 19;
    const [x, y] = falling(flake, page, time, 14 + depth * 15 + 12 * flake.speed);
    const sway = sin(time * 0.7 + flake.phase) * 6 * (depth + 1);
    const size = isCrystal ? 12 + 8 * flake.size : 3 + 3.5 * depth + 2.5 * flake.size;
    const turn = isCrystal ? flake.phase + time * (flake.speed - 0.5) * 1.6 : 0;
    const at = around(page.width, x + wind * (10 + 16 * depth)) + sway;
    stamp(air, isCrystal ? crystal() : light("#ffffff"), at, y, size, size, turn, 0.4 + 0.22 * depth + 0.1 * flake.speed);
  }
}

/** Two-toned petals that tumble in the wind, and now and then a blossom. */
function petals(air, page, time) {
  const TONES = [["#fff1f5", "#f9a8d4"], ["#ffe4ec", "#f472b6"], ["#fdf2f8", "#fbcfe8"]];
  const wind = blown(time);
  for (let n = 0; n < many(page, 64); n += 1) {
    const one = kept(n);
    const isWhole = n % 14 === 13;
    const [x, y] = falling(one, page, time, 22 + 30 * one.size);
    const at = around(page.width, x + time * (8 + 18 * one.speed) + wind * 30);
    const flip = one.phase + time * (1.4 + 2 * one.speed);
    const size = isWhole ? 20 + 8 * one.size : 14 + 16 * one.size;
    const width = size * max(0.12, abs(cos(flip)));
    const height = size * (0.75 + 0.25 * abs(sin(flip * 0.7)));
    const turn = one.phase + time * (one.speed - 0.5) * 3.2;
    stamp(air, isWhole ? blossom() : petal(...TONES[n % 3]), at, y, width, height, turn, 0.6 + 0.35 * one.size);
  }
}

/** Hearts that rise and fade near the top, with sparkles among them. */
function hearts(air, page, time) {
  const TONES = [["#ffb3c7", "#f2557a"], ["#fda4af", "#e11d48"], ["#fbcfe8", "#ec4899"]];
  for (let n = 0; n < many(page, 28); n += 1) {
    const one = kept(n);
    const [from, down] = falling(one, page, time, 14 + 30 * one.size);
    const [x, y] = [from + sin(time * 0.9 + one.phase) * (10 + 20 * one.speed), page.height - down];
    const size = (19 + 35 * one.size) * (1 + sin(time * 2.2 + one.phase) * 0.04);
    const shown = max(0, min(1, y / (page.height * 0.3)));
    stamp(air, heart(...TONES[n % 3]), x, y, size, size, sin(time * 0.8 + one.phase) * 0.22, (0.35 + 0.45 * one.size) * shown);

    // Each has a sparkle by it now and then.
    const EVERY = 5;
    const turn = time / EVERY + one.speed;
    const life = ((turn % 1) * EVERY) / 0.8;
    if (life >= 1) continue;
    const near = thing(n + floor(turn) * 97);
    const large = 6 + 6 * near.size;
    stamp(air, sparkle(), x + (near.x - 0.5) * 60, y + (near.y - 0.5) * 60, large, large, life, sin(life * Math.PI) * 0.9);
  }
}

/** A few at a time, some farther away: they flap across, and swoop. */
function bats(air, page, time) {
  const COUNT = 7;
  const POSES = 8;
  for (let n = 0; n < COUNT; n += 1) {
    const one = kept(n);
    const speed = 60 + 120 * one.size;
    // A while out of sight between two flights.
    const span = page.width + 160 + speed * 7;
    const way = one.x * span + time * speed;
    const flight = thing(n + COUNT * floor(way / span));
    const along = (way % span) - 80;
    if (along > page.width + 80) continue;
    const x = flight.speed < 0.5 ? page.width - along : along;
    const bob = sin(time * 1.7 + one.phase) * (8 + 18 * one.speed);
    const swoop = Math.pow(max(0, sin(time * 0.45 + one.phase)), 3) * (30 + 60 * one.y);
    const y = page.height * (0.05 + 0.55 * flight.y) + bob + swoop;
    const flap = sin(time * (6 + 3 * one.speed) * Math.PI + one.phase);
    const pose = Math.round(((flap + 1) / 2) * POSES);
    const size = (9 + 20 * one.size) * 2;
    stamp(air, bat(pose, (pose / POSES) * 2 - 1), x, y, size, size, sin(time * 0.9 + one.phase) * 0.12, 0.55 + 0.4 * one.size);
  }
}

/** Low on the page, each lit up now and then. */
function fireflies(air, page, time) {
  air.globalCompositeOperation = "lighter";
  for (let n = 0; n < many(page, 42); n += 1) {
    const fly = kept(n);
    const way = (speed, turn) => sin(time * speed * (0.5 + fly.speed) + turn);
    const x = fly.x * page.width + way(0.23, fly.phase) * 50 + way(0.71, fly.phase * 3) * 16;
    const y = (0.3 + 0.7 * fly.y) * page.height + way(0.31, fly.phase * 2) * 28 + way(0.53, fly.phase) * 12;
    const turn = (time / (2.2 + 2.8 * fly.speed) + fly.phase) % 1;
    const lit = turn < 0.3 ? Math.pow(sin((turn / 0.3) * Math.PI), 2) : 0;
    const size = 0.7 + 0.6 * fly.size;
    const halo = size * 70 * (0.6 + 0.4 * lit);
    stamp(air, light("#bef264"), x, y, halo, halo, 0, 0.05 + 0.33 * lit);
    stamp(air, light("#fef9c3"), x, y, size * 10, size * 10, 0, 0.25 + 0.75 * lit);
  }
}

// --- the fireworks ------------------------------------------------------------------------

const COLORS = ["#f5c542", "#fb7185", "#60a5fa", "#34d399", "#c084fc", "#f97316", "#f472b6"];

/** Sparks that fly from the same place at once, by a rocket's kind. */
function bursts(rocket, number) {
  const color = COLORS[(number * 3) % COLORS.length];
  const burst = (count, slowest, fastest, color, lasts, more) =>
    Object.assign({ count, slowest, fastest, color, lasts, drag: 1.5, gravity: 80 }, more);
  const kind = floor(rocket.size * 5);
  if (kind < 2) return [burst(70, 60, 200, color, 1.6), burst(20, 30, 90, "#fff7ed", 0.9)];
  if (kind === 2) return [burst(48, 170, 170, color, 1.3), burst(24, 95, 95, COLORS[(number * 3 + 2) % COLORS.length], 1.1)];
  // A willow, whose sparks droop and linger.
  if (kind === 3) return [burst(70, 70, 170, "#fbbf24", 3, { drag: 2.2, gravity: 46 })];
  return [burst(60, 50, 180, "#fef3c7", 1.3, { crackles: true })];
}

function sparks(air, x, y, burst, since, salt) {
  if (since > burst.lasts) return;
  // Slowed down by the air, while they fall ever faster.
  const still = exp(-burst.drag * since);
  const slowed = (1 - still) / burst.drag;
  const fallen = (burst.gravity * (since - slowed)) / burst.drag;
  const falls = burst.gravity * slowed;
  Object.assign(air, { strokeStyle: burst.color, lineWidth: 1.6 });
  for (let n = 0; n < burst.count; n += 1) {
    const spark = thing(salt + n);
    const share = since / (burst.lasts * (0.7 + 0.3 * spark.speed));
    if (share > 1) continue;
    // Some flash at the end.
    if (burst.crackles && share > 0.55 && thing(salt + n + floor(since * 30) * 7).x < 0.5) continue;
    const angle = (n / burst.count) * TURN + (spark.x - 0.5) * 0.08;
    const speed = burst.slowest + (burst.fastest - burst.slowest) * spark.size;
    const [wx, wy] = [cos(angle) * speed, sin(angle) * speed];
    const [px, py] = [x + wx * slowed, y + wy * slowed + fallen];
    const fade = 1 - share;
    air.globalAlpha = fade * 0.85;
    air.beginPath();
    air.moveTo(px - wx * still * 0.05, py - (wy * still + falls) * 0.05);
    air.lineTo(px, py);
    air.stroke();
    const size = 7 * (0.6 + 0.6 * fade);
    stamp(air, light(burst.color), px, py, size, size, 0, fade * 0.85);
  }
}

/** A rocket on its way up, with sparks behind it. */
function rise(air, page, x, y, since, lasts) {
  const at = (time, drift, size, strength) => {
    const share = max(0, min(1, time / lasts));
    const from = page.height + 10;
    stamp(air, light("#fde68a"), x - 12 * (1 - share) + drift, from + (y - from) * share, size, size, 0, strength);
  };
  at(since, 0, 10, 0.9);
  for (let n = 1; n < 9; n += 1) at(since - n * 0.05, sin(since * 40 + n * 2) * 3, 4, 0.7 * (1 - (n * 0.05) / 0.45));
}

function fireworks(air, page, time) {
  const [SITES, EVERY, RISE] = [4, 8, 1.3];
  air.globalCompositeOperation = "lighter";
  for (let site = 0; site < SITES; site += 1) {
    const now = time + EVERY * (site / SITES + 1);
    const number = floor(now / EVERY) * SITES + site;
    const rocket = thing(number);
    // Not in step with the others.
    const since = (now % EVERY) - rocket.speed * 1.5;
    if (since < 0) continue;
    const [x, y] = [(0.12 + 0.76 * rocket.x) * page.width, (0.1 + 0.32 * rocket.y) * page.height];
    if (since < RISE) rise(air, page, x, y, since, RISE);
    else bursts(rocket, number).forEach((burst, i) => sparks(air, x, y, burst, since - RISE, number * 1000 + i * 500));
  }
}

const AIR = { christmas: snow, sakura: petals, valentine: hearts, halloween: bats, summer: fireflies, newyear: fireworks };

// --- showing them -----------------------------------------------------------------------------

let canvas = null;
let shown = null;
let last = 0;
let next = 0;

function draw(now) {
  next = requestAnimationFrame(draw);
  // Not under a video or a chapter.
  if (now - last < FRAME || document.body.classList.contains("full")) return;
  last = now;
  const page = { width: innerWidth, height: innerHeight };
  const scale = min(devicePixelRatio || 1, 2);
  const [width, height] = [Math.round(page.width * scale), Math.round(page.height * scale)];
  if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
  const air = canvas.getContext("2d");
  air.setTransform(scale, 0, 0, scale, 0, 0);
  air.globalCompositeOperation = "source-over";
  air.clearRect(0, 0, page.width, page.height);
  // It starts over before the time is too large to be exact.
  AIR[shown](air, page, (Date.now() / 1000) % 36000);
}

export function stopAir() {
  if (!canvas) return;
  cancelAnimationFrame(next);
  canvas.remove();
  [canvas, shown, drawings] = [null, null, {}];
}

export function startAir(holiday) {
  // Those who asked their device for less motion get none here either.
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return stopAir();
  if (shown === holiday) return;
  stopAir();
  shown = holiday;
  canvas = el("canvas.air", { "aria-hidden": "true" });
  document.body.append(canvas);
  next = requestAnimationFrame(draw);
}
