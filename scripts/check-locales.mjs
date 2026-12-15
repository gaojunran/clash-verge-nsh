// Checks every locales/*.yml file for the invariants the app relies on:
//
//   node scripts/check-locales.mjs
//
//  - the same 15 languages and the same key set in every file;
//  - no duplicate keys and no bare keys (a key with no translation, or a value
//    that still reads as a dotted key path);
//  - every placeholder (`%{name}`) matches across all languages of a key;
//  - every literal t("…") key used in app/**/*.tsx or app/**/*.ts is defined.
//
// Exits non-zero and lists every problem when any check fails.

import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const localesDir = join(root, "locales");
const LANGUAGES = [
  "ar", "de", "en", "es", "fa", "id", "ja", "ko", "pt", "ru", "tr", "tt", "vi",
  "zh-CN", "zh-TW",
];
const problems = [];
const defined = new Map();

function report(file, line, message) {
  problems.push(`${file}:${line}: ${message}`);
}

const files = readdirSync(localesDir)
  .filter((name) => name.endsWith(".yml"))
  .sort();
if (files.length === 0) {
  console.error("locales: no .yml files in locales/");
  process.exit(1);
}

let keyCount = 0;
for (const file of files) {
  const lines = readFileSync(join(localesDir, file), "utf8").split(/\r?\n/);
  const seenKeys = new Set();
  let key = null;
  let lineOfKey = 0;
  let values = new Map();

  const flush = (endLine) => {
    if (key === null) return;
    keyCount += 1;
    const where = `${file}:${lineOfKey}`;
    if (seenKeys.has(key)) problems.push(`${where}: duplicate key ${key}`);
    seenKeys.add(key);
    if (!/^[A-Za-z][A-Za-z0-9]*(\.[A-Za-z0-9_-]+)+$/.test(key)) {
      problems.push(`${where}: key is not a dotted translation path: ${key}`);
    }
    if (defined.has(key)) problems.push(`${where}: key already defined in ${defined.get(key)}`);
    defined.set(key, where);
    if (values.size === 0) {
      problems.push(`${where}: bare key ${key} has no translations`);
      key = null;
      values = new Map();
      return;
    }
    for (const language of LANGUAGES) {
      if (!values.has(language)) {
        problems.push(`${where}: ${key} is missing ${language}`);
      }
    }
    for (const language of values.keys()) {
      if (!LANGUAGES.includes(language)) {
        problems.push(`${where}: ${key} has unknown language ${language}`);
      }
    }
    const base = placeholderSet(values.get("en") ?? values.get("zh-CN") ?? "");
    for (const [language, value] of values) {
      if (value.trim() === "") {
        problems.push(`${where}: ${key} ${language} is empty (bare key)`);
      } else if (value === key || value.endsWith(`.${key.split(".").at(-1)}`)) {
        problems.push(`${where}: ${key} ${language} is an untranslated key path: ${value}`);
      }
      const got = placeholderSet(value);
      if (got !== base) {
        problems.push(
          `${where}: ${key} ${language} placeholders [${got}] differ from [${base}]`,
        );
      }
    }
    // Each language's line must have been read once; duplicates overwrite in the Map.
    key = null;
    values = new Map();
  };

  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    const lineNo = index + 1;
    if (!line.trim() || line.trimStart().startsWith("#") || line.startsWith("_version:")) {
      if (key !== null && line.trim() !== "") {
        // A comment or blank line ends an entry only if no indented values follow.
        if (!line.trimStart().startsWith("#")) flush(lineNo - 1);
      }
      continue;
    }
    if (!line.startsWith(" ")) {
      flush(lineNo - 1);
      const match = /^(?:"([^"]+)"|([A-Za-z0-9_.-]+)):\s*$/.exec(line);
      if (!match) {
        report(file, lineNo, `unexpected top-level line (bare key?): ${JSON.stringify(line)}`);
        key = null;
        continue;
      }
      key = match[1] ?? match[2];
      lineOfKey = lineNo;
      values = new Map();
      continue;
    }
    if (key === null) {
      report(file, lineNo, `translation without a key: ${JSON.stringify(line)}`);
      continue;
    }
    const match = /^ {2}([A-Za-z-]+):\s*"((?:\\.|[^"\\])*)"\s*$/.exec(line);
    if (!match) {
      report(file, lineNo, `not a quoted language value: ${JSON.stringify(line)}`);
      continue;
    }
    const [, language, raw] = match;
    let value;
    try {
      value = JSON.parse(`"${raw}"`);
    } catch {
      report(file, lineNo, `invalid string literal for ${key} ${language}`);
      continue;
    }
    if (values.has(language)) {
      report(file, lineNo, `${key} lists ${language} twice`);
    }
    values.set(language, value);
  }
  flush(lines.length);
}

/** `%{name}` placeholders of a translation, sorted and comma separated. */
function placeholderSet(text) {
  return [...String(text).matchAll(/%\{(\w+)\}/g)]
    .map((match) => match[1])
    .sort()
    .join(",");
}

function sourceFiles(dir) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    if (entry.startsWith(".") || entry === "node_modules") continue;
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) out.push(...sourceFiles(path));
    else if (/\.(tsx?|mjs)$/.test(entry) && !entry.endsWith(".d.ts")) out.push(path);
  }
  return out;
}

const used = new Map();
for (const path of sourceFiles(join(root, "app"))) {
  const text = readFileSync(path, "utf8");
  for (const match of text.matchAll(/\bt\(\s*["']([^"'`$]+)["']/g)) {
    const key = match[1];
    if (!used.has(key)) used.set(key, relative(root, path));
  }
}
for (const [key, source] of used) {
  if (!defined.has(key)) problems.push(`${source}: t("${key}") has no entry in locales/`);
}

if (problems.length > 0) {
  console.error(`locales: ${problems.length} problem(s)`);
  for (const problem of problems) console.error(`  ${problem}`);
  process.exit(1);
}
console.log(
  `locales: ${files.length} files, ${keyCount} keys × ${LANGUAGES.length} languages, ` +
    `${used.size} literal t() keys resolved — ok`,
);
