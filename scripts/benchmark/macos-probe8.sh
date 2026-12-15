#!/usr/bin/env bash
set -u
ROOT=$PWD
WKDIR=/tmp/probe8
mkdir -p "$WKDIR"
swiftc "$ROOT/scripts/benchmark/macos/benchctl.swift" -o "$WKDIR/benchctl" 2>&1 | head -20
DUMP="$ROOT/scripts/benchmark/macos/axdump.applescript"
PRESS="$ROOT/scripts/benchmark/macos/axpress.applescript"
"$WKDIR/benchctl" screens

node scripts/big-profile.mjs --nodes 3000 --out "$WKDIR/big.yaml"

seed_home() {
  local home="$1"
  mkdir -p "$home/profiles"
  cp "$WKDIR/big.yaml" "$home/profiles/Lbench00001.yaml"
  printf 'profile:\n  store-selected: true\n' > "$home/profiles/Merge.yaml"
  printf 'function main(config, profileName) { return config; }\n' > "$home/profiles/Script.js"
  cat > "$home/profiles.yaml" <<'YAML'
current: Lbench00001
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
YAML
}

echo "== setup upstream =="
curl -fsSL --retry 3 -o "$WKDIR/upstream.dmg" https://github.com/clash-verge-rev/clash-verge-rev/releases/download/v2.6.0/Clash.Verge_2.6.0_aarch64.dmg
hdiutil attach -nobrowse -quiet -mountpoint "$WKDIR/mnt" "$WKDIR/upstream.dmg"
rm -rf "/Applications/Clash Verge.app"
cp -R "$WKDIR/mnt/Clash Verge.app" "/Applications/Clash Verge.app"
hdiutil detach -quiet "$WKDIR/mnt"
xattr -dr com.apple.quarantine "/Applications/Clash Verge.app" 2>/dev/null || true
UP="$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-rev"
rm -rf "$UP"
open "/Applications/Clash Verge.app"
sleep 5
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" || true
sleep 1
seed_home "$UP"
sed -i '' 's|^start_page:.*|start_page: "/proxies"|' "$UP/verge.yaml" || true
sed -i '' 's|^language:.*|language: en|' "$UP/verge.yaml" || true
open "/Applications/Clash Verge.app"
sleep 8
UPID=$(pgrep -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" | head -1)
echo "upstream pid=$UPID"
echo "--- upstream AX all ---"
osascript "$DUMP" "$UPID" "" 90 2>&1 | grep -E "Select|Node-|Proxies|AXButton|AXStaticText" | head -45
echo "--- upstream press Select ---"
osascript "$PRESS" "$UPID" "Select" 2>&1
sleep 2
screencapture -x "$WKDIR/upstream-open1.png"
osascript "$DUMP" "$UPID" "Node-" 20 2>&1 | head -8
echo "--- upstream click window-relative ---"
"$WKDIR/benchctl" screens | grep "Clash Verge.app" | head -5
"$WKDIR/benchctl" click 500 162
sleep 2
screencapture -x "$WKDIR/upstream-open2.png"
osascript "$DUMP" "$UPID" "Node-" 20 2>&1 | head -8

echo "== setup ours =="
curl -fsSL --retry 3 -o "$WKDIR/ours.tar.gz" https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p "$WKDIR/ours"; tar -xzf "$WKDIR/ours.tar.gz" -C "$WKDIR/ours"
rm -rf "/Applications/Clash Verge NSH.app"
cp -R "$WKDIR/ours/Clash Verge.app" "/Applications/Clash Verge NSH.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge NSH.app" 2>/dev/null || true
NS="$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh"
rm -rf "$NS"
open "/Applications/Clash Verge NSH.app"
sleep 4
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
sleep 1
seed_home "$NS"
sed -i '' 's|^start_page:.*|start_page: "/profiles"|' "$NS/verge.yaml" || true
sed -i '' 's|^language:.*|language: en|' "$NS/verge.yaml" || true
open "/Applications/Clash Verge NSH.app"
sleep 4
NSID=$(pgrep -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" | head -1)
echo "ours pid=$NSID"
echo "--- ours profiles AX ---"
osascript "$DUMP" "$NSID" "" 120 2>&1 | grep -E "Generate|Profiles|Settings|Home|Proxies|AXButton" | head -50
echo "--- ours press Generate ---"
osascript "$PRESS" "$NSID" "Generate config" 2>&1
sleep 3
ls -l "$NS/clash-verge.yaml" 2>&1 | head -2
echo "--- ours press Settings ---"
osascript "$PRESS" "$NSID" "Settings" 2>&1
sleep 2
"$WKDIR/benchctl" scroll 500 400 -100 12
sleep 1
screencapture -x "$WKDIR/ours-settings-bottom.png"
echo "--- ours press Start ---"
osascript "$PRESS" "$NSID" "Start" 2>&1
sleep 3
ls -l "$NS/verge-mihomo.sock" 2>&1
curl -s --unix-socket "$NS/verge-mihomo.sock" http://localhost/version 2>&1 | head -c 200; echo
echo "--- ours press Proxies ---"
osascript "$PRESS" "$NSID" "Proxies" 2>&1
sleep 3
screencapture -x "$WKDIR/ours-proxies-loaded.png"
osascript "$DUMP" "$NSID" "" 120 2>&1 | grep -E "Select|Node-|Proxies|AXButton|AXStaticText" | head -45
"$WKDIR/benchctl" screens | grep -i "Clash" | head -8
echo "--- ours click header ---"
"$WKDIR/benchctl" click 500 152
sleep 2
screencapture -x "$WKDIR/ours-open.png"
osascript "$DUMP" "$NSID" "Node-" 20 2>&1 | head -8
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" || true
sleep 1
pkill -f "verge-mihomo" || true
echo "== done =="
