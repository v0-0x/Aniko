// A franchise's watch order: the story's, the release order, and its movies
// apart. The story's can be changed; that's kept with the user's settings.

import {
  api, attempt, chip, dialog, el, field, fill, filled, icon, iconButton, offer, picture, plural, state, toast, word,
} from "./ui.js";
import { formatName } from "./cards.js";
import { app } from "./shell.js";

const VIEWS = [["story", "Story"], ["release", "Release"], ["movies", "Movies"]];

const isMovie = ({ media }) => media.format === "MOVIE";

/** Where the user is with an anime: on the list, and in the library. */
function whereWith({ entry, count, here }) {
  const names = { COMPLETED: "Watched", PLANNING: "Planning", PAUSED: "Paused", DROPPED: "Dropped" };
  const status = entry && (names[entry.status] || `Watching · ${entry.progress}${count > 0 ? "/" + count : ""}`);
  return [status, here > 0 && "In your library"].filter(Boolean).join(" · ");
}

export function watchOrder(media) {
  const box = el("section.order", null, el("div.loading", null, el("i.spinner")));
  let order = null;
  let view = "story";
  let isOpen = false;

  const line = (one, number, more) => {
    const { media: own, part } = one;
    const facts = [
      formatName(own.format),
      own.year || "TBA",
      own.count > 0 && !isMovie(one) && plural(own.count, "episode"),
    ];
    const isHere = own.id === media.id;
    const isFound = view === "story" && !order.isEdited && number;
    return el(
      "li.line",
      { class: [isHere && "current", one.isHidden && "past"].filter(Boolean).join(" ") },
      number && el("small", null, String(number)),
      picture(own.cover),
      el(
        "span",
        null,
        el("a", { href: "#/anime/" + own.id }, own.title),
        el(
          "em",
          null,
          el("span", null, facts.filter(Boolean).join(" · ")),
          isHere && el("b", null, "You're here"),
          part && el("b", null, part),
          isFound && one.isUnsure && el("span.warning", null, icon("alert"), "order unsure"),
          isFound && one.isByDate && el("span.faint", null, icon("calendarClock"), "by release date"),
        ),
      ),
      el("small.with", null, whereWith(own)),
      more,
    );
  };
  const list = (all, isCounted) => el("ol.card", null, all.map((one, i) => line(one, isCounted && i + 1)));

  const load = (edit) => api(`anime/${media.id}/order`, edit);
  const again = () =>
    attempt(async () => {
      order = await api(`anime/${media.id}/order?refresh=true`);
      show();
    });

  // --- changing it ---

  const change = () => {
    let all = order.story.slice();
    const hidden = new Set(all.filter((one) => one.isHidden).map((one) => one.media.id));
    const lines = el("ol.card");
    /** Draws them again, with a remote on the same button of the line `at`. */
    const drawAt = (at, button) => {
      draw();
      lines.children[at].querySelectorAll("button")[button].focus();
    };
    const move = (index, by) => {
      if (!all[index + by]) return;
      all.splice(index + by, 0, all.splice(index, 1)[0]);
      drawAt(index + by, by < 0 ? 0 : 1);
    };
    const turn = (index) => {
      const { id } = all[index].media;
      if (!hidden.delete(id)) hidden.add(id);
      drawAt(index, 2);
    };
    // At the ends they do nothing but stay: a remote would lose its place.
    const small = (isOff) => ({ class: isOff ? "small off" : "small", "aria-disabled": isOff && "true" });
    const draw = () =>
      fill(
        lines,
        all.map((one, i) => {
          const isHidden = hidden.has(one.media.id);
          return line(Object.assign({}, one, { isHidden }), i + 1, [
            iconButton("up", "Move up", () => move(i, -1), small(i === 0)),
            iconButton("down", "Move down", () => move(i, 1), small(i === all.length - 1)),
            iconButton(isHidden ? "eye" : "eyeOff", isHidden ? "Show it" : "Hide it", () => turn(i), small(false)),
          ]);
        }),
      );
    const save = (edit) =>
      attempt(async () => {
        order = await load(edit);
        show();
      });
    const edited = () => ({ order: all.map((one) => one.media.id), hidden: Array.from(hidden) });
    draw();
    fill(
      box,
      name(),
      el("p", null, "Move anime up or down and hide what you'd skip. Saved on this device."),
      lines,
      el(
        "div.buttons",
        null,
        filled("check", "Save", () => save(edited()), { class: "small" }),
        word(null, "Cancel", show, { class: "small quiet" }),
        order.isEdited && word("undo", "Back to Aniko's order", () => save(null), { class: "small quiet" }),
        word("flag", "Report wrong order", () => report(edited()), { class: "small quiet" }),
      ),
      el("p.note", null, "Report wrong order saves a file to attach to a bug report."),
    );
  };

  /** Asks what's wrong, and keeps that with both orders in a file. */
  const report = (edit) =>
    dialog(
      ["Report wrong order", "Saves a file with both orders, to attach to a bug report."],
      (body, close) => {
        const note = field("What's wrong with it? (optional)", "", null, { maxlength: 4000 });
        const save = async () => {
          if (!(await attempt(() => api(`anime/${media.id}/order/report`, { edit, note: note.value })))) return;
          close();
          const said = "Report saved in the folder watch-order-reports";
          if (state.app.isHere && !app) offer(said, "Open folder", () => attempt(() => api("computer/open", {})));
          else toast(`${said}, where Aniko keeps its data`);
        };
        note.addEventListener("keydown", (e) => e.key === "Enter" && save());
        body.append(note, el("footer", null, filled("check", "Save the file", save), word(null, "Cancel", close, { class: "quiet" })));
      },
      null,
      460,
    );

  // --- showing it ---

  const name = (...more) => el("header", null, icon("listOrdered"), el("h3", null, "Watch order"), el("span.badge.warning", null, "Experimental"), el("span.grow"), more);

  const story = () => {
    const all = order[view];
    const shown = all.filter((one) => !one.isHidden);
    const away = all.length - shown.length;
    const said = view === "release" ? "Release order." : order.isEdited ? "Your order, saved on this device." : "Story order.";
    const isGuess = view === "story" && !order.isEdited && shown.some((one) => one.isUnsure);
    return [
      el("p", null, said + (away > 0 ? ` ${away} hidden.` : "")),
      isGuess && el("p.warning", null, icon("alert"), "Part of this order is a guess. Edit it if it's wrong."),
      list(shown, true),
    ];
  };
  const movies = () => {
    const own = order.story.filter((one) => isMovie(one) && !one.isHidden);
    const others = order.extras.filter(isMovie);
    const which = own.length === 1 ? "The movie" : `The ${own.length} movies`;
    const rest = others.length > 0 ? `, then ${others.length === 1 ? "one" : others.length} from spin-offs and other versions` : "";
    return [
      el("p", null, `${which} of the story, in ${order.isEdited ? "your" : "story"} order${rest}.`),
      el("ol.card", null, own.map((one, i) => line(one, i + 1)), others.map((one) => line(one))),
    ];
  };
  const show = () => {
    // Nothing to put in order.
    if (order.story.length < 2 && !order.extras.length) return box.remove();
    const count = order.story.concat(order.extras).filter((one) => isMovie(one) && !one.isHidden).length;
    const choose = (chosen) => () => {
      view = chosen;
      show();
    };
    const turn = () => {
      isOpen = !isOpen;
      show();
    };
    const views = VIEWS.filter(([id]) => id !== "movies" || count > 0);
    fill(
      box,
      name(
        el("div.choices", null, views.map(([id, label]) => chip(label, id === view, choose(id), id === "movies" ? count : null))),
        view === "story" && word("edit", "Edit", change, { class: "small quiet" }),
        iconButton("refresh", "Ask AniList again", again, { class: "small" }),
      ),
      view === "movies" ? movies() : story(),
      order.isPartial && el("p.note", null, "Only part of this franchise is shown."),
      order.extras.length > 0 && el("button.quiet", { onclick: turn }, `${isOpen ? "Hide" : "Show"} spin-offs and other versions (${order.extras.length})`),
      isOpen && list(order.extras),
    );
  };

  const look = () =>
    load().then(
      (found) => {
        order = found;
        show();
      },
      (e) => fill(box, el("p.failed", null, icon("alert"), `Couldn't find the watch order: ${e.message}`, word(null, "Try again", look, { class: "small quiet" }))),
    );
  look();
  return box;
}
