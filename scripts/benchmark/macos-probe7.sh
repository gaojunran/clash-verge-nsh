#!/usr/bin/env bash
set -u
WKDIR=/tmp/probe7
mkdir -p "$WKDIR"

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
  set needle to item 2 of argv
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
          set outLine to (r & "|" & n & "|" & d & "|" & v)
          if needle is "" or outLine contains needle then
            set p to position of e
            set sz to size of e
            set outLine to outLine & "|" & (item 1 of p) & "," & (item 2 of p) & "|" & (item 1 of sz) & "x" & (item 2 of sz)
            if (count of out) < 80 then set end of out to outLine
          end if
        end try
      end repeat
      set AppleScript's text item delimiters to linefeed
      return out as text
    end tell
  end tell
end run
EOF

cat > "$WKDIR/axpress.applescript" <<'EOF'
on run argv
  set pidv to (item 1 of argv) as integer
  set needle to item 2 of argv
  tell application "System Events"
    tell (first process whose unix id is pidv)
      set elems to entire contents of window 1
      repeat with e in elems
        try
          set r to role of e
          set n to ""
          set d to ""
          try
            if name of e is not missing value then set n to name of e as text
          end try
          try
            if description of e is not missing value then set d to description of e as text
          end try
          if (r is "AXButton" or r is "AXStaticText" or r is "AXLink") and (n is needle or d is needle) then
            set p to position of e
            set sz to size of e
            set outLine to (r & "|" & n & "|" & d & "|" & (item 1 of p) & "," & (item 2 of p) & "|" & (item 1 of sz) & "x" & (item 2 of sz))
            try
              perform action "AXPress" of e
              return "pressed|" & outLine
            on error errMsg
              return "pressfail:" & errMsg & "|" & outLine
            end try
          end if
        end try
      end repeat
      return "NOTFOUND"
    end tell
  end tell
end run
EOF

cat > "$WKDIR/streamhash.swift" <<'EOF'
import ScreenCaptureKit
import CoreMedia
import CoreGraphics
import Foundation

class Output: NSObject, SCStreamOutput {
  let t0 = Date()
  var hashes: [String] = []
  var frames = 0
  var complete = 0
  func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
    guard type == .screen, sb.isValid else { return }
    frames += 1
    if let attachments = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
       let raw = attachments.first?[.status] as? Int,
       SCFrameStatus(rawValue: raw) == .complete {
      complete += 1
      let ts = Date().timeIntervalSince1970
      guard let pb = CMSampleBufferGetImageBuffer(sb) else { return }
      CVPixelBufferLockBaseAddress(pb, .readOnly)
      let w = CVPixelBufferGetWidth(pb), h = CVPixelBufferGetHeight(pb)
      let rowBytes = CVPixelBufferGetBytesPerRow(pb)
      if let base = CVPixelBufferGetBaseAddress(pb)?.assumingMemoryBound(to: UInt8.self) {
        var hash: UInt64 = 1469598103934665603
        for y in stride(from: 0, to: h, by: 8) {
          let row = base + y * rowBytes
          for x in stride(from: 0, to: w * 4, by: 64) {
            hash ^= UInt64(row[x])
            hash &*= 1099511628211
          }
        }
        hashes.append(String(format: "%.6f %016llx", ts, hash))
      }
      CVPixelBufferUnlockBaseAddress(pb, .readOnly)
    }
  }
}

let args = CommandLine.arguments
let duration = args.count > 1 ? Double(args[1]) ?? 2.0 : 2.0
let sem = DispatchSemaphore(value: 0)
Task {
  do {
    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    guard let display = content.displays.first else { print("no display"); sem.signal(); return }
    let filter = SCContentFilter(display: display, excludingWindows: [])
    let cfg = SCStreamConfiguration()
    cfg.width = display.width
    cfg.height = display.height
    cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
    cfg.showsCursor = false
    cfg.queueDepth = 6
    let out = Output()
    let stream = SCStream(filter: filter, configuration: cfg, delegate: nil)
    try stream.addStreamOutput(out, type: .screen, sampleHandlerQueue: DispatchQueue(label: "capture"))
    try await stream.startCapture()
    try await Task.sleep(nanoseconds: UInt64(duration * 1_000_000_000))
    try await stream.stopCapture()
    print("frames=\(out.frames) complete=\(out.complete)")
    for line in out.hashes { print(line) }
  } catch {
    print("stream error: \(error)")
  }
  sem.signal()
}
sem.wait()
EOF
echo "== compile streamhash =="
swiftc "$WKDIR/streamhash.swift" -o "$WKDIR/streamhash" 2>&1 | head -20
if [ -x "$WKDIR/streamhash" ]; then "$WKDIR/streamhash" 1.0 2>&1 | head -30; fi

