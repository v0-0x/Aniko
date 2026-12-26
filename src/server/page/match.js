// Which anime files are of: matching them by hand, and taking that back.

import {
  api, attempt, choices, dialog, el, empty, field, fill, filled, grid, loading, offer, picture, plural,
  query, toast, word,
} from "./ui.js";
import { formatName, pickMedia } from "./cards.js";

const paths = (files) => files.map((file) => file.path);

/** Everything about the library is out of date then. */
const changed = () => dispatchEvent(new Event("changed"));

export async function unmatch(files) {
  if (await attempt(() => api("tools/unmatch", { paths: paths(files) }), `Unmatched ${plural(files.length, "file")}`)) changed();
}

export async function restore(files) {
  if (await attempt(() => api("tools/restore", { paths: paths(files) }))) changed();
}

export async function ignore(files) {
  if (!(await attempt(() => api("tools/ignore", { paths: paths(files) })))) return;
  offer(`Ignored ${plural(files.length, "file")}`, "Undo", () => restore(files));
  changed();
}

/** Asks which anime files are of, then which episodes. `done` comes after. */
export function match(files, done) {
  const named = files.find((file) => file.title);
  const again = () => match(files, done);
  pickMedia(`Match ${plural(files.length, "file")} to…`, named ? named.title : "", (media) => check(files, media, done, again));
}

/** Asks which of the library's folders have an anime's files. */
export function addFiles(media, done) {
  dialog(`Add files to ${media.title}`, async (box, close) => {
    const body = el("div", null, loading());
    box.append(body);
    const chosen = new Set();
    try {
      const folders = await api("tools/folders" + query({ id: media.id }));
      if (!folders.length) return fill(body, empty("folder", "Nothing to add", "Every folder's files are of this anime already."));
      const next = filled("link", "Next", async () => {
        next.disabled = true;
        await attempt(async () => {
          const files = await api("tools/look", { folders: Array.from(chosen) });
          close();
          check(files, media, done);
        });
        next.disabled = false;
      }, { disabled: true });
      const line = (folder) => {
        const input = el("input", { type: "checkbox", "aria-label": folder.name, disabled: !folder.isUsable });
        input.addEventListener("change", () => {
          if (input.checked) chosen.add(folder.path);
          else chosen.delete(folder.path);
          next.disabled = !chosen.size;
        });
        return el(
          "div.line",
          { class: folder.isUsable ? "" : "past" },
          el("label", null, input, el("span", null, el("strong", null, folder.name), el("em", null, folder.isUsable ? folder.facts : folder.problem))),
        );
      };
      const list = el("div.lines.tall");
      const filter = field("Filter by name", "", null);
      const show = () => {
        const text = filter.value.trim().toLowerCase();
        fill(list, grid("lines", folders.filter((folder) => folder.name.toLowerCase().includes(text)), line));
      };
      filter.addEventListener("input", show);
      show();
      fill(body, el("p", null, "The likeliest come first."), filter, list, el("footer", null, next, word(null, "Cancel", close)));
    } catch (e) {
      fill(body, el("p.bad", null, e.message));
    }
  });
}

/** Shows which episodes files would be of `media`, to put that right first. */
function check(files, media, done, again) {
  dialog("Check the episodes", (box, close) => {
    const kinds = [["names", "As their names say"], ["shifted", "Shifted"], ["inOrder", "1, 2, 3… in order"]];
    const facts = [formatName(media.format), media.year, media.count > 0 && plural(media.count, "episode")];
    const controls = el("div.controls");
    const warning = el("p.accent");
    const list = el("div.lines.tall.numbers", null, loading());
    let numbering = null;
    let asked = 0;

    const finish = async () => {
      go.disabled = true;
      const isDone = await attempt(
        () => api("tools/match", { paths: paths(files), id: media.id, numbering }),
        `Matched ${plural(files.length, "file")} to ${media.title}`,
      );
      go.disabled = false;
      if (!isDone) return;
      close();
      if (done) done();
      changed();
    };
    const go = filled("link", `Match ${plural(files.length, "file")}`, finish, { disabled: true });
    const kindOf = () => (typeof numbering === "string" ? numbering : "shifted");
    const showControls = () => {
      const by = field("By", kindOf() === "shifted" ? numbering.shifted : 0, null, { type: "number", min: -9999, max: 9999, class: "short" });
      by.addEventListener("input", () => look({ shifted: Math.round(Number(by.value)) || 0 }));
      fill(
        controls,
        choices(kinds, kindOf(), (kind) => {
          look(kind === "shifted" ? { shifted: 0 } : kind);
          showControls();
        }),
        kindOf() === "shifted" && [el("span", null, "by"), by],
      );
    };
    const look = async (asks) => {
      const mine = (asked += 1);
      numbering = asks;
      try {
        const found = await api("tools/numbering", { paths: paths(files), id: media.id, numbering });
        if (mine !== asked) return;
        const isFirst = !numbering;
        numbering = found.numbering;
        if (isFirst) showControls();
        const above = found.files.filter((file) => file.isAbove).length;
        const has = above === 1 ? "has" : "have";
        warning.textContent = above > 0 ? `${plural(above, "file")} ${has} a number above ${found.last}, the last episode. Shift them down?` : "";
        fill(list, grid("lines", found.files, (file) => el("div.line", null, el("span", null, el("em", null, file.name)), el("em", { class: file.isAbove ? "bad" : "good" }, file.number))));
        go.disabled = false;
      } catch (e) {
        if (mine === asked) fill(list, el("p.bad", null, e.message));
      }
    };
    box.classList.add("wide");
    box.append(
      el("div.line", null, picture(media.cover), el("span", null, el("strong", null, media.title), el("em", null, facts.filter(Boolean).join(" · ")))),
      controls,
      warning,
      list,
      el(
        "footer",
        null,
        go,
        again &&
          word(null, "Choose another anime", () => {
            close();
            again();
          }),
      ),
    );
    look(null);
  });
}

/** The files of an anime, or `null` once it's said why there are none. */
export async function filesOf(media) {
  let files = null;
  await attempt(async () => {
    files = await api("tools/files" + query({ id: media.id }));
  });
  if (files && !files.length) toast("None of your files are of this anime.", true);
  return files && files.length ? files : null;
}
