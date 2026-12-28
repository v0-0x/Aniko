// How far something was watched while Aniko couldn't be told: it's kept in
// this browser until it can.

import { api } from "./ui.js";

const KEY = "unsent-progress";

const load = () => JSON.parse(localStorage.getItem(KEY) || "{}");
const save = (all) => localStorage.setItem(KEY, JSON.stringify(all));

/** Keeps where a video was left. Gives what forgets that again. */
export function keep({ media, episode, from }, position, duration) {
  if (!media || episode <= 0) return () => {};
  const name = `${media.id}/${episode}`;
  const isOnline = from !== "file" && from !== "shared";
  const late = { id: media.id, episode, position, duration, isOnline, at: Date.now() };
  save(Object.assign(load(), { [name]: late }));
  return () => forget(name, late.at);
}

/** Not what's from later than `at`. */
function forget(name, at) {
  const all = load();
  if (!all[name] || all[name].at !== at) return;
  delete all[name];
  save(all);
}

let isSending = false;

/** Sends what's kept. */
export async function sendKept() {
  const all = load();
  if (isSending) return;
  isSending = true;
  for (const name of Object.keys(all)) {
    const late = all[name];
    const ago = Math.max(0, Math.round((Date.now() - late.at) / 1000));
    try {
      await api("watched", Object.assign({}, late, { ago }));
      forget(name, late.at);
    } catch (e) {
      // It isn't there, or wants the password: another time.
      if (e.status === 0 || e.status === 401) break;
      forget(name, late.at);
    }
  }
  isSending = false;
}
