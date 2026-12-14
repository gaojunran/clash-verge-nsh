// Screenshots a page in headless Chromium once the app has drawn, and writes a
// PNG: `node scripts/shoot.mjs <url> <out.png>`.
//
// It talks the DevTools protocol to the browser it starts (a fresh profile, a
// port the OS picks) instead of Chrome's `--screenshot`, so the picture is taken
// after the app's own first frame rather than at a fixed delay: the page is
// polled with `--wait` until the expression holds. Chrome exits with the script.
//
// Options: --browser PATH ($CHROME, else the first Chromium found), --size
// 1100x720, --scheme light|dark (the page's prefers-color-scheme), --wait
// EXPRESSION, --settle MS after it holds, --timeout SECONDS, --scroll PX
// (scrolls the largest scrollable view, e.g. the page content, before the shot),
// --click SELECTOR (repeatable, presses each in turn).
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { resolve } from "node:path";

const [url, out, ...rest] = process.argv.slice(2);
if (!url || !out) throw new Error("usage: shoot.mjs <url> <out.png> [options]");

const options = {};
const clicks = [];
for (let i = 0; i < rest.length; i += 2) {
  const key = rest[i].replace(/^--/, "");
  if (key === "click") clicks.push(rest[i + 1]);
  else options[key] = rest[i + 1];
}
const [width, height] = (options.size ?? "1100x720").split("x").map(Number);
const timeout = Number(options.timeout ?? 60) * 1000;
const wait = options.wait ?? "document.querySelectorAll('.nsh-run').length > 0";
const settle = Number(options.settle ?? 800);
/** The Chromium to run: `--browser`, `$CHROME`, this machine's Playwright cache, or `PATH`. */
function findBrowser() {
  if (options.browser) return options.browser;
  if (process.env.CHROME) return process.env.CHROME;
  const home = homedir();
  const caches = [`${home}/.cache/ms-playwright`, `${home}/Library/Caches/ms-playwright`];
  for (const dir of caches) {
    for (const name of ["chromium_headless_shell-*", "chromium-*"]) {
      const matches = globSync(`${dir}/${name}`);
      for (const match of matches.sort().reverse()) {
        for (const file of [
          "chrome-headless-shell-linux64/chrome-headless-shell",
          "chrome-linux64/chrome",
          "chrome-mac/Chromium.app/Contents/MacOS/Chromium",
        ]) {
          const path = `${match}/${file}`;
          if (existsSync(path)) return path;
        }
      }
    }
  }
  for (const name of ["chrome-headless-shell", "chromium", "chromium-browser", "google-chrome", "google-chrome-stable", "microsoft-edge"]) {
    for (const dir of (process.env.PATH ?? "").split(":")) {
      if (dir && existsSync(`${dir}/${name}`)) return `${dir}/${name}`;
    }
  }
  throw new Error("no Chromium found: pass --browser PATH or set CHROME");
}

/** Directories matching `pattern`, whose only wildcard is a trailing `*`. */
function globSync(pattern) {
  const dir = pattern.slice(0, pattern.lastIndexOf("/"));
  const prefix = pattern.slice(pattern.lastIndexOf("/") + 1, -1);
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((entry) => entry.startsWith(prefix))
    .map((entry) => `${dir}/${entry}`);
}

const browser = findBrowser();
const profile = mkdtempSync(`${tmpdir()}/nsh-shoot-`);
const headlessShell = browser.includes("headless-shell");
const child = spawn(
  browser,
  [
    ...(headlessShell ? [] : ["--headless=new"]),
    "--no-sandbox",
    "--disable-gpu",
    "--hide-scrollbars",
    "--no-first-run",
    "--disable-extensions",
    "--force-device-scale-factor=1",
    `--window-size=${width},${height}`,
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "about:blank",
  ],
  { stdio: ["ignore", "ignore", "pipe"] },
);
let stderr = "";
child.stderr.on("data", (chunk) => (stderr += chunk));
const exited = new Promise((resolve) => child.once("exit", resolve));

