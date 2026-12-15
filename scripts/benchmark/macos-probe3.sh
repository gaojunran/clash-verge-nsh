#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe3
node scripts/big-profile.mjs --nodes 3000 --out /tmp/probe3/big.yaml
cat > /tmp/probe3/capture.swift <<'EOF'
import CoreGraphics
import Foundation

let t0 = Date()
var mode = "none"
let cs = CGColorSpaceCreateDeviceRGB()
var images = 0
for i in 0..<30 {
  var image: CGImage?
  if #available(macOS 14.0, *) {
    // Try ScreenCaptureKit? skip
  }
  image = CGWindowListCreateImage(.infinite, .optionOnScreenOnly, kCGNullWindowID, [.bestResolution])
  if image == nil {
    image = CGDisplayCreateImage(CGMainDisplayID())
  }
  if let img = image {
    images += 1
    if images == 1 {
      print("image \(img.width)x\(img.height)")
    }
  }
}
let dt = Date().timeIntervalSince(t0)
print("captured \(images)/30 in \(dt)s (\(Double(images)/dt) fps)")
EOF
echo "== compile capture =="
swiftc /tmp/probe3/capture.swift -o /tmp/probe3/capture 2>&1 | head -20
if [ -x /tmp/probe3/capture ]; then /tmp/probe3/capture 2>&1; fi
cat > /tmp/probe3/input.swift <<'EOF'
import CoreGraphics
import Foundation

let args = CommandLine.arguments
func num(_ i: Int) -> Double { Double(args[i]) ?? 0 }
let cmd = args[1]
if cmd == "scroll" {
  let x = num(2), y = num(3), dy = Int32(args[4]) ?? 0, count = Int(args[5]) ?? 1
  CGWarpMouseCursorPosition(CGPoint(x: x, y: y))
  let move = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)
  move?.post(tap: .cghidEventTap)
  usleep(100_000)
  for _ in 0..<count {
    let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: dy, wheel2: 0, wheel3: 0)
    e?.post(tap: .cghidEventTap)
    usleep(16_667)
  }
} else if cmd == "click" {
  let x = num(2), y = num(3)
  CGWarpMouseCursorPosition(CGPoint(x: x, y: y))
  usleep(80_000)
  let down = CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)
  let up = CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)
  down?.post(tap: .cghidEventTap)
  usleep(60_000)
  up?.post(tap: .cghidEventTap)
}
EOF
swiftc /tmp/probe3/input.swift -o /tmp/probe3/input 2>&1 | head -20
ls -l /tmp/probe3/input 2>&1

WKDIR=/tmp/probe3
curl -fsSL --retry 3 -o "$WKDIR/upstream.dmg" https://github.com/clash-verge-rev/clash-verge-rev/releases/download/v2.6.0/Clash.Verge_2.6.0_aarch64.dmg
hdiutil attach -nobrowse -quiet -mountpoint "$WKDIR/mnt" "$WKDIR/upstream.dmg"
rm -rf "/Applications/Clash Verge.app"
cp -R "$WKDIR/mnt/Clash Verge.app" "/Applications/Clash Verge.app"
hdiutil detach -quiet "$WKDIR/mnt"
xattr -dr com.apple.quarantine "/Applications/Clash Verge.app" 2>/dev/null || true

UP="$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-rev"
rm -rf "$UP"
echo "== upstream fresh launch to create templates =="
open "/Applications/Clash Verge.app"
sleep 6
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" || true
sleep 1
pkill -f "verge-mihomo" || true
pkill -f "com.apple.WebKit" || true
sleep 1
cat "$UP/verge.yaml" | head -80
echo "---- profiles.yaml"
cat "$UP/profiles.yaml"

mkdir -p "$UP/profiles"
cp "$WKDIR/big.yaml" "$UP/profiles/Lbench00001.yaml"
cat > "$UP/profiles/Merge.yaml" <<'EOF'
# Profile Enhancement Merge Template for Clash Verge

profile:
  store-selected: true
EOF
cat > "$UP/profiles/Script.js" <<'EOF'
// Define main function (script entry)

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
grep -n "start_page\|language" "$UP/verge.yaml"
echo "== upstream launch proxies =="
open "/Applications/Clash Verge.app"
sleep 10
tail -40 "$UP/logs/latest.log" | cut -c1-250
echo "== upstream ps =="
ps -axo pid,ppid,rss,comm,args | grep -iE "clash-verge|Clash Verge|WebKit|verge-mihomo" | grep -v grep | cut -c1-500
echo "== upstream core version =="
curl -s --unix-socket /var/folders/jn/h2s6tv791h76hrvb66f711gm0000gn/T/verge-mihomo.sock http://localhost/version 2>&1 | head -c 300; echo
ls -l /var/folders/jn/h2s6tv791h76hrvb66f711gm0000gn/T/verge-mihomo.sock 2>&1
echo "== upstream AX proxies =="
cat > "$WKDIR/ax.applescript" <<'EOF'
on run argv
  set procName to item 1 of argv
  tell application "System Events"
    tell (first process whose name contains procName)
      set elems to entire contents of window 1
      set out to {}
      repeat with e in elems
        try
          set n to name of e
          set r to role of e
          set p to position of e
          if n is not missing value and (n contains "Proxies" or n contains "Select" or n contains "Node-") then
            set end of out to (r & "|" & n & "|" & (item 1 of p) & "," & (item 2 of p))
          end if
        end try
      end repeat
      return out
    end tell
  end tell
