// Reading a manga: pages side by side like the book, one by one, or as one
// long strip.

import { api, attempt, el, fill, icon, iconButton, loading, menu, query, state, word } from "./ui.js";

/** How many pages tell whether a chapter comes in strips. */
const SAMPLE = 6;

/** The ways of showing them, each with its sign. */
const MODES = [["double", "Two pages", "book"], ["paged", "Single page", "page"], ["long-strip", "Long strip", "strip"]];

/** A page's shape until it's known. */
const USUAL = 0.7;

// --- pairs ----------------------------------------------------------------------

/**
 * What a page's picture tells about it: its shape, and where its art runs off
 * the page: above 0 the left edge, below 0 the right one. In print that's the
 * outer edge.
 */
function lookAt(image) {
  const [width, height] = [image.naturalWidth, image.naturalHeight];
  const ratio = width / Math.max(1, height);
  const look = { ratio, edge: 0, isBanner: ratio > 2.5 && height < 600 };
  if (ratio > 1 || width < 8) return look;
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [1, 200];
  const paint = canvas.getContext("2d", { willReadFrequently: true });
  const inset = Math.round(width * 0.004) + 1;
  const ink = (x) => {
    paint.drawImage(image, x, 0, 1, height, 0, 0, 1, 200);
    const pixels = paint.getImageData(0, 0, 1, 200).data;
    let inked = 0;
    for (let i = 1; i < pixels.length; i += 4) inked += pixels[i] < 235 ? 1 : 0;
    return inked / 200;
  };
  const difference = ink(inset) - ink(width - 1 - inset);
  if (Math.abs(difference) >= 0.1) look.edge = difference;
  return look;
}

/**
 * Pairs pages like the printed book. A page wider than it's tall stays alone,
 * and so does the first one (the cover). What's between is paired so that art
 * running off a page does so on the outside. `isShifted` pairs them the other
 * way round, for when that's wrong.
 */
export function pairUp(pages, look, isRtl, isShifted) {
  const count = pages.length;
  const looks = pages.map((page) => look(page) || { ratio: 0, edge: 0 });
  const isWide = (k) => k >= 0 && k < count && looks[k].ratio > 1;
  // Above 0: the second page of a pair; below 0: the first.
  const second = (k) => looks[k].edge * (isRtl ? 1 : -1);
  const starts = (k) => k === 0 || isWide(k - 1);
  const alone = (k) => {
    if (isWide(k) || k === 0 || k === count - 1) return 0;
    return k === 1 || starts(k) ? 0.3 : 1.5;
  };
  const paired = (k) => {
    if (k + 1 >= count || isWide(k) || isWide(k + 1)) return Infinity;
    const covers = k === 0 && second(0) >= 0 ? 0.4 : 0;
    return covers + Math.max(0, second(k)) + Math.max(0, -second(k + 1));
  };
  // The least all pages from `k` on cost, from the last to the first.
  const best = new Array(count + 2).fill(0);
  const isPair = new Array(count).fill(false);
  for (let k = count - 1; k >= 0; k -= 1) {
    const [one, two] = [alone(k) + best[k + 1], paired(k) + best[k + 2]];
    isPair[k] = two <= one;
    best[k] = Math.min(one, two);
  }
  const spreads = [];
  // Where the pages since the last wide one start, and whether by a pair.
  let [start, isByPair] = [0, false];
  for (let k = 0; k < count; ) {
    if (starts(k)) [start, isByPair] = [k, isPair[k]];
    const canPair = !isWide(k) && k + 1 < count && !isWide(k + 1);
    const isTwo = isShifted ? canPair && (k > start || !isByPair) : isPair[k];
    spreads.push(pages.slice(k, isTwo ? k + 2 : k + 1));
    k += isTwo ? 2 : 1;
  }
  return spreads;
}

// --- the reader --------------------------------------------------------------------------

