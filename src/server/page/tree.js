// What a plugin draws, from the tree of parts that the server made of it.
// What's typed and which tabs are open is remembered by the place in the tree,
// for when it's drawn again.

import { address, choices, dialog, el, fill, icon, later, select, toggle, word } from "./ui.js";

/** How long after the last key a text is told to the plugin. */
const PAUSE = 250;

const isWeb = (url) => /^https?:\/\//.test(url);
const plain = (value) => (value == null ? "" : typeof value === "object" ? JSON.stringify(value) : String(value));

/** The name of a part and what's in it: `"separator"` or `{ text: "…" }`. */
function open(part) {
  if (typeof part === "string") return [part, null];
  const name = Object.keys(part)[0];
  return [name, part[name]];
}

/** What's written in parts that are pressed as a whole. */
function words(items) {
  const one = (node) => {
    const [kind, of] = open(node.part);
    if (kind === "text") return of;
    if (kind === "badge") return of[0];
    if (kind === "button") return of.label;
    if (kind === "tooltip") return words([of[0]]);
    return of && Array.isArray(of.items) ? words(of.items) : "";
  };
  return items.map(one).filter(Boolean).join(" ");
}

const color = (of) => of && `rgba(${of[0]}, ${of[1]}, ${of[2]}, ${of[3] / 255})`;
const px = (n) => (n == null ? "" : n + "px");
const ALIGN = { start: "flex-start", center: "center", end: "flex-end", between: "space-between" };

/** How it's to look, as the browser has it. */
function dress(box, style, isWhole) {
  if (style.isMuted) box.classList.add("faint");
  const { width } = style;
  Object.assign(box.style, {
    color: color(style.color) || "",
    background: color(style.background) || "",
    fontSize: px(style.size),
    fontWeight: style.isBold ? "600" : "",
    width: width ? (width.points != null ? px(width.points) : width.share * 100 + "%") : "",
    borderRadius: px(style.radius),
    flex: style.isGrowing ? "1" : "",
    marginTop: style.spaceAbove ? px(style.spaceAbove) : "",
  });
  if (isWhole) return box;
  Object.assign(box.style, {
    minHeight: px(style.height),
    maxHeight: px(style.maxHeight),
    overflowY: style.maxHeight != null ? "auto" : "",
    padding: style.padding ? px(style.padding) : "",
    border: style.hasBorder ? "1px solid var(--thin)" : "",
  });
  if (style.picture && isWeb(style.picture)) {
    Object.assign(box.style, { backgroundImage: `url("${address(style.picture)}")`, backgroundSize: "cover", backgroundPosition: "center" });
  }
  return box;
}

/**
 * Draws `tree` in `box`, or nothing. `tell` gets what's done with it, and
 * `memory`, a map that starts empty, belongs to this tree.
 */
export function drawTree(box, tree, tell, memory) {
  const said = JSON.stringify(tree);
  if (memory.get("tree") === said) return;
  memory.set("tree", said);
  const again = () => draw(box, tree, tell, memory, again);
  again();
}

/** Puts something else in `box`, and leaves the keyboard where it was. */
function refill(box, make) {
  const at = document.activeElement;
  const isInside = at && box.contains(at);
  const all = () => Array.from(box.querySelectorAll("a, button, input, textarea"));
  const index = isInside ? all().indexOf(at) : -1;
  const marked = isInside && /^(text|search)$|^textarea$/.test(at.type) ? [at.selectionStart, at.selectionEnd] : null;
  fill(box, make());
  if (index < 0) return;
  const next = at.isConnected ? at : all()[index];
  if (!next) return;
  next.focus({ preventScroll: true });
  if (marked && next === at) at.setSelectionRange(marked[0], marked[1]);
}

function draw(box, tree, tell, memory, again) {
  const seen = new Set();
  const drawing = { tell, memory, seen, again, tabs: [] };
  refill(box, () => tree && node(tree, "", drawing));
  // Dialogs of what isn't there anymore.
  Array.from(memory.keys()).forEach((key) => {
    const kept = memory.get(key);
    if (kept && kept.isDialog && !seen.has(key)) kept.leave();
  });
}

function node({ part, style }, path, drawing) {
  if (style.isHidden) return null;
  const [kind, of] = open(part);
  const make = PARTS[kind];
  return make ? make(of, style, path, drawing) : null;
}

/** Parts in a row or below each other, with room between them. */
function group(items, isRow, gap, style, path, drawing) {
  const box = el(isRow ? "div.across" : "div.below");
  const place = ALIGN[style ? style.place : "start"];
  if (isRow) box.style.justifyContent = place;
  else if (place !== "space-between") box.style.alignItems = place === "flex-start" ? "" : place;
  const made = items.map((item, i) => node(item, `${path}/${i}`, drawing)).filter(Boolean);
  made.slice(0, -1).forEach((one) => (one.style[isRow ? "marginRight" : "marginBottom"] = px(gap)));
  return fill(box, made);
}

