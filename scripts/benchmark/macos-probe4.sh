#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe4
WKDIR=/tmp/probe4

cat > "$WKDIR/capture.swift" <<'EOF'
import ScreenCaptureKit
import CoreGraphics
import Foundation

let args = CommandLine.arguments
let count = args.count > 1 ? Int(args[1]) ?? 10 : 10
let sem = DispatchSemaphore(value: 0)
Task {
  do {
    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    guard let display = content.displays.first else {
      print("no display")
      sem.signal(); return
    }
    print("display \(display.width)x\(display.height) windows=\(content.windows.count)")
    let filter = SCContentFilter(display: display, excludingWindows: [])
    let config = SCStreamConfiguration()
    config.width = display.width
    config.height = display.height
    config.showsCursor = false
    config.minimumFrameInterval = CMTime(value: 1, timescale: 60)
    let t0 = Date()
    var ok = 0
    for _ in 0..<count {
      let img = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
      if img.width > 0 { ok += 1 }
    }
    let dt = Date().timeIntervalSince(t0)
    print("captured \(ok)/\(count) in \(dt)s fps=\(Double(ok)/dt)")
  } catch {
    print("capture error: \(error)")
  }
  sem.signal()
}
sem.wait()
EOF
echo "== compile capture =="
swiftc "$WKDIR/capture.swift" -o "$WKDIR/capture" 2>&1 | head -20
if [ -x "$WKDIR/capture" ]; then "$WKDIR/capture" 20 2>&1; fi

cat > "$WKDIR/input.swift" <<'EOF'
import CoreGraphics
import Foundation
let args = CommandLine.arguments
func num(_ i: Int) -> Double { Double(args[i]) ?? 0 }
let cmd = args[1]
if cmd == "scroll" {
  let x = num(2), y = num(3), dy = Int32(args[4]) ?? 0, count = Int(args[5]) ?? 1
  CGWarpMouseCursorPosition(CGPoint(x: x, y: y))
  CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap)
  usleep(100_000)
  for _ in 0..<count {
    CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: dy, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap)
    usleep(16_667)
  }
} else if cmd == "click" {
  let x = num(2), y = num(3)
  CGWarpMouseCursorPosition(CGPoint(x: x, y: y))
  usleep(80_000)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap)
  usleep(60_000)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap)
}
EOF
swiftc "$WKDIR/input.swift" -o "$WKDIR/input" 2>&1 | head -5

cat > "$WKDIR/axdump.applescript" <<'EOF'
on run argv
  set pidv to (item 1 of argv) as integer
  tell application "System Events"
    tell (first process whose unix id is pidv)
      set elems to entire contents of window 1
      set out to {}
      repeat with e in elems
        try
          set r to role of e
          set n to ""
          set d to ""
          set v to ""
          try
            if name of e is not missing value then set n to name of e as text
          end try
          try
            if description of e is not missing value then set d to description of e as text
          end try
          try
            if value of e is not missing value then set v to value of e as text
          end try
          if d is not "" or n is not "" or v is not "" then
            set p to position of e
            set sz to size of e
            set end of out to (r & "|" & n & "|" & d & "|" & v & "|" & (item 1 of p) & "," & (item 2 of p) & "|" & (item 1 of sz) & "x" & (item 2 of sz))
          end if
        end try
      end repeat
      return out
    end tell
  end tell
end run
EOF

cat > "$WKDIR/axclick.applescript" <<'EOF'
on run argv
  set pidv to (item 1 of argv) as integer
  set needle to item 2 of argv
  tell application "System Events"
    tell (first process whose unix id is pidv)
      set elems to entire contents of window 1
      repeat with e in elems
        try
          set r to role of e
          if r is "AXButton" or r is "AXStaticText" or r is "AXLink" then
            set n to ""
            set d to ""
            try
              if name of e is not missing value then set n to name of e as text
            end try
            try
              if description of e is not missing value then set d to description of e as text
            end try
            if n is needle or d is needle then
              set p to position of e
              set sz to size of e
              return (r & "|" & n & "|" & d & "|" & (item 1 of p) & "," & (item 2 of p) & "|" & (item 1 of sz) & "x" & (item 2 of sz))
            end if
          end if
        end try
      end repeat
      return "NOTFOUND"
    end tell
  end tell
end run
EOF

node scripts/big-profile.mjs --nodes 3000 --out "$WKDIR/big.yaml"

echo "== upstream =="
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
sleep 1; pkill -f "verge-mihomo" || true; pkill -f "com.apple.WebKit" || true; sleep 1
mkdir -p "$UP/profiles"
cp "$WKDIR/big.yaml" "$UP/profiles/Lbench00001.yaml"
cat > "$UP/profiles/Merge.yaml" <<'EOF'
profile:
  store-selected: true
