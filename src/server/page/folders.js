// Choosing a folder of the computer Sabiko runs on, from that computer.

import { api, dialog, el, fill, filled, grid, icon, iconButton, loading, query, word } from "./ui.js";

/** `act` gets the path of the folder that's chosen. */
export function chooseFolder(title, act, from) {
  dialog(title, (box, close) => {
    const at = el("p.path");
    const list = el("div.lines.tall", null, loading());
    let shown = null;
    const choose = filled("check", "Choose this folder", () => {
      close();
      act(shown.path);
    }, { disabled: true });
    const line = ({ name, path }) => el("button.line.folder", { onclick: () => look(path) }, icon("directory"), el("span", null, name));
    const up = iconButton("up", "The folder this one is in", () => look(shown.parent));
    const home = iconButton("home", "Your own folder", () => look(shown.home));
    const look = async (path) => {
      fill(list, loading());
      choose.disabled = true;
      try {
        shown = await api("folders" + query({ path }));
        at.textContent = shown.path;
        up.disabled = !shown.parent;
        choose.disabled = false;
        fill(list, shown.folders.length ? grid("lines", shown.folders, line) : el("p", null, "No folders in it."));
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
