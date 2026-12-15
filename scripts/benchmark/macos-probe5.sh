#!/usr/bin/env bash
set -u
WKDIR=/tmp/probe5
mkdir -p "$WKDIR"

cat > "$WKDIR/ax.swift" <<'EOF'
import ApplicationServices
import CoreGraphics
import Foundation

func attr(_ el: AXUIElement, _ name: String) -> AnyObject? {
  var value: AnyObject?
  let err = AXUIElementCopyAttributeValue(el, name as CFString, &value)
  return err == .success ? value : nil
}
func str(_ el: AXUIElement, _ name: String) -> String {
  guard let v = attr(el, name) else { return "" }
  if let s = v as? String { return s }
  if let n = v as? NSNumber { return n.stringValue }
  return ""
}
func point(_ el: AXUIElement, _ name: String) -> CGPoint? {
  guard let v = attr(el, name) else { return nil }
  var p = CGPoint.zero
  if AXValueGetValue(v as! AXValue, .cgPoint, &p) { return p }
  return nil
}
func size(_ el: AXUIElement) -> CGSize? {
  guard let v = attr(el, kAXSizeAttribute as String) else { return nil }
  var s = CGSize.zero
  if AXValueGetValue(v as! AXValue, .cgSize, &s) { return s }
  return nil
}
func role(_ el: AXUIElement) -> String { str(el, kAXRoleAttribute as String) }
func title(_ el: AXUIElement) -> String { str(el, kAXTitleAttribute as String) }
func desc(_ el: AXUIElement) -> String { str(el, kAXDescriptionAttribute as String) }
func value(_ el: AXUIElement) -> String { str(el, kAXValueAttribute as String) }
func identifier(_ el: AXUIElement) -> String { str(el, kAXIdentifierAttribute as String) }

func children(_ el: AXUIElement) -> [AXUIElement] {
  guard let v = attr(el, kAXChildrenAttribute as String) else { return [] }
  return v as? [AXUIElement] ?? []
}

var visited = Set<UInt>()
func traverse(_ el: AXUIElement, depth: Int, limit: Int, visit: (AXUIElement, Int) -> Bool) -> Bool {
  if depth > limit { return false }
  let hash = CFHash(el)
  if visited.contains(hash) { return false }
  visited.insert(hash)
  if !visit(el, depth) { return true }
  for child in children(el) {
    if traverse(child, depth: depth + 1, limit: limit, visit: visit) { return true }
  }
  return false
}

let args = CommandLine.arguments
let cmd = args[1]
let pid = pid_t(args[2])!
let app = AXUIElementCreateApplication(pid)

if cmd == "dump" {
  let needle = args.count > 3 ? args[3].lowercased() : ""
  AXUIElementSetMessagingTimeout(app, 5.0)
  _ = traverse(app, depth: 0, limit: 40) { el, _ in
    let r = role(el)
    let t = title(el)
    let d = desc(el)
    let v = value(el)
    let id = identifier(el)
    let line = "\(r)|\(t)|\(d)|\(v)|\(id)"
    if needle.isEmpty || line.lowercased().contains(needle) {
      let p = point(el, kAXPositionAttribute as String) ?? .zero
      let s = size(el) ?? .zero
      print("\(line)|\(Int(p.x)),\(Int(p.y))|\(Int(s.width))x\(Int(s.height))")
    }
    return false
  }
} else if cmd == "click" {
  let needle = args[3]
  AXUIElementSetMessagingTimeout(app, 5.0)
  var found: AXUIElement?
  _ = traverse(app, depth: 0, limit: 40) { el, _ in
    let r = role(el)
    let t = title(el)
    let d = desc(el)
    let v = value(el)
    if r == "AXButton" || r == "AXLink" || r == "AXStaticText" || r == "AXRadioButton" || r == "AXMenuItem" {
      if t == needle || d == needle || v == needle {
        found = el
        return true
      }
    }
    return false
  }
  guard let el = found else { print("NOTFOUND"); exit(0) }
  let r = role(el), t = title(el), d = desc(el), v = value(el)
  let p = point(el, kAXPositionAttribute as String) ?? .zero
  let s = size(el) ?? .zero
  var pressErr = AXUIElementPerformAction(el, kAXPressAction as CFString)
  print("found \(r)|\(t)|\(d)|\(v)|\(Int(p.x)),\(Int(p.y))|\(Int(s.width))x\(Int(s.height)) press=\(pressErr.rawValue)")
  if pressErr != .success && p.x != 0 {
    let pt = CGPoint(x: p.x + s.width / 2, y: p.y + s.height / 2)
    CGWarpMouseCursorPosition(pt)
    usleep(80_000)
    CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: pt, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(60_000)
    CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: pt, mouseButton: .left)?.post(tap: .cghidEventTap)
    print("fallback-click \(Int(pt.x)),\(Int(pt.y))")
  }
}
EOF
echo "== compile ax =="
swiftc "$WKDIR/ax.swift" -o "$WKDIR/ax" 2>&1 | head -20

