// What Aniko says on its computer's desktop, for whoever has its page open:
// in the page's corner, or by the browser while the page isn't seen.

import { address, api, go, offer, state } from "./ui.js";
import { pageOf } from "./bell.js";
import { app } from "./shell.js";

/** Whether the browser may show them: "granted", "denied", "default", or
 * "unsupported" where it can't, as over plain http from another device. */
export function permission() {
  const canAsk = !app && window.Notification && window.isSecureContext;
  return canAsk ? Notification.permission : "unsupported";
}

/** The last one the page knows of, by its number. */
let last = null;

function say(news) {
  const path = pageOf(news) || "/library";
  const open = () => go(path);
  if (document.hidden && permission() === "granted") {
    try {
      const icon = news.image ? address(news.image) : "logo.png";
      const shown = new Notification(news.title, { body: news.text, icon, tag: "aniko-" + path });
      shown.onclick = () => {
        window.focus();
        open();
        shown.close();
      };
      return;
    } catch (e) {
      // Phones' browsers only show those of a service worker.
    }
  }
  offer(`${news.title} · ${news.text}`, "Open", open);
}

/** Says what's new since the page was opened. `said` is the last one's number. */
export async function tell(said) {
  const before = last;
  last = said;
  if (before == null || said <= before) return;
  const news = await api("news/said?after=" + before).catch(() => []);
  if (!state.app.mutesNotices) news.forEach(say);
}
