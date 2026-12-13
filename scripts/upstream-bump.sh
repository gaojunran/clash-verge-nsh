#!/usr/bin/env bash
# Moves every upstream crate rev to `upstream/dev`'s HEAD, re-resolves and
# checks. Needs the upstream checkout (`../clash-verge-rev`) with an `upstream`
# remote; EXT is the extension's manifest, the only file that names the rev.
set -euo pipefail
cd "$(dirname "$0")/.."

UPSTREAM_DIR=${UPSTREAM_DIR:-../clash-verge-rev}
MANIFEST=ext/clash-verge-native/Cargo.toml

git -C "$UPSTREAM_DIR" fetch upstream --quiet
rev=$(git -C "$UPSTREAM_DIR" rev-parse upstream/dev)
echo "upstream/dev is $rev"

sed -i -E "s/clash-verge-rev(-crates)?\", rev = \"[0-9a-f]{40}\"/clash-verge-rev\1\", rev = \"$rev\"/g" "$MANIFEST"
grep -c "rev = \"$rev\"" "$MANIFEST"

cargo check --manifest-path "$MANIFEST" --all-targets
echo "✓ bumped to $rev: review the manifest and its Cargo.lock, then commit both"