const tellHandler = (drawing, name, payload) => name && drawing.tell({ kind: "handler", name, payload });

/** Something that's pressed as a whole. */
function trigger(items, path, drawing, act) {
  const inside = group(items, true, 6, null, path, drawing);
  // It may have a button in it, that then is what's pressed.
  const box = el("div.pressed", { role: "button", tabindex: inside.querySelector("button") ? null : "0" }, inside);
  box.addEventListener("click", (e) => {
    if (e.target.closest(".pressed") === box) act();
  });
  box.addEventListener("keydown", (e) => e.key === "Enter" && e.target === box && act());
  return box;
}

const PARTS = {
  group: (of, style, path, drawing) => {
    const isRow = style.isRow == null ? of.isRow : style.isRow;
    return dress(group(of.items, isRow, style.gap == null ? of.gap : style.gap, style, path, drawing), style);
  },
  text: (text, style) => {
    const box = dress(el("div.words", null, text), style);
    if (style.place === "center" || style.place === "end") box.style.textAlign = style.place === "end" ? "right" : "center";
    return box;
  },
  button: (of, style, path, drawing) => {
    const props = {
      class: "small is-" + of.intent,
      disabled: of.isDisabled || of.isLoading,
      onclick: (e) => {
        e.stopPropagation();
        tellHandler(drawing, of.click, {});
        const pressed = e.currentTarget.closest(".pressed");
        if (pressed) pressed.click();
      },
    };
    const button = el(of.intent === "primary" ? "button.filled" : "button.word", props, of.isLoading && icon("refresh"), of.label);
    return dress(button, style, true);
  },
  link: (of, style, path, drawing) => {
    const inside = group(of.items, true, 4, null, path, drawing);
    const props = { onclick: () => tellHandler(drawing, of.click, {}) };
    if (isWeb(of.url)) Object.assign(props, { href: of.url, target: "_blank", rel: "noopener", title: of.url });
    return dress(el("a.link", props, inside), style);
  },
  picture: (of, style) => {
    if (!isWeb(of.url) && !/^data:image\//.test(of.url)) return null;
    const box = dress(el("img", { src: address(of.url), alt: of.text }), style, true);
    if (of.width != null) box.style.width = px(of.width);
    if (of.height != null || style.height != null) box.style.height = px(of.height == null ? style.height : of.height);
    return box;
  },
  badge: ([text, intent], style) => dress(el("span.badge", { class: "is-" + intent }, text), style, true),
  alert: (of, style) => dress(el("div.said", { class: "is-" + (of.intent === "plain" ? "info" : of.intent) }, of.title && el("strong", null, of.title), of.text && el("p", null, of.text)), style),
  tooltip: ([item, text], style, path, drawing) => {
    const inside = node(item, path + "/item", drawing);
    if (inside) inside.title = text;
    return inside;
  },
  separator: () => el("hr"),
  html: (html, style) => el("iframe.plugin-page.white", { sandbox: "", srcdoc: html, title: "What the plugin shows", style: { height: px(style.height == null ? 320 : style.height) } }),
  field,
  modal,
  popover: (of, style, path, drawing) => {
    const { memory, again } = drawing;
    const key = path + "/open";
    const flip = () => {
      memory.set(key, !memory.get(key));
      again();
    };
    return dress(
      el("div.below", null, trigger(of.trigger, path + "/trigger", drawing, flip), memory.get(key) && el("div.opened", null, group(of.items, false, 4, null, path + "/items", Object.assign({}, drawing, { shut: flip })))),
      style,
    );
  },
  menuItem: (of, style, path, drawing) =>
    word(null, words(of.item), () => {
      tellHandler(drawing, of.click, {});
      if (drawing.shut) drawing.shut();
    }, { disabled: of.isDisabled }),
  menuLabel: (text) => el("small", null, text),
  tabs: (of, style, path, drawing) => {
    const key = path + "/tab";
    const choose = (value) => {
      drawing.memory.set(key, value);
      drawing.again();
    };
    const around = { shown: drawing.memory.has(key) ? drawing.memory.get(key) : of.first, choose };
    return dress(group(of.items, false, 12, null, path, Object.assign({}, drawing, { tabs: drawing.tabs.concat(around) })), style);
  },
  tab: (of, style, path, { tabs }) => {
    const around = tabs[tabs.length - 1];
    if (!around) return null;
    const isOpen = around.shown === of.value;
    return word(null, words(of.item), () => around.choose(of.value), { class: isOpen ? "small tab on" : "small tab", "aria-pressed": String(isOpen) });
  },
  tabContent: (of, style, path, drawing) => {
    const around = drawing.tabs[drawing.tabs.length - 1];
    if (!around || around.shown !== of.value) return null;
    return dress(group(of.items, false, 8, style, path, drawing), style);
  },
};

// --- what's typed and chosen --------------------------------------------------------------

/**
 * A field stays the same one as long as the plugin has no other value for it
 * than those it got from here: more may be typed by the time they come back.
 */
function field(of, style, path, drawing) {
  const key = path + "/field";
  const said = JSON.stringify([Object.assign({}, of, { value: null }), style]);
  const value = JSON.stringify(of.value);
  const before = drawing.memory.get(key);
  const isSame = before && (before.value === value || before.sent.includes(value));
  if (isSame) before.value = value;
  if (isSame && before.said === said) return before.box;
  const now = isSame ? before.now : of.value;
  const kept = { said, value, now, sent: [], box: null };
  const { tell } = drawing;
  const change = (value) => {
    kept.now = value;
    kept.sent = kept.sent.slice(-20).concat(JSON.stringify(value));
    tell({ kind: "field", field: of.id, value, handler: of.change });
  };
  const [kind, options] = open(of.kind);
  const input = fieldOf(kind, options, of, now, change, drawing);
  const isLine = kind === "checkbox" || kind === "switch";
  const label = of.label && el("small", null, of.label);
  kept.box = dress(isLine ? el("label.across", null, input, el("span", null, of.label)) : el("div.below.of-field", null, label, input), style);
  drawing.memory.set(key, kept);
  return kept.box;
}

function fieldOf(kind, options, of, now, change, drawing) {
  if (kind === "switch" || kind === "checkbox") {
    const isOn = Boolean(now);
    if (kind === "switch") return toggle(isOn, of.label, change);
    const box = el("input", { type: "checkbox", checked: isOn, disabled: of.isDisabled, "aria-label": of.label });
    box.addEventListener("change", () => change(box.checked));
    return box;
  }
  if (kind === "select" || kind === "radio") {
    const all = options.map((option) => [plain(option.value), option.label]);
    const choose = (chosen) => change(options.find((option) => plain(option.value) === chosen).value);
    if (kind === "radio") return choices(all, plain(now), choose);
    const isThere = all.some(([value]) => value === plain(now));
    return select(isThere ? all : [[plain(now), of.placeholder || "Choose"]].concat(all), plain(now), choose, { disabled: of.isDisabled });
  }
  const props = { placeholder: of.placeholder, value: plain(now), disabled: of.isDisabled, "aria-label": of.label || of.placeholder };
  const input = kind === "lines" ? el("textarea.field", Object.assign({ rows: 4 }, props)) : el("input.field", Object.assign({ type: "text" }, props));
  let last = input.value;
  const typed = () => {
    if (input.value === last) return;
    last = input.value;
    change(last);
  };
  input.addEventListener("input", later(typed, PAUSE));
  input.addEventListener("change", typed);
  if (kind === "line") {
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Enter") return;
      typed();
      tellHandler(drawing, of.enter, { value: input.value });
    });
  }
  return input;
}

