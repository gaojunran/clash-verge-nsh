#!/usr/bin/env node
// Builds and signs the release manifest for this app's updater, or verifies
// an existing manifest (`docs/p5-packaging.md` §3.6).
//
//   NSH_UPDATE_SIGNING_KEY="<base64 seed>" node scripts/update-manifest.mjs \
//     --version 0.2.0 --notes CHANGES.md --dist dist --out dist \
//     --base-url https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0
//   node scripts/update-manifest.mjs --verify [PUBLIC_KEY] [--out dist]
//
// Without positional artifact arguments the script picks every packaged file
// for the version from --dist (Linux tar.gz/AppImage/deb, macOS darwin-*.tar.gz,
// Windows windows-x86_64.zip). Explicit paths remain accepted:
//   ... --out dist dist/Clash-Verge-0.2.0-linux-x86_64.tar.gz dist/...AppImage ...
//
// The Ed25519 signing seed is read only from NSH_UPDATE_SIGNING_KEY; no key
// file is read or written in the repository. The signature uses the same
// framing as `nsh update-manifest` (`nsh-updater-manifest\0` + manifest bytes),
// so the Rust verifier and NSH tools accept the same key pair. The public key
// lives in one place: nsh.json `update.publicKey`.
import { createHash, createPrivateKey, createPublicKey, sign, verify } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const config = JSON.parse(readFileSync(join(root, "nsh.json"), "utf8"));
const context = Buffer.from("nsh-updater-manifest\0", "utf8");
const ed25519Pkcs8Prefix = Buffer.from("302e020100300506032b657004220420", "hex");
const ed25519SpkiPrefix = Buffer.from("302a300506032b6570032100", "hex");

