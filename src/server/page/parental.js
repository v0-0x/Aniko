// Parental controls: setting them for another device, and lifting those that
// are on here.

import {
  ago, api, attempt, dialog, el, empty, field, fill, filled, grid, icon, iconButton, loading, picture, signed,
  tabs, toggle, word,
} from "./ui.js";
import { pickMedia } from "./cards.js";

/** Says what's kept away here and who set it, and takes the PIN. */
export function controlsHere({ from, about, hasPin }, done) {
  const names = from.join(" and ");
  const pin = field("PIN", "", null, { type: "password", autocomplete: "off" });
  const lift = async () => {
    if (!pin.value.trim()) return;
    button.disabled = true;
    const isLifted = await attempt(() => api("sharing/unlock", { pin: pin.value }), "Parental controls lifted on this computer");
    button.disabled = false;
    pin.value = "";
    if (isLifted) done();
  };
  const button = word(null, "Lift with the PIN", lift, { class: "small" });
  pin.addEventListener("keydown", (e) => e.key === "Enter" && lift());
  return el(
    "div.setting.controlled",
    null,
    el("strong", null, icon("shield"), `Parental controls are on, set by ${names}`),
    el("p", null, `${about}. Change them on ${names}. Library sharing stays on meanwhile.`),
    hasPin && el("div.with-button", null, pin, button),
  );
}

export function parentalControls({ id, name }, done) {
  const about = "What it may watch. The rest is hidden and won't play, also away from home.";
  const make = async (body, close) => {
    const [nav, panel, foot] = [el("div"), el("div", null, loading()), el("footer")];
    body.append(nav, panel, foot);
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
      fill(nav, tabs([["rules", [icon("shield"), "What it may watch"]], ["watched", "What it watched", found.watched.length || null]], tab, choose));
      fill(panel, isRules ? theRules(Object.assign({}, found, { rules }), pin, show) : watched(found));
      fill(
        foot,
        isRules && filled(null, "Save", save(false)),
        isRules && found.isOn && word(null, "Turn off", save(true), { class: "quiet" }),
      );
      foot.hidden = !isRules;
    };
    show();
  };
  dialog([`Parental controls · ${name}`, about], make, null, 640);
}

/** A rule: its name, what it means, and what it's set with. */
const rule = (name, text, ...more) => el("div.rule", null, el("div", null, el("strong", null, name), el("p", null, text)), more);

function theRules({ rules, genres, media, hasPin }, pin, show) {
  const choice = (key, name, text) =>
    rule(
      name,
      text,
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
    return word(null, [one, goesAlong && el("small", null, " 18+")], turn, { class: isOn ? "on" : "", "aria-pressed": String(isOn), disabled: goesAlong });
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
      const name = known ? known.title : `Anime ${id}`;
      return el("div.ruled", null, picture(known && known.cover), el("span", null, name), iconButton("close", `Remove ${name}`, drop, { class: "small" }));
    };
    return el("div", null, rules[key].map(line), word("plus", label, add, { class: "small" }));
  };
  const typed = field(hasPin ? "A new PIN (or leave it)" : "4 to 12 digits (optional)", pin.new, null, {
    type: "password", autocomplete: "new-password", disabled: pin.isRemoved,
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
    rule("Blocked genres", "Anime with any of these are blocked."),
    el("div.genres", null, genres.filter((one) => one !== "Hentai").map(genre)),
    choice("onlyAllowed", "Only these anime", "Nothing else plays. Genres and 18+ are ignored."),
    rules.onlyAllowed && list("allowed", "Allow an anime"),
    rule("Always blocked", "These anime, whatever else is allowed."),
    list("blocked", "Block an anime"),
    rule(["PIN on the device", hasPin && !pin.isRemoved && el("span.badge.good", null, "Set")], "Lifts the controls on the device, in its Settings › Devices & network. This computer sets them again while it's reachable."),
    el("div.with-button", null, signed("key", typed), hasPin && word(null, pin.isRemoved ? "Keep the PIN" : "Remove the PIN", turnPin, { class: "small quiet" })),
  );
}

function watched({ isOn, watched: all, media }) {
  if (!all.length) {
    return empty("shield", "Nothing yet", isOn ? "What it watches shows here." : "Turn parental controls on to see what it watches.");
  }
  return grid("rules", all, ({ id, episode, at, from, share }) => {
    const known = media[id];
    return el(
      "div.ruled.tall",
      null,
      picture(known && known.cover),
      el(
        "span",
        null,
        el("strong", null, known ? known.title : `Anime ${id}`, known && known.isAdult && el("span.badge.bad", null, "18+")),
        el("p", null, [`Episode ${episode}`, ago(at), from].join(" · ")),
        share > 0 && el("span.progress", null, el("u", { style: { width: share * 100 + "%" } })),
      ),
    );
  });
}