// --- dialogs ---------------------------------------------------------------------------------

/** A plugin's dialog: what opens it is here, the rest is over the page. */
function modal(of, style, path, drawing) {
  const { memory, seen } = drawing;
  const key = path + "/modal";
  seen.add(key);
  let kept = memory.get(key);
  if (!kept) memory.set(key, (kept = { isDialog: true, theirs: false, box: null, close: null, leave: () => kept.close && kept.close() }));
  // Told of when the user does it.
  kept.change = (isOpen) => tellHandler(drawing, of.change, { open: isOpen });
  const inside = () => [
    of.text && el("p", null, of.text),
    group(of.items, false, 12, null, path + "/items", drawing),
    of.footer.length > 0 && el("footer", null, group(of.footer, true, 8, null, path + "/footer", drawing)),
  ];
  const show = () => {
    if (kept.box) return;
    kept.close = dialog(
      of.title,
      (box) => {
        kept.box = el("div.plugin-tree");
        fill(kept.box, inside());
        box.append(kept.box);
      },
      () => {
        kept.box = null;
        kept.close = null;
        if (kept.theirs) kept.change(false);
        kept.theirs = false;
      },
    );
  };
  if (of.isOpen !== kept.said) {
    kept.said = of.isOpen;
    kept.theirs = of.isOpen;
    if (of.isOpen) setTimeout(show);
    else kept.leave();
  } else if (kept.box) refill(kept.box, inside);
  if (!of.trigger.length) return null;
  return trigger(of.trigger, path + "/trigger", drawing, () => {
    if (kept.box) return;
    show();
    kept.theirs = true;
    kept.change(true);
  });
}
