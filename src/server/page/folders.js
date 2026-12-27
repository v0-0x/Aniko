// Choosing a folder of the computer Aniko runs on, from that computer.

import { api, dialog, el, field, fill, filled, grid, icon, iconButton, loading, plural, query, signed } from "./ui.js";

/** `act` gets the path of the folder that's chosen. */
export function chooseFolder(title, act, from) {
  browse(title, from, "Use this folder", null, ([path]) => act(path));
}

/** `act` gets the paths of the files that are chosen, or of a folder. */
export function chooseFiles(title, act) {
  browse(title, null, "Add this folder", (n) => `Add ${plural(n, "file")}`, act);
}

/** With `named`, files can be chosen too: it's what the button says then. */
function browse(title, from, label, named, act) {
  const make = (body, close) => {
    const files = new Set();
    const list = el("div.folders", null, loading());
    const at = field(null, from || "", (path) => look(path), { "aria-label": "Folder" });
    let shown = null;
    const choose = filled(null, label, () => {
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
      return el("label", null, input, name);
    };
    const line = ({ name, path }) => el("button", { onclick: () => look(path) }, icon("folderPlain"), name);
    const look = async (path) => {
      choose.disabled = true;
      try {
        shown = await api("folders" + query({ path, files: named ? true : null }));
        at.value = shown.path;
        choose.disabled = false;
        const up = shown.parent && el("button.up", { onclick: () => look(shown.parent) }, icon("folderOpen"), "..");
        const all = shown.folders.map((one) => () => line(one)).concat(shown.files.map((one) => () => file(one)));
        fill(list, up, grid("some", all, (make) => make()));
        const first = list.querySelector("button");
        if (first) first.focus({ preventScroll: true });
      } catch (e) {
        fill(list, el("p.bad", null, e.message));
        // The one before is still there to go on from.
        choose.disabled = !shown;
      }
    };
    const home = iconButton("home", "Your own folder", () => look(shown && shown.home));
    body.append(el("div.folders-from", null, signed("folderPlain", at), home), list, el("footer", null, choose));
    look(from);
  };
  dialog(title, make, null, 620);
}

/** Adds a folder to the library, which is looked through then. */
export function addLibraryFolder(folders, change) {
  chooseFolder("Choose a folder", (path) => folders.includes(path) || change(folders.concat(path)));
}
