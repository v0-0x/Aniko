// Parental controls: setting them for another device, and lifting those that
// are on here.

import {
  ago, api, attempt, dialog, el, empty, field, fill, filled, grid, heading, iconButton, loading, picture,
  tabs, toggle, word,
} from "./ui.js";
import { pickMedia } from "./cards.js";

/** Says what's kept away here and who set it, and takes the PIN. */
export function controlsHere({ from, about, hasPin }, done) {
  const names = from.join(" and ");
  const pin = field("PIN", "", null, { type: "password", class: "short", autocomplete: "off" });
  const lift = async () => {
    if (!pin.value.trim()) return;
    button.disabled = true;
    const isLifted = await attempt(() => api("sharing/unlock", { pin: pin.value }), "Parental controls lifted on this computer");
    button.disabled = false;
    pin.value = "";
    if (isLifted) done();
  };
  const button = word("key", "Lift with the PIN", lift);
  pin.addEventListener("keydown", (e) => e.key === "Enter" && lift());
  return el(
    "div.setting",
    null,
    el(
      "div",
      null,
      el("strong", null, `Parental controls are on, set by ${names}`),
      el("p", null, `${about}. Change them on ${names}. Library sharing stays on meanwhile.`),
    ),
    hasPin && el("span.buttons", null, pin, button),
  );
}

export function parentalControls({ id, name }, done) {
  dialog(`Parental controls · ${name}`, async (box, close) => {
    box.classList.add("wide");
    const [nav, panel, foot] = [el("div"), el("div.scroll", null, loading()), el("footer")];
    box.append(el("p", null, "What it may watch. The rest is hidden and won't play, also away from home."), nav, panel, foot);
    const path = `sharing/devices/${encodeURIComponent(id)}/rules`;
    let found;
    try {
      found = await api(path);
    } catch (e) {
      return fill(panel, el("p.bad", null, e.message));
    }
    // Lists without anything in them aren't sent.
    const rules = Object.assign({ genres: [], blocked: [], allowed: [] }, found.rules);
    const pin = { new: "", isRemoved: false };
    let tab = "rules";

    const save = (isOff) => async () => {
      const wanted = isOff ? { rules: {}, removesPin: true } : { rules, pin: pin.new, removesPin: pin.isRemoved };
      const isOn = !isOff && (rules.noAdult || rules.onlyAllowed || rules.genres.length > 0 || rules.blocked.length > 0);
      foot.querySelectorAll("button").forEach((button) => (button.disabled = true));
      if (await attempt(() => api(path, wanted), `Parental controls ${isOn ? "saved" : "off"} for ${name}`)) {
        close();
        done();
      } else show();
    };
    const show = () => {
      const choose = (chosen) => {
        tab = chosen;
        show();
      };
      const isRules = tab === "rules";
      fill(nav, tabs([["rules", "What it may watch"], ["watched", "What it watched", found.watched.length || null]], tab, choose));
      fill(panel, isRules ? theRules(Object.assign({}, found, { rules }), pin, show) : watched(found));
      fill(
        foot,
        isRules && filled(null, "Save", save(false)),
        isRules && found.isOn && word(null, "Turn off", save(true)),
        word(null, "Close", close),
      );
    };
    show();
  });
}

function theRules({ rules, genres, media, hasPin }, pin, show) {
  const choice = (key, name, text) =>
    el(
      "div.setting",
      null,
      el("div", null, el("strong", null, name), el("p", null, text)),
      toggle(rules[key], name, (isOn) => {
        rules[key] = isOn;
        show();
      }),
    );
  // Hentai is 18+, which has its own switch.
  const genre = (one) => {
    const goesAlong = rules.noAdult && one === "Ecchi";
    const isOn = goesAlong || rules.genres.includes(one);
    const turn = () => {
      rules.genres = isOn ? rules.genres.filter((other) => other !== one) : rules.genres.concat(one);
      show();
    };
    return word(null, one, turn, { class: isOn ? "on" : "", "aria-pressed": String(isOn), disabled: goesAlong });
  };
  const list = (key, label) => {
    const add = () =>
      pickMedia(label, "", (picked) => {
        media[picked.id] = picked;
        if (!rules[key].includes(picked.id)) rules[key].push(picked.id);
        show();
      });
    const line = (id) => {
      const drop = () => {
        rules[key] = rules[key].filter((other) => other !== id);
        show();
      };
      const known = media[id];
      return el(
        "div.line",
        null,
        known && picture(known.cover),
        el("span", null, el("strong", null, known ? known.title : `Anime ${id}`)),
        iconButton("close", "Take it off", drop),
      );
    };
    return [el("div.lines", null, rules[key].map(line)), word("plus", label, add)];
  };
  const typed = field(hasPin ? "A new PIN (or leave it)" : "4 to 12 digits (optional)", pin.new, null, {
    type: "password", autocomplete: "new-password", disabled: pin.isRemoved, class: "narrow",
  });
  typed.addEventListener("input", () => (pin.new = typed.value));
  const turnPin = () => {
    pin.isRemoved = !pin.isRemoved;
    pin.new = "";
    show();
  };
  return el(
    "div.rules",
    null,
    choice("noAdult", "Block 18+ anime", "Hides and blocks adult anime and manga, Hentai, Ecchi, and anything AniList tags as sexual content."),
    heading("Blocked genres"),
    el("p", null, "Anime with any of these are blocked."),
    el("div.genres", null, genres.filter((one) => one !== "Hentai").map(genre)),
    choice("onlyAllowed", "Only these anime", "Nothing else plays. Genres and 18+ are ignored."),
    rules.onlyAllowed && list("allowed", "Allow an anime"),
    heading("Always blocked"),
    el("p", null, "These anime, whatever else is allowed."),
    list("blocked", "Block an anime"),
    heading("PIN on the device"),
    el("p", null, "Lifts the controls there, in its Settings › Devices. This computer sets them again while it's reachable."),
    el("div.controls", null, typed, hasPin && word(null, pin.isRemoved ? "Keep the PIN" : "Remove the PIN", turnPin)),
  );
}

function watched({ isOn, watched: all, media }) {
  if (!all.length) {
    return empty("shield", "Nothing yet", isOn ? "What it watches shows here." : "Turn parental controls on to see what it watches.");
  }
  return grid("lines.rows", all, ({ id, episode, at, from, share }) => {
    const known = media[id];
    return el(
      "div.line",
      null,
      known && picture(known.cover),
      el(
        "span",
        null,
        el("strong", null, known ? known.title : `Anime ${id}`),
        el("em", null, [`Episode ${episode}`, ago(at), from, known && known.isAdult && "18+"].filter(Boolean).join(" · ")),
        share > 0 && el("span.progress", null, el("u", { style: { width: share * 100 + "%" } })),
      ),
    );
  });
}