/** Waits for a file to appear; the browser writes its DevTools port there. */
async function devtoolsPort() {
  const file = `${profile}/DevToolsActivePort`;
  const deadline = Date.now() + Math.min(timeout, 15000);
  while (Date.now() < deadline) {
    if (existsSync(file)) return Number(readFileSync(file, "utf8").split("\n")[0]);
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error(`the browser did not open a DevTools port:\n${stderr}`);
}

const port = await devtoolsPort();
const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = pages.find((target) => target.type === "page");
if (!page) throw new Error("the browser opened no page");

const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.addEventListener("open", resolve, { once: true });
  socket.addEventListener("error", reject, { once: true });
});
let last = 0;
const sending = new Map();
let gone = false;
child.once("exit", () => (gone = true));
socket.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  if (message.id && sending.has(message.id)) {
    const { resolve, reject } = sending.get(message.id);
    sending.delete(message.id);
    message.error ? reject(new Error(message.error.message)) : resolve(message.result);
  }
});
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    sending.set(++last, { resolve, reject });
    socket.send(JSON.stringify({ id: last, method, params }));
  });

const evaluate = async (expression) =>
  (await send("Runtime.evaluate", { expression, returnByValue: true })).result.value;

await send("Page.enable");
await send("Runtime.enable");
await send("Emulation.setDeviceMetricsOverride", {
  width,
  height,
  deviceScaleFactor: 1,
  mobile: false,
});
if (options.scheme) {
  await send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: options.scheme }],
  });
}
await send("Page.navigate", { url });

const deadline = Date.now() + timeout;
let drawn = false;
while (Date.now() < deadline) {
  if (gone) throw new Error(`the browser exited before the page drew:\n${stderr}`);
  drawn = await evaluate(wait).catch(() => false);
  if (drawn) break;
  await new Promise((r) => setTimeout(r, 100));
}
if (!drawn) throw new Error(`the page never held \`${wait}\` within ${timeout / 1000}s`);
// The page's own transitions and the fonts' last measurements happen now.
await new Promise((r) => setTimeout(r, settle));

// `--click SELECTOR` presses the middle of the first element it matches, as a
// mouse does: the app hears a real press, not a script's `click()`. `--click @N`
// presses the Nth pressable view instead (`@9` is the settings route: the
// collapse button, then the eight sidebar routes). Repeat `--click` to press
// several controls in order.
for (const click of clicks) {
  const target = click.startsWith("@")
    ? `document.querySelectorAll('.nsh-press')[${Number(click.slice(1)) - 1}]`
    : `document.querySelector(${JSON.stringify(click)})`;
  const at = await evaluate(`(() => {
    const el = ${target};
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  })()`);
  if (!at) throw new Error(`nothing matched ${click}`);
  const press = { x: at.x, y: at.y, button: "left", clickCount: 1 };
  await send("Input.dispatchMouseEvent", { type: "mousePressed", ...press });
  await send("Input.dispatchMouseEvent", { type: "mouseReleased", ...press });
  await new Promise((r) => setTimeout(r, settle));
}

if (options.scroll) {
  const amount = Number(options.scroll);
  const scrolled = await evaluate(`(() => {
    const candidates = [...document.querySelectorAll('*')].filter((el) => {
      const overflow = getComputedStyle(el).overflowY;
      return (overflow === 'auto' || overflow === 'scroll') && el.scrollHeight > el.clientHeight + 20;
    });
    const target = candidates.sort(
      (a, b) => (b.scrollHeight - b.clientHeight) - (a.scrollHeight - a.clientHeight)
    )[0];
    if (!target) return null;
    target.scrollTop = ${amount};
    target.dispatchEvent(new Event('scroll', { bubbles: true }));
    return target.scrollTop;
  })()`);
  if (scrolled === null) throw new Error("no scrollable view to scroll");
  await new Promise((r) => setTimeout(r, settle));
}

const { data } = await send("Page.captureScreenshot", { format: "png", fromSurface: true });
writeFileSync(resolve(out), Buffer.from(data, "base64"));
console.log(`wrote ${out} (${width}×${height})`);

socket.close();
child.kill("SIGKILL");
await exited;
rmSync(profile, { recursive: true, force: true });
