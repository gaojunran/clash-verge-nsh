#!/usr/bin/env bash
# Renders the app's real UI and writes PNGs to .tmp/shots/:
#
#   scripts/screenshot.sh [--no-build] [--out PATH] [--size 1100x720]
#                         [--scheme light|dark] [--wait EXPRESSION] [--click SELECTOR]...
#                         [--scroll PX]
#
# This machine has no GTK 4 (see docs/screenshots.md), so the app is rendered by
# NSH's web backend — the same TSX, engine and layout, in Chromium — and not by
# the GTK desktop host. `nsh package --target web` builds the bundle, a static
# server serves it, and `scripts/shoot.mjs` takes the picture once the app has
# drawn. Everything started here is stopped again, with a hard timeout.
set -euo pipefail
cd "$(dirname "$0")/.."

out=.tmp/shots/shell.png
size=1100x720
build=1
shoot_args=()

while (($#)); do
  case $1 in
    --no-build) build=0 ;;
    --out) out=$2; shift ;;
    --size) size=$2; shift ;;
    --scheme | --wait | --click | --scroll) shoot_args+=("$1" "$2"); shift ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

# `mise` supplies node and nsh when they are not on PATH already.
if command -v nsh >/dev/null; then NSH=(nsh); else NSH=(mise exec -- nsh); fi
if command -v node >/dev/null; then NODE=(node); else NODE=(mise exec -- node); fi

if ((build)); then
  # `nsh package --target web` builds the app's Rust crate for wasm32: the C
  # code among the dependencies needs a clang that targets WebAssembly, and
  # cargo takes the git dependencies with git itself (libgit2's fetch fails here).
  # cargo 1.100 rejects the `1` older releases took for these truthy flags.
  export CC_wasm32_unknown_unknown=clang AR_wasm32_unknown_unknown=llvm-ar
  export CARGO_NET_GIT_FETCH_WITH_CLI=true
  clang_dir=$(mise where conda:clang 2>/dev/null || true)
  tools_dir=$(mise where conda:llvm-tools 2>/dev/null || true)
  if [[ -d $clang_dir/bin ]]; then
    PATH="${tools_dir:+$tools_dir/bin:}$clang_dir/bin:$PATH"
    export PATH
  fi
  # A fresh clone has no WebAssembly target in its toolchain yet.
  if ! rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown; then
    if command -v rustup >/dev/null; then rustup target add wasm32-unknown-unknown; else mise exec -- rustup target add wasm32-unknown-unknown; fi
  fi
  "${NSH[@]}" package --target web
fi

bundle=".nsh/out/Clash Verge"
[[ -f $bundle/index.html ]] || { echo "no web bundle in $bundle: run without --no-build" >&2; exit 1; }

mkdir -p "$(dirname "$out")"
log=$(mktemp)
# The server answers on a port the OS picks, and ends with this script whatever
# happens (the timeout is the backstop for a kill that never arrives).
timeout 600 "${NODE[@]}" scripts/serve-web.mjs "$bundle" 0 >"$log" 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; rm -f "$log"' EXIT

for _ in $(seq 100); do
  port=$(sed -n 's|.*127\.0\.0\.1:\([0-9]*\)$|\1|p' "$log")
  [[ -n $port ]] && break
  kill -0 $server 2>/dev/null || { cat "$log" >&2; exit 1; }
  sleep 0.1
done
[[ -n ${port:-} ]] || { echo "the server did not start" >&2; cat "$log" >&2; exit 1; }

"${NODE[@]}" scripts/shoot.mjs "http://127.0.0.1:$port/" "$out" --size "$size" ${shoot_args[@]+"${shoot_args[@]}"}
