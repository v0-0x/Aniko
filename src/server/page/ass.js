// Subtitles on a video: styled ones as their makers wrote them (ASS), and
// plain ones in the look from the settings.

import { el } from "./ui.js";

// --- reading them ----------------------------------------------------------------

const seconds = (text) => text.trim().split(":").reduce((all, part) => all * 60 + Number(part), 0);

/** WebVTT as `[{ start, end, text }]`. */
export function readVtt(text) {
  const cues = [];
  text.replace(/\r/g, "").split(/\n{2,}/).forEach((block) => {
    const lines = block.split("\n");
    const at = lines.findIndex((line) => line.includes("-->"));
    if (at < 0) return;
    const [start, end] = lines[at].split("-->").map((t) => seconds(t.trim().split(/\s/)[0].replace(",", ".")));
    const said = lines.slice(at + 1).join("\n").trim();
    if (said && end > start) cues.push({ start, end, text: said });
  });
  return cues.sort((a, b) => a.start - b.start);
}

/** `&HAABBGGRR` as a color and how much it's seen. */
function color(text) {
  const n = parseInt(String(text).replace(/[&H]/gi, ""), 16) || 0;
  return { rgb: [n & 255, (n >> 8) & 255, (n >> 16) & 255], alpha: 1 - ((n >>> 24) & 255) / 255 };
}

const css = ({ rgb, alpha }) => `rgba(${rgb.join(",")},${alpha})`;

/** The color of what's written: a song's words have another until they're sung. */
const ink = (style) => css(style.isUnsung ? style.c2 : style.c1);

/** What a style line says, by the names of its format line. */
function readStyle(row, isOld) {
  const number = (name, usual) => (Number.isFinite(parseFloat(row[name])) ? parseFloat(row[name]) : usual);
  const isOn = (name) => number(name, 0) !== 0;
  let align = number("alignment", 2);
  // The first version counted otherwise: 5 to 7 at the top.
  if (isOld) align = oldAlign(align);
  return {
    font: (row.fontname || "Arial").replace(/^@/, ""),
    size: number("fontsize", 18),
    c1: color(row.primarycolour),
    c2: color(row.secondarycolour || row.primarycolour),
    c3: color(row.outlinecolour || row.tertiarycolour),
    c4: color(row.backcolour),
    bold: isOn("bold"),
    italic: isOn("italic"),
    underline: isOn("underline"),
    strike: isOn("strikeout"),
    scaleX: number("scalex", 100),
    scaleY: number("scaley", 100),
    spacing: number("spacing", 0),
    rz: number("angle", 0),
    rx: 0,
    ry: 0,
    box: number("borderstyle", 1) === 3,
    border: number("outline", 2),
    shadow: number("shadow", 2),
    blur: 0,
    align,
    left: number("marginl", 10),
    right: number("marginr", 10),
    vertical: number("marginv", 10),
  };
}

const oldAlign = (n) => (n >= 9 ? n - 5 : n >= 5 ? n + 2 : n) || 2;

/** The script's size, styles and lines. */
export function readAss(text) {
  const script = { width: 0, height: 0, wrap: 0, styles: {}, events: [] };
  let part = "";
  let format = [];
  text.replace(/^\uFEFF/, "").split(/\r?\n/).forEach((line) => {
    if (line.startsWith("[")) {
      part = line.trim().toLowerCase();
      return;
    }
    const at = line.indexOf(":");
    if (at < 0 || line.startsWith(";")) return;
    const [name, value] = [line.slice(0, at).trim().toLowerCase(), line.slice(at + 1).trim()];
    if (part === "[script info]") {
      if (name === "playresx") script.width = parseFloat(value) || 0;
      if (name === "playresy") script.height = parseFloat(value) || 0;
      if (name === "wrapstyle") script.wrap = Number(value) || 0;
    } else if (name === "format") {
      format = value.split(",").map((f) => f.trim().toLowerCase());
    } else if (name === "style" || name === "dialogue") {
      // The last one is the text, with commas of its own.
      const parts = value.split(",");
      const rest = parts.splice(format.length - 1).join(",");
      const row = {};
      parts.concat(rest).forEach((v, i) => (row[format[i]] = v.trim()));
      if (name === "style") script.styles[row.name.replace(/^\*/, "")] = readStyle(row, part === "[v4 styles]");
      else script.events.push(readEvent(row, script.events.length));
    }
  });
  if (!script.width && !script.height) [script.width, script.height] = [384, 288];
  if (!script.width) script.width = (script.height * 4) / 3;
  if (!script.height) script.height = (script.width * 3) / 4;
  script.events.sort((a, b) => a.start - b.start);
  return script;
}

