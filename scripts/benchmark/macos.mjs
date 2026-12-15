#!/usr/bin/env node
// Runs the macOS benchmark protocol for both apps on one machine.
//
//   node scripts/benchmark/macos.mjs --target baseline --out /tmp/result.json
//   node scripts/benchmark/macos.mjs --target current --ours-tar dist/... --out /tmp/result.json
//
// Measurements use external observation only: ScreenCaptureKit frame hashes for
// startup/click/scrolling, ps + footprint for memory, and ps CPU-time deltas for CPU.
import { spawn, spawnSync } from "node:child_process";
import http from "node:http";
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const TMP = "/tmp/clash-bench";
const BENCH = path.join(TMP, "benchctl");
const AX_DIR = path.join(ROOT, "scripts/benchmark/macos");
const UPSTREAM_URL =
  "https://github.com/clash-verge-rev/clash-verge-rev/releases/download/v2.6.0/Clash.Verge_2.6.0_aarch64.dmg";
const OURS_RELEASE_URL =
  "https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz";

function parseArgs(argv) {
  const options = {
    target: "current",
    oursTar: "",
    samples: 5,
    idleSeconds: 60,
    scrollSeconds: 8,
    out: path.join(TMP, "result.json"),
    smoke: false,
    openEnv: [],
    scrollShot: false,
  };
  let scrollSecondsGiven = false;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const next = () => argv[++i];
    if (arg === "--target") options.target = next();
    else if (arg === "--ours-tar") options.oursTar = next();
    else if (arg === "--samples") options.samples = Number(next());
    else if (arg === "--idle-seconds") options.idleSeconds = Number(next());
    else if (arg === "--scroll-seconds") {
      options.scrollSeconds = Number(next());
      scrollSecondsGiven = true;
    }
    else if (arg === "--out") options.out = next();
    else if (arg === "--open-env") options.openEnv.push(next());
    else if (arg === "--scroll-shot") options.scrollShot = true;
    else if (arg === "--smoke") options.smoke = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  if (options.smoke) {
    options.samples = 1;
    options.idleSeconds = 5;
    if (!scrollSecondsGiven) options.scrollSeconds = 1.5;
  }
  return options;
}

const options = parseArgs(process.argv.slice(2));
const startedAt = new Date().toISOString();
const LOG = [];
const statePayload = {
  meta: { startedAt, target: options.target },
  sizes: null,
  samples: [],
  log: LOG,
};

function persist(extra = {}) {
  statePayload.meta.updatedAt = new Date().toISOString();
  Object.assign(statePayload.meta, extra);
  try {
    writeFileSync(options.out, JSON.stringify(statePayload, null, 2));
  } catch {}
}

function log(...parts) {
  const line = parts.join(" ");
  LOG.push(`${new Date().toISOString()} ${line}`);
  console.log(line);
}

