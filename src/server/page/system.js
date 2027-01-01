// Copying to the clipboard, and Aniko starting again.

import { api, dialog, el, loading, toast } from "./ui.js";

/** Without a clipboard for pages there's the text to copy by hand. */
export async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    toast("Copied");
  } catch (e) {
    dialog("Copy this", (body) => {
      const field = el("textarea.field", { rows: 6, readonly: true });
      field.value = text;
      body.append(field);
      field.select();
    });
  }
}

/** Waits until Aniko is there again, and starts the page anew. */
export function waitForRestart() {
  dialog("Restarting Aniko…", (body) => body.append(el("p", null, "This page reloads when Aniko is back."), loading()));
  const again = async () => {
    try {
      await api("status");
      location.reload();
    } catch (e) {
      setTimeout(again, 1000);
    }
  };
  // It's still the one before at first.
  setTimeout(again, 3000);
}