function readEvent(row, order) {
  const text = row.text || "";
  return {
    order,
    layer: parseInt(row.layer, 10) || 0,
    start: seconds(row.start || "0"),
    end: seconds(row.end || "0"),
    style: (row.style || "Default").replace(/^\*/, ""),
    left: parseInt(row.marginl, 10) || 0,
    right: parseInt(row.marginr, 10) || 0,
    vertical: parseInt(row.marginv, 10) || 0,
    parts: split(text),
    // Drawn again and again, as it changes while it's shown.
    isMoving: /\\(t\s*\(|move|fad)/i.test(text),
    sungAt: sungAt(text),
  };
}

/** When each part of a song's line is sung, in milliseconds from its start. */
function sungAt(text) {
  const lengths = text.match(/\\k[fo]?\d+/gi) || [];
  let at = 0;
  return lengths.map((length) => {
    const start = at;
    at += parseInt(length.replace(/\D/g, ""), 10) * 10;
    return start;
  });
}

/** The text between tags, each with the tags before it. */
function split(text) {
  const parts = [];
  text.split(/(\{[^}]*\})/).forEach((piece) => {
    if (!piece) return;
    if (piece[0] === "{") parts.push({ tags: readTags(piece.slice(1, -1)), text: "" });
    else if (parts.length && !parts[parts.length - 1].text) parts[parts.length - 1].text = piece;
    else parts.push({ tags: [], text: piece });
  });
  return parts;
}

/** `\pos(1,2)\b1` as `[["pos", ["1", "2"]], ["b", ["1"]]]`. */
function readTags(text) {
  const tags = [];
  const names = /^(i?clip|move|pos|org|fade?|alpha|[1-4]?c|[1-4]a|an|a|bord|[xy]?bord|[xy]?shad|blur|be|fscx|fscy|fsp|fs|fn|fr[xyz]?|fa[xy]|fe|b|i|u|s|q|r|pbo|p|K|k[fot]?|t)/;
  let rest = text;
  for (let at = rest.indexOf("\\"); at >= 0; at = rest.indexOf("\\")) {
    rest = rest.slice(at + 1);
    const name = names.exec(rest);
    if (!name) continue;
    rest = rest.slice(name[0].length);
    if (rest.trimStart()[0] === "(") {
      let depth = 0;
      let end = 0;
      for (; end < rest.length; end += 1) {
        if (rest[end] === "(") depth += 1;
        if (rest[end] === ")" && (depth -= 1) === 0) break;
      }
      const inside = rest.slice(rest.indexOf("(") + 1, end);
      rest = rest.slice(end + 1);
      const tagsAt = name[0] === "t" ? inside.indexOf("\\") : -1;
      const values = (tagsAt < 0 ? inside : inside.slice(0, tagsAt)).split(",").map((v) => v.trim());
      if (tagsAt >= 0) tags.push(["t", values.filter(Boolean), readTags(inside.slice(tagsAt))]);
      else tags.push([name[0], values]);
    } else {
      const end = rest.indexOf("\\");
      tags.push([name[0], [(end < 0 ? rest : rest.slice(0, end)).trim()]]);
    }
  }
  return tags;
}

// --- drawing them -------------------------------------------------------------------------

/** How much larger a font's lines are than its letters: ASS counts lines. */
const heights = {};

function lineHeight(font) {
  if (!heights[font]) {
    const paint = document.createElement("canvas").getContext("2d");
    paint.font = `100px ${font}`;
    const size = paint.measureText("x");
    const all = size.fontBoundingBoxAscent + size.fontBoundingBoxDescent;
    heights[font] = all > 0 ? all / 100 : 1.2;
  }
  return heights[font];
}

