// How the page dresses up for a holiday: a drawing on the logo, one behind
// the pages, and what hangs from the bar. What's in the air is in air.js.

import { HEART, startAir, stopAir } from "./air.js";
import { el } from "./ui.js";

const range = (count) => Array.from({ length: count }, (_, i) => i);

const svg = (width, height, content, props) => {
  const box = document.createElement("div");
  box.innerHTML = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" ${props || ""}>${content}</svg>`;
  const drawing = box.firstChild;
  drawing.setAttribute("aria-hidden", "true");
  return drawing;
};

const path = (d, fill) => `<path d="${d}" fill="${fill}"/>`;
const line = (d, width, color, strength) =>
  `<path d="${d}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round" opacity="${strength || 1}"/>`;
const ellipse = (x, y, width, height, fill) => `<ellipse cx="${x}" cy="${y}" rx="${width}" ry="${height}" fill="${fill}"/>`;
const circle = (x, y, radius, fill) => ellipse(x, y, radius, radius, fill);
const box = (x, y, width, height, radius, fill) =>
  `<rect x="${x}" y="${y}" width="${width}" height="${height}" rx="${radius}" fill="${fill}"/>`;

// --- each holiday's little drawing ---------------------------------------------

const ICONS = {
  // A Santa hat.
  christmas: () => path("M5 21C8 12 14 5 23 5c2 4 3 10 4 16Z", "#e5484d") + box(3, 19, 26, 7, 3.5, "#f4f4f5") + circle(23.5, 5, 3.5, "#f4f4f5"),
  // A pumpkin.
  halloween: () =>
    line("M15 9c0-3 1-5 4-6", 2.5, "#65a30d") +
    ellipse(10, 19, 7, 9, "#ea580c") +
    ellipse(22, 19, 7, 9, "#ea580c") +
    ellipse(16, 19, 7.5, 10, "#f97316") +
    path("M10 16l3 3h-4ZM22 16l-3 3h4ZM10.5 23q5.5 4 11 0q-2 1.5-3 .5l-1 1.5-1.5-1.5-1.5 1.5-1-1.5q-1 1-3-.5Z", "#431407"),
  valentine: () => path(HEART, "#f2557a"),
  // A cherry blossom.
  sakura: () =>
    range(5).map((n) => `<g transform="rotate(${n * 72} 16 16)">${ellipse(16, 8.5, 5, 7.5, "#f9a8d4")}</g>`).join("") + circle(16, 16, 3.2, "#fde047"),
  // Sparkles.
  newyear: () =>
    path("M13 3l2.4 7.6L23 13l-7.6 2.4L13 23l-2.4-7.6L3 13l7.6-2.4Z", "#f5c542") +
    path("M24 18l1.3 3.7L29 23l-3.7 1.3L24 28l-1.3-3.7L19 23l3.7-1.3Z", "#fde68a"),
  // A paper lantern.
  summer: () =>
    line("M16 1v4", 1.5, "#a1a1aa") +
    box(7, 7, 18, 18, 9, "#ef4444") +
    box(11, 4, 10, 3, 1, "#3f3f46") +
    box(11, 25, 10, 3, 1, "#3f3f46") +
    line("M8 12h16M7 16h18M8 20h16", 1.2, "#b91c1c"),
};

export function holidayIcon(holiday) {
  return svg(32, 32, ICONS[holiday](), `class="holiday-icon ${holiday}"`);
}

// --- behind the pages ------------------------------------------------------------

/** Scattered, but always the same: the `n`th number from 0 to 1. */
const scattered = (n) => (n * 0.618034) % 1;

/** A few stars, always in the same places. */
const stars = (count, strength, color) =>
  range(count)
    .map((n) => {
      const [x, y] = [scattered(n * 7 + 1) * 1600, scattered(n * 3 + 2) * 340];
      const shine = (0.25 + 0.55 * scattered(n * 5 + 3)) * strength;
      return `<g opacity="${shine.toFixed(2)}">${circle(x.toFixed(0), y.toFixed(0), (0.5 + 1.3 * scattered(n * 11)).toFixed(1), color(n))}</g>`;
    })
    .join("");

const PETAL = "M0 0C-.55-.3-.45-1-.1-1L0-.82L.1-1C.45-1 .55-.3 0 0Z";

