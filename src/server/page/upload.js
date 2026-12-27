// Sending files of the computer Aniko runs on to another one's library.

import {
  api, asked, attempt, dialog, el, fill, filled, icon, iconButton, plural, query, select, size, word,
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
  dialog(["Upload to a server", "Send episodes with their subtitles, or downloaded manga, to its library."], async (box, close) => {
    const [to, chosen, list, foot] = [el("div.two"), el("div.pair"), el("div"), el("footer")];
    box.append(el("div.fields.close", null, to, chosen, list), foot);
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
        ? el("small.bad", null, trouble)
        : !folders
          ? el("small", null, "…")
          : folders.length
            ? select(folders, folder, (id) => {
                folder = id;
                show();
              }, { disabled: now.isRunning })
            : el("small.warning", null, "Set its library folder in its Settings › Local library.");
      return [asked("To", select(hosts, host, choose, { disabled: now.isRunning })), asked("Into", into)];
    };
    const small = { class: "small" };
    const ways = () => [
      word("filePlus", "Add files or a folder", () => chooseFiles("What should be sent?", add), small),
      folder === MANGA && word("book", "All my downloaded manga", () => add([]), small),
      items.length > 0 &&
        word(null, "Clear", () => {
          items = [];
          show();
        }, { class: "small quiet" }),
    ];
    const toSend = () => {
      const drawn = (item) => {
        const drop = () => {
          items = items.filter((other) => other !== item);
          show();
        };
        return line(item, "waiting", null, iconButton("close", `Remove ${item.to}`, drop));
      };
      return items.length > 0 && listed(items, 0, items.slice(0, MOST).map(drawn));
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
      const stop = word(null, "Stop", () => attempt(() => api("uploads", undefined, "DELETE")).then(update));
      // What's being sent goes on without this dialog.
      fill(foot, now.isRunning ? stop : [start(), word(null, "Close", close, { class: "quiet" })]);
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
  }, null, 640);
}

/** A file, with how it's going. */
function line(file, state, share, ...more) {
  const symbol = { done: "done", wasThere: "done", failed: "alert" }[state] || "server";
  const said = { wasThere: "Already there", failed: file.error }[state];
  return el(
    "div",
    { class: state },
    icon(symbol),
    el("span", null, el("strong", null, file.to), said && el("small", null, said), share != null && bar(share)),
    el("em", null, size(file.size)),
    more,
  );
}

/** What's sent, with how much of it is there. */
const listed = (files, have, lines) => {
  const all = sum(files, (file) => file.size);
  const share = all > 0 ? have / all : 0;
  return el(
    "div.sent",
    null,
    el("p", null, el("span", null, `${plural(files.length, "file")} · ${size(all)}`), `${Math.floor(share * 100)}%`),
    bar(share),
    el("div", null, lines, files.length > MOST && el("p", null, `And ${files.length - MOST} more`)),
  );
};

/** How sending goes, as a whole and file by file. */
function sent(files) {
  // What's going on first.
  const order = ["sending", "failed", "waiting", "done", "wasThere"];
  const sorted = files.slice().sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
  const lines = sorted.slice(0, MOST).map((file) => line(file, file.state, file.state === "sending" ? file.have / (file.size || 1) : null));
  return listed(files, sum(files, (file) => file.have), lines);
}