EOF
cat > "$UP/profiles/Script.js" <<'EOF'
function main(config, profileName) {
  return config;
}
EOF
cat > "$UP/profiles.yaml" <<'EOF'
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
EOF
sed -i '' 's|^start_page:.*|start_page: /proxies|' "$UP/verge.yaml"
sed -i '' 's|^language:.*|language: en|' "$UP/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 8
UPID=$(pgrep -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" | head -1)
echo "upstream pid=$UPID"
osascript "$WKDIR/axdump.applescript" "$UPID" 2>&1 | tr ',' '\n' | grep -iE "Proxies|Select|Node-|Core|Global|Rule" | head -40
echo "== upstream click Select =="
osascript "$WKDIR/axclick.applescript" "$UPID" "Select" 2>&1
sleep 2
echo "== upstream after click =="
osascript "$WKDIR/axdump.applescript" "$UPID" 2>&1 | tr ',' '\n' | grep -iE "Node-0" | head -10
screencapture -x "$WKDIR/upstream-proxies.png"
echo "== upstream scroll =="
"$WKDIR/input" scroll 600 400 -40 40
sleep 1
osascript "$WKDIR/axdump.applescript" "$UPID" 2>&1 | tr ',' '\n' | grep -iE "Node-0" | head -10
screencapture -x "$WKDIR/upstream-proxies-scrolled.png"
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" || true
sleep 1; pkill -f "verge-mihomo" || true; pkill -f "com.apple.WebKit" || true; sleep 1

echo "== ours =="
curl -fsSL --retry 3 -o "$WKDIR/ours.tar.gz" https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p "$WKDIR/ours"
tar -xzf "$WKDIR/ours.tar.gz" -C "$WKDIR/ours"
rm -rf "/Applications/Clash Verge.app"
cp -R "$WKDIR/ours/Clash Verge.app" "/Applications/Clash Verge.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge.app" 2>/dev/null || true
NS="$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh"
rm -rf "$NS"
open "/Applications/Clash Verge.app"
sleep 4
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1
mkdir -p "$NS/profiles"
cp "$WKDIR/big.yaml" "$NS/profiles/Lbench00001.yaml"
cat > "$NS/profiles/Merge.yaml" <<'EOF'
profile:
  store-selected: true
EOF
cat > "$NS/profiles/Script.js" <<'EOF'
function main(config, profileName) {
  return config;
}
EOF
cat > "$NS/profiles.yaml" <<'EOF'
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
EOF
sed -i '' 's|^start_page:.*|start_page: /profiles|' "$NS/verge.yaml"
sed -i '' 's|^language:.*|language: en|' "$NS/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 4
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1
sed -i '' 's|^start_page:.*|start_page: /settings|' "$NS/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 3
NSID=$(pgrep -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" | head -1)
echo "ours pid=$NSID"
osascript "$WKDIR/axdump.applescript" "$NSID" 2>&1 | tr ',' '\n' | grep -iE "AXButton|Start|Stop|Restart" | head -40
echo "== ours click Start =="
osascript "$WKDIR/axclick.applescript" "$NSID" "Start" 2>&1
sleep 2
echo "== ours find Start pos =="
STARTLINE=$(osascript "$WKDIR/axclick.applescript" "$NSID" "Start" 2>&1)
echo "$STARTLINE"
if [ "$STARTLINE" != "NOTFOUND" ]; then
  POS=$(echo "$STARTLINE" | awk -F'|' '{print $4}')
  SZ=$(echo "$STARTLINE" | awk -F'|' '{print $5}')
  CX=$(echo "$POS" | awk -F, '{print $1 + $NF/2}')
  # compute center from pos and size
  PX=$(echo "$POS" | awk -F, '{print $1}')
  PY=$(echo "$POS" | awk -F, '{print $2}')
  W=$(echo "$SZ" | awk -F'x' '{print $1}')
  H=$(echo "$SZ" | awk -F'x' '{print $2}')
  CX=$(python3 -c "print($PX + $W/2)")
  CY=$(python3 -c "print($PY + $H/2)")
  echo "click at $CX,$CY"
  "$WKDIR/input" click "$CX" "$CY"
  sleep 2
fi
ls -l "$NS/verge-mihomo.sock" 2>&1
curl -s --unix-socket "$NS/verge-mihomo.sock" http://localhost/version 2>&1 | head -c 200; echo
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1; pkill -f "verge-mihomo" || true; sleep 1
sed -i '' 's|^start_page:.*|start_page: /proxies|' "$NS/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 3
NSID=$(pgrep -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" | head -1)
echo "== ours proxies AX =="
osascript "$WKDIR/axdump.applescript" "$NSID" 2>&1 | tr ',' '\n' | grep -iE "Select|Node-|Proxies|Core" | head -30
echo "== ours click Select =="
osascript "$WKDIR/axclick.applescript" "$NSID" "Select" 2>&1
sleep 2
osascript "$WKDIR/axdump.applescript" "$NSID" 2>&1 | tr ',' '\n' | grep -iE "Node-0" | head -10
screencapture -x "$WKDIR/ours-proxies.png"
echo "== ours scroll =="
"$WKDIR/input" scroll 700 400 -40 40
sleep 1
osascript "$WKDIR/axdump.applescript" "$NSID" 2>&1 | tr ',' '\n' | grep -iE "Node-0" | head -10
screencapture -x "$WKDIR/ours-proxies-scrolled.png"
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
pkill -f "verge-mihomo" || true
echo "== done =="
