// The playlists, and one of them: its episodes in order, moved with buttons
// so that a TV's remote can do it too.

import {
  api, attempt, confirm, dialog, el, field, fill, filled, go, icon, iconButton, menu, onHold, picture,
  plural, word,
} from "./ui.js";

const HOW = "add episodes from an episode's ⋯ menu.";

/** Asks for a name. `act` gives whether it was taken. */
function askName(title, name, label, act) {
  dialog(
    title,
    (body, close) => {
      const input = field("Name", name, null, { maxlength: 100, placeholder: null });
      const save = filled(null, label, null, { type: "submit", disabled: !name });
      input.addEventListener("input", () => (save.disabled = !input.value.trim()));
      const enter = async (e) => {
        e.preventDefault();
        if (input.value.trim() && (await act(input.value.trim()))) close();
      };
      body.append(el("form.asks", { onsubmit: enter }, input, save));
      input.select();
    },
    null,
    "narrow",
  );
}

const playAll = (list, from) => go(`/play/listed/${list.id}/${from || 0}`);

export async function playlists(root) {
  const update = async () => {
    const all = await api("playlists");
    const create = () => askName("New playlist", "", "Create", (name) => attempt(() => api("playlists", { name }).then(update)));
    const row = (list) => {
      const page = "/playlist/" + list.id;
      const play = list.items.length > 0 && (() => playAll(list));
      const node = el(
        "div.line",
        null,
        el(
          "a",
          { href: "#" + page },
          list.items.length && list.items[0].image ? picture(list.items[0].image) : el("span.picture.sign", null, icon("playlist")),
          el("span", null, el("strong", null, list.name), el("em", null, plural(list.items.length, "episode"))),
        ),
        play && iconButton("play", "Play all", play),
      );
      onHold(node, (at) =>
        menu(at, [play && { icon: "play", label: "Play all", act: play }, { icon: "playlist", label: "Open", act: () => go(page) }]),
      );
      return node;
    };
    fill(
      root,
      el(
        "div.content",
        null,
        el("header.title", null, el("h1", null, "Playlists"), iconButton("plus", "New playlist", create)),
        all.length ? el("div.rows.tall", null, all.map(row)) : el("p.none", null, "No playlists yet: " + HOW),
      ),
    );
  };
  await update();
  return { update };
}

export async function playlist(root, [id]) {
  const update = async () => {
    const list = (await api("playlists")).find((l) => l.id === id);
    if (!list) throw new Error("The playlist is gone.");
    const path = "playlists/" + id;
    const last = list.items.length - 1;
    /** Does it, and keeps the remote on the same button of the row `at`. */
    const change = async (act, at, label) => {
      if (!(await attempt(act))) return;
      await update();
      const rows = root.querySelectorAll(".rows > .line");
      const row = rows[Math.min(at, rows.length - 1)];
      const button = row && Array.from(row.querySelectorAll("button")).find((b) => b.getAttribute("aria-label") === label);
      if (button) button.focus();
    };
    const move = (from, to, label) =>
      to >= 0 && to <= last && change(() => api(path + "/move", { from, to }), to, label);
    const row = (item, index) => {
      const acts = [
        ["play", "Play from here", () => playAll(list, index)],
        ["chevronUp", "Move up", () => move(index, index - 1, "Move up"), index === 0],
        ["chevronDown", "Move down", () => move(index, index + 1, "Move down"), index === last],
        ["close", "Remove", () => change(() => api(`${path}/items/${index}`, undefined, "DELETE"), index, "Remove")],
      ];
      const page = `/anime/${item.mediaId}`;
      // At the ends they do nothing but stay: a remote would lose its place.
      const button = ([symbol, label, act, isOff]) =>
        iconButton(symbol, label, act, { "aria-disabled": isOff && "true", class: isOff ? "off" : "" });
      const node = el(
        "div.line",
        null,
        el("a.shot.wide", { href: "#" + page, tabindex: "-1", "aria-label": item.title }, picture(item.image)),
        el("span", null, el("strong", null, item.title), el("em", null, `${index + 1}. Episode ${item.episode}`)),
        el("div.acts", null, acts.map(button)),
      );
      onHold(node, (at) => {
        const items = acts.filter(([, , , isOff]) => !isOff).map(([symbol, label, act]) => ({ icon: symbol, label, act }));
        items.splice(1, 0, { icon: "info", label: "Anime page", act: () => go(page) });
        items.splice(-1, 0, "line");
        menu(at, items);
      });
      return node;
    };
    const rename = () => askName("Rename playlist", list.name, "Save", (name) => attempt(() => api(path, { name }).then(update)));
    const remove = () =>
      confirm(`Delete ${list.name}?`, "The episodes stay in your library.", "Delete", async () => {
        if (await attempt(() => api(path, undefined, "DELETE"))) go("/playlists");
      });
    fill(
      root,
      el(
        "div.content",
        null,
        el("a.word.tiny.quiet.up-to", { href: "#/playlists" }, icon("back"), "Playlists"),
        el("header.title.of-one", null, el("div", null, el("h1", null, list.name), el("p", null, plural(list.items.length, "episode")))),
        el(
          "div.buttons.of-one",
          null,
          list.items.length > 0 && filled(null, [icon("play"), "Play all"], () => playAll(list)),
          word("edit", "Rename", rename),
          word("trash", "Delete", remove, { class: "danger" }),
        ),
        list.items.length ? el("div.rows.tall", null, list.items.map(row)) : el("p.none", null, "Empty: " + HOW),
      ),
    );
  };
  await update();
  return { update };
}