function run(cmd, args, { timeout = 120_000, allowFailure = false, cwd } = {}) {
  const result = spawnSync(cmd, args, {
    encoding: "utf8",
    timeout,
    cwd,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error) {
    if (allowFailure) return { status: 1, stdout: "", stderr: String(result.error) };
    throw new Error(`${cmd} ${args.join(" ")} failed to start: ${result.error}`);
  }
  if (!allowFailure && result.status !== 0) {
    throw new Error(
      `${cmd} ${args.join(" ")} exited ${result.status}\nstdout:\n${result.stdout}\nstderr:\n${result.stderr}`,
    );
  }
  return { status: result.status ?? 1, stdout: result.stdout ?? "", stderr: result.stderr ?? "" };
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function waitFor(check, { timeoutMs = 10_000, intervalMs = 100, label = "condition" } = {}) {
  const deadline = Date.now() + timeoutMs;
  let last;
  while (Date.now() < deadline) {
    last = await check();
    if (last) return last;
    await sleep(intervalMs);
  }
  throw new Error(`timed out waiting for ${label}`);
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  if (sorted.length === 0) return null;
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
}

function percentile(values, p) {
  const sorted = [...values].sort((a, b) => a - b);
  if (sorted.length === 0) return null;
  const index = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[index];
}

// ---------------------------------------------------------------------------
// Process helpers

function listProcesses() {
  const result = run("ps", ["-axo", "pid=,ppid=,rss=,time=,command="], { allowFailure: true });
  const processes = [];
  for (const line of result.stdout.split("\n")) {
    const match = line.match(/^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/);
    if (!match) continue;
    processes.push({
      pid: Number(match[1]),
      ppid: Number(match[2]),
      rssKb: Number(match[3]),
      time: match[4],
      command: match[5],
    });
  }
  return processes;
}

function parseCpuTime(text) {
  let days = 0;
  let rest = text;
  if (rest.includes("-")) {
    const [dayPart, ...tail] = rest.split("-");
    days = Number(dayPart);
    rest = tail.join("-");
  }
  const parts = rest.split(":").map(Number);
  let seconds = 0;
  for (const part of parts) seconds = seconds * 60 + part;
  return days * 86400 + seconds;
}

function descendants(map, root) {
  const result = new Set();
  const queue = [root];
  while (queue.length > 0) {
    const pid = queue.pop();
    if (result.has(pid)) continue;
    result.add(pid);
    for (const child of map.children.get(pid) ?? []) queue.push(child);
  }
  return result;
}

function buildProcessMap(processes) {
  const byPid = new Map();
  const children = new Map();
  for (const process of processes) {
    byPid.set(process.pid, process);
    if (!children.has(process.ppid)) children.set(process.ppid, []);
    children.get(process.ppid).push(process.pid);
  }
  return { byPid, children };
}

const WEBKIT_PROCESS = /com\.apple\.WebKit\./;

function baselineWebkitPids() {
  return new Set(
    listProcesses()
      .filter((process) => WEBKIT_PROCESS.test(process.command))
      .map((process) => process.pid),
  );
}

const appDefinitions = {
  upstream: {
    id: "upstream",
    label: "clash-verge-rev v2.6.0",
    bundleId: "io.github.clash-verge-rev.clash-verge-rev",
    installedApp: "/Applications/Clash Verge.app",
    exePath: "/Applications/Clash Verge.app/Contents/MacOS/clash-verge",
    home: path.join(homedir(), "Library/Application Support/io.github.clash-verge-rev.clash-verge-rev"),
    autoStartsCore: true,
  },
  ours: {
    id: "ours",
    label: "clash-verge-nsh",
    bundleId: "io.github.clash-verge-rev.clash-verge-nsh",
    installedApp: "/Applications/Clash Verge NSH.app",
    exePath: "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge",
    home: path.join(homedir(), "Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh"),
    autoStartsCore: false,
  },
};
const upstream = appDefinitions.upstream;
const ours = appDefinitions.ours;
ours.autoStartsCore = options.target === "current";
const appList = [upstream, ours];

function pidsMatching(predicate) {
  return listProcesses()
    .filter(predicate)
    .map((process) => process.pid)
    .filter((pid) => pid !== process.pid);
}

async function killAllApps() {
  for (const app of appList) {
    const pids = pidsMatching(
      (process) =>
        process.command.includes(app.installedApp) ||
        process.command.includes(app.exePath) ||
        process.command.includes(app.bundleId),
    );
    for (const pid of pids) {
      try {
        process.kill(pid, "SIGTERM");
      } catch {}
    }
  }
  const corePids = pidsMatching((process) => /(^|\/)verge-mihomo(\s|$)/.test(process.command));
  for (const pid of corePids) {
    try {
      process.kill(pid, "SIGTERM");
    } catch {}
  }
  await sleep(600);
  const leftovers = listProcesses().filter(
    (process) =>
      appList.some(
        (app) =>
          process.command.includes(app.installedApp) ||
          process.command.includes(app.exePath) ||
          process.command.includes(app.bundleId),
      ) ||
      /(^|\/)verge-mihomo(\s|$)/.test(process.command) ||
      (WEBKIT_PROCESS.test(process.command) && !baselineWebkit?.has(process.pid)),
  );
  for (const item of leftovers) {
    try {
      process.kill(item.pid, "SIGKILL");
    } catch {}
  }
  if (leftovers.length > 0) await sleep(400);
}

let baselineWebkit = new Set();
let sampleExtraWebkit = new Set();

function currentWebkitPids() {
  return new Set(
    listProcesses()
      .filter((process) => WEBKIT_PROCESS.test(process.command))
      .map((process) => process.pid),
  );
}

function mainPid(app) {
  const pids = pidsMatching(
    (process) =>
      process.command.includes(app.exePath) ||
      (process.command.includes(app.installedApp) && !process.command.includes("Helper")),
  );
  return pids[0] ?? 0;
}

function socketPath(app) {
  // Both apps keep their sidecar socket in the per-user temporary directory on
  // macOS (`sidecar_ipc_path_for` / `Paths::core_ipc`).
  return path.join(tmpdir(), "verge-mihomo.sock");
}

function socketReady(app) {
  const socket = socketPath(app);
  if (!existsSync(socket)) return false;
  const result = run("curl", ["-sS", "--max-time", "2", "--unix-socket", socket, "http://localhost/version"], {
    allowFailure: true,
    timeout: 5_000,
  });
  return result.status === 0 && result.stdout.includes("version");
}

// ---------------------------------------------------------------------------
// ScreenCaptureKit frames and input

function startStream(durationSeconds, region, onFrame) {
  const args = ["stream", String(durationSeconds)];
  if (region) args.push(...region.map((value) => String(value)));
  const child = spawn(BENCH, args, { stdio: ["ignore", "pipe", "pipe"] });
  const frames = [];
  let buffer = "";
  let startedAt = null;
  let endedAt = null;
  let error = "";
  const ready = new Promise((resolve) => {
    let resolved = false;
    const resolveOnce = () => {
      if (!resolved) {
        resolved = true;
        resolve();
      }
    };
    child.stdout.on("data", (chunk) => {
      buffer += chunk.toString();
      let newline;
      while ((newline = buffer.indexOf("\n")) >= 0) {
        const line = buffer.slice(0, newline).trim();
        buffer = buffer.slice(newline + 1);
        if (line.startsWith("start ")) {
          startedAt = Date.now() / 1000;
          resolveOnce();
        } else if (line.startsWith("f ")) {
          const [, ts, hash] = line.split(/\s+/);
          const frame = { ts: Number(ts), hash };
          frames.push(frame);
          if (onFrame) onFrame(frame);
        } else if (line.startsWith("error ")) {
          error = line;
          resolveOnce();
        }
      }
    });
    child.stderr.on("data", (chunk) => {
      error += chunk.toString();
    });
    child.on("close", () => {
      endedAt = Date.now() / 1000;
      resolveOnce();
    });
    setTimeout(resolveOnce, 3000);
  });
  const done = new Promise((resolve) => {
    child.on("close", () => resolve({ frames, error, startedAt, endedAt }));
  });
  return { child, frames, ready, done };
}

function click(x, y) {
  run(BENCH, ["click", String(x), String(y)], { timeout: 5_000 });
}

function runUntimed(cmd, args, { timeout = 120_000 } = {}) {
  const result = spawnSync(cmd, args, { encoding: "utf8", timeout, maxBuffer: 16 * 1024 * 1024 });
  if (result.status !== 0) {
    throw new Error(`${cmd} ${args.join(" ")} exited ${result.status}: ${result.stderr}`);
  }
  return result.stdout;
}

function windowBounds(app) {
  const pid = mainPid(app);
  const fallback = app === upstream ? { x: 42, y: 31, w: 940, h: 677 } : { x: 0, y: 31, w: 1024, h: 679 };
  if (!pid) return fallback;
  const result = run(BENCH, ["screens"], { allowFailure: true, timeout: 3_000 });
  for (const line of result.stdout.split("\n")) {
    const match = line.match(/^window (\d+) (-?\d+) (-?[\d.]+) (-?[\d.]+) ([\d.]+) ([\d.]+) /);
    if (!match) continue;
    if (Number(match[1]) !== pid || Number(match[2]) !== 0) continue;
    const w = Number(match[5]);
    const h = Number(match[6]);
    if (w > 500 && h > 400) {
      return { x: Number(match[3]), y: Number(match[4]), w, h };
    }
  }
  return fallback;
}

function clickRelative(app, dx, dy) {
  const bounds = windowBounds(app) ?? { x: 0, y: 31, w: 1024, h: 700 };
  click(bounds.x + dx, bounds.y + dy);
  return bounds;
}

const sidebarOffsets = {
  ours: {
    home: [100, 126],
    proxies: [100, 182],
    connections: [100, 294],
    profiles: [100, 234],
    settings: [100, 518],
  },
  upstream: {
    home: [100, 125],
    proxies: [100, 179],
    connections: [100, 290],
    profiles: [100, 234],
    settings: [100, 512],
  },
};

async function navigateSidebar(app, route) {
  const relative = sidebarOffsets[app.id][route];
  clickRelative(app, relative[0], relative[1]);
  await sleep(250);
}

function saveShot(target, name) {
  const dir = path.join(TMP, "shots");
  mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${target}-${name}.png`);
  run("screencapture", ["-x", file], { allowFailure: true, timeout: 5_000 });
  return file;
}

const WINDOW_TARGET = { x: 42, y: 31, w: 940, h: 677 };

function coreProxyLoaded(app) {
  return new Promise((resolve) => {
    const request = http.get(
      { socketPath: socketPath(app), path: "/proxies", timeout: 2000 },
      (response) => {
        let body = "";
        response.setEncoding("utf8");
        response.on("data", (chunk) => {
          body += chunk;
        });
        response.on("end", () => {
          try {
            const proxies = JSON.parse(body).proxies ?? {};
            resolve(Boolean(proxies.Select?.now));
          } catch {
            resolve(false);
          }
        });
      },
    );
    request.on("error", () => resolve(false));
    request.on("timeout", () => {
      request.destroy();
      resolve(false);
    });
  });
}

async function waitForCoreData(app, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await coreProxyLoaded(app)) return;
    await sleep(150);
  }
  throw new Error(`${app.id} core never loaded the proxy view`);
}

async function normalizeWindow(app, pid) {
  // Both apps are compared at the same 940x677 window (upstream's default on
  // this 1024x768 runner display); our default is wider and clamped to 1024.
  const tell = (command) => `tell application "System Events" to tell (first process whose unix id is ${pid}) to ${command}`;
  run("osascript", ["-e", tell(`set size of window 1 to {${WINDOW_TARGET.w}, ${WINDOW_TARGET.h}}`)], {
    allowFailure: true,
    timeout: 8_000,
  });
  run("osascript", ["-e", tell(`set position of window 1 to {${WINDOW_TARGET.x}, ${WINDOW_TARGET.y}}`)], {
    allowFailure: true,
    timeout: 8_000,
  });
  await sleep(350);
  const bounds = windowBounds(app);
  log(`[${options.target}] ${app.id}: window ${bounds.x},${bounds.y} ${bounds.w}x${bounds.h}`);
}

function contentRegion(app, regionType) {
  const bounds = windowBounds(app) ?? { ...WINDOW_TARGET };
  if (regionType === "proxies") {
    const x = Math.round(bounds.x + 240);
    const y = Math.round(bounds.y + 90);
    const w = Math.max(100, Math.round(bounds.w - 240 - 12));
    const h = Math.max(100, Math.min(540, 768 - y - 100));
    return [x, y, w, h];
  }
  return [0, 0, 1024, 768];
}

// ---------------------------------------------------------------------------
// Memory and CPU measurement

function relatedProcesses(app, mainPidValue) {
  const processes = listProcesses();
  const map = buildProcessMap(processes);
  const pids = mainPidValue ? descendants(map, mainPidValue) : new Set();
  for (const process of processes) {
    if (!pids.has(process.pid)) {
      if (
        process.command.includes(app.installedApp) ||
        process.command.includes(app.exePath) ||
        process.command.includes(app.bundleId)
      ) {
        pids.add(process.pid);
      } else if (app === upstream && WEBKIT_PROCESS.test(process.command) && sampleExtraWebkit.has(process.pid)) {
        // WebKit helpers are XPC children of launchd; attribute the ones that
        // appeared after this sample launched upstream. Our native app spawns none.
        pids.add(process.pid);
      }
    }
  }
  const related = [];
  for (const pid of pids) {
    const process = map.byPid.get(pid);
    if (!process) continue;
    related.push(process);
  }
  return related;
}

function footprintFor(pid) {
  let result = run("footprint", ["-p", String(pid), "-f", "bytes"], { allowFailure: true, timeout: 12_000 });
  if (result.status !== 0) {
    result = run("footprint", ["-p", String(pid), "-f", "bytes"], { allowFailure: true, timeout: 12_000 });
  }
  const raw = `${result.stdout}\n${result.stderr}`;
  let bytes = null;
  const patterns = [
    /Footprint:\s*([\d.,]+)\s*(bytes|B|KB|MB|GB)\b/i,
    /phys_footprint:\s*([\d.,]+)\s*(bytes|B|KB|MB|GB)\b/i,
  ];
  for (const pattern of patterns) {
    const match = raw.match(pattern);
    if (!match) continue;
    const value = Number(match[1].replace(/,/g, ""));
    const unit = match[2].toLowerCase();
    const multiplier = unit === "b" ? 1 : unit === "kb" ? 1024 : unit === "mb" ? 1024 ** 2 : 1024 ** 3;
    bytes = Math.round(value * multiplier);
    break;
  }
  return {
    pid,
    status: result.status,
    bytes,
    raw: raw.slice(0, 4096),
  };
}

function measureMemory(app, mainPidValue) {
  const related = relatedProcesses(app, mainPidValue);
  const rows = related.map((process) => {
    const footprint = footprintFor(process.pid);
    return {
      pid: process.pid,
      ppid: process.ppid,
      rssBytes: process.rssKb * 1024,
      footprintBytes: footprint.bytes,
      footprintRaw: footprint.raw,
      command: process.command,
    };
  });
  const rssBytes = rows.reduce((sum, row) => sum + row.rssBytes, 0);
  const footprintBytes = rows.every((row) => row.footprintBytes !== null)
    ? rows.reduce((sum, row) => sum + row.footprintBytes, 0)
    : null;
  return { rssBytes, footprintBytes, processes: rows, allProcessMatch: related.map((p) => p.command) };
}

function cpuSnapshot(app, mainPidValue) {
  const map = new Map();
  for (const process of relatedProcesses(app, mainPidValue)) {
    map.set(process.pid, {
      pid: process.pid,
      command: process.command,
      seconds: parseCpuTime(process.time),
    });
  }
  return map;
}

function cpuSecondsByRelated(app, mainPidValue) {
  const related = relatedProcesses(app, mainPidValue);
  const total = related.reduce((sum, process) => sum + parseCpuTime(process.time), 0);
  return { seconds: total, pids: related.map((process) => process.pid) };
}

async function measureCpu(app, mainPidValue, seconds, tickLabel = "") {
  const main = mainPidValue ?? mainPid(app);
  const before = cpuSnapshot(app, main);
  const wallStart = Date.now();
  await sleep(seconds * 1000);
  const after = cpuSnapshot(app, main);
  const wall = (Date.now() - wallStart) / 1000;
  const processes = [];
  for (const [pid, entry] of after) {
    const previous = before.get(pid)?.seconds ?? 0;
    const cpuSeconds = Math.max(0, entry.seconds - previous);
    processes.push({
      pid,
      command: entry.command,
      cpuSeconds,
      percentOfOneCore: (cpuSeconds / wall) * 100,
    });
  }
  const totalSeconds = processes.reduce((sum, entry) => sum + entry.cpuSeconds, 0);
  return {
    label: tickLabel,
    wallSeconds: wall,
    cpuSeconds: totalSeconds,
    percentOfOneCore: (totalSeconds / wall) * 100,
    processes,
  };
}

function cpuSecondsNow(app, mainPidValue) {
  return relatedProcesses(app, mainPidValue).reduce((sum, process) => sum + parseCpuTime(process.time), 0);
}

function scrollAndMeasure(app, pid, args) {
  return new Promise((resolve, reject) => {
    const child = spawn(BENCH, args, { stdio: ["ignore", "pipe", "pipe"] });
    let output = "";
    let scrollFrom = null;
    let scrollTo = null;
    let cpuAtStart = null;
    let cpuAtEnd = null;
    let wallStart = null;
    let wallEnd = null;
    child.stdout.on("data", (chunk) => {
      output += chunk.toString();
      for (const line of output.split("\n")) {
        if (line.startsWith("scrollStart ") && scrollFrom === null) {
          scrollFrom = Number(line.split(/\s+/)[1]);
          wallStart = Date.now();
          cpuAtStart = cpuSecondsNow(app, pid);
        } else if (line.startsWith("scrollEnd ") && scrollTo === null) {
          scrollTo = Number(line.split(/\s+/)[1]);
          wallEnd = Date.now();
          cpuAtEnd = cpuSecondsNow(app, pid);
        }
      }
    });
    child.stderr.on("data", (chunk) => {
      output += chunk.toString();
    });
    child.on("error", reject);
    child.on("close", () => {
      const wallSeconds = (wallEnd - wallStart) / 1000;
      const cpuSeconds = Math.max(0, (cpuAtEnd ?? 0) - (cpuAtStart ?? 0));
      resolve({
        output,
        scrollFrom,
        scrollTo,
        wallSeconds,
        cpuSeconds,
        percentOfOneCore: wallSeconds > 0 ? (cpuSeconds / wallSeconds) * 100 : 0,
      });
    });
  });
}

// ---------------------------------------------------------------------------
// App preparation

function restoreHome(app, snapshot) {
  rmSync(app.home, { recursive: true, force: true });
  mkdirSync(path.dirname(app.home), { recursive: true });
  cpSync(snapshot, app.home, { recursive: true });
  for (const dir of [
    path.join(homedir(), "Library/WebKit", app.bundleId),
    path.join(homedir(), "Library/Caches", app.bundleId),
    path.join(homedir(), "Library/HTTPStorages", app.bundleId),
  ]) {
    rmSync(dir, { recursive: true, force: true });
  }
  const homeSocket = path.join(app.home, "verge-mihomo.sock");
  rmSync(homeSocket, { force: true });
}

function seedProfiles(app, bigProfile) {
  const profilesDir = path.join(app.home, "profiles");
  mkdirSync(profilesDir, { recursive: true });
  cpSync(bigProfile, path.join(profilesDir, "Lbench00001.yaml"));
  writeFileSync(path.join(profilesDir, "Merge.yaml"), "profile:\n  store-selected: true\n");
  writeFileSync(path.join(profilesDir, "Script.js"), "function main(config, profileName) { return config; }\n");
  writeFileSync(
    path.join(app.home, "profiles.yaml"),
    `current: Lbench00001
items:
  - uid: Merge
    type: merge
    file: Merge.yaml
    updated: 1700000000
  - uid: Script
    type: script
    file: Script.js
    updated: 1700000000
  - uid: Lbench00001
    type: local
    name: Big Profile 3000
    desc: benchmark
    file: Lbench00001.yaml
    updated: 1700000000
`,
  );
}

function patchVerge(app, key, value) {
  const file = path.join(app.home, "verge.yaml");
  if (!existsSync(file)) return;
  const lines = readFileSync(file, "utf8").split("\n");
  const pattern = new RegExp(`^${key}:`);
  let replaced = false;
  const next = lines.map((line) => {
    if (pattern.test(line)) {
      replaced = true;
      return `${key}: ${value}`;
    }
    return line;
  });
  if (!replaced) next.push(`${key}: ${value}`);
  writeFileSync(file, next.join("\n"));
}

function openApp(app) {
  const args = [];
  if (app === ours) {
    for (const entry of options.openEnv) args.push("--env", entry);
  }
  args.push(app.installedApp);
  run("open", args, { timeout: 15_000 });
}

function readOursPerfLog(app) {
  const file = path.join(app.home, "logs/app.log");
  if (!existsSync(file)) return [];
  return readFileSync(file, "utf8")
    .split("\n")
    .filter((line) => line.includes("[perf]") || line.includes("nsh::fps"));
}

async function launchApp(app) {
  openApp(app);
  return waitFor(() => mainPid(app), { timeoutMs: 12_000, label: `${app.id} main process` });
}

async function startCoreFromSettings(app) {
  const bounds = windowBounds(app);
  saveShot(options.target, `${app.id}-settings`);
  // Scroll the settings page to the bottom where the Clash Setting card sits.
  run(BENCH, ["scroll", String(bounds.x + 500), String(bounds.y + 400), "-100", "24"], { timeout: 5_000 });
  await sleep(800);
  saveShot(options.target, `${app.id}-settings-scrolled`);
  // At the normalized 940x677 window the Start button center is at (393, 379)
  // relative to the window origin.
  clickRelative(app, 393, 379);
  await sleep(400);
  saveShot(options.target, `${app.id}-settings-after-start`);
  await waitFor(() => socketReady(app), { timeoutMs: 15_000, label: `${app.id} core socket` });
}

async function startCoreViaSettingsRelaunch(app) {
  // Our v0.2.0 release has no auto-start on launch and its Settings sidebar row
  // is hidden below the fold at this screen height, so enter settings through
  // start_page and press the visible Start button there.
  await killAllApps();
  patchVerge(app, "start_page", '"/settings"');
  await launchApp(app);
  await sleep(1500);
  const pid = await waitFor(() => mainPid(app), { timeoutMs: 12_000, label: `${app.id} main process after relaunch` });
  await normalizeWindow(app, pid);
  await startCoreFromSettings(app);
  patchVerge(app, "start_page", '"/"');
}

async function expandGroup(app) {
  // The group header row: the card header spans the content column above the list.
  clickRelative(app, app === ours ? 612 : 458, app === ours ? 173 : 131);
  await sleep(500);
}

// ---------------------------------------------------------------------------
// Traffic generator

function startTraffic() {
  const script = path.join(ROOT, "scripts/benchmark/traffic.mjs");
  const child = spawn(process.execPath, [script], { stdio: ["ignore", "pipe", "pipe"] });
  let output = "";
  child.stdout.on("data", (chunk) => {
    output += chunk.toString();
  });
  child.stderr.on("data", (chunk) => {
    output += chunk.toString();
  });
  return {
    child,
    output: () => output,
    async stop() {
      try {
        child.kill("SIGTERM");
      } catch {}
      await sleep(300);
      try {
        child.kill("SIGKILL");
      } catch {}
    },
  };
}

// ---------------------------------------------------------------------------
// One measured sample for one app

async function runSample(app, sampleIndex, bigProfile) {
  const record = { index: sampleIndex, app: app.id };
  statePayload.samples.push(record);
  persist();
  log(`[${options.target}] sample ${sampleIndex + 1} ${app.id}: restore home`);
  await killAllApps();
  restoreHome(app, path.join(TMP, `snapshot-${app.id}`));
  await sleep(1000);
  const webkitBeforeLaunch = currentWebkitPids();

  // --- cold start to first frame (external frame capture) ---
  const startupStream = startStream(5.0, [20, 40, 984, 660]);
  await startupStream.ready;
  await waitFor(() => startupStream.frames.length >= 2, {
    timeoutMs: 2000,
    intervalMs: 20,
    label: "startup baseline frames",
  });
  const baselineHash = startupStream.frames[startupStream.frames.length - 1].hash;
  const launchAt = Date.now() / 1000;
  let firstFrameAt = null;
  openApp(app);
  const deadline = Date.now() + 4500;
  while (firstFrameAt === null && Date.now() < deadline) {
    const frame = startupStream.frames.find(
      (entry) => entry.ts >= launchAt && entry.hash !== baselineHash,
    );
    if (frame) firstFrameAt = frame.ts;
    await sleep(25);
  }
  if (startupStream.child.exitCode === null) startupStream.child.kill("SIGTERM");
  await startupStream.done;
  const firstFrameMs = firstFrameAt === null ? null : Math.round((firstFrameAt - launchAt) * 1000);
  record.startup = {
    firstFrameMs,
    baselineHash,
    launchAtMs: Math.round(launchAt * 1000),
    firstFrameAtMs: firstFrameAt === null ? null : Math.round(firstFrameAt * 1000),
  };
  persist();
  let pid = await waitFor(() => mainPid(app), { timeoutMs: 12_000, label: `${app.id} main process` });
  log(`[${options.target}] sample ${sampleIndex + 1} ${app.id}: first frame ${firstFrameMs} ms, pid ${pid}`);
  await normalizeWindow(app, pid);

  // Bring both apps to the same running-core state.
  if (app.autoStartsCore) {
    try {
      await waitFor(() => socketReady(app), { timeoutMs: 12_000, intervalMs: 150, label: `${app.id} core on launch` });
    } catch {
      if (app !== ours) throw new Error(`${app.id} core did not start automatically`);
      await startCoreViaSettingsRelaunch(app);
      await navigateSidebar(app, "home");
    }
  } else {
    await startCoreViaSettingsRelaunch(app);
    await navigateSidebar(app, "home");
  }
  await waitFor(() => socketReady(app), { timeoutMs: 12_000, label: `${app.id} core socket` });
  await waitForCoreData(app);
  pid = await waitFor(() => mainPid(app), { timeoutMs: 12_000, label: `${app.id} main process after relaunch` });
  await normalizeWindow(app, pid);
  await sleep(3500);
  sampleExtraWebkit = new Set([...currentWebkitPids()].filter((value) => !webkitBeforeLaunch.has(value)));
  record.webkitPids = [...sampleExtraWebkit];
  log(`[${options.target}] sample ${sampleIndex + 1} ${app.id}: webkit helpers ${record.webkitPids.length}`);

  // --- home idle ---
  const homeMemory = measureMemory(app, pid);
  saveShot(options.target, `s${sampleIndex}-${app.id}-home`);
  log(
    `[${options.target}] sample ${sampleIndex + 1} ${app.id}: home rss=${(homeMemory.rssBytes / 1e6).toFixed(1)} MB footprint=${homeMemory.footprintBytes === null ? "?" : (homeMemory.footprintBytes / 1e6).toFixed(1)} MB`,
  );
  record.home = { memory: homeMemory };
  persist();
  const idleCpu = await measureCpu(app, pid, options.idleSeconds, "homeIdle");
  record.home.idleCpu = idleCpu;
  persist();
  log(
    `[${options.target}] sample ${sampleIndex + 1} ${app.id}: idle CPU ${idleCpu.percentOfOneCore.toFixed(2)}%`,
  );

  // --- click Proxies -> list stable ---
  const proxyRegion = contentRegion(app, "proxies");
  const clickStream = startStream(4.5, proxyRegion);
  await clickStream.ready;
  await sleep(350);
  const clickAt = Date.now() / 1000;
  await navigateSidebar(app, "proxies");
  await clickStream.done;
  const framesAfterClick = clickStream.frames.filter((frame) => frame.ts >= clickAt);
  let lastChangeTs = null;
  let previousHash = null;
  for (const frame of framesAfterClick) {
    if (previousHash === null) {
      previousHash = frame.hash;
    } else if (frame.hash !== previousHash) {
      lastChangeTs = frame.ts;
      previousHash = frame.hash;
    }
  }
  const clickToStableMs = lastChangeTs === null ? null : Math.round((lastChangeTs - clickAt) * 1000);
  log(`[${options.target}] sample ${sampleIndex + 1} ${app.id}: click proxies -> stable ${clickToStableMs} ms`);
  record.proxies = { clickToStableMs, clickStreamFrames: clickStream.frames.length };
  persist();
  await sleep(700);
  saveShot(options.target, `s${sampleIndex}-${app.id}-proxies`);

  // Expand the 3000-node group (click the group header row).
  const bounds = windowBounds(app) ?? { x: 0, y: 31, w: 1024, h: 700 };
  await expandGroup(app);
  await sleep(1800);
  saveShot(options.target, `s${sampleIndex}-${app.id}-proxies-open`);
  const proxiesMemory = measureMemory(app, pid);
  record.proxies.memory = proxiesMemory;
  persist();
  log(
    `[${options.target}] sample ${sampleIndex + 1} ${app.id}: proxies rss=${(proxiesMemory.rssBytes / 1e6).toFixed(1)} MB footprint=${proxiesMemory.footprintBytes === null ? "?" : (proxiesMemory.footprintBytes / 1e6).toFixed(1)} MB`,
  );

  // --- scrolling: CPU + external frame capture at the same time ---
  const scrollRegion = proxyRegion;
  const scrollCount = Math.max(1, Math.round(options.scrollSeconds * 60));
  const scrollStream = startStream(options.scrollSeconds + 1.5, scrollRegion);
  await scrollStream.ready;
  await sleep(300);
  const hudShot =
    options.scrollShot && app === ours && options.scrollSeconds >= 2
      ? setTimeout(() => saveShot(options.target, `s${sampleIndex}-${app.id}-scroll-hud`), 5500)
      : null;
  const scrollResult = await scrollAndMeasure(app, pid, [
    "scroll",
    String(bounds.x + 480),
    String(bounds.y + 380),
    "-40",
    String(scrollCount),
    String(1 / 60),
  ]);
  if (hudShot) clearTimeout(hudShot);
  await scrollStream.done;
  const scrollCpu = {
    wallSeconds: scrollResult.wallSeconds,
    cpuSeconds: scrollResult.cpuSeconds,
    percentOfOneCore: scrollResult.percentOfOneCore,
  };
  const scrollFrom = scrollResult.scrollFrom;
  const scrollTo = scrollResult.scrollTo;
  const scrollFrames = scrollStream.frames.filter((frame) => frame.ts >= scrollFrom - 0.02 && frame.ts <= scrollTo + 0.02);
  const intervals = [];
  const longGaps = [];
  let changedFrames = 0;
  for (let i = 1; i < scrollFrames.length; i += 1) {
    const gap = (scrollFrames[i].ts - scrollFrames[i - 1].ts) * 1000;
    intervals.push(gap);
    if (gap > 20) longGaps.push({ at: Math.round(scrollFrames[i].ts * 1000), ms: Math.round(gap * 10) / 10 });
    if (scrollFrames[i].hash !== scrollFrames[i - 1].hash) changedFrames += 1;
  }
  const scrollDuration = Math.max(0.001, (scrollTo - scrollFrom));
  const smoothness = {
    durationSeconds: scrollDuration,
    capturedFrames: scrollFrames.length,
    changedFrames,
    captureFps: (scrollFrames.length - 1) / scrollDuration,
    changedFps: changedFrames / scrollDuration,
    frameIntervalMsMedian: median(intervals),
    frameIntervalMsP95: percentile(intervals, 95),
    frameIntervalMsP99: percentile(intervals, 99),
    frameIntervalMsMax: intervals.length ? Math.max(...intervals) : null,
    longFramesOver20ms: intervals.filter((entry) => entry > 20).length,
    longFramesOver33ms: intervals.filter((entry) => entry > 33).length,
    longGaps,
  };
  record.proxies.scroll = { cpu: scrollCpu, smoothness };
  persist();
  log(
    `[${options.target}] sample ${sampleIndex + 1} ${app.id}: scroll CPU ${scrollCpu.percentOfOneCore.toFixed(2)}%, capture ${smoothness.captureFps.toFixed(1)} fps, changed ${smoothness.changedFps.toFixed(1)} fps, p95 ${smoothness.frameIntervalMsP95?.toFixed(1)} ms`,
  );

  // --- connections page with live traffic ---
  const trafficHandle = startTraffic();
  await sleep(1200);
  await navigateSidebar(app, "connections");
  await sleep(3500);
  saveShot(options.target, `s${sampleIndex}-${app.id}-connections`);
  const connectionsMemory = measureMemory(app, pid);
  const connectionsTraffic = trafficHandle.output().slice(0, 1000);
  log(
    `[${options.target}] sample ${sampleIndex + 1} ${app.id}: connections rss=${(connectionsMemory.rssBytes / 1e6).toFixed(1)} MB footprint=${connectionsMemory.footprintBytes === null ? "?" : (connectionsMemory.footprintBytes / 1e6).toFixed(1)} MB`,
  );
  record.connections = { memory: connectionsMemory, trafficOutput: connectionsTraffic };
  if (app === ours) {
    const perfLog = readOursPerfLog(app);
    record.perfLog = perfLog.slice(-4000);
    for (const line of record.perfLog) log(`[perf] ${line}`);
  }
  persist();
  await trafficHandle.stop();
  await killAllApps();
  return record;
}

// ---------------------------------------------------------------------------
// Set up installed artifacts and snapshot homes

function installApps() {
  mkdirSync(TMP, { recursive: true });
  if (!existsSync(path.join(TMP, "upstream.dmg"))) {
    log("downloading upstream dmg");
    run("curl", ["-fsSL", "--retry", "3", "-o", path.join(TMP, "upstream.dmg"), UPSTREAM_URL], {
      timeout: 300_000,
    });
  }
  const mount = path.join(TMP, "mnt");
  rmSync(mount, { recursive: true, force: true });
  mkdirSync(mount, { recursive: true });
  run("hdiutil", ["attach", "-nobrowse", "-quiet", "-mountpoint", mount, path.join(TMP, "upstream.dmg")]);
  rmSync(upstream.installedApp, { recursive: true, force: true });
  cpSync(path.join(mount, "Clash Verge.app"), upstream.installedApp, { recursive: true });
  run("hdiutil", ["detach", "-quiet", mount]);
  run("xattr", ["-dr", "com.apple.quarantine", upstream.installedApp], { allowFailure: true });

  let oursTar = options.oursTar;
  if (options.target === "baseline") {
    oursTar = path.join(TMP, "ours-release.tar.gz");
    if (!existsSync(oursTar)) {
      log("downloading ours v0.2.0 release tar");
      run("curl", ["-fsSL", "--retry", "3", "-o", oursTar, OURS_RELEASE_URL], { timeout: 300_000 });
    }
  } else if (!oursTar) {
    const dist = path.join(ROOT, "dist");
    const match = readdirSync(dist).find((name) => /^Clash-Verge-.*-darwin-arm64\.tar\.gz$/.test(name));
    if (!match) throw new Error("no darwin arm64 tar.gz in dist/; pass --ours-tar");
    oursTar = path.join(dist, match);
  }
  if (!existsSync(oursTar)) throw new Error(`ours tar not found: ${oursTar}`);
  const unpack = path.join(TMP, "ours-unpack");
  rmSync(unpack, { recursive: true, force: true });
  mkdirSync(unpack, { recursive: true });
  run("tar", ["-xzf", oursTar, "-C", unpack]);
  rmSync(ours.installedApp, { recursive: true, force: true });
  cpSync(path.join(unpack, "Clash Verge.app"), ours.installedApp, { recursive: true });
  run("xattr", ["-dr", "com.apple.quarantine", ours.installedApp], { allowFailure: true });

  return {
    upstream: {
      packageBytes: statSync(path.join(TMP, "upstream.dmg")).size,
      appDuKb: Number(run("du", ["-sk", upstream.installedApp]).stdout.split(/\s+/)[0]),
      source: UPSTREAM_URL,
    },
    ours: {
      packageBytes: statSync(oursTar).size,
      appDuKb: Number(run("du", ["-sk", ours.installedApp]).stdout.split(/\s+/)[0]),
      source: options.target === "baseline" ? OURS_RELEASE_URL : oursTar,
    },
  };
}

async function prepareHome(app, bigProfile) {
  log(`preparing home for ${app.id}`);
  await killAllApps();
  for (const dir of [
    app.home,
    path.join(homedir(), "Library/WebKit", app.bundleId),
    path.join(homedir(), "Library/Caches", app.bundleId),
    path.join(homedir(), "Library/HTTPStorages", app.bundleId),
  ]) {
    rmSync(dir, { recursive: true, force: true });
  }
  await launchApp(app);
  await sleep(5000);
  await killAllApps();
  await sleep(800);

  const defaultVerge = path.join(app.home, "verge.yaml");
  if (!existsSync(defaultVerge)) {
    log(`warning: ${app.id} did not create verge.yaml; listing home`);
    log(readdirSync(app.home).join(", "));
  }
  seedProfiles(app, bigProfile);
  patchVerge(app, "language", "en");
  patchVerge(app, "start_page", '"/profiles"');

  // Launch once with the seeded profile so it renders a profile runtime config
  // (ours does that from the profiles page; upstream does it during startup).
  await launchApp(app);
  await sleep(5000);
  const runtime = path.join(app.home, "clash-verge.yaml");
  if (app === ours && !existsSync(runtime)) {
    // The top-right generate icon is the last button in the profiles header.
    clickRelative(app, 990, 70);
    await waitFor(() => existsSync(runtime), { timeoutMs: 20_000, label: "ours clash-verge.yaml" });
  }
  await sleep(2000);
  await killAllApps();
  await sleep(800);
  patchVerge(app, "start_page", '"/"');
  rmSync(path.join(app.home, "verge-mihomo.sock"), { force: true });

  const snapshot = path.join(TMP, `snapshot-${app.id}`);
  rmSync(snapshot, { recursive: true, force: true });
  cpSync(app.home, snapshot, { recursive: true });
  rmSync(path.join(snapshot, "verge-mihomo.sock"), { force: true });
  log(`snapshot ${app.id}: runtime=${existsSync(path.join(snapshot, "clash-verge.yaml"))}`);
}

// ---------------------------------------------------------------------------
// Main

async function main() {
  mkdirSync(TMP, { recursive: true });
  rmSync(options.out, { force: true });
  log(`benchmark start target=${options.target} samples=${options.samples} idle=${options.idleSeconds}s scroll=${options.scrollSeconds}s`);
  run("swiftc", [path.join(AX_DIR, "benchctl.swift"), "-O", "-o", BENCH], { timeout: 180_000 });
  const screens = run(BENCH, ["screens"], { allowFailure: true }).stdout;
  log("screens:\n" + screens);
  const host = {
    macosVersion: run("sw_vers", ["-productVersion"], { allowFailure: true }).stdout.trim(),
    macosBuild: run("sw_vers", ["-buildVersion"], { allowFailure: true }).stdout.trim(),
    uname: run("uname", ["-a"], { allowFailure: true }).stdout.trim(),
    cpu: run("sysctl", ["-n", "machdep.cpu.brand_string"], { allowFailure: true }).stdout.trim(),
    memoryBytes: Number(run("sysctl", ["-n", "hw.memsize"], { allowFailure: true }).stdout.trim()) || null,
    node: process.version,
    gitSha: process.env.GITHUB_SHA || run("git", ["-C", ROOT, "rev-parse", "HEAD"], { allowFailure: true }).stdout.trim(),
    oursVersion: JSON.parse(readFileSync(path.join(ROOT, "nsh.json"), "utf8")).version,
  };
  log(`host: ${JSON.stringify(host)}`);
  Object.assign(statePayload.meta, {
    samples: options.samples,
    idleSeconds: options.idleSeconds,
    scrollSeconds: options.scrollSeconds,
    smoke: options.smoke,
    screens,
    host,
  });
  baselineWebkit = baselineWebkitPids();
  log(`baseline webkit pids: ${[...baselineWebkit].join(",") || "none"}`);

  const bigProfile = path.join(TMP, "big-profile.yaml");
  run(process.execPath, [path.join(ROOT, "scripts/big-profile.mjs"), "--nodes", "3000", "--out", bigProfile]);
  const sizes = installApps();
  statePayload.sizes = sizes;
  persist();
  log(`sizes: ${JSON.stringify(sizes)}`);

  // Warm each app once, seeding and snapshotting its home.
  for (const app of appList) {
    await prepareHome(app, bigProfile);
  }

  for (let index = 0; index < options.samples; index += 1) {
    const order = index % 2 === 0 ? [upstream, ours] : [ours, upstream];
    for (const app of order) {
      await runSample(app, index, bigProfile);
    }
  }
  persist({ finishedAt: new Date().toISOString() });
  log("benchmark done");
}

main().catch((error) => {
  log(`ERROR: ${error?.stack ?? error}`);
  statePayload.error = String(error?.stack ?? error);
  persist();
  process.exitCode = 1;
});
