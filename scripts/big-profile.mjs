// Writes a synthetic profile with many nodes for performance checks; the file is
// generated under .tmp/ and never committed.
//
//   node scripts/big-profile.mjs [--nodes 3000] [--out .tmp/big-profile.yaml]
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";

const args = process.argv.slice(2);
const value = (flag, fallback) => {
  const at = args.indexOf(flag);
  return at >= 0 && args[at + 1] ? args[at + 1] : fallback;
};
const count = Number(value("--nodes", "3000"));
if (!Number.isInteger(count) || count < 2) {
  throw new Error("--nodes must be an integer of at least 2");
}
const out = resolve(value("--out", ".tmp/big-profile.yaml"));

const names = Array.from({ length: count }, (_, index) => `Node-${String(index + 1).padStart(4, "0")}`);
const lines = ["proxies:"];
for (let index = 0; index < names.length; index += 1) {
  lines.push(
    `  - {name: ${names[index]}, type: http, server: 127.0.0.1, port: ${20000 + (index % 5000)}}`,
  );
}
lines.push("proxy-groups:");
lines.push("  - name: Select");
lines.push("    type: select");
lines.push("    proxies:");
for (const name of names) lines.push(`      - ${name}`);
lines.push("rules:");
lines.push("  - MATCH,Select");
lines.push("");

mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, lines.join("\n"));
console.log(`${out}: ${count} nodes (${Buffer.byteLength(lines.join("\n"))} bytes)`);
