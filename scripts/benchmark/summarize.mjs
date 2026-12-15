#!/usr/bin/env node
// Summarizes a macos.mjs result file: per app and metric, median and min/max over
// samples, plus the upstream/ours ratio (larger means clash-verge-nsh is ahead).
import { readFileSync, writeFileSync } from "node:fs";

const args = process.argv.slice(2);
const value = (flag, fallback) => {
  const index = args.indexOf(flag);
  return index >= 0 && args[index + 1] ? args[index + 1] : fallback;
};
const input = value("--input", "/tmp/clash-bench/result.json");
const output = value("--output", "");

const data = JSON.parse(readFileSync(input, "utf8"));
const samples = (data.samples ?? []).filter((sample) => sample.app);
const metrics = [
  ["startup.firstFrameMs", (s) => s.startup?.firstFrameMs, "ms", true],
  ["home.rss", (s) => s.home?.memory?.rssBytes, "MB", true],
  ["home.footprint", (s) => s.home?.memory?.footprintBytes, "MB", true],
  ["home.idleCpu", (s) => s.home?.idleCpu?.percentOfOneCore, "%", true],
  ["proxies.clickToStable", (s) => s.proxies?.clickToStableMs, "ms", true],
  ["proxies.rss", (s) => s.proxies?.memory?.rssBytes, "MB", true],
  ["proxies.footprint", (s) => s.proxies?.memory?.footprintBytes, "MB", true],
  ["proxies.scrollCpu", (s) => s.proxies?.scroll?.cpu?.percentOfOneCore, "%", true],
  ["proxies.scrollCaptureFps", (s) => s.proxies?.scroll?.smoothness?.captureFps, "fps", false],
  ["proxies.scrollChangedFps", (s) => s.proxies?.scroll?.smoothness?.changedFps, "fps", false],
  ["proxies.scrollP95Ms", (s) => s.proxies?.scroll?.smoothness?.frameIntervalMsP95, "ms", true],
  ["proxies.scrollLongOver20", (s) => s.proxies?.scroll?.smoothness?.longFramesOver20ms, "frames", true],
  ["connections.rss", (s) => s.connections?.memory?.rssBytes, "MB", true],
  ["connections.footprint", (s) => s.connections?.memory?.footprintBytes, "MB", true],
];

function stats(values) {
  const clean = values.filter((entry) => typeof entry === "number" && Number.isFinite(entry));
  if (clean.length === 0) return null;
  const sorted = [...clean].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const median = sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
  return { n: clean.length, median, min: sorted[0], max: sorted[sorted.length - 1] };
}

function convert(metric, value) {
  if (typeof value !== "number") return null;
  if (metric.endsWith(".rss") || metric.endsWith(".footprint")) return value / 1e6;
  return value;
}

const summary = {
  meta: data.meta,
  sizes: data.sizes,
  metrics: {},
};
const lines = [];
for (const [name, read, unit, higherIsOurs] of metrics) {
  const perApp = {};
  for (const app of ["upstream", "ours"]) {
    const values = samples
      .filter((sample) => sample.app === app)
      .map((sample) => convert(name, read(sample)));
    perApp[app] = stats(values);
  }
  const ratio =
    perApp.upstream && perApp.ours && perApp.ours.median !== 0
      ? perApp.upstream.median / perApp.ours.median
      : null;
  summary.metrics[name] = { unit, perApp, ratio, higherIsOurs };
  const format = (entry) =>
    entry
      ? `${entry.median.toFixed(2)} [${entry.min.toFixed(2)}–${entry.max.toFixed(2)}] (n=${entry.n})`
      : "n/a";
  lines.push(
    `| ${name} (${unit}) | ${format(perApp.upstream)} | ${format(perApp.ours)} | ${ratio === null ? "n/a" : ratio.toFixed(2) + "×"} |`,
  );
}

if (data.sizes) {
  const row = (label, key) => {
    const upstreamValue = data.sizes.upstream[key];
    const oursValue = data.sizes.ours[key];
    const ratio = oursValue ? upstreamValue / oursValue : null;
    lines.push(`| ${label} | ${upstreamValue} | ${oursValue} | ${ratio?.toFixed(2)}× |`);
  };
  row("package bytes", "packageBytes");
  row("app du KB", "appDuKb");
}

const markdown = [
  "| Metric | upstream clash-verge-rev v2.6.0 | clash-verge-nsh | upstream / ours |",
  "|---|---:|---:|---:|",
  ...lines,
  "",
].join("\n");

if (output) writeFileSync(output, JSON.stringify(summary, null, 2));
console.log(markdown);
