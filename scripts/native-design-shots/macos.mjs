#!/usr/bin/env node
// Launches a packaged macOS app, saves light and dark window screenshots into
// --out. Dark is chosen with the in-app theme button; if the click does not
// persist it, the config is flipped and the app relaunched as a fallback.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const args = process.argv.slice(2);
const flag = (name) => {
  const index = args.indexOf(`--${name}`);
  if (index < 0 || !args[index + 1]) throw new Error(`missing --${name}`);
  return args[index + 1];
};
const app = resolve(flag("app"));
const out = resolve(flag("out"));
const benchctl = resolve(flag("benchctl"));
const appHome = join(homedir(), "Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh");
const verge = join(appHome, "verge.yaml");

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const run = (cmd, list) =>
  spawnSync(cmd, list, { encoding: "utf8", timeout: 30_000, maxBuffer: 8 * 1024 * 1024 });

function windows() {
  const result = run(benchctl, ["screens"]);
  const list = [];
  for (const line of (result.stdout ?? "").split("\n")) {
    const match = line.match(/^window (\d+) (-?\d+) (-?[\d.]+) (-?[\d.]+) ([\d.]+) ([\d.]+) (.*)$/);
    if (!match) continue;
    const w = Number(match[5]);
    const h = Number(match[6]);
    if (w > 500 && h > 400 && match[7].includes("Clash Verge")) {
      list.push({ pid: Number(match[1]), x: Number(match[3]), y: Number(match[4]), w, h });
    }
  }
  return list;
}

async function waitForWindow(timeoutMs = 30_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const found = windows();
    if (found.length > 0) return found[0];
    await sleep(300);
  }
  throw new Error("the app's window did not appear");
}

function stopApp() {
  run("pkill", ["-f", "Clash Verge.app/Contents/MacOS/ClashVerge"]);
}

function patchTheme(mode) {
  let text = existsSync(verge) ? readFileSync(verge, "utf8") : "";
  if (/^theme_mode:/m.test(text)) {
    text = text.replace(/^theme_mode:.*$/m, `theme_mode: ${mode}`);
  } else {
    text += `${text.endsWith("\n") || text === "" ? "" : "\n"}theme_mode: ${mode}\n`;
  }
  mkdirSync(appHome, { recursive: true });
  writeFileSync(verge, text);
}

async function launch() {
  run("open", ["-na", app]);
  const win = await waitForWindow();
  await sleep(2500);
  return win;
}

function shot(win, file) {
  const result = run("screencapture", ["-x", "-R", `${win.x},${win.y},${win.w},${win.h}`, join(out, file)]);
  if (result.status !== 0) throw new Error(`screencapture failed: ${result.stderr}`);
  console.log(`shot ${file} (${win.w}x${win.h})`);
}

try {
  mkdirSync(out, { recursive: true });
  stopApp();
  await sleep(500);
  let win = await launch();
  shot(win, "macos-light.png");
  const before = existsSync(verge) && /^theme_mode:\s*dark/m.test(readFileSync(verge, "utf8"));
  run(benchctl, ["click", String(Math.round(win.x + 104)), String(Math.round(win.y + win.h - 14))]);
  await sleep(1500);
  const persisted = existsSync(verge) && /^theme_mode:\s*dark/m.test(readFileSync(verge, "utf8"));
  if (!persisted && !before) {
    console.log("in-app theme click did not persist; relaunching with theme_mode: dark");
    stopApp();
    await sleep(800);
    patchTheme("dark");
    win = await launch();
  }
  shot(win, "macos-dark.png");
} finally {
  stopApp();
}