const args = process.argv.slice(2);
const options = {};
const files = [];
let verifyKey;
let verifyOnly = false;
for (let index = 0; index < args.length; index += 1) {
  const arg = args[index];
  if (arg === "-h" || arg === "--help") {
    console.log(
      "usage: update-manifest.mjs [--version X] [--base-url URL] [--repo OWNER/REPO] " +
        "[--notes FILE] [--dist DIR] [--out DIR] [--platform KEY] [artifacts...]\n" +
        "       update-manifest.mjs --verify [PUBLIC_KEY] [--out DIR]",
    );
    process.exit(0);
  }
  if (arg === "--verify") {
    verifyOnly = true;
    const next = args[index + 1];
    if (next && !next.startsWith("--")) {
      verifyKey = next;
      index += 1;
    }
  } else if (arg.startsWith("--")) {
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

const outDir = resolve(options.out ?? "dist");
const manifestPath = join(outDir, "latest.json");
const signaturePath = join(outDir, "latest.json.sig");

function decodeKey(text, what) {
  const bytes = Buffer.from(String(text ?? "").trim(), "base64");
  if (bytes.length !== 32) {
    throw new Error(`${what} must decode to 32 bytes of base64, got ${bytes.length}`);
  }
  return bytes;
}

function verifyManifest(publicKeyText, manifest, signatureText) {
  const publicKey = createPublicKey({
    key: Buffer.concat([ed25519SpkiPrefix, decodeKey(publicKeyText, "public key")]),
    format: "der",
    type: "spki",
  });
  const signature = Buffer.from(String(signatureText ?? "").trim(), "base64");
  if (signature.length !== 64) {
    return false;
  }
  return verify(null, Buffer.concat([context, manifest]), publicKey, signature);
}

if (verifyOnly) {
  const key = verifyKey ?? config.update?.publicKey;
  if (!key) {
    throw new Error("--verify needs a public key argument or nsh.json update.publicKey");
  }
  if (!existsSync(manifestPath) || !existsSync(signaturePath)) {
    throw new Error(`missing ${manifestPath} or ${signaturePath}`);
  }
  const manifest = readFileSync(manifestPath);
  const signature = readFileSync(signaturePath, "utf8");
  if (!verifyManifest(key, manifest, signature)) {
    throw new Error(`signature verification failed for ${manifestPath}`);
  }
  console.log(`verified ${manifestPath} with public key ${key.trim()}`);
  process.exit(0);
}

const id = String(config.id ?? "").trim();
if (!id) {
  throw new Error("nsh.json has no id");
}
const version = options.version ?? config.version;
if (!version) {
  throw new Error("nsh.json has no version");
}
const repo = options.repo ?? "gaojunran/clash-verge-nsh";
const baseUrl = (
  options["base-url"] ?? `https://github.com/${repo}/releases/download/v${version}`
).replace(/\/+$/, "");
if (!baseUrl) {
  throw new Error("missing --base-url");
}
const notes = options.notes ? readFileSync(options.notes, "utf8") : "";

const seedText = process.env.NSH_UPDATE_SIGNING_KEY?.trim();
if (!seedText) {
  throw new Error("NSH_UPDATE_SIGNING_KEY must hold the base64 32-byte Ed25519 signing seed");
}
const seed = decodeKey(seedText, "NSH_UPDATE_SIGNING_KEY");
const privateKey = createPrivateKey({
  key: Buffer.concat([ed25519Pkcs8Prefix, seed]),
  format: "der",
  type: "pkcs8",
});
const publicKey = createPublicKey(privateKey)
  .export({ format: "der", type: "spki" })
  .subarray(-32)
  .toString("base64");
const configured = config.update?.publicKey?.trim();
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

const artifactDir = options.dist ?? "dist";
const candidates = [
  join(artifactDir, `Clash-Verge-${version}-linux-x86_64.tar.gz`),
  join(artifactDir, `Clash-Verge-${version}-x86_64.AppImage`),
  join(artifactDir, `clash-verge_${version}_amd64.deb`),
  join(artifactDir, `Clash-Verge-${version}-darwin-arm64.tar.gz`),
  join(artifactDir, `Clash-Verge-${version}-darwin-x86_64.tar.gz`),
  join(artifactDir, `Clash-Verge-${version}-windows-x86_64.zip`),
];
const artifacts =
  files.length > 0 ? files : candidates.filter((file) => existsSync(file));
if (artifacts.length === 0) {
  throw new Error(`no release artifacts found for ${version} in ${artifactDir}`);
}
const platformArchivePattern =
  /-(linux-x86_64|darwin-arm64|darwin-x86_64|windows-x86_64)\.(tar\.gz|zip)$/i;

function platformFromArtifact(file) {
  const match = basename(file).match(platformArchivePattern);
  if (!match) return null;
  const platform = match[1].toLowerCase();
  const extension = match[2].toLowerCase();
  if (platform.startsWith("windows") !== (extension === "zip")) {
    throw new Error(`platform ${platform} cannot use a .${extension} archive: ${file}`);
  }
  return platform;
}

const manifest = {
  id,
  version,
  ...(notes ? { notes } : {}),
  platforms: {},
  assets: {},
};
for (const file of artifacts) {
  if (!existsSync(file)) {
    throw new Error(`missing artifact ${file}`);
  }
  const lower = file.toLowerCase();
  if (lower.endsWith(".tar.gz") || lower.endsWith(".zip")) {
    const platform = platformFromArtifact(file) ?? options.platform;
    if (!platform) {
      throw new Error(
        `cannot tell the platform of ${file}; name it *-<platform>.tar.gz/.zip or pass --platform`,
      );
    }
    if (manifest.platforms[platform]) {
      throw new Error(`duplicate platform ${platform}: ${file}`);
    }
    manifest.platforms[platform] = asset(file);
  } else if (lower.endsWith(".appimage")) {
    if (manifest.assets.appimage) throw new Error(`duplicate appimage asset: ${file}`);
    manifest.assets.appimage = asset(file);
  } else if (lower.endsWith(".deb")) {
    if (manifest.assets.deb) throw new Error(`duplicate deb asset: ${file}`);
    manifest.assets.deb = asset(file);
  } else {
    throw new Error(`unknown update asset type: ${file}`);
  }
}
if (Object.keys(manifest.platforms).length === 0) {
  throw new Error("at least one platform archive (.tar.gz or .zip) is required");
}

mkdirSync(outDir, { recursive: true });
const bytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`);
const signature = sign(null, Buffer.concat([context, bytes]), privateKey).toString("base64");
if (!verifyManifest(publicKey, bytes, signature)) {
  throw new Error("self-check of the generated signature failed");
}
writeFileSync(manifestPath, bytes);
writeFileSync(signaturePath, `${signature}\n`);
console.log(`${manifestPath} (${bytes.length} bytes)`);
console.log(`${signaturePath} (${signature.length} bytes, key ${publicKey})`);
console.log(`signature verified with public key ${publicKey}`);
