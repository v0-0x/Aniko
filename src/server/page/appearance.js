// The settings about how Aniko looks: themes, the accent color, holidays, and
// what Home and the covers show.

import { api, el, fill, iconButton, state, toggle, word } from "./ui.js";
import { group, line, pickOf, stack } from "./settingparts.js";
import { app, tvWidth } from "./shell.js";

/** A window in small in a theme's colors: the bar, a banner, covers. */
function smallPage({ surface, raised, bright, accent }) {
  const dash = (background) => el("i", { style: { background } });
  return el(
    "span.small-page",
    { "aria-hidden": "true" },
    el("span", null, dash(accent), dash(bright), dash(bright)),
    el("b", { style: { background: surface } }, dash(accent)),
    el("span", null, [0, 1, 2, 3, 4].map(() => dash(raised))),
  );
}

function themes(all, ui, save) {
  const tile = ({ id, name, colors }) =>
    el(
      "button.theme-tile",
      {
        class: ui.theme === id ? "on" : "",
        "aria-pressed": String(ui.theme === id),
        style: { background: colors.background, color: colors.text },
        onclick: () => save({ theme: id, accent: "" }),
      },
      smallPage(colors),
      name,
    );
  return stack("Colors", null, el("div.theme-tiles", null, all.themes.map(tile)));
}

function accents(all, ui, save, worn) {
  const chosen = (ui.accent || "").slice(0, 7).toLowerCase();
  const isOwn = !chosen || chosen === all.themes.find((one) => one.id === ui.theme).colors.accent;
  const dot = ({ color, name }) =>
    el("button.accent-dot", {
      class: color === chosen ? "on" : "",
      title: name,
      "aria-label": `Accent ${name.toLowerCase()}`,
      "aria-pressed": String(color === chosen),
      style: { background: color },
      onclick: () => save({ accent: color }),
    });
  const any = el("input", { type: "color", value: chosen || state.app.theme.accent, title: "Another color", "aria-label": "Another color" });
  any.addEventListener("change", () => save({ accent: any.value }));
  const own = word(null, "Theme's own", () => save({ accent: "" }), { class: isOwn ? "own on" : "own", "aria-pressed": String(isOwn) });
  return stack(
    "Accent color",
    worn && `While the ${worn.name} theme is on, its color is used instead.`,
    el("div.accents", null, own, all.accents.map(dot), any),
  );
}

function holidays(all, ui, save, worn) {
  const times = all.holidays.map((one) => `${one.name} ${one.when.replace(/^In /, "in ")}`).join(", ");
  const text = {
    auto: `Each in its time: ${times}.${worn ? ` ${worn.name} is on now.` : ""}`,
    off: "No holiday colors, decorations or animations.",
  }[ui.holiday];
  const options = [["auto", "By the date"], ["off", "Off"]].concat(all.holidays.map((one) => [one.id, `Always ${one.name}`]));
  const effects = toggle(ui.holidayEffects, "Holiday animations", (holidayEffects) => save({ holidayEffects }));
  effects.firstChild.disabled = ui.holiday === "off";
  return [
    line("Holiday themes", text || `${worn ? worn.name : "It"}, whatever the date.`, pickOf(176, options, ui.holiday, (holiday) => save({ holiday }))),
    line("Holiday animations", `${worn ? worn.effect : "Snow, bats, hearts"} over the pages. Off with Reduce motion.`, effects),
  ];
}

/** Which rows Home has, and in which order. */
function homeRows(make) {
  const rows = make.all.homeRows;
  const hidden = make.now("ui", "homeHidden");
  const move = (from, to) => () => {
    const order = rows.map((row) => row.id);
    order.splice(to, 0, order.splice(from, 1)[0]);
    make.redraw({ ui: { homeOrder: order } });
  };
  const row = ({ id, name }, i) =>
    line(
      name,
      null,
      iconButton("chevronUp", `Move ${name} up`, move(i, i - 1), { disabled: i === 0, class: "small" }),
      iconButton("chevronDown", `Move ${name} down`, move(i, i + 1), { disabled: i === rows.length - 1, class: "small" }),
      toggle(!hidden.includes(id), name, (isOn) => make.redraw({ ui: { homeHidden: isOn ? hidden.filter((one) => one !== id) : hidden.concat(id) } })),
    );
  return group("Home", "The rows on Home: their order, and which are shown.", rows.map(row));
}

export function appearance(make) {
  const { onOff, pick, change, now } = make;
  const [colors, holiday] = [el("div.rows-in"), el("div.rows-in")];
  api("themes").then((all) => {
    const { ui } = make.all.settings;
    const save = (changes) => make.redraw({ ui: changes });
    const worn = all.holidays.find((one) => one.id === (ui.holiday === "auto" ? all.today : ui.holiday));
    fill(colors, themes(all, ui, save), accents(all, ui, save, worn));
    fill(holiday, holidays(all, ui, save, worn));
  }, (e) => fill(colors, el("p.bad", null, e.message)));
  return [
    group(
      "Theme",
      null,
      colors,
      holiday,
      pick("ui", "cardSize", "Card size", null, 144, [["sm", "Compact"], ["md", "Comfortable"], ["lg", "Large"]]),
      onOff("ui", "reducedMotion", "Reduce motion", "Turn off animations"),
      app && state.isTv && line("Size on the TV", "Smaller fits more on the screen", pickOf(144, tvWidth.all, tvWidth.get(), (width) => tvWidth.set(Number(width)))),
    ),
    homeRows(make),
    group(
      "Content",
      null,
      pick("ui", "titleLanguage", "Anime titles", "Japanese titles are in romaji.", 144, [["english", "English"], ["romaji", "Japanese"]]),
      onOff("ui", "blurUnwatched", "Hide spoilers", "Blur thumbnails of unwatched episodes"),
      line("Show adult content", "Include 18+ entries in search and discover", toggle(!now("ui", "hideAdult"), "Show adult content", (isOn) => change("ui", "hideAdult", !isOn))),
    ),
  ];
}
