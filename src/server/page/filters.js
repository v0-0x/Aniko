// What a search can be narrowed to: the panel with all of it, and what's
// chosen in it, as words to take off one at a time.

import { api, chip, el, field, fill, icon, select, signed, state, word } from "./ui.js";

/** The words of an address that can be there more than once. */
export const MANY = ["genre", "xgenre", "tag", "xtag", "format", "status", "source"];
/** Those there once that are in the panel. */
export const ONE = ["country", "from", "to", "score", "min", "max", "list"];

/** AniList's groups of tags, as the panel names them. */
const GROUPS = {
  "Cast-Main Cast": "Main cast",
  "Cast-Traits": "Characters",
  Demographic: "Audience",
  "Setting-Scene": "Setting",
  "Setting-Time": "Time",
  "Setting-Universe": "World",
  Technical: "Style",
  "Sexual Content": "Adult",
};
const groupName = (name) => GROUPS[name] || name.replace(/^Theme-/, "").replace(/-/g, " · ");

let tags = null;

const nameIn = (options, value) => (options.find(([one]) => one === value) || [value, value])[1];

/** AniList calls the same thing something else for manga. */
export function choicesFor(all, isManga) {
  return {
    format: isManga ? all.mangaFormats : all.formats,
    status: all.statuses.map(([value, name]) => [value, value === "RELEASING" && isManga ? "Publishing" : name]),
    source: all.sources.filter(([value]) => value !== (isManga ? "MANGA" : "ANIME")),
    country: all.countries,
  };
}

/**
 * The panel. `asked` gives what's chosen, and `change` takes what's to be
 * chosen instead: a list for what can be there more than once.
 */