export async function reader(root, [id, provider, chapterId]) {
  const reading = await api(`manga/${id}/reading` + query({ provider, chapter: chapterId }));
  const { chapters } = reading;
  let { mode, direction } = state.app.manga;
  let at = reading.at;
  let sheets = [];
  let isStrip = false;
  let isRead = false;
  let saved = null;
  let turn = 0;
  let zoom = Number(localStorage.getItem("reader-zoom")) || 1;
  const shifted = {};

  const stage = el("div.leaves");
  const title = el("button.reader-title", { title: "Chapters", type: "button", onclick: (e) => contents(e) });
  const count = el("span.sheets");
  const line = el("u");
  const bar = el("header.reader-bar");
  const left = el("button.turn", { type: "button", onclick: () => turnPage(direction === "rtl") }, icon("chevronLeft"));
  const right = el("button.turn.right", { type: "button", onclick: () => turnPage(direction !== "rtl") }, icon("chevronRight"));
  const box = el("div.reader.on-dark", null, stage, bar, left, right, el("div.reader-line", null, line));
  fill(root, box);

  const chapter = () => chapters[at.chapter];
  const name = (c) => c.title || (c.chapter ? `Chapter ${c.chapter}` : "Special");

  // --- the buttons ---

  let hiding = 0;
  let isOverBar = false;
  const showBar = (stays) => {
    box.classList.add("active");
    clearTimeout(hiding);
    if (!stays) hiding = setTimeout(() => isOverBar || box.classList.remove("active"), 2500);
  };
  bar.addEventListener("mouseenter", () => (isOverBar = true));
  bar.addEventListener("mouseleave", () => (isOverBar = false));
  const setting = (key, value) => {
    state.app.manga[key === "readingMode" ? "mode" : key] = value;
    attempt(() => api("settings", { manga: { [key]: value } }));
  };
  const isTall = () => innerHeight > innerWidth;
  const choose = (e) => {
    const isLong = box.classList.contains("long");
    const pick = (key, value, label, isOn, set) => ({
      label,
      isOn,
      act: () => {
        set();
        setting(key, value);
        show();
      },
    });
    const pairs = {
      label: "Shift pairs by one page",
      isOn: Boolean(shifted[chapter().id]),
      act: () => {
        shifted[chapter().id] = !shifted[chapter().id];
        show();
      },
    };
    menu(
      e.currentTarget,
      [{ heading: "Reading mode" }]
        .concat(MODES.map(([value, label]) => pick("readingMode", value, label, mode === value, () => (mode = value))))
        .concat(isLong ? [] : ["line", { heading: "Reading direction" }])
        .concat(
          isLong
            ? []
            : [["rtl", "Right to left (manga)"], ["ltr", "Left to right"]].map(([value, label]) =>
                pick("direction", value, label, direction === value, () => (direction = value)),
              ),
        )
        .concat(mode !== "double" ? [] : ["line", isTall() ? el("p", null, "One page at a time in a tall window") : pairs]),
      null,
      false,
      "on-dark",
    );
  };
  const contents = (e) =>
    menu(
      e.currentTarget,
      chapters
        .map((c, i) => ({ label: name(c), isOn: i === at.chapter, act: () => openChapter({ chapter: i, page: 0 }) }))
        .reverse(),
      null,
      true,
      "on-dark",
    );
  const zoomTo = (to) => {
    zoom = Math.min(1, Math.max(0.5, Math.round(to * 100) / 100));
    localStorage.setItem("reader-zoom", zoom);
    box.style.setProperty("--zoom", zoom);
    percent.textContent = `${Math.round(zoom * 100)}%`;
    smaller.disabled = zoom <= 0.5;
    larger.disabled = zoom >= 1;
  };
  const fullscreen = () => {
    if (document.fullscreenElement) document.exitFullscreen();
    else if (box.requestFullscreen) box.requestFullscreen().catch(() => {});
  };
  const smaller = iconButton("zoomOut", "Zoom out (−)", () => zoomTo(zoom - 0.05));
  const larger = iconButton("zoomIn", "Zoom in (+)", () => zoomTo(zoom + 0.05));
  const percent = el("button.percent", { title: "Fit (0)", onclick: () => zoomTo(1) });
  const how = iconButton("book", "Reading mode", choose);
  const whole = iconButton("fullscreen", "Full screen (F)", fullscreen);
  const previous = iconButton("first", "Previous chapter", () => goBack(0));
  const next = iconButton("last", "Next chapter", () => goOn());
  fill(bar, iconButton("back", "Back", () => history.back()), title, count, smaller, percent, larger, how, document.fullscreenEnabled && whole, previous, next);
  zoomTo(zoom);
  const onFullscreen = () => {
    const isWhole = Boolean(document.fullscreenElement);
    fill(whole, icon(isWhole ? "windowed" : "fullscreen"));
    whole.title = isWhole ? "Exit full screen (F)" : "Full screen (F)";
  };

  // --- chapters ---

  const openChapter = async (to) => {
    const mine = (turn += 1);
    at = to;
    isRead = false;
    saved = null;
    count.textContent = "";
    previous.disabled = at.chapter === 0;
    next.disabled = at.chapter === chapters.length - 1;
    sheets.forEach((s) => s.image && (s.image.src = ""));
    sheets = [];
    fill(title, el("strong", null, name(chapter())));
    fill(stage, loading());
    left.hidden = true;
    right.hidden = true;
    showBar();
    const ask = { provider: reading.provider, chapter: chapter().id };
    try {
      const pages = await api(`manga/${id}/pages` + query(ask));
      if (mine !== turn) return;
      if (!pages) throw new Error("This chapter has no pages.");
      for (let page = 0; page < pages; page += 1) {
        sheets.push({ address: `/api/manga/${id}/page` + query(Object.assign({ page: String(page) }, ask)), look: null, image: null });
      }
      at.page = Math.min(at.page, pages - 1);
      isStrip = false;
      show();
      // How it's to be shown is only known once the first ones are there.
      await Promise.all(sheets.slice(0, SAMPLE).map(load));
      if (mine !== turn) return;
      const looks = sheets.slice(0, SAMPLE).map((s) => s.look).filter(Boolean);
      const strips = looks.filter((l) => l.ratio > 2.5 || l.ratio < 0.4).length;
      const wasStrip = isStrip;
      isStrip = strips * 2 > looks.length;
      if (isStrip !== wasStrip || mode === "double") show();
    } catch (e) {
      if (mine === turn) fill(stage, missing(e.message, () => openChapter(at)));
    }
  };
  const goOn = () => at.chapter + 1 < chapters.length && openChapter({ chapter: at.chapter + 1, page: 0 });
  const goBack = (page) => at.chapter > 0 && openChapter({ chapter: at.chapter - 1, page });

  /** What stands where a chapter or a page would. */
  const missing = (text, again) => el("div.missing-page", null, el("p.said", null, text), word("refresh", "Try again", again));

  /** Loads a page, and gives whether it's there. It's tried again when it's
   * wanted again. */
  const load = (sheet) => {
    if (sheet.loading) return sheet.loading;
    const image = new Image();
    image.alt = "";
    image.decoding = "async";
    sheet.image = image;
    sheet.loading = new Promise((done) => {
      image.addEventListener("load", () => {
        sheet.look = lookAt(image);
        done(true);
      });
      image.addEventListener("error", () => {
        sheet.loading = null;
        done(false);
      });
    });
    image.src = sheet.address;
    return sheet.loading;
  };

  // --- where reading is ---

  const keepPlace = (shown, isAtEnd) => {
    const page = shown[0];
    count.textContent = `${shown.map((p) => p + 1).join("–")} / ${sheets.length}`;
    line.style.width = ((shown[shown.length - 1] + 1) / sheets.length) * 100 + "%";
    const isNew = saved !== page;
    if (!isNew && (!isAtEnd || isRead)) return;
    saved = page;
    const position = {
      provider: reading.provider,
      chapterId: chapter().id,
      chapter: chapter().chapter,
      page: isAtEnd ? sheets.length - 1 : page,
      pages: sheets.length,
      isAtEnd: isAtEnd && !isRead,
    };
    isRead = isRead || isAtEnd;
    api(`manga/${id}/position`, position).catch(() => {});
  };

  // --- showing them ---

  const spreads = () => {
    const pages = sheets.map((_, i) => i).filter((i) => !(sheets[i].look && sheets[i].look.isBanner));
    if (mode !== "double" || isTall()) return pages.map((p) => [p]);
    return pairUp(pages, (p) => sheets[p].look, direction === "rtl", shifted[chapter().id]);
  };

  let watch = null;
  const show = () => {
    if (!sheets.length) return;
    if (watch) watch.disconnect();
    watch = null;
    const isLong = isStrip || mode === "long-strip";
    box.classList.toggle("long", isLong);
    box.classList.toggle("rtl", direction === "rtl" && !isLong);
    fill(how, icon(MODES.find(([value]) => value === mode)[2]));
    fill(title, el("strong", null, name(chapter())), isLong && mode !== "long-strip" && el("small", null, "Shown as one long strip"));
    if (isLong) showStrip();
    else showSpread();
  };

  /** What wasn't seen isn't read. */
  const isWhole = (spread) => spread.every((p) => sheets[p].image && sheets[p].image.naturalWidth > 0);

  const showSpread = () => {
    const all = spreads();
    const found = all.findIndex((s) => s[s.length - 1] >= at.page);
    const index = found < 0 ? all.length - 1 : found;
    const spread = all[index];
    const pages = direction === "rtl" ? spread.slice().reverse() : spread;
    const mine = turn;
    spread.concat([1, 2, 3, 4].map((n) => spread[spread.length - 1] + n), [spread[0] - 1, spread[0] - 2])
      .filter((p) => sheets[p])
      .forEach((p) => {
        const wasUnknown = !sheets[p].look;
        load(sheets[p]).then(() => {
          // Its shape may pair the pages otherwise.
          const isStill = mine === turn && stage.isConnected && !box.classList.contains("long");
          if (wasUnknown && isStill && mode === "double" && JSON.stringify(spreads()) !== JSON.stringify(all)) showSpread();
        });
      });
    const shape = (p) => (sheets[p].look ? sheets[p].look.ratio : USUAL);
    const wide = pages.reduce((sum, p) => sum + shape(p), 0);
    const isLastSpread = index === all.length - 1;
    pages.forEach((p) => {
      const { image } = sheets[p];
      const width = (shape(p) / wide) * 100 + "%";
      image.style.width = width;
      load(sheets[p]).then((isThere) => {
        if (mine !== turn || !image.isConnected) return;
        if (isThere) return void (isLastSpread && keepPlace(spread, isWhole(spread)));
        const instead = missing("This page couldn't be loaded.", showSpread);
        instead.style.width = width;
        image.replaceWith(instead);
      });
    });
    fill(stage, el("div.spread", { class: pages.length > 1 ? "of-two" : "" }, pages.map((p) => sheets[p].image)));
    const isFirst = index === 0 && at.chapter === 0;
    const isLast = isLastSpread && at.chapter === chapters.length - 1;
    const isRtl = direction === "rtl";
    left.hidden = isRtl ? isLast : isFirst;
    right.hidden = isRtl ? isFirst : isLast;
    left.setAttribute("aria-label", isRtl ? "Next page" : "Previous page");
    right.setAttribute("aria-label", isRtl ? "Previous page" : "Next page");
    keepPlace(spread, isLastSpread && isWhole(spread));
    // A phone's memory doesn't hold a whole volume.
    sheets.forEach((sheet, p) => {
      if (sheet.image && (p < spread[0] - 6 || p > spread[0] + 12) && p >= SAMPLE) {
        sheet.image.src = "";
        [sheet.image, sheet.loading] = [null, null];
      }
    });
  };
  const turnPage = (isForward) => {
    if (!sheets.length) return;
    const all = spreads();
    const index = Math.max(0, all.findIndex((s) => s[s.length - 1] >= at.page));
    const next = all[index + (isForward ? 1 : -1)];
    if (next) {
      at.page = next[0];
      showSpread();
    } else if (isForward) goOn();
    else goBack(Number.MAX_SAFE_INTEGER);
  };

  const bring = async (sheet, leaf) => {
    if (leaf.contains(sheet.image)) return;
    const isThere = await load(sheet);
    leaf.classList.toggle("wait", !isThere);
    fill(leaf, isThere ? sheet.image : missing("This page couldn't be loaded.", () => bring(sheet, leaf)));
  };

  const showStrip = () => {
    const places = sheets.map((sheet, i) => {
      const box = el("span.leaf.wait", { "data-page": i });
      if (sheet.look) box.style.minHeight = "0";
      return box;
    });
    const more = at.chapter + 1 < chapters.length && el("button.next-chapter", { onclick: goOn }, "Next chapter");
    fill(stage, places, more);
    const start = places[at.page];
    watch = new IntersectionObserver(
      (seen) =>
        seen.forEach((s) => {
          const sheet = sheets[Number(s.target.dataset.page)];
          if (!s.isIntersecting || !sheet) return;
          bring(sheet, s.target);
        }),
      { root: stage, rootMargin: "2500px" },
    );
    places.forEach((p) => watch.observe(p));
    if (start && at.page) start.scrollIntoView();
  };
  const onScroll = () => {
    if (!box.classList.contains("long") || !sheets.length) return;
    const middle = stage.scrollTop + stage.clientHeight / 2;
    const places = Array.from(stage.querySelectorAll(".leaf"));
    const page = Math.max(0, places.findIndex((p) => p.offsetTop + p.offsetHeight > middle));
    const last = places[places.length - 1];
    const isAtEnd = last && !last.classList.contains("wait") && last.offsetTop + last.offsetHeight <= stage.scrollTop + stage.clientHeight + 40;
    at.page = page;
    keepPlace([page], Boolean(isAtEnd));
  };
  stage.addEventListener("scroll", onScroll, { passive: true });

  // --- what's done with it ---

  let from = null;
  let wasSwiped = false;
  let touched = 0;
  stage.addEventListener("touchstart", (e) => {
    touched = Date.now();
    wasSwiped = false;
    from = e.touches.length === 1 ? e.touches[0] : null;
  }, { passive: true });
  stage.addEventListener("touchend", (e) => {
    if (!from || box.classList.contains("long")) return;
    const to = e.changedTouches[0];
    const [x, y] = [to.clientX - from.clientX, to.clientY - from.clientY];
    if (Math.abs(x) < 50 || Math.abs(x) < Math.abs(y) * 1.5) return;
    wasSwiped = true;
    turnPage(direction === "rtl" ? x > 0 : x < 0);
  }, { passive: true });
  stage.addEventListener("click", (e) => {
    if (wasSwiped || e.target.closest("button")) return;
    const x = e.clientX / innerWidth;
    const isLong = box.classList.contains("long");
    if (isLong || (x > 0.4 && x < 0.6)) {
      if (box.classList.contains("active")) box.classList.remove("active");
      else showBar();
      return;
    }
    turnPage(direction === "rtl" ? x < 0.5 : x >= 0.5);
  });
  // Phones say a mouse moved before each tap.
  box.addEventListener("mousemove", () => Date.now() - touched > 1000 && showBar());

  const onKey = (e) => {
    if (document.querySelector(".back") || e.ctrlKey || e.metaKey || e.altKey) return;
    const isLong = box.classList.contains("long");
    const isInBar = bar.contains(document.activeElement);
    // Before the page's own keys, which would go to its buttons.
    const done = () => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    if (e.key === "f" || e.key === "F") {
      done();
      fullscreen();
    } else if ("-+=0".includes(e.key)) {
      done();
      zoomTo(e.key === "0" ? 1 : zoom + (e.key === "-" ? -0.05 : 0.05));
    } else if (e.key === "Escape" || e.key === "Backspace") {
      done();
      if (isInBar) document.activeElement.blur();
      else history.back();
    } else if (state.isTv && e.key === "ArrowUp" && !isInBar && (!isLong || stage.scrollTop < 4)) {
      done();
      showBar(true);
      bar.querySelector("button").focus();
    } else if (isInBar) {
      if (e.key === "ArrowDown") {
        done();
        document.activeElement.blur();
        showBar();
      }
    } else if (isLong) {
      const by = { ArrowDown: 0.4, ArrowUp: -0.4, " ": e.shiftKey ? -0.9 : 0.9, PageDown: 0.9, PageUp: -0.9 }[e.key];
      if (by) {
        done();
        stage.scrollBy({ top: by * stage.clientHeight, behavior: "smooth" });
      }
      const isOn = e.key === "ArrowRight";
      if (isOn || e.key === "ArrowLeft") {
        done();
        if (isOn) goOn();
        else goBack(0);
      }
    } else {
      const isRtl = direction === "rtl";
      const forward = [isRtl ? "ArrowLeft" : "ArrowRight", "PageDown", " ", "Enter"];
      const back = [isRtl ? "ArrowRight" : "ArrowLeft", "PageUp"];
      const isBack = back.includes(e.key) || (e.key === " " && e.shiftKey);
      if (!isBack && !forward.includes(e.key)) return;
      done();
      turnPage(!isBack);
    }
  };
  const onResize = () => !box.classList.contains("long") && sheets.length && showSpread();
  addEventListener("keydown", onKey, true);
  addEventListener("resize", onResize);
  document.addEventListener("fullscreenchange", onFullscreen);
  openChapter(at);
  return {
    leave: () => {
      turn += 1;
      if (watch) watch.disconnect();
      clearTimeout(hiding);
      removeEventListener("keydown", onKey, true);
      removeEventListener("resize", onResize);
      document.removeEventListener("fullscreenchange", onFullscreen);
      if (document.fullscreenElement) document.exitFullscreen();
    },
  };
}
