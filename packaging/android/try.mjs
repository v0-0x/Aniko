// Uses Aniko like someone at a phone and at a TV would, on the Android that
// adb reaches (an emulator: it has to let adb be root), and takes pictures:
//
//   node try.mjs ANIKO.apk VIDEO.mkv FOLDER
//
// Fails when the app doesn't start, or doesn't play the video itself.

import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";

const [apk, video, folder] = process.argv.slice(2);
const APP = "app.kumo";
const OWN = `/data/data/${APP}/files`;
const PORT = 9322;

const wait = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));
const say = (what) => console.log(`${Math.round(performance.now() / 1000)} s: ${what}`);
const adb = (...args) => execFileSync("adb", args, { maxBuffer: 64 << 20, timeout: 120_000 });
const shell = (command) => adb("shell", command).toString().trim();
const press = (...keys) => keys.forEach((key) => shell(`input keyevent KEYCODE_${key}`));
const picture = (name) => writeFileSync(`${folder}/${name}.png`, adb("exec-out", "screencap", "-p"));

/** What was promised, or an error when it takes too long. */
function within(seconds, what, promise) {
  const late = wait(seconds).then(() => {
    throw new Error(`${what} within ${seconds} seconds`);
  });
  return Promise.race([promise, late]);
}

/** Asks until there's an answer. */
async function until(what, seconds, ask) {
  const end = Date.now() + seconds * 1000;
  let last = "";
  while (Date.now() < end) {
    try {
      const answer = await ask();
      if (answer) return answer;
    } catch (e) {
      last = `: ${e.message}`;
    }
    await wait(1);
  }
  throw new Error(`${what} within ${seconds} seconds${last}`);
}

// --- the page ----------------------------------------------------------------

/** The app's page, as Chrome's developer tools see it. */
class Page {
  static async open() {
    const socket = await until("The page didn't show", 90, () => {
      const pid = shell(`pidof ${APP}`).split(" ")[0];
      return pid && shell("cat /proc/net/unix").match(new RegExp(`webview_devtools_remote_${pid}\\b`));
    });
    say(`the app has the page ${socket[0]}`);
    adb("forward", `tcp:${PORT}`, `localabstract:${socket[0]}`);
    const page = await until("The page can't be asked", 60, async () => {
      const answer = await fetch(`http://127.0.0.1:${PORT}/json`, { signal: AbortSignal.timeout(10_000) });
      const all = await answer.json();
      return all.find((one) => one.url.startsWith("http://127.0.0.1:43311"));
    });
    say(`its address is ${page.url}`);
    const line = new WebSocket(page.webSocketDebuggerUrl);
    const opened = new Promise((done, fail) => Object.assign(line, { onopen: done, onerror: fail }));
    await within(20, "The page's tools didn't answer", opened);
    return new Page(line);
  }

  constructor(line) {
    this.line = line;
    this.asked = new Map();
    this.count = 0;
    line.onmessage = ({ data }) => {
      const { id, result, error } = JSON.parse(data);
      const answer = this.asked.get(id);
      if (!answer) return;
      this.asked.delete(id);
      if (error) answer.fail(new Error(error.message));
      else answer.done(result);
    };
  }

  ask(method, params = {}) {
    const id = ++this.count;
    const answer = new Promise((done, fail) => {
      this.asked.set(id, { done, fail });
      this.line.send(JSON.stringify({ id, method, params }));
    });
    return within(30, `The page didn't answer ${params.expression ?? method}`, answer);
  }

