// Sending files of the computer Sabiko runs on to another one's library.

import {
  api, attempt, dialog, el, fill, filled, heading, icon, iconButton, plural, query, select, size, word,
} from "./ui.js";
import { chooseFiles } from "./folders.js";
import { redraw, whileShown } from "./live.js";

/** The folder there that manga go to. */
const MANGA = "manga";
/** How long a list is shown whole. */
const MOST = 200;

const sum = (files, of) => files.reduce((all, file) => all + of(file), 0);

const bar = (share) => el("span.progress", null, el("u", { style: { width: share * 100 + "%" } }));

/** To the computer `host`, or the first that takes files. */
export function upload(host) {
  dialog("Upload to a library", async (box, close) => {
    box.classList.add("wide");
    const [to, chosen, list, foot] = [el("div.controls"), el("div.controls"), el("div"), el("footer")];
    box.append(el("p", null, "Episodes with their subtitles, or downloaded manga. What's cut short goes on where it stopped."), to, chosen, list, foot);
    let [now, folders, folder, items, trouble] = [null, null, "0", [], ""];

    const look = async () => {
      [folders, folder, trouble] = [null, "0", ""];
      const asked = host;
      try {
        const there = await api("uploads/folders" + query({ host }));
        if (asked === host) folders = there.folders.map((name, i) => [String(i), name]).concat(there.manga ? [[MANGA, "Its manga"]] : []);
        if (folders && folders.length) folder = folders[0][0];
      } catch (e) {
        if (asked === host) trouble = e.message;
      }
      show();
    };
    const add = async (paths) => {
      await attempt(async () => {
        const found = await api("uploads/look", { paths });
        items = items.concat(found.filter((one) => !items.some((other) => other.path === one.path)));
      });
      show();
    };
    const send = (files) => async () => {
      const isSent = await attempt(() => api("uploads", { host, folder, files: files.map(({ path, to }) => ({ path, to })) }));
      if (isSent) items = [];
      await update();
      show();
    };

    const targets = () => {
      const hosts = now.takers.map((one) => [one.id, one.name + (one.isOnline ? "" : " (not on)")]);
      const choose = (id) => {
        host = id;
        look();
        show();
      };
      const into = trouble
        ? el("em.bad", null, trouble)
        : !folders
          ? el("i.spinner")
          : folders.length
            ? select(folders, folder, (id) => {
                folder = id;
                show();
              })
            : el("em", null, "Add a library folder there first");
      return [el("span", null, "To"), select(hosts, host, choose, { disabled: now.isRunning }), el("span", null, "into"), into];
    };
    const ways = () => [
      word("plus", "Add files or a folder", () => chooseFiles("What should be sent?", add)),
      folder === MANGA && word("book", "All my downloaded manga", () => add([])),
      items.length > 0 &&
        word(null, "Clear", () => {
          items = [];
          show();
        }),
    ];
    const toSend = () => {
      const line = (item) => {
        const drop = () => {
          items = items.filter((other) => other !== item);
          show();
        };
        return el("div.line", null, el("span", null, el("strong", null, item.to), el("em", null, size(item.size))), iconButton("close", "Leave it out", drop));
      };
      return items.length > 0 && [
        heading(`${size(sum(items, (one) => one.size))} to send`, items.length),
        el("div.lines.tall", null, items.slice(0, MOST).map(line)),
        leftOut(items.length),
      ];
    };
    const start = () => {
      const failed = now.files.filter((file) => file.state === "failed");
      const isAgain = !items.length && failed.length > 0;
      const files = isAgain ? failed : items;
      const label = isAgain ? "Try again" : items.length ? `Upload ${plural(items.length, "file")}` : "Upload";
      return filled("upload", label, send(files), { disabled: !files.length || !folders || !folders.length });
    };
    const show = () => {
      if (!now) return;
      fill(to, targets());
      fill(chosen, !now.isRunning && ways());
      const showsSent = now.isRunning || (!items.length && now.files.length > 0);
      fill(list, showsSent ? sent(now.files) : toSend());
      const stop = word("close", "Stop", () => attempt(() => api("uploads", undefined, "DELETE")).then(update));
      // What's being sent goes on without this dialog.
      fill(foot, now.isRunning ? stop : start(), word(null, "Close", close));
    };
    const update = async () => {
      const was = now && now.isRunning;
      now = await api("uploads");
      if (now.isRunning !== was) show();
      else if (now.isRunning) redraw(list, sent(now.files));
    };

    if (!(await attempt(update))) return;
    host = host || (now.takers[0] || {}).id;
    show();
    if (host) look();
    whileShown(list, update, 1);
  });
}

const leftOut = (count) => count > MOST && el("p", null, `And ${count - MOST} more`);

/** How sending goes, as a whole and file by file. */
function sent(files) {
  const [all, have] = [sum(files, (file) => file.size), sum(files, (file) => file.have)];
  const share = all > 0 ? have / all : 1;
  // What's going on first.
  const order = ["sending", "failed", "waiting", "done", "wasThere"];
  const sorted = files.slice().sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
  const line = (file) => {
    const facts = {
      waiting: size(file.size),
      sending: `${Math.floor((100 * file.have) / (file.size || 1))}% of ${size(file.size)}`,
      done: size(file.size),
      wasThere: "Already there",
      failed: file.error,
    }[file.state];
    const symbol = { sending: "upload", failed: "alert", waiting: "more" }[file.state] || "check";
    return el(
      "div.line",
      null,
      icon(symbol),
      el("span", null, el("strong", null, file.to), el("em", { class: file.state === "failed" ? "bad" : "" }, facts)),
    );
  };
  return [
    el("p", null, `${plural(files.length, "file")} · ${size(have)} of ${size(all)} · ${Math.floor(share * 100)}%`),
    bar(share),
    el("div.lines.tall.notes", null, sorted.slice(0, MOST).map(line)),
    leftOut(files.length),
  ];
}
