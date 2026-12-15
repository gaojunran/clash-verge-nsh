#!/usr/bin/env node
// Builds the app icon assets from app/assets/logo/icon-source.svg:
// icon.png (1024), icon.icns, icon.ico, and the light/dark SVG icons the sidebar
// uses. The accent comes from theme.json's primary tokens unless overridden:
//   node scripts/icons/build.mjs [--accent #RRGGBB] [--accent-dark #RRGGBB] [--out DIR]
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const logoDir = join(root, "app/assets/logo");
const sourcePath = join(logoDir, "icon-source.svg");
const theme = JSON.parse(readFileSync(join(root, "theme.json"), "utf8"));

const args = process.argv.slice(2);
const flag = (name, fallback) => {
  const index = args.indexOf(`--${name}`);
  return index >= 0 && args[index + 1] ? args[index + 1] : fallback;
};
const accentLight = flag("accent", theme.cssVars.light.primary);
const accentDark = flag("accent-dark", theme.cssVars.dark.primary);
const outDir = resolve(flag("out", logoDir));
const source = readFileSync(sourcePath, "utf8");

function findBrowser() {
  if (process.env.CHROME) return process.env.CHROME;
  const home = homedir();
  for (const cache of [`${home}/.cache/ms-playwright`, `${home}/Library/Caches/ms-playwright`]) {
    if (!existsSync(cache)) continue;
    const matches = readdirSync(cache)
      .filter((entry) => /^(chromium_headless_shell|chromium)-/.test(entry))
      .sort()
      .reverse();
    for (const entry of matches) {
      for (const file of [
        "chrome-headless-shell-linux64/chrome-headless-shell",
        "chrome-linux64/chrome",
        "chrome-mac/Chromium.app/Contents/MacOS/Chromium",
      ]) {
        const path = join(cache, entry, file);
        if (existsSync(path)) return path;
      }
    }
  }
  for (const name of ["chrome-headless-shell", "chromium", "chromium-browser", "google-chrome", "google-chrome-stable"]) {
    for (const dir of (process.env.PATH ?? "").split(":")) {
      if (dir && existsSync(join(dir, name))) return join(dir, name);
    }
  }
  throw new Error("no Chromium found: pass --browser via CHROME or install chrome-headless-shell");
}

const browser = findBrowser();
const work = mkdtempSync(join(tmpdir(), "clash-verge-icons-"));

function render(svg, size) {
  const html = `<!doctype html><html><body style="margin:0;background:transparent"><img src="data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}" width="${size}" height="${size}" style="display:block"/></body></html>`;
  const page = join(work, `${size}.html`);
  const out = join(work, `${size}.png`);
  writeFileSync(page, html);
  execFileSync(
    browser,
    [
      "--no-sandbox",
      "--disable-gpu",
      "--hide-scrollbars",
      "--default-background-color=00000000",
      `--window-size=${size},${size}`,
      `--screenshot=${out}`,
      `file://${page}`,
    ],
    { stdio: "ignore", timeout: 30_000 },
  );
  return readFileSync(out);
}

const accentFill = /fill="#[0-9A-Fa-f]{6}"/;
const lightSvg = source.replace(accentFill, `fill="${accentLight}"`);
const darkSvg = source.replace(accentFill, `fill="${accentDark}"`);

function writeIcns(pngs) {
  const entries = [
    ["icp4", 16],
    ["icp5", 32],
    ["icp6", 64],
    ["ic07", 128],
    ["ic08", 256],
    ["ic09", 512],
    ["ic10", 1024],
  ];
  const chunks = entries.map(([type, size]) => {
    const data = pngs.get(size);
    const header = Buffer.alloc(8);
    header.write(type, 0, 4, "ascii");
    header.writeUInt32BE(8 + data.length, 4);
    return Buffer.concat([header, data]);
  });
  const header = Buffer.alloc(8);
  header.write("icns", 0, 4, "ascii");
  header.writeUInt32BE(8 + chunks.reduce((sum, chunk) => sum + chunk.length, 0), 4);
  return Buffer.concat([header, ...chunks]);
}

function writeIco(pngs) {
  const sizes = [16, 24, 32, 48, 64, 128, 256];
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(sizes.length, 4);
  const directory = Buffer.alloc(16 * sizes.length);
  let offset = 6 + directory.length;
  sizes.forEach((size, index) => {
    const data = pngs.get(size);
    const at = index * 16;
    directory.writeUInt8(size === 256 ? 0 : size, at);
    directory.writeUInt8(size === 256 ? 0 : size, at + 1);
    directory.writeUInt8(0, at + 2);
    directory.writeUInt8(0, at + 3);
    directory.writeUInt16LE(1, at + 4);
    directory.writeUInt16LE(32, at + 6);
    directory.writeUInt32LE(data.length, at + 8);
    directory.writeUInt32LE(offset, at + 12);
    offset += data.length;
  });
  return Buffer.concat([header, directory, ...sizes.map((size) => pngs.get(size))]);
}

try {
  mkdirSync(outDir, { recursive: true });
  const sizes = [...new Set([16, 24, 32, 48, 64, 128, 256, 512, 1024])];
  const pngs = new Map(sizes.map((size) => [size, render(lightSvg, size)]));

  writeFileSync(join(outDir, "icon.png"), pngs.get(1024));
  writeFileSync(join(outDir, "icon.icns"), writeIcns(pngs));
  writeFileSync(join(outDir, "icon.ico"), writeIco(pngs));
  writeFileSync(join(outDir, "icon-light.svg"), lightSvg);
  writeFileSync(join(outDir, "icon-dark.svg"), darkSvg);
  console.log(`icons: ${accentLight}/${accentDark} -> ${outDir}`);
} finally {
  rmSync(work, { recursive: true, force: true });
}
