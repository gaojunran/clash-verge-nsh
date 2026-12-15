#!/usr/bin/env node
// WCAG 2.x contrast audit of theme.json: body text >= 4.5:1, controls/large text >= 3:1.
// Alpha tokens (primary/12 selected rows) are composited over their backing surface.
import { readFileSync } from "node:fs";

const theme = JSON.parse(readFileSync(new URL("../theme.json", import.meta.url), "utf8")).cssVars;

const rgba = (hex) => {
  const h = hex.replace("#", "");
  const full = h.length === 6 ? `${h}ff` : h.length === 8 ? h : null;
  if (!full) throw new Error(`unsupported color ${hex}`);
  return [0, 2, 4, 6].map((i) => parseInt(full.slice(i, i + 2), 16));
};
const blend = (fg, bg, alpha) => {
  const f = rgba(fg);
  const b = rgba(bg);
  return f.map((v, i) => Math.round(v * alpha + b[i] * (1 - alpha)));
};
const lum = (rgb) => {
  const [r, g, b] = rgb.slice(0, 3).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (fgRgb, bgRgb) => {
  const [hi, lo] = [lum(fgRgb), lum(bgRgb)].sort((a, b) => b - a);
  return (hi + 0.05) / (lo + 0.05);
};
const toCss = (rgb) => `#${rgb.slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("").toUpperCase()}`;

const surfaces = ["background", "surface", "surface-2", "popover", "sidebar"];
const bodyPairs = (t) => {
  const pairs = [];
  for (const bg of surfaces) {
    for (const fg of ["foreground", "muted-foreground", "primary", "success", "warning", "destructive"]) {
      pairs.push([`${fg} on ${bg}`, t[fg], t[bg]]);
    }
  }
  pairs.push(["sidebar-foreground on sidebar", t["sidebar-foreground"], t.sidebar]);
  pairs.push(["primary-foreground on primary", t["primary-foreground"], t.primary]);
  pairs.push(["destructive-foreground on destructive", t["destructive-foreground"], t.destructive]);
  for (const bg of surfaces) {
    pairs.push([
      `primary on primary/12 over ${bg}`,
      t.primary,
      toCss(blend(t.primary, t[bg], 0.12)),
    ]);
  }
  return pairs;
};
const controlPairs = (t) => {
  const pairs = [];
  for (const bg of ["background", "surface", "surface-2", "popover", "sidebar"]) {
    pairs.push([`ring on ${bg}`, t.ring, t[bg]]);
    for (const fg of ["primary", "success", "warning", "destructive"]) {
      pairs.push([`${fg} (dot/glyph) on ${bg}`, t[fg], t[bg]]);
    }
  }
  pairs.push(["primary-foreground (large) on primary", t["primary-foreground"], t.primary]);
  return pairs;
};

let failed = 0;
const report = [];
for (const mode of ["light", "dark"]) {
  const t = theme[mode];
  for (const [name, fg, bg] of bodyPairs(t)) {
    const r = ratio(rgba(fg), rgba(bg));
    const ok = r >= 4.5;
    if (!ok) failed += 1;
    report.push({ mode, kind: "body", name, fg, bg, ratio: r, min: 4.5, ok });
  }
  for (const [name, fg, bg] of controlPairs(t)) {
    const r = ratio(rgba(fg), rgba(bg));
    const ok = r >= 3;
    if (!ok) failed += 1;
    report.push({ mode, kind: "control", name, fg, bg, ratio: r, min: 3, ok });
  }
}

if (process.argv.includes("--json")) {
  console.log(JSON.stringify({ failed, report }, null, 2));
} else {
  console.log("| mode | kind | pair | fg | bg | ratio | min | result |");
  console.log("|---|---|---|---|---|---:|---:|---|");
  for (const row of report) {
    console.log(
      `| ${row.mode} | ${row.kind} | ${row.name} | ${row.fg} | ${row.bg} | ${row.ratio.toFixed(2)} | ${row.min.toFixed(1)} | ${row.ok ? "pass" : "FAIL"} |`,
    );
  }
  console.log(`\n${report.length} pairs checked, ${failed} failed.`);
}
process.exitCode = failed > 0 ? 1 : 0;
