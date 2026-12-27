// What's asked before an extension is installed or allowed, how it's set up,
// and what it logged.

import {
  api, asked, attempt, dialog, el, field, fill, filled, icon, loading, select, signed, state, timeOfDay,
  toast, toggle, word,
} from "./ui.js";

const changed = () => dispatchEvent(new Event("changed"));
export const path = (one, what) => `extensions/${encodeURIComponent(one.id)}${what ? "/" + what : ""}`;

/** Does something with an extension, after which all is asked for again. */
export const act = (what, done) => attempt(what, done).then((isDone) => isDone && changed());

/** What a plugin asks for, to allow it when it isn't yet. */
export async function permissions(one) {
  let asks;
  if (!(await attempt(async () => (asks = await api(path(one, "permissions")))))) return;
  const canAllow = state.app.isHere && !(one.isOn && one.isAllowed);
  const symbols = { usual: "check", login: "key", web: "globe" };
  const make = (body, close) => {
    const allow = () => {
      close();
      act(() => api(path(one, "permissions"), asks.asked), `${one.name} enabled`);
    };
    const point = ({ topic, text, reason, isRisky }) =>
      el("p.point", { class: isRisky ? "warning" : "" }, icon(symbols[topic]), el("span", null, text, reason && el("small", null, `“${reason}”`)));
    body.append(
      el("p.label", null, "Requested access"),
      el("div.points", null, asks.points.map(point)),
      el("div.remarks", null, asks.remarks.map((text) => el("p", null, text))),
      el(
        "footer",
        null,
        canAllow
          ? [filled("shield", "Grant & enable", allow), word(null, "Cancel", close, { class: "quiet" })]
          : filled(null, "Close", close),
      ),
    );
  };
  dialog([canAllow ? `Allow ${one.name}?` : `What ${one.name} may do`, "Check what this plugin asks for before enabling it."], make);
}

function control(one, values) {
  const set = (value) => (values[one.name] = value);
  const name = one.label || one.name;
  if (one.type === "switch") return toggle(values[one.name] === "true", name, (isOn) => set(String(isOn)));
  if (one.type === "select") return select(one.options.map((option) => [option.value, option.label]), values[one.name], set);
  const input = field(one.default, values[one.name], null, { "aria-label": name });
  input.addEventListener("input", () => set(input.value));
  return input;
}

export async function configure(one) {
  let form;
  if (!(await attempt(async () => (form = await api(path(one, "settings")))))) return;
  const { fields, values } = form;
  dialog(`Configure ${one.name}`, (body, close) => {
    const save = () => {
      close();
      act(() => api(path(one, "settings"), values), "Saved");
    };
    const line = (of) => asked(of.label || of.name, control(of, values), of.description);
    body.append(el("div.fields.close", null, fields.map(line)), el("footer", null, filled(null, "Save", save)));
  });
}

export function logs(one) {
  const make = async (body) => {
    fill(body, loading());
    try {
      const lines = await api(path(one, "log"));
      const line = ({ at, level, text }) => el("p", { class: "is-" + level }, el("small", null, timeOfDay(at), " "), text);
      const all = el("div.logged", null, lines.map(line));
      fill(body, lines.length ? all : el("p.no-output", null, "No output yet."));
      all.scrollTop = all.scrollHeight;
    } catch (e) {
      fill(body, el("p.bad", null, e.message));
    }
  };
  dialog("Extension logs", make, null, 820);
}

/** Installs one, or its latest version, and asks for what it needs. */
export async function install(address) {
  let one;
  const isDone = await attempt(async () => {
    one = await api("extensions", { address });
  });
  if (!isDone) return false;
  toast(`${one.name} is installed`, false, true);
  changed();
  if (one.isPlugin && !one.isAllowed) permissions(one);
  return true;
}

export function installFrom() {
  dialog(["Install from URL", "Paste an extension's manifest URL."], (body, close) => {
    const input = field("https://raw.githubusercontent.com/…/manifest.json", "", null, { type: "url", autocomplete: "off", "aria-label": "Manifest URL" });
    const enter = async () => {
      const address = input.value.trim();
      if (!address) return;
      go.disabled = true;
      if (await install(address)) close();
      go.disabled = false;
    };
    const go = filled(null, "Install", enter, { disabled: true });
    input.addEventListener("input", () => (go.disabled = !input.value.trim()));
    input.addEventListener("keydown", (e) => e.key === "Enter" && enter());
    body.append(signed("link", input), el("footer", null, go));
  });
}
