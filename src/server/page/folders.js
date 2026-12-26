// Choosing a folder of the computer Sabiko runs on, from that computer.

import { api, dialog, el, fill, filled, grid, icon, iconButton, loading, plural, query, word } from "./ui.js";

/** `act` gets the path of the folder that's chosen. */
export function chooseFolder(title, act, from) {
  browse(title, from, "Choose this folder", null, ([path]) => act(path));
}

/** `act` gets the paths of the files that are chosen, or of a folder. */
export function chooseFiles(title, act) {
  browse(title, null, "Add this folder", (n) => `Add ${plural(n, "file")}`, act);
}

/** With `named`, files can be chosen too: it's what the button says then. */
function browse(title, from, label, named, act) {
  dialog(title, (box, close) => {
    const files = new Set();
    const at = el("p.path");
    const list = el("div.lines.tall", null, loading());
    let shown = null;
    const choose = filled("check", label, () => {
      close();
      act(files.size ? Array.from(files) : [shown.path]);
    }, { disabled: true });
    const file = ({ name, path }) => {
      const input = el("input", { type: "checkbox", checked: files.has(path), "aria-label": name });
      input.addEventListener("change", () => {
        if (input.checked) files.add(path);
        else files.delete(path);
        choose.lastChild.textContent = files.size ? named(files.size) : label;
      });
      return el("div.line.folder", null, el("label", null, input, el("span", null, name)));
    };
    const line = ({ name, path }) => el("button.line.folder", { onclick: () => look(path) }, icon("directory"), el("span", null, name));
    const up = iconButton("up", "The folder this one is in", () => look(shown.parent));
    const home = iconButton("home", "Your own folder", () => look(shown.home));
    const look = async (path) => {
      fill(list, loading());
      choose.disabled = true;
      try {
        shown = await api("folders" + query({ path, files: named ? true : null }));
        at.textContent = shown.path;
        up.disabled = !shown.parent;
        choose.disabled = false;
        const none = named ? "It's empty." : "No folders in it.";
        const all = shown.folders.map((one) => () => line(one)).concat(shown.files.map((one) => () => file(one)));
        fill(list, all.length ? grid("lines", all, (make) => make()) : el("p", null, none));
        const first = list.querySelector("button");
        if (first) first.focus({ preventScroll: true });
      } catch (e) {
        fill(list, el("p.bad", null, e.message));
        // The one before is still there to go on from.
        choose.disabled = !shown;
      }
    };
    box.append(el("div.controls.place", null, up, home, at), list, el("footer", null, choose, word(null, "Cancel", close)));
    look(from);
  });
}

/** Adds a folder to the library, which is looked through then. */
export function addLibraryFolder(folders, change) {
  chooseFolder("Where is your anime?", (path) => folders.includes(path) || change(folders.concat(path)));
}