end run
EOF
osascript "$WKDIR/ax.applescript" "Clash Verge" 2>&1 | head -20
screencapture -x "$WKDIR/upstream-proxies.png"
echo "== upstream click Select =="
osascript -e 'tell application "System Events"
set targetProc to first process whose name contains "Clash Verge"
tell targetProc
  set elems to entire contents of window 1
  repeat with e in elems
    try
      if (name of e) is "Select" then
        set p to position of e
        click at p
        return "clicked " & (item 1 of p) & "," & (item 2 of p)
      end if
    end try
  end repeat
  return "not found"
end tell
end tell' 2>&1
sleep 2
screencapture -x "$WKDIR/upstream-proxies-open.png"
osascript "$WKDIR/ax.applescript" "Clash Verge" 2>&1 | head -20
echo "== upstream scroll test =="
/tmp/probe3/input scroll 600 400 -30 60 2>&1
sleep 1
screencapture -x "$WKDIR/upstream-proxies-scrolled.png"
osascript "$WKDIR/ax.applescript" "Clash Verge" 2>&1 | head -20
echo "== quit upstream =="
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" || true
sleep 1
pkill -f "verge-mihomo" || true
pkill -f "com.apple.WebKit" || true
sleep 1

echo "== ours =="
curl -fsSL --retry 3 -o "$WKDIR/ours.tar.gz" https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p "$WKDIR/ours"
tar -xzf "$WKDIR/ours.tar.gz" -C "$WKDIR/ours"
rm -rf "/Applications/Clash Verge.app"
cp -R "$WKDIR/ours/Clash Verge.app" "/Applications/Clash Verge.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge.app" 2>/dev/null || true
NS="$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh"
rm -rf "$NS"
echo "== ours fresh launch to create templates =="
open "/Applications/Clash Verge.app"
sleep 4
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1
mkdir -p "$NS/profiles"
cp "$WKDIR/big.yaml" "$NS/profiles/Lbench00001.yaml"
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
echo "== ours launch profiles to render =="
open "/Applications/Clash Verge.app"
sleep 5
ls -l "$NS/clash-verge.yaml" 2>&1
head -10 "$NS/clash-verge.yaml" 2>&1
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1
sed -i '' 's|^start_page:.*|start_page: /settings|' "$NS/verge.yaml"
echo "== ours launch settings + click Start =="
open "/Applications/Clash Verge.app"
sleep 3
screencapture -x "$WKDIR/ours-settings.png"
cat > "$WKDIR/oursax.applescript" <<'EOF'
on run argv
  set procName to item 1 of argv
  tell application "System Events"
    tell (first process whose name contains procName)
      set elems to entire contents of window 1
      set out to {}
      repeat with e in elems
        try
          set n to name of e
          set r to role of e
          set p to position of e
          if n is not missing value then
            set end of out to (r & "|" & n & "|" & (item 1 of p) & "," & (item 2 of p))
          end if
        end try
      end repeat
      return out
    end tell
  end tell
end run
EOF
osascript "$WKDIR/oursax.applescript" "Clash" 2>&1 | grep -iE "start|stop|settings|proxies|core" | head -30
osascript -e 'tell application "System Events"
set targetProc to first process whose name contains "Clash"
tell targetProc
  set elems to entire contents of window 1
  repeat with e in elems
    try
      if (name of e) is "Start" then
        set p to position of e
        click at p
        return "clicked " & (item 1 of p) & "," & (item 2 of p)
      end if
    end try
  end repeat
  return "not found"
end tell
end tell' 2>&1
sleep 3
ls -l "$NS/verge-mihomo.sock" 2>&1
curl -s --unix-socket "$NS/verge-mihomo.sock" http://localhost/version 2>&1 | head -c 300; echo
echo "== ours launch proxies =="
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1
pkill -f "verge-mihomo" || true
sleep 1
# core stops when app exits? check
sed -i '' 's|^start_page:.*|start_page: /proxies|' "$NS/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 3
screencapture -x "$WKDIR/ours-proxies.png"
osascript "$WKDIR/oursax.applescript" "Clash" 2>&1 | grep -iE "Select|Node-|Proxies" | head -20
echo "== ours click Select =="
osascript -e 'tell application "System Events"
set targetProc to first process whose name contains "Clash"
tell targetProc
  set elems to entire contents of window 1
  repeat with e in elems
    try
      if (name of e) is "Select" then
        set p to position of e
        click at p
        return "clicked " & (item 1 of p) & "," & (item 2 of p)
      end if
    end try
  end repeat
  return "not found"
end tell
end tell' 2>&1
sleep 2
screencapture -x "$WKDIR/ours-proxies-open.png"
osascript "$WKDIR/oursax.applescript" "Clash" 2>&1 | grep -iE "Select|Node-" | head -20
echo "== ours scroll test =="
/tmp/probe3/input scroll 600 400 -30 60 2>&1
sleep 1
screencapture -x "$WKDIR/ours-proxies-scrolled.png"
osascript "$WKDIR/oursax.applescript" "Clash" 2>&1 | grep -iE "Select|Node-" | head -20
echo "== end =="
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
pkill -f "verge-mihomo" || true