function branch() {
  const blossoms = [
    [300, 32, 13, 10], [262, 50, 10, 40], [232, 96, 12, -20], [214, 180, 10, 25], [190, 70, 14, 0],
    [140, 42, 10, 30], [106, 46, 8, -10], [120, 104, 12, 15], [104, 168, 9, 50], [74, 128, 11, -30],
  ];
  const buds = [[330, 22], [244, 120], [160, 86], [90, 150]];
  const petals = range(5).map((n) => `<path d="${PETAL}" transform="rotate(${n * 72})" fill="url(#petal)"/>`).join("");
  return (
    '<linearGradient id="petal" gradientUnits="userSpaceOnUse" x2="0" y2="-1"><stop stop-color="#f472b6"/><stop offset="1" stop-color="#fdf2f8"/></linearGradient>' +
    line("M362 18C300 30 250 60 196 66S110 96 70 130M250 52C238 84 240 112 226 140M196 66C180 46 160 40 140 42M120 104C112 126 116 150 104 170", 4, "#5b3a37") +
    line("M226 140c-6 16-4 30-12 42M140 42c-14-2-26 6-36 4", 2.4, "#5b3a37") +
    blossoms.map(([x, y, size, turn]) => `<g transform="translate(${x} ${y}) rotate(${turn}) scale(${size})">${petals}${circle(0, 0, 0.16, "#fde047")}</g>`).join("") +
    buds.map(([x, y]) => ellipse(x, y, 3.5, 5, "#f472b6")).join("")
  );
}

/** Soft hearts, each with its place, size, strength and how blurred it is. */
const hearts = (all) =>
  all
    .map(([x, y, size, strength, blur]) => {
      const soft = blur ? ` style="filter:blur(${blur}px)"` : "";
      return `<g opacity="${strength}"${soft}><path d="${HEART}" fill="#f472b6" transform="translate(${x} ${y}) scale(${size / 32})"/></g>`;
    })
    .join("");

const BACKDROPS = {
  halloween: () =>
    svg(
      260,
      220,
      '<radialGradient id="haze"><stop stop-color="#fdba74" stop-opacity=".16"/><stop offset="1" stop-color="#fdba74" stop-opacity="0"/></radialGradient>' +
        '<radialGradient id="face" cx=".4" cy=".37" r=".68"><stop stop-color="#fffbeb" stop-opacity=".26"/><stop offset="1" stop-color="#fde68a" stop-opacity=".14"/></radialGradient>' +
        circle(150, 95, 110, "url(#haze)") +
        circle(150, 95, 44, "url(#face)") +
        [[136, 84, 8], [163, 108, 11], [158, 78, 5]].map(([x, y, size]) => circle(x, y, size, "rgba(0,0,0,.06)")).join(""),
      'class="moon"',
    ),
  sakura: () => svg(360, 230, branch(), 'class="branch"'),
  valentine: () => [
    svg(260, 180, hearts([[80, 24, 60, 0.1, 5], [150, 90, 34, 0.14, 2], [20, 110, 22, 0.12, 0], [190, 20, 18, 0.16, 0]]), 'class="upper"'),
    svg(260, 180, hearts([[30, 20, 70, 0.08, 5], [120, 90, 28, 0.12, 2], [20, 120, 20, 0.14, 0]]), 'class="lower"'),
  ],
  // A night sky with gold in it.
  newyear: () => svg(1600, 340, stars(70, 0.7, (n) => (n % 5 ? "#e0e7ff" : "#fde68a")), 'class="stars" preserveAspectRatio="xMidYMin slice"'),
  summer: () => svg(1600, 340, stars(40, 0.5, () => "#ccfbf1"), 'class="stars" preserveAspectRatio="xMidYMin slice"'),
  christmas: () =>
    svg(
      1000,
      64,
      path("M0 40C80 30 140 46 230 38S380 26 470 36 640 48 730 38 880 28 1000 36V64H0Z", "rgba(248,250,252,.07)") +
        path("M0 50C100 42 170 56 270 50S420 40 520 48 700 58 800 50 920 44 1000 48V64H0Z", "rgba(248,250,252,.08)"),
      'class="snow" preserveAspectRatio="none"',
    ),
};

// --- what hangs from the bar ---------------------------------------------------------

/** A wire that dips between its hooks. `make` gets where each dip starts. */
function wire(width, span, sag, color, make) {
  const count = Math.max(2, Math.round(width / span));
  const step = width / count;
  const dips = range(count).map((n) => `M${n * step} 2q${step / 2} ${2 * sag} ${step} 0`);
  return line(dips.join(""), 1.5, color) + range(count).map((n) => make(n * step, step, n)).join("");
}

function lights(width) {
  const SAG = 10;
  const COLORS = ["#ef4444", "#22c55e", "#facc15", "#60a5fa", "#f97316"];
  const bulb = (x, y, n) => {
    const color = COLORS[n % COLORS.length];
    const delay = (n * -0.37).toFixed(2);
    return (
      `<g transform="translate(${x.toFixed(1)} ${y})">${box(-1.8, -1, 3.6, 3.4, 0.8, "#3f3f46")}` +
      `<g class="bulb" style="animation-delay:${delay}s"><g opacity=".25">${circle(0, 7, 9, color)}</g>${ellipse(0, 6.8, 2.9, 4.4, color)}</g>` +
      `${ellipse(-1, 5.2, 0.7, 1.5, "rgba(255,255,255,.55)")}</g>`
    );
  };
  // A quarter along each dip, at its bottom, and at three quarters.
  const along = [[0.25, 0.75], [0.5, 1], [0.75, 0.75]];
  const bulbs = (x, step, n) => along.map(([share, down], i) => bulb(x + step * share, 2 + SAG * down, n * 3 + i)).join("");
  return svg(width, 40, wire(width, 116, SAG, "#1f2a1f", bulbs), `width="${width}" height="40"`);
}