cat > "$WKDIR/stream.swift" <<'EOF'
import ScreenCaptureKit
import CoreMedia
import CoreGraphics
import Foundation

class Output: NSObject, SCStreamOutput {
  var frames = 0
  var complete = 0
  var times: [Double] = []
  let t0 = Date()
  func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
    guard type == .screen, sb.isValid else { return }
    frames += 1
    if let attachments = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
       let raw = attachments.first?[.status] as? Int,
       SCFrameStatus(rawValue: raw) == .complete {
      complete += 1
      times.append(Date().timeIntervalSince(t0))
    }
  }
}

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
    // move cursor to force frames
    let mover = Thread {
      for i in 0..<120 {
        let x = 200 + (i % 200)
        let y = 300 + (i % 100)
        CGWarpMouseCursorPosition(CGPoint(x: x, y: y))
        usleep(16_000)
      }
    }
    mover.start()
    try await Task.sleep(nanoseconds: 2_500_000_000)
    try await stream.stopCapture()
    let intervals = zip(out.times.dropFirst(), out.times).map { $0 - $1 }
    let avg = intervals.isEmpty ? 0 : intervals.reduce(0, +) / Double(intervals.count)
    print("stream frames=\(out.frames) complete=\(out.complete) avgInterval=\(avg) fps=\(out.complete > 1 ? Double(out.complete - 1) / (out.times.last! - out.times.first!) : 0)")
  } catch {
    print("stream error: \(error)")
  }
  sem.signal()
}
sem.wait()
EOF
echo "== compile stream =="
swiftc "$WKDIR/stream.swift" -o "$WKDIR/stream" 2>&1 | head -30
if [ -x "$WKDIR/stream" ]; then "$WKDIR/stream" 2>&1; fi

cat > "$WKDIR/scroll.swift" <<'EOF'
import CoreGraphics
import Foundation
let args = CommandLine.arguments
let x = Double(args[1])!, y = Double(args[2])!, dy = Int32(args[3])!, count = Int(args[4])!
CGWarpMouseCursorPosition(CGPoint(x: x, y: y))
CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap)
usleep(100_000)
for _ in 0..<count {
  CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: dy, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap)
  usleep(16_667)
}
EOF
swiftc "$WKDIR/scroll.swift" -o "$WKDIR/scroll" 2>&1 | head -5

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
"$WKDIR/ax" dump "$UPID" "select" 2>&1 | head -30
echo "-- click Select via ax --"
"$WKDIR/ax" click "$UPID" "Select" 2>&1
sleep 2
screencapture -x "$WKDIR/upstream-open.png"
"$WKDIR/ax" dump "$UPID" "node-000" 2>&1 | head -10
echo "-- scroll --"
"$WKDIR/scroll" 600 400 -40 40
sleep 1
screencapture -x "$WKDIR/upstream-scrolled.png"
"$WKDIR/ax" dump "$UPID" "node-0" 2>&1 | grep -oE "Node-[0-9]+" | sort -u | head -10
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
seed_home "$NS"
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
echo "-- scroll settings --"
"$WKDIR/scroll" 500 400 -100 12
sleep 1
screencapture -x "$WKDIR/ours-settings-scrolled.png"
"$WKDIR/ax" dump "$NSID" "start" 2>&1 | head -20
"$WKDIR/ax" dump "$NSID" "core" 2>&1 | head -20
echo "-- click Start via ax --"
"$WKDIR/ax" click "$NSID" "Start" 2>&1
sleep 3
ls -l "$NS/verge-mihomo.sock" 2>&1
curl -s --unix-socket "$NS/verge-mihomo.sock" http://localhost/version 2>&1 | head -c 200; echo
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
sleep 1; pkill -f "verge-mihomo" || true; sleep 1
sed -i '' 's|^start_page:.*|start_page: /proxies|' "$NS/verge.yaml"
open "/Applications/Clash Verge.app"
sleep 3
NSID=$(pgrep -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" | head -1)
echo "-- ours proxies dump --"
"$WKDIR/ax" dump "$NSID" "select" 2>&1 | head -20
"$WKDIR/ax" click "$NSID" "Start" 2>&1 || true
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" || true
pkill -f "verge-mihomo" || true
echo "== done =="
