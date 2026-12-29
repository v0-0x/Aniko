// What Aniko says while it's open, in the page's corner.

import { api, go, offer, state } from "./ui.js";
import { pageOf } from "./bell.js";

/** The last one the page knows of, by its number. */
let last = null;

const say = (news) => offer(`${news.title} · ${news.text}`, "Open", () => go(pageOf(news) || "/library"));

/** Says what's new since the page was opened. `said` is the last one's number. */
export async function tell(said) {
  const before = last;
  last = said;
  if (before == null || said <= before) return;
  const news = await api("news/said?after=" + before).catch(() => []);
  if (!state.app.mutesNotices) news.forEach(say);
}