function lanterns(width) {
  const SAG = 7;
  const COLORS = {
    red: ["#b91c1c", "#ef4444", "#7f1d1d", "#fca5a5"],
    white: ["#e7e5e4", "#fffbeb", "#a8a29e", "#fde68a"],
  };
  const paper = (name) => {
    const [side, middle] = COLORS[name];
    return `<linearGradient id="${name}"><stop stop-color="${side}"/><stop offset=".5" stop-color="${middle}"/><stop offset="1" stop-color="${side}"/></linearGradient>`;
  };
  const lantern = (x, step, n) => {
    const name = n % 3 === 2 ? "white" : "red";
    const [, , rib, tassel] = COLORS[name];
    return (
      `<g transform="translate(${(x + step / 2).toFixed(1)} ${2 + SAG}) scale(.78)"><g class="lantern" style="animation-delay:${(n * -0.7).toFixed(1)}s">` +
      circle(0, 24, 26, "url(#halo)") +
      line("M0 0v6", 1.2, "#52525b") +
      box(-11, 8, 22, 30, 11, `url(#${name})`) +
      line("M-10.5 15q10.5 1.5 21 0M-10.5 22q10.5 1.5 21 0M-10.5 29q10.5 1.5 21 0", 0.8, rib, 0.7) +
      box(-6, 5, 12, 4, 1, "#27272a") +
      box(-6, 37, 12, 4, 1, "#27272a") +
      line("M0 41v7M-2 48h4", 1, tassel) +
      "</g></g>"
    );
  };
  const halo = '<radialGradient id="halo"><stop stop-color="#fdba74" stop-opacity=".45"/><stop offset="1" stop-color="#fdba74" stop-opacity="0"/></radialGradient>';
  const all = halo + paper("red") + paper("white") + wire(width, 150, SAG, "#3f3f46", lantern);
  return svg(width, 60, all, `width="${width}" height="60"`);
}

/** In a corner, with its spider on a thread. */
function cobweb() {
  const angles = [0, 14, 29, 45, 61, 76, 90];
  const at = (angle, reach) =>
    [Math.cos, Math.sin].map((f) => (f((angle / 180) * Math.PI) * reach).toFixed(1)).join(" ");
  const threads = angles.map((angle) => `M0 0L${at(angle, 120)}`);
  [0.22, 0.4, 0.58, 0.76, 0.94].forEach((share) =>
    angles.slice(1).forEach((angle, i) => {
      const middle = (angles[i] + angle) / 2;
      threads.push(`M${at(angles[i], share * 120)}Q${at(middle, share * 103)} ${at(angle, share * 120)}`);
    }),
  );
  const spider =
    line("M-3-1-8-5M-3 1-9 1M-3 3-8 7M3-1 8-5M3 1 9 1M3 3 8 7", 1, "#a78bfa") + ellipse(0, 0, 3.5, 4.5, "#a78bfa") + circle(0, -5.5, 2.4, "#a78bfa");
  const all = line(threads.join(""), 0.9, "#e9d5ff", 0.2) + line("M12 12V136", 0.8, "#e9d5ff", 0.24) + `<g opacity=".6" transform="translate(12 144)">${spider}</g>`;
  return svg(170, 170, all, 'width="170" height="170"');
}

const GARLANDS = { christmas: lights, summer: lanterns, halloween: cobweb };

// --- all of it --------------------------------------------------------------------------

let worn = null;
let wornWidth = 0;

/** Dresses the page up, or makes it plain again without a holiday. */
export function dress(holiday, moves) {
  if (moves && holiday) startAir(holiday);
  else stopAir();
  document.body.classList.toggle("moving", Boolean(moves));
  if (worn === holiday && wornWidth === innerWidth) return;
  [worn, wornWidth] = [holiday, innerWidth];
  document.querySelectorAll(".backdrop, .garland").forEach((old) => old.remove());
  document.body.classList.toggle("hung", holiday === "christmas" || holiday === "summer");
  if (!holiday) return;
  const garland = GARLANDS[holiday];
  document.body.prepend(el("div.backdrop", null, BACKDROPS[holiday](), el("i")));
  if (garland) document.body.append(el("div.garland", null, garland(document.documentElement.clientWidth)));
}

addEventListener("resize", () => worn && dress(worn, document.body.classList.contains("moving")));