  async run(expression) {
    const answer = await this.ask("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (answer.exceptionDetails) throw new Error(answer.exceptionDetails.exception?.description ?? answer.exceptionDetails.text);
    return answer.result.value;
  }

  api(path, body) {
    const how = body && { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
    return this.run(`fetch("/api/${path}", ${JSON.stringify(how) ?? "{}"}).then(async (r) => {
      if (!r.ok) throw new Error(await r.text());
      return (await r.text()).slice(0, 2000);
    })`);
  }

  async show(address) {
    await this.run(`void (location.hash = ${JSON.stringify(address)})`);
    await wait(4);
  }

  isThere(selector) {
    return this.run(`Boolean(document.querySelector(${JSON.stringify(selector)}))`);
  }

  /** What the app's own player says of the video. */
  async facts() {
    return JSON.parse(await this.run(`new Promise((resolve) => {
      aniko.givePass = (pass) => resolve(AnikoApp.videoFacts(pass));
      AnikoApp.askForPass();
    })`));
  }

  time() {
    return this.run(`document.querySelector(".player .time")?.textContent`);
  }
}

// --- what's tried --------------------------------------------------------------

/** Plays the video, uses the keys of a remote, and leaves it. */
async function play(page, file, name) {
  await page.show(`#/play/file/${encodeURIComponent(file)}`);
  const facts = await until("The app's player didn't start", 60, async () => {
    const facts = await page.facts();
    return facts["video-codec"] && facts;
  });
  console.log(`::notice::${name}: it plays ${facts["video-codec"]} with ${facts["hwdec-current"] || "the processor"}, ${facts["audio-codec-name"]}`);
  await wait(4);
  const before = await page.time();
  picture(`${name}-video`);
  await wait(4);
  const after = await page.time();
  if (before === after) throw new Error(`The video doesn't go on: it stays at ${before}`);
  press("MEDIA_PAUSE");
  await wait(2);
  const paused = await page.time();
  await wait(3);
  if ((await page.time()) !== paused) throw new Error("The remote's pause button doesn't stop it");
  press("DPAD_UP");
  await wait(1);
  picture(`${name}-controls`);
  press("MEDIA_PLAY", "MEDIA_FAST_FORWARD");
  await wait(3);
  console.log(`::notice::${name}: ${before}, then ${after}, paused at ${paused}, forward to ${await page.time()}`);
  // The first may only close what's open.
  for (let i = 0; i < 3 && (await page.isThere(".player")); i++) {
    press("BACK");
    await wait(2);
  }
  if (await page.isThere(".player")) throw new Error("The back button doesn't leave the video");
}

async function main() {
  mkdirSync(folder, { recursive: true });
  adb("root");
  await wait(3);
  adb("wait-for-device");
  say("installing it");
  adb("install", "-r", apk);
  shell("logcat -c");
  say("starting it");
  shell(`am start -W -n ${APP}/.MainActivity`);
  picture("phone-start");
  let page = await Page.open();
  await until("The page stayed empty", 60, () => page.isThere("main *"));
  await wait(3);
  picture("phone-first");
  console.log(`::notice::${shell("getprop ro.build.version.release")}: the app started`);

  adb("push", video, "/data/local/tmp/video.mkv");
  const file = `${OWN}/videos/Aniko test 01.mkv`;
  shell(`mkdir -p ${OWN}/videos && cp /data/local/tmp/video.mkv "${file}" && chown -R $(stat -c %u:%g ${OWN}) ${OWN}/videos && restorecon -R ${OWN}/videos`);
  await page.api("settings", { library: { off: false, folders: [`${OWN}/videos`] } });
  await page.api("library/scan", {});
  await page.show("#/settings?tab=devices");
  picture("phone-devices");
  await play(page, file, "phone");

  // A TV of the same Android: wide, and with a remote.
  shell(`am force-stop ${APP} && wm size 1920x1080 && wm density 320`);
  await wait(3);
  shell(`am start -W -n ${APP}/.MainActivity`);
  page = await Page.open();
  await until("The page stayed empty on a TV", 60, () => page.isThere("main *"));
  await page.ask("Page.enable");
  await page.ask("Page.addScriptToEvaluateOnNewDocument", {
    // The app's functions only come after this has run.
    source: `{
      let real;
      const tv = { isTv: () => true };
      for (const name of ["hasVideo", "askForPass", "video", "videoFacts", "install", "saving", "fillScreen"]) tv[name] = (...given) => real[name](...given);
      Object.defineProperty(window, "AnikoApp", { get: () => real && tv, set: (app) => (real = app) });
    }`,
  });
  await page.run(`void (location.href = "/")`);
  await wait(3);
  await until("The page doesn't take it for a TV", 30, () => page.run("Boolean(document.querySelector('main *')) && AnikoApp.isTv()"));
  await wait(5);
  press("DPAD_DOWN", "DPAD_DOWN");
  await wait(1);
  picture("tv-first");
  if (!(await page.run("document.activeElement !== document.body"))) throw new Error("The remote's arrows don't get anywhere");
  await page.show("#/settings");
  picture("tv-settings");
  await play(page, file, "tv");
  await page.show("#/");
  press("BACK");
  await wait(2);
  if (shell("dumpsys activity activities").match(/(topResumedActivity|mResumedActivity).*app\.aniko/)) throw new Error("The back button doesn't leave the app");
  if (!shell(`pidof ${APP}`)) throw new Error("The app ended when it was left");
  console.log("::notice::It started, played on a phone and a TV, and was left");
}

try {
  await main();
} catch (e) {
  console.log(`::error::${e.message}`);
  try {
    picture("failed");
    const log = shell(`logcat -d -v brief -t 4000 | grep -E "aniko|AndroidRuntime|DEBUG  |chromium" | tail -60`);
    writeFileSync(`${folder}/log.txt`, log);
    log.split("\n").slice(-20).forEach((line) => console.log(`::notice::${line.slice(0, 300)}`));
  } catch (e) {
    console.log(`::notice::There's no picture or log: ${e.message}`);
  }
  process.exitCode = 1;
}
process.exit();