/** Changes a style by its tags. `t` is how far between them it is, 0 to 1. */
function apply(style, tags, base, line, at) {
  const mix = (from, to, t) => from + (to - from) * t;
  const run = (tags, t) =>
    tags.forEach(([name, values, inner]) => {
      const value = values[0] || "";
      const number = parseFloat(value);
      const set = (key, usual) => (style[key] = mix(style[key], Number.isFinite(number) ? number : usual, t));
      const paint = (key) => {
        if (!value) return void (style[key] = base[key]);
        const { rgb } = color(value);
        style[key] = { rgb: rgb.map((c, i) => Math.round(mix(style[key].rgb[i], c, t))), alpha: style[key].alpha };
      };
      const see = (key) => {
        const { alpha } = value ? { alpha: 1 - parseInt(value.replace(/[&H]/gi, ""), 16) / 255 } : base[key];
        style[key] = { rgb: style[key].rgb, alpha: mix(style[key].alpha, alpha, t) };
      };
      if (t < 0.5 && ["b", "i", "u", "s", "fn"].includes(name)) return;
      switch (name) {
        case "c":
        case "1c": return paint("c1");
        case "2c": return paint("c2");
        case "3c": return paint("c3");
        case "4c": return paint("c4");
        case "alpha": return ["c1", "c2", "c3", "c4"].forEach(see);
        case "1a": return see("c1");
        case "2a": return see("c2");
        case "3a": return see("c3");
        case "4a": return see("c4");
        case "fs":
          // `\fs+2` is that much larger.
          if (/^[+-]/.test(value)) style.size *= 1 + (number / 10) * t;
          else set("size", base.size);
          return;
        case "fscx": return set("scaleX", base.scaleX);
        case "fscy": return set("scaleY", base.scaleY);
        case "fsp": return set("spacing", base.spacing);
        case "fr":
        case "frz": return set("rz", base.rz);
        case "frx": return set("rx", 0);
        case "fry": return set("ry", 0);
        case "bord": return set("border", base.border);
        case "shad": return set("shadow", base.shadow);
        case "blur":
        case "be": return set("blur", 0);
        case "b": return void (style.bold = value ? number === 1 || number >= 600 : base.bold);
        case "i": return void (style.italic = value ? number === 1 : base.italic);
        case "u": return void (style.underline = value ? number === 1 : base.underline);
        case "s": return void (style.strike = value ? number === 1 : base.strike);
        case "fn": return void (style.font = value.replace(/^@/, "") || base.font);
        case "p": return void (style.drawing = number || 0);
        case "r": {
          const drawing = style.drawing;
          return void Object.assign(style, line.styles[value] || base, { drawing });
        }
        case "an": return void (line.align = line.align || number);
        case "a": return void (line.align = line.align || oldAlign(number));
        case "q": return void (line.wrap = number);
        case "pos": return void (line.pos = line.pos || values.map(Number));
        case "org": return void (line.org = line.org || values.map(Number));
        case "clip": return void (line.clip = values.length === 4 ? values.map(Number) : line.clip);
        case "K":
        case "k":
        case "kf":
        case "ko":
          style.isUnsung = at < line.sung;
          line.sung += (number || 0) * 10;
          return undefined;
        case "move": {
          if (line.pos) return undefined;
          const [x1, y1, x2, y2, from, to] = values.map(Number);
          const start = to ? from : 0;
          const end = to || line.length;
          const far = Math.min(1, Math.max(0, (at - start) / Math.max(1, end - start)));
          return void (line.pos = [mix(x1, x2, far), mix(y1, y2, far)]);
        }
        case "fad": {
          const [into, out] = values.map(Number);
          if (into && at < into) line.opacity = at / into;
          if (out && line.length - at < out) line.opacity = Math.max(0, (line.length - at) / out);
          return undefined;
        }
        case "fade": {
          const [a1, a2, a3, t1, t2, t3, t4] = values.map(Number);
          const between = (a, b, from, to) => mix(a, b, Math.min(1, Math.max(0, (at - from) / Math.max(1, to - from))));
          line.opacity = 1 - (at < t2 ? between(a1, a2, t1, t2) : between(a2, a3, t3, t4)) / 255;
          return undefined;
        }
        case "t": {
          const times = values.map(Number);
          const [from, to] = times.length > 1 ? times : [0, line.length];
          const speed = times.length === 1 ? times[0] : times[2] || 1;
          const far = Math.min(1, Math.max(0, (at - from) / Math.max(1, to - from)));
          if (inner && far > 0) run(inner, Math.pow(far, speed));
          return undefined;
        }
        default: return undefined;
      }
    });
  run(tags, 1);
}

