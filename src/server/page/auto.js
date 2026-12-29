// Rules for the new episodes that go to the torrent client by themselves.

import {
  ago, api, asked, attempt, confirm, dialog, el, empty, field, fill, filled, iconButton, loading, menu,
  onHold, picture, plural, select, size, state, toast, toggle, word,
} from "./ui.js";
import { pickMedia } from "./cards.js";

const EPISODES = [["recent", "Only episodes after my progress"], ["all", "Every missing episode"]];

const words = (text) => text.split(",").map((w) => w.trim()).filter(Boolean);
const whole = (text) => Math.max(0, Math.floor(Number(text)) || 0);

/** A rule as it is before anything's said about it. */
function blank() {
  const { resolution } = state.app.torrent;
  return {
    id: 0,
    enabled: true,
    mediaId: 0,
    title: "",
    releaseGroups: [],
    resolutions: resolution && resolution !== "any" ? [resolution] : ["1080"],
    additionalTerms: [],
    excludeTerms: [],
    episodeType: "recent",
    minSeeders: 1,
    provider: "nyaa",
    minSizeMb: 0,
    maxSizeMb: 0,
    delayMinutes: 0,
    batches: true,
  };
}

/** Changes a copy of `old`; `save` gives whether it was taken. */
function edit(old, name, providers, save) {
  const rule = Object.assign({}, old);
  const make = (body, close) => {
    /** A field that writes `rule[key]` while it's typed. */
    const written = (key, shown, read, props) => {
      const input = field(null, shown, null, props);
      input.addEventListener("input", () => (rule[key] = read(input.value)));
      return input;
    };
    const text = (key) => written(key, rule[key], (value) => value);
    const list = (key) => written(key, rule[key].join(", "), words);
    const number = (key, placeholder, label) =>
      written(key, rule[key] || "", whole, { type: "number", min: 0, placeholder, "aria-label": label });
    const title = text("title");
    const choose = () =>
      pickMedia("Choose an anime", "", (media) => {
        rule.mediaId = media.id;
        rule.title = title.value = rule.title || media.titles[0] || media.title;
        chosen.textContent = media.title;
      });
    const chosen = word(null, name || "Choose an anime…", choose);
    const enter = async () => {
      if (!rule.mediaId) return toast("Pick an anime first", true);
      accept.disabled = true;
      if (await save(rule)) {
        toast("Rule saved");
        close();
      }
      accept.disabled = false;
    };
    const accept = filled(null, "Save rule", enter);
    body.append(
      el(
        "div.fields",
        null,
        el("div.asked", null, el("b", null, "Anime"), chosen),
        asked("Comparison title", title, "The title used in torrent names."),
        el(
          "div.two",
          null,
          asked("Release groups", list("releaseGroups"), "Preferred first, e.g. SubsPlease, Erai-raws"),
          asked("Resolutions", list("resolutions"), "Preferred first, e.g. 1080, 720"),
          asked("Must contain", list("additionalTerms"), "Extra words, comma separated"),
          asked("Must not contain", list("excludeTerms"), "Comma separated"),
          el(
            "div.asked",
            null,
            el("b", null, "Size (MB)"),
            el("div.pair", null, number("minSizeMb", "Min", "Minimum size (MB)"), number("maxSizeMb", "Max", "Maximum size (MB)")),
          ),
          asked("Wait before grabbing", number("delayMinutes", "0"), "Minutes, for a preferred release"),
          asked("Minimum seeders", number("minSeeders", "0")),
          asked("Episodes", select(EPISODES, rule.episodeType, (type) => (rule.episodeType = type))),
          asked("Provider", select(providers, rule.provider, (id) => (rule.provider = id))),
          asked("Finished shows as a season", toggle(rule.batches, "Finished shows as a season", (isOn) => (rule.batches = isOn)), "One torrent for all that's missing"),
        ),
      ),
      el("footer", null, accept, word(null, "Cancel", close, { class: "quiet" })),
    );
  };
  dialog(rule.id ? "Edit rule" : "New rule", make, null, 620);
}