node scripts/big-profile.mjs --nodes 3000 --out "$WKDIR/big.yaml"

seed_home() {
  local home="$1"
  mkdir -p "$home/profiles"
  cp "$WKDIR/big.yaml" "$home/profiles/Lbench00001.yaml"
  cat > "$home/profiles/Merge.yaml" <<'EOF'
profile:
  store-selected: true
EOF
  cat > "$home/profiles/Script.js" <<'EOF'
function main(config, profileName) {
  return config;
}
EOF
  cat > "$home/profiles.yaml" <<'EOF'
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
}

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
seed_home "$UP"
sed -i '' 's|^start_page:.*|start_page: /proxies|' "$UP/verge.yaml"
sed -i '' 's|^language:.*|language: en|' "$UP/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 8
UPID=$(pgrep -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" | head -1)
echo "upstream pid=$UPID"
echo "--- upstream AX relevant ---"
osascript "$WKDIR/axdump.applescript" "$UPID" "" 2>&1 | grep -iE "select|proxies|node-|proxy groups|AXButton" | head -40
echo "--- upstream AX press Select ---"
osascript "$WKDIR/axpress.applescript" "$UPID" "Select" 2>&1
sleep 2
echo "--- upstream after press ---"
osascript "$WKDIR/axdump.applescript" "$UPID" "Node-" 2>&1 | head -8
screencapture -x "$WKDIR/upstream-open.png"
echo "--- upstream scroll ---"
"$WKDIR/input" scroll 600 400 -40 40
sleep 1
screencapture -x "$WKDIR/upstream-scrolled.png"
osascript "$WKDIR/axdump.applescript" "$UPID" "Node-" 2>&1 | head -5
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" || true
sleep 1; pkill -f "verge-mihomo" || true; pkill -f "com.apple.WebKit" || true; sleep 1

echo "== ours renamed path =="
curl -fsSL --retry 3 -o "$WKDIR/ours.tar.gz" https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p "$WKDIR/ours"
tar -xzf "$WKDIR/ours.tar.gz" -C "$WKDIR/ours"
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
sed -i '' 's|^start_page:.*|start_page: /profiles|' "$NS/verge.yaml"
sed -i '' 's|^language:.*|language: en|' "$NS/verge.yaml"
open "/Applications/Clash Verge NSH.app"
sleep 4
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
sleep 1
sed -i '' 's|^start_page:.*|start_page: /settings|' "$NS/verge.yaml"
open "/Applications/Clash Verge NSH.app"
sleep 3
NSID=$(pgrep -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" | head -1)
echo "ours pid=$NSID"
"$WKDIR/input" scroll 500 400 -100 12
sleep 1
echo "--- ours AX press Start ---"
osascript "$WKDIR/axpress.applescript" "$NSID" "Start" 2>&1
sleep 3
ls -l "$NS/verge-mihomo.sock" 2>&1
curl -s --unix-socket "$NS/verge-mihomo.sock" http://localhost/version 2>&1 | head -c 200; echo
echo "--- ours AX press Proxies ---"
osascript "$WKDIR/axpress.applescript" "$NSID" "Proxies" 2>&1
sleep 2
screencapture -x "$WKDIR/ours-proxies-loaded.png"
echo "--- ours AX dump proxied ---"
osascript "$WKDIR/axdump.applescript" "$NSID" "" 2>&1 | grep -iE "select|node-|proxies|AXButton" | head -40
echo "--- ours click group header coord ---"
"$WKDIR/input" click 500 152
sleep 2
screencapture -x "$WKDIR/ours-proxies-open.png"
osascript "$WKDIR/axdump.applescript" "$NSID" "Node-" 2>&1 | head -5
echo "--- ours scroll ---"
"$WKDIR/input" scroll 700 400 -40 40
sleep 1
screencapture -x "$WKDIR/ours-proxies-scrolled.png"
osascript "$WKDIR/axdump.applescript" "$NSID" "Node-" 2>&1 | head -5
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
sleep 1; pkill -f "verge-mihomo" || true
echo "== done =="