export function panel(all, isManga, asked, change) {
  const box = el("div.filters");
  const options = choicesFor(all, isManga);
  let find = "";
  let showsAll = false;

  const part = (name, hint, ...more) => el("section", null, el("p", null, name, hint && el("small", null, hint)), more);
  const without = (list, value) => list.filter((one) => one !== value);
  /** Wanted, then not wanted, then neither. */
  const pick = (kind) => (name, about) => {
    const [wanted, unwanted] = [asked().getAll(kind), asked().getAll("x" + kind)];
    const [isWanted, isUnwanted] = [wanted.includes(name), unwanted.includes(name)];
    const step = () => {
      if (isWanted) change({ [kind]: without(wanted, name), ["x" + kind]: unwanted.concat(name) });
      else if (isUnwanted) change({ ["x" + kind]: without(unwanted, name) });
      else change({ [kind]: wanted.concat(name) });
    };
    const button = chip(name, isWanted, step);
    if (isUnwanted) button.classList.add("not");
    if (about) button.title = about;
    return button;
  };
  const several = (kind) => {
    const chosen = asked().getAll(kind);
    const one = ([value, name]) => {
      const isOn = chosen.includes(value);
      return chip(name, isOn, () => change({ [kind]: isOn ? without(chosen, value) : chosen.concat(value) }));
    };
    return el("div.choices.many", null, options[kind].map(one));
  };
  const country = () => {
    const chosen = asked().get("country");
    const one = ([value, name]) => chip(name, chosen === value, () => change({ country: chosen === value ? "" : value }));
    return el("div.choices.many", null, options.country.map(one));
  };
  const one = (kind, options) => select(options, asked().get(kind) || "", (value) => change({ [kind]: value }));
  const number = (kind, hint, label) => {
    const input = field(hint, asked().get(kind) || "", null, { type: "number", min: 0, inputmode: "numeric", class: "short", "aria-label": label });
    input.addEventListener("change", () => change({ [kind]: input.value }));
    return input;
  };

  const search = field("Find a tag…", "", null, {});
  const tagBox = el("div");
  const showTags = () => {
    const known = tags || [];
    const about = (name) => (known.find((tag) => tag.name === name) || {}).description;
    const one = pick("tag");
    const text = find.trim().toLowerCase();
    const chosen = asked().getAll("tag").concat(asked().getAll("xtag"));
    const found = known.map((tag) => tag.name).filter((name) => name.toLowerCase().includes(text)).slice(0, 80);
    const names = text ? found : chosen.concat(all.popularTags.filter((name) => !chosen.includes(name)));
    const groups = known.reduce((map, tag) => map.set(tag.category, (map.get(tag.category) || []).concat(tag)), new Map());
    const isOpen = showsAll && !text;
    const more = word(null, ["All tags", icon(isOpen ? "chevronUp" : "chevronDown")], () => {
      showsAll = !showsAll;
      showTags();
    }, { class: "chip all-tags", "aria-expanded": String(isOpen), hidden: Boolean(text) || !known.length });
    fill(
      tagBox,
      el("div.find-tag", null, signed("search", search), more),
      names.length ? el("div.choices.many", null, names.map((name) => one(name, about(name)))) : el("em", null, "No tag called that."),
      isOpen && Array.from(groups).map(([name, list]) => el("div.tag-group", null, el("p", null, groupName(name)), el("div.choices.many", null, list.map((tag) => one(tag.name, tag.description))))),
    );
  };
  search.addEventListener("input", () => {
    find = search.value;
    showTags();
    search.focus();
  });

  const show = () => {
    const years = [["", "Any year"]];
    for (let year = new Date().getFullYear() + 1; year >= all.firstYear; year -= 1) years.push([String(year), String(year)]);
    const count = isManga ? "Chapters" : "Episodes";
    showTags();
    fill(
      box,
      part("Genres", "Again to leave out", el("div.choices.many", null, all.genres.map((name) => pick("genre")(name)))),
      part("Tags", tags && `${tags.length} in all`, tagBox),
      el(
        "div.halves",
        null,
        part("Format", null, several("format")),
        part("Status", null, several("status")),
        part("Country", null, country()),
        part("Source", null, several("source")),
      ),
      el(
        "div.quarters",
        null,
        part("From", null, one("from", years)),
        part("To", null, one("to", years)),
        part("Score", null, one("score", [["", "Any score"]].concat(all.scores.map((score) => [String(score), `${score}% or more`])))),
        state.app.viewer && part("Your list", null, one("list", [["", "Everything"], ["off", "Not on my list"], ["on", "Only my list"]])),
      ),
      part(count, "Known counts only", el("div.from-to", null, number("min", "Min", `Fewest ${count.toLowerCase()}`), el("em", null, "–"), number("max", "Max", `Most ${count.toLowerCase()}`))),
    );
  };
  show();
  if (!tags) {
    api("tags").then(
      (all) => {
        tags = all;
        show();
      },
      () => {},
    );
  }
  return { box, show };
}

/** What's chosen, each with a cross that takes it off. */
export function chosenWords(all, isManga, asked, change) {
  const options = choicesFor(all, isManga);
  const unit = isManga ? "chapters" : "episodes";
  const name = (kind, value) => {
    if (options[kind]) return nameIn(options[kind], value);
    const names = {
      xgenre: `Not ${value}`,
      xtag: `Not ${value}`,
      from: `From ${value}`,
      to: `To ${value}`,
      score: `${value}%+`,
      min: `${value}+ ${unit}`,
      max: `Up to ${value} ${unit}`,
      list: value === "on" ? "On my list" : "Not on my list",
    };
    return names[kind] || value;
  };
  const words = [];
  MANY.concat(ONE).forEach((kind) =>
    asked.getAll(kind).forEach((value) => {
      const rest = asked.getAll(kind).filter((one) => one !== value);
      const take = () => change({ [kind]: MANY.includes(kind) ? rest : "" });
      const isNot = kind === "xgenre" || kind === "xtag";
      words.push(word(null, [name(kind, value), icon("close")], take, { class: `tiny taken${isNot ? " danger" : ""}`, "aria-label": `Remove ${name(kind, value)}` }));
    }),
  );
  return words.length > 0 && el("div.taken-words", null, words);
}