/** What a rule would do now, and why it leaves out the rest. */
function test(rule, name) {
  const about = el("span");
  const line = (one) => {
    const facts = [one.episode > 0 && `Ep ${one.episode}`, one.group, one.resolution, `${one.seeders} seeders`, one.size > 0 && size(one.size)];
    return el(
      "li",
      { tabindex: "0", class: one.skipped ? "skipped" : "" },
      el("div", null, el("p", null, one.name), el("small", null, facts.filter(Boolean).join(" · "))),
      el("span.badge", { class: one.skipped ? "" : "good" }, one.skipped || "Grab"),
    );
  };
  const make = (body, close) => {
    const list = el("div");
    const look = async () => {
      again.disabled = true;
      fill(list, loading());
      try {
        const found = await api("auto/test", rule);
        const wanted = found.filter((one) => !one.skipped).length;
        about.textContent = wanted ? `Would grab ${wanted}` : "Nothing to grab";
        fill(list, found.length ? el("ul.candidates", null, found.map(line)) : el("p", null, "No results"));
      } catch (e) {
        fill(list, el("p.bad", null, e.message));
      }
      again.disabled = false;
    };
    const again = word(null, "Again", look, { class: "quiet" });
    body.append(list, el("footer", null, filled(null, "Close", close), again));
    look();
  };
  dialog([`Test: ${name}`, about], make, null, 620);
}

export async function auto(root) {
  let all = null;

  const save = async (rule) => {
    const isSaved = await attempt(() => api("auto", rule));
    await update();
    return isSaved;
  };
  const providers = () => all.providers.map((p) => [p.id, p.name]);

  const run = async (e) => {
    const button = e.currentTarget;
    button.disabled = true;
    await attempt(async () => {
      const count = await api("auto/run", null);
      toast(count ? `Added ${plural(count, "new torrent")}` : "Nothing new right now");
      await update();
    });
    button.disabled = false;
  };

  const row = ({ rule, media }) => {
    const name = media ? media.title : rule.title;
    const facts = rule.releaseGroups.concat(
      rule.resolutions.map((r) => (/^\d+$/.test(r) ? r + "p" : r)),
      rule.episodeType === "all" ? "All episodes" : "New episodes",
      rule.delayMinutes > 0 ? `Waits ${rule.delayMinutes} min` : [],
    );
    const remove = () =>
      confirm(`Delete the rule for ${name}?`, "Its new episodes aren't downloaded any more.", "Delete", async () => {
        await attempt(() => api("auto/" + rule.id, undefined, "DELETE"));
        await update();
      });
    const items = [
      { icon: "edit", label: "Edit", act: () => edit(rule, name, providers(), save) },
      { icon: "test", label: "Test", act: () => test(rule, name) },
      { icon: "trash", label: "Delete", isDanger: true, act: remove },
    ];
    const node = el(
      "div.line",
      null,
      el("a", { href: media && `#/anime/${media.id}`, class: rule.enabled ? "" : "is-off" }, picture(media && media.cover), el("span", null, el("strong", null, name), el("em", null, facts.join(" · ")))),
      toggle(rule.enabled, `Rule for ${name} enabled`, (enabled) => save(Object.assign({}, rule, { enabled }))),
      iconButton("moreVertical", "More", (e) => menu(e.currentTarget, items)),
    );
    onHold(node, (at) => menu(at, items));
    return node;
  };

  const update = async () => {
    all = await api("auto");
    const turn = (isOn) => attempt(() => api("settings", { torrent: { autoDownloader: isOn } }));
    fill(
      root,
      el(
        "div.content",
        null,
        el(
          "header.title",
          null,
          el("h1", null, "Auto downloader"),
          el(
            "div.buttons",
            null,
            el("label.enabled", null, "Enabled", toggle(all.isOn, "Enabled", turn)),
            iconButton("play", "Check now", run),
            filled("plus", "New rule", () => edit(blank(), "", providers(), save)),
          ),
        ),
        !all.hasClient && el("p.said-first", null, "No torrent client yet. ", el("a", { href: "#/settings?tab=torrents" }, "Set one up"), " first."),
        all.rules.length
          ? el("div.rows.tall.two-wide", null, all.rules.map(row))
          : empty("rss", "No rules yet", "A rule sends an airing anime's new episodes to your torrent client."),
        all.grabbed.length > 0 &&
          el("section.group.grabbed", null, el("p", null, "Recently grabbed"), el("div", null, all.grabbed.slice(0, 30).map((g) => el("p", null, el("span", null, g.name), el("em", null, ago(g.at)))))),
      ),
    );
  };
  await update();
  return { update };
}
