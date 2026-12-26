// Rules for torrents to download by themselves.

import {
  ago, api, attempt, choices, confirm, dialog, el, empty, field, fill, filled, heading, iconButton, loading,
  menu, picture, plural, select, size, state, toast, toggle, word,
} from "./ui.js";
import { pickMedia } from "./cards.js";

const words = (text) => text.split(",").map((w) => w.trim()).filter(Boolean);

export async function auto(root) {
  let all = null;

  const save = async (rule) => {
    const isSaved = await attempt(() => api("auto", rule));
    await update();
    return isSaved;
  };

  const edit = (rule, name) =>
    dialog(rule.id ? "Change the rule" : "New rule", (box, close) => {
      const text = (label, key, hint) => {
        const list = Array.isArray(rule[key]);
        const input = field(hint, list ? rule[key].join(", ") : rule[key], null, { "aria-label": label });
        input.addEventListener("input", () => (rule[key] = list ? words(input.value) : input.value));
        return line(label, input);
      };
      const number = (label, key) => {
        const input = field("0", rule[key], null, { type: "number", min: 0, class: "short", "aria-label": label });
        input.addEventListener("input", () => (rule[key] = Math.max(0, parseInt(input.value, 10) || 0)));
        return line(label, input);
      };
      const line = (label, control) => el("div.setting", null, el("div", null, el("strong", null, label)), control);
      const enter = async () => {
        if (await save(rule)) close();
      };
      const providers = [["all", "All providers"]].concat(all.providers.map((p) => [p.id, p.name]));
      box.classList.add("wide");
      box.append(
        el(
          "div.scroll",
          null,
          el("p", null, name),
          text("What releases call it", "title", "Its title"),
          text("Release groups, the most wanted first", "releaseGroups", "Any"),
          text("Resolutions, the most wanted first", "resolutions", "1080, 720"),
          text("Only with these words", "additionalTerms", "HEVC, dual audio"),
          text("Never with these words", "excludeTerms", "dub"),
          line("Episodes", choices([["recent", "New ones"], ["all", "All of them"]], rule.episodeType, (type) => (rule.episodeType = type))),
          line("Provider", select(providers, rule.provider, (id) => (rule.provider = id))),
          number("Least seeders", "minSeeders"),
          number("Smallest size in MB, 0 for any", "minSizeMb"),
          number("Largest size in MB, 0 for any", "maxSizeMb"),
          number("Minutes to wait for a better one", "delayMinutes"),
        ),
        el("footer", null, filled("check", "Save", enter), word(null, "Cancel", close)),
      );
    });

  const create = () =>
    pickMedia("Which anime?", "", (media) => {
      const { resolution } = state.app.torrent;
      const rule = {
        id: 0,
        enabled: true,
        mediaId: media.id,
        title: media.titles[0] || media.title,
        releaseGroups: [],
        resolutions: resolution && resolution !== "any" ? [resolution] : [],
        additionalTerms: [],
        excludeTerms: [],
        episodeType: "recent",
        minSeeders: 1,
        provider: "nyaa",
        minSizeMb: 0,
        maxSizeMb: 0,
        delayMinutes: 0,
      };
      edit(rule, media.title);
    });

  const test = (rule) =>
    dialog("What the rule would do now", async (box) => {
      const list = el("div.lines.tall", null, loading());
      box.classList.add("wide");
      box.append(list);
      try {
        const found = await api("auto/test", rule);
        const wanted = found.filter((f) => !f.skipped).length;
        fill(
          list,
          el("p", null, `It would download ${wanted} of ${plural(found.length, "release")}.`),
          found.map((f) =>
            el(
              "div.line",
              { class: f.skipped ? "past" : "" },
              el("span", null, el("strong", null, f.name), el("em", null, [f.skipped || "Would be downloaded", f.size > 0 && size(f.size), plural(f.seeders, "seeder")].filter(Boolean).join(" · "))),
            ),
          ),
        );
      } catch (e) {
        fill(list, el("p", null, e.message));
      }
    });

  const run = () =>
    attempt(async () => {
      toast("Looking for new episodes");
      const count = await api("auto/run", null);
      toast(count ? `Added ${plural(count, "torrent")}` : "Nothing new right now");
      await update();
    });

  const line = ({ rule, media }) => {
    const name = media ? media.title : rule.title;
    const about = rule.releaseGroups.concat(
      rule.resolutions.map((r) => (/^\d+$/.test(r) ? r + "p" : r)),
      rule.episodeType === "all" ? "All episodes" : "New episodes",
      rule.delayMinutes > 0 ? `Waits ${rule.delayMinutes} min` : [],
    );
    const remove = () =>
      confirm("Delete the rule?", `New episodes of ${name} aren't downloaded any more.`, "Delete", async () => {
        await attempt(() => api("auto/" + rule.id, undefined, "DELETE"));
        await update();
      });
    const change = () => edit(Object.assign({}, rule), name);
    return el(
      "div.line",
      { class: rule.enabled ? "" : "past" },
      el("a", { href: media && `#/anime/${media.id}` }, picture(media && media.cover), el("span", null, el("strong", null, name), el("em", null, about.join(" · ")))),
      toggle(rule.enabled, name, (enabled) => save(Object.assign({}, rule, { enabled }))),
      iconButton("more", "More", (e) =>
        menu(e.currentTarget, [
          { icon: "edit", label: "Change it", act: change },
          { icon: "test", label: "Test it", act: () => test(rule) },
          { icon: "trash", label: "Delete it", act: remove },
        ]),
      ),
    );
  };

  const update = async () => {
    all = await api("auto");
    const turn = (isOn) => attempt(() => api("settings", { torrent: { autoDownloader: isOn } }));
    fill(
      root,
      el(
        "div.content",
        null,
        el("h1", null, "Auto downloader"),
        el("p.note", null, "New episodes of anime you choose go to your torrent client."),
        el(
          "div.controls",
          null,
          filled("plus", "New rule", create),
          word("refresh", "Check now", run),
          el("span", null, `Check every ${all.minutes} minutes`),
          toggle(all.isOn, "Check by itself", turn),
        ),
        !all.hasClient && el("p.bad", null, "There's no torrent client yet. Choose one in Settings on the computer Sabiko runs on."),
        all.rules.length
          ? el("div.lines.rows", null, all.rules.map(line))
          : empty("rss", "No rules yet", "A rule says which releases of an anime to download."),
        all.grabbed.length > 0 && [
          heading("Downloaded lately", all.grabbed.length),
          el("div.lines.rows", null, all.grabbed.map((g) => el("div.line", null, el("span", null, el("strong", null, g.name)), el("em", null, ago(g.at))))),
        ],
      ),
    );
  };
  await update();
  return { update };
}
