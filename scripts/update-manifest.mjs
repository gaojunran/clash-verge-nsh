#!/usr/bin/env node
// Builds and signs the release manifest for this app's updater
// (`docs/p5-packaging.md` §3.3, §3.6).
//
//   NSH_UPDATE_SIGNING_KEY="<base64 seed>" node scripts/update-manifest.mjs \
//     --version 0.2.0 --notes CHANGES.md \
//     --base-url https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0 \
//     --out dist \
//     dist/Clash-Verge-0.2.0-linux-x86_64.tar.gz \
//     dist/Clash-Verge-0.2.0-x86_64.AppImage \
//     dist/clash-verge_0.2.0_amd64.deb
//
// The Ed25519 signing seed is read only from NSH_UPDATE_SIGNING_KEY; no key
// file is read or written in the repository. The signature uses the same
// framing as `nsh update-manifest` (`nsh-updater-manifest\0` + manifest bytes),
// so the Rust verifier and NSH tools accept the same key pair.
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const config = JSON.parse(readFileSync(join(root, "nsh.json"), "utf8"));
const args = process.argv.slice(2);
const options = {};
const files = [];
for (let index = 0; index < args.length; index += 1) {
  const arg = args[index];
  if (arg.startsWith("--")) {
    const key = arg.slice(2);
    const value = args[index + 1];
    if (!value || value.startsWith("--")) {
      throw new Error(`missing value for ${arg}`);
    }
    options[key] = value;
    index += 1;
  } else {
    files.push(arg);
  }
}

const version = options.version ?? config.version;
const baseUrl = (options["base-url"] ?? "").replace(/\/+$/, "");
if (!version || !baseUrl) {
  throw new Error("usage: update-manifest.mjs --version X --base-url URL [--notes FILE] [--out DIR] <artifacts...>");
}
const notes = options.notes ? readFileSync(options.notes, "utf8") : "";

const seedText = process.env.NSH_UPDATE_SIGNING_KEY?.trim();
if (!seedText) {
  throw new Error("NSH_UPDATE_SIGNING_KEY must hold the base64 32-byte Ed25519 signing seed");
}
const seed = Buffer.from(seedText, "base64");
if (seed.length !== 32) {
  throw new Error("NSH_UPDATE_SIGNING_KEY must decode to 32 bytes");
}
// RFC 8410 PKCS#8 prefix for an Ed25519 private key followed by the raw seed.
const pkcs8 = Buffer.concat([
  Buffer.from("302e020100300506032b657004220420", "hex"),
  seed,
]);
const privateKey = createPrivateKey({ key: pkcs8, format: "der", type: "pkcs8" });
const publicKey = createPublicKey(privateKey)
  .export({ format: "der", type: "spki" })
  .subarray(-32)
  .toString("base64");
const configured = config.update?.publicKey;
if (configured && configured !== publicKey) {
  throw new Error(
    `signing key ${publicKey} does not match nsh.json update.publicKey ${configured}`,
  );
}

function asset(file) {
  const bytes = readFileSync(file);
  return {
    url: `${baseUrl}/${encodeURIComponent(basename(file))}`,
    sha256: createHash("sha256").update(bytes).digest("hex"),
    size: bytes.length,
  };
}

const manifest = {
  id: config.id,
  version,
  ...(notes ? { notes } : {}),
  platforms: {},
  assets: {},
};
for (const file of files) {
  const lower = file.toLowerCase();
  if (lower.endsWith(".tar.gz")) {
    manifest.platforms[options.platform ?? "linux-x86_64"] = asset(file);
  } else if (lower.endsWith(".appimage")) {
    manifest.assets.appimage = asset(file);
  } else if (lower.endsWith(".deb")) {
    manifest.assets.deb = asset(file);
  } else {
    throw new Error(`unknown update asset type: ${file}`);
  }
}
if (!manifest.platforms["linux-x86_64"]) {
  throw new Error("a .tar.gz update archive is required");
}

const out = options.out ?? "dist";
mkdirSync(out, { recursive: true });
const bytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`);
const framed = Buffer.concat([Buffer.from("nsh-updater-manifest\0"), bytes]);
const signature = sign(null, framed, privateKey).toString("base64");
const manifestPath = join(out, "latest.json");
writeFileSync(manifestPath, bytes);
writeFileSync(`${manifestPath}.sig`, `${signature}\n`);
console.log(`${manifestPath} (${bytes.length} bytes)`);
console.log(`${manifestPath}.sig (${signature.length} bytes, key ${publicKey})`);