/** ASS's drawing commands as those of SVG. */
function drawing(text, scale) {
  const parts = text.trim().split(/\s+/);
  const box = [Infinity, Infinity, -Infinity, -Infinity];
  let path = "";
  let command = "";
  let points = [];
  const flush = () => {
    const letter = { m: "M", n: "M", l: "L", b: "C", s: "L", p: "L" }[command];
    const step = letter === "C" ? 3 : 1;
    for (let i = 0; letter && i + step <= points.length; i += step) {
      path += (letter === "M" && path ? "Z" : "") + letter + points.slice(i, i + step).map((p) => p.join(" ")).join(" ");
    }
    points = [];
  };
  for (let i = 0; i < parts.length; i += 1) {
    if (/^[a-z]$/i.test(parts[i])) {
      flush();
      command = parts[i].toLowerCase();
    } else {
      const point = [parseFloat(parts[i]) / scale || 0, parseFloat(parts[(i += 1)]) / scale || 0];
      points.push(point);
      point.forEach((v, axis) => {
        box[axis] = Math.min(box[axis], v);
        box[axis + 2] = Math.max(box[axis + 2], v);
      });
    }
  }
  flush();
  return { path: path + "Z", box };
}

function svg(tag, props) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  Object.keys(props).forEach((name) => node.setAttribute(name, props[name]));
  return node;
}

function drawn(style, text) {
  const { path, box } = drawing(text, Math.pow(2, style.drawing - 1));
  const [width, height] = [Math.max(1, box[2]), Math.max(1, box[3])];
  const node = svg("svg", { width: (width * style.scaleX) / 100, height: (height * style.scaleY) / 100, viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none" });
  node.style.cssText = "display:inline-block;overflow:visible;vertical-align:bottom";
  if (style.border > 0) node.append(svg("path", { d: path, fill: "none", stroke: css(style.c3), "stroke-width": style.border * 2 }));
  node.append(svg("path", { d: path, fill: ink(style) }));
  if (style.blur > 0) node.style.filter = `blur(${style.blur * 0.6}px)`;
  return node;
}

/** One piece of text: `isBehind` is its outline and shadow. */
function written(style, text, isBehind) {
  const node = el("span", null, text);
  const family = `"${style.font.replace(/["\\]/g, "")}", Inter, sans-serif`;
  const weight = `${style.italic ? "italic " : ""}${style.bold ? "bold " : ""}`;
  const css1 = node.style;
  css1.fontFamily = family;
  css1.fontSize = style.size / lineHeight(family) + "px";
  css1.lineHeight = style.size + "px";
  css1.fontStyle = style.italic ? "italic" : "normal";
  css1.fontWeight = weight.includes("bold") ? "700" : "400";
  if (style.spacing) css1.letterSpacing = style.spacing + "px";
  const lines = [style.underline && "underline", style.strike && "line-through"].filter(Boolean).join(" ");
  if (lines) css1.textDecoration = lines;
  if (!isBehind) {
    css1.color = ink(style);
    if (style.blur > 0 && style.border === 0) css1.filter = `blur(${style.blur * 0.6}px)`;
    return node;
  }
  if (style.box) {
    css1.color = "transparent";
    css1.background = css(style.c3);
    css1.boxShadow = `0 0 0 ${style.border}px ${css(style.c3)}`;
    return node;
  }
  css1.color = style.border > 0 ? css(style.c3) : "transparent";
  if (style.border > 0) css1.webkitTextStroke = `${style.border * 2}px ${css(style.c3)}`;
  if (style.shadow > 0) css1.textShadow = `${style.shadow}px ${style.shadow}px 0 ${css(style.c4)}`;
  if (style.blur > 0) css1.filter = `blur(${style.blur * 0.6}px)`;
  return node;
}

/** A line as it's `now`, and where it's to be. */
function make(script, event, now) {
  const own = script.styles[event.style] || script.styles.Default || Object.values(script.styles)[0] || readStyle({});
  const line = { styles: script.styles, align: 0, wrap: script.wrap, opacity: 1, sung: 0, length: (event.end - event.start) * 1000 };
  const style = Object.assign({ drawing: 0 }, own);
  const [behind, front] = [el("span.behind"), el("span.front")];
  let last = style;
  event.parts.forEach(({ tags, text }) => {
    apply(style, tags, own, line, (now - event.start) * 1000);
    last = Object.assign({}, style);
    if (!text) return;
    if (style.drawing) {
      front.append(drawn(style, text));
      return;
    }
    const lines = text.replace(/\\h/g, "\u00a0").replace(/\\n/g, line.wrap === 2 ? "\n" : " ").split(/\\N|\n/);
    lines.forEach((piece, i) => {
      if (i) [behind, front].forEach((node) => node.append(el("br")));
      if (!piece) return;
      behind.append(written(style, piece, true));
      front.append(written(style, piece, false));
    });
  });
  const align = line.align || own.align;
  const across = (align - 1) % 3;
  const down = Math.floor((align - 1) / 3);
  const node = el("div.ass", null, behind, front);
  const box = node.style;
  box.textAlign = ["left", "center", "right"][across];
  box.whiteSpace = line.wrap === 2 || line.pos ? "pre" : "pre-wrap";
  box.opacity = line.opacity;
  const turns = [
    last.ry && `rotateY(${last.ry}deg)`,
    last.rx && `rotateX(${last.rx}deg)`,
    last.rz && `rotateZ(${-last.rz}deg)`,
    !last.drawing && (last.scaleX !== 100 || last.scaleY !== 100) && `scale(${last.scaleX / 100}, ${last.scaleY / 100})`,
  ].filter(Boolean).join(" ");
  const origin = [["0%", "50%", "100%"][across], ["100%", "50%", "0%"][down]];
  if (line.pos) {
    const [x, y] = line.pos;
    box.left = x + "px";
    box.top = y + "px";
    const shift = `translate(-${origin[0]}, -${origin[1]})`;
    box.transformOrigin = line.org ? `calc(${origin[0]} + ${line.org[0] - x}px) calc(${origin[1]} + ${line.org[1] - y}px)` : origin.join(" ");
    box.transform = `${shift} ${turns}`;
  } else {
    box.left = (event.left || own.left) + "px";
    box.right = (event.right || own.right) + "px";
    box.transformOrigin = origin.join(" ");
    box.transform = turns;
  }
  const holder = el("div.ass-line", { style: { zIndex: event.layer } }, node);
  if (line.clip) {
    const [x1, y1, x2, y2] = line.clip;
    holder.style.clipPath = `polygon(${x1}px ${y1}px, ${x2}px ${y1}px, ${x2}px ${y2}px, ${x1}px ${y2}px)`;
  }
  return { holder, node, place: line.pos ? null : { down, margin: event.vertical || own.vertical } };
}

/** Shows an ASS script in `box`. */
export class Styled {
  constructor(box, text) {
    this.box = box;
    this.script = readAss(text);
    this.shown = new Map();
    this.canvas = el("div.ass-canvas", { style: { width: this.script.width + "px", height: this.script.height + "px" } });
    box.append(this.canvas);
  }

  /** `area` is where the picture is: `{ left, top, width, height }`. */
  resize(area) {
    const { width, height } = this.script;
    Object.assign(this.canvas.style, {
      left: area.left + "px",
      top: area.top + "px",
      transform: `scale(${area.width / width}, ${area.height / height})`,
    });
  }

  draw(now) {
    const events = this.script.events.filter((e) => e.start <= now && now < e.end);
    let isNew = false;
    this.shown.forEach((made, event) => {
      if (events.includes(event)) return;
      made.holder.remove();
      this.shown.delete(event);
      isNew = true;
    });
    events.forEach((event) => {
      const before = this.shown.get(event);
      const sung = event.sungAt.filter((at) => at <= (now - event.start) * 1000).length;
      if (before && !event.isMoving && before.sung === sung) return;
      const made = Object.assign(make(this.script, event, now), { sung });
      if (before) before.holder.replaceWith(made.holder);
      else this.canvas.append(made.holder);
      this.shown.set(event, made);
      isNew = true;
    });
    if (isNew) this.stack();
  }

  /** Puts lines at the same place over each other, the first at the edge. */
  stack() {
    const taken = {};
    const lines = Array.from(this.shown.entries()).sort((a, b) => a[0].order - b[0].order);
    lines.forEach(([event, { node, place }]) => {
      if (!place) return;
      const { height } = this.script;
      const own = node.offsetHeight;
      const key = `${event.layer} ${place.down}`;
      const from = Math.max(place.margin, taken[key] || 0);
      if (place.down === 0) node.style.top = height - from - own + "px";
      else if (place.down === 2) node.style.top = from + "px";
      else node.style.top = (height - own) / 2 + (taken[key] || 0) + "px";
      taken[key] = (place.down === 1 ? taken[key] || 0 : from) + own;
    });
  }

  close() {
    this.canvas.remove();
  }
}

/** Shows plain subtitles in `box`, in the look from the settings. */
export class Plain {
  constructor(box, cues, look) {
    this.cues = cues;
    this.node = el("div.plain", { class: `text-${look.size} on-${look.background} at-${look.position}` });
    this.key = "";
    box.append(this.node);
  }

  resize(area) {
    this.node.style.setProperty("--picture", area.height + "px");
    this.node.style.bottom = area.bottom + "px";
  }

  draw(now) {
    const shown = this.cues.filter((c) => c.start <= now && now < c.end);
    const key = shown.map((c) => c.start + c.text).join();
    if (key === this.key) return;
    this.key = key;
    this.node.textContent = "";
    shown.forEach((cue) => cue.text.split("\n").forEach((line) => this.node.append(el("p", null, el("span", null, marked(line))))));
  }

  close() {
    this.node.remove();
  }
}

/** Text with `<i>`, `<b>` and `<u>`, and nothing else of its tags. */
function marked(text) {
  const spell = document.createElement("textarea");
  const plain = (t) => {
    spell.innerHTML = t.replace(/</g, "&lt;");
    return spell.value;
  };
  const top = el("span");
  let at = top;
  text.split(/(<[^>]*>)/).forEach((piece) => {
    const tag = /^<(\/?)([ibu])\b[^>]*>$/i.exec(piece);
    if (tag && !tag[1]) {
      const inner = el(tag[2].toLowerCase());
      at.append(inner);
      at = inner;
    } else if (tag) {
      at = at === top ? top : at.parentNode;
    } else if (!/^<[^>]*>$/.test(piece)) {
      at.append(plain(piece));
    }
  });
  return top;
}

// --- fonts --------------------------------------------------------------------------------------

/** The names a font file has for itself, and how bold it is. */
function describeFont(data) {
  const view = new DataView(data);
  const tables = {};
  for (let i = 0; i < view.getUint16(4); i += 1) {
    const at = 12 + i * 16;
    const name = String.fromCharCode(...new Uint8Array(data, at, 4));
    tables[name] = view.getUint32(at + 8);
  }
  const names = new Set();
  const start = tables.name;
  const strings = start + view.getUint16(start + 4);
  for (let i = 0; i < view.getUint16(start + 2); i += 1) {
    const at = start + 6 + i * 12;
    const [platform, id] = [view.getUint16(at), view.getUint16(at + 6)];
    if (![1, 4, 16].includes(id)) continue;
    const bytes = new Uint8Array(data, strings + view.getUint16(at + 10), view.getUint16(at + 8));
    let name = "";
    // Windows' names have two bytes a letter.
    for (let b = platform === 1 ? 0 : 1; b < bytes.length; b += platform === 1 ? 1 : 2) {
      name += String.fromCharCode(platform === 1 ? bytes[b] : bytes[b - 1] * 256 + bytes[b]);
    }
    names.add(name);
  }
  const os2 = tables["OS/2"];
  const weight = os2 ? view.getUint16(os2 + 4) : 400;
  const isItalic = Boolean(os2) && (view.getUint16(os2 + 62) & 1) === 1;
  return { names: Array.from(names), weight: String(weight >= 600 ? 700 : 400), style: isItalic ? "italic" : "normal" };
}

/** Loads the fonts of a video. One that's broken is left out. */
export async function loadFonts(addresses) {
  await Promise.all(
    addresses.map(async (address) => {
      try {
        const data = await (await fetch(address)).arrayBuffer();
        const { names, weight, style } = describeFont(data);
        await Promise.all(
          names.map(async (name) => {
            const face = new FontFace(name, data, { weight, style });
            document.fonts.add(await face.load());
          }),
        );
      } catch (e) {
        // Its lines are shown in another font.
      }
    }),
  );
  Object.keys(heights).forEach((font) => delete heights[font]);
}
