#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe2
echo "== download upstream =="
curl -fsSL --retry 3 -o /tmp/probe2/upstream.dmg https://github.com/clash-verge-rev/clash-verge-rev/releases/download/v2.6.0/Clash.Verge_2.6.0_aarch64.dmg
hdiutil attach -nobrowse -quiet -mountpoint /tmp/probe2/mnt /tmp/probe2/upstream.dmg
rm -rf "/Applications/Clash Verge.app"
cp -R "/tmp/probe2/mnt/Clash Verge.app" "/Applications/Clash Verge.app"
hdiutil detach -quiet /tmp/probe2/mnt
xattr -dr com.apple.quarantine "/Applications/Clash Verge.app" 2>/dev/null || true
echo "== launch upstream from /Applications =="
open "/Applications/Clash Verge.app"
sleep 10
echo "== processes =="
ps -axo pid,ppid,rss,comm,args | grep -iE "clash-verge|Clash Verge|WebKit|verge-mihomo" | grep -v grep | cut -c1-400
echo "== footprint =="
for pid in $(pgrep -f "Clash Verge.app/Contents/MacOS/clash-verge"); do footprint -p "$pid" 2>&1 | grep -E "Footprint|TOTAL"; done
echo "== data dir =="
find "$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-rev" -maxdepth 2 2>/dev/null | head -50
echo "== logs =="
tail -80 "$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-rev/logs/latest.log" 2>/dev/null | cut -c1-300
echo "== windows via CX =="
cat > /tmp/probe2/win.swift <<'EOF'
import CoreGraphics
import Foundation
let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
if let list = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] {
  for w in list {
    let owner = w[kCGWindowOwnerName as String] as? String ?? ""
    let name = w[kCGWindowName as String] as? String ?? ""
    let layer = w[kCGWindowLayer as String] as? Int ?? -1
    let pid = w[kCGWindowOwnerPID as String] as? Int ?? -1
    let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    if owner.lowercased().contains("clash") {
      print("WIN owner=\(owner) name=\(name) layer=\(layer) pid=\(pid) bounds=\(bounds) id=\(w[kCGWindowNumber as String] ?? "")")
    }
  }
}
print("screen: \(CGDisplayBounds(CGMainDisplayID()))")
EOF
swiftc /tmp/probe2/win.swift -o /tmp/probe2/win 2>&1 | head -20
/tmp/probe2/win
echo "== System Events AX =="
osascript -e 'tell application "System Events"
set targetProc to first process whose name contains "Clash"
return {name of targetProc, (count of windows of targetProc), position of targetProc, frontmost of targetProc}
end tell' 2>&1
osascript -e 'tell application "System Events"
tell (first process whose name contains "Clash")
get {name, role, description} of every UI element of window 1
end tell
end tell' 2>&1 | head -5
echo "== screencapture timing =="
/usr/bin/time -p sh -c 'for i in 1 2 3 4 5; do screencapture -x /tmp/probe2/shot$i.png; done' 2>&1
ls -l /tmp/probe2/shot*.png
echo "== try click =="
osascript -e 'tell application "System Events" to click at {1000, 600}' 2>&1
sleep 1
echo "== data files after =="
find "$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-rev" -maxdepth 2 -type f 2>/dev/null | head -40
echo "== quit upstream =="
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/clash-verge" 2>&1
sleep 1
pkill -f "verge-mihomo" 2>&1
pkill -f "com.apple.WebKit" 2>&1
sleep 1
echo "== download ours =="
curl -fsSL --retry 3 -o /tmp/probe2/ours.tar.gz https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p /tmp/probe2/ours
tar -xzf /tmp/probe2/ours.tar.gz -C /tmp/probe2/ours
rm -rf "/Applications/Clash Verge.app"
cp -R "/tmp/probe2/ours/Clash Verge.app" "/Applications/Clash Verge.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge.app" 2>/dev/null || true
open "/Applications/Clash Verge.app"
sleep 4
echo "== ours processes =="
ps -axo pid,ppid,rss,comm,args | grep -iE "ClashVerge|clash-verge|verge-mihomo" | grep -v grep | cut -c1-300
echo "== ours data dir =="
find "$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh" -maxdepth 2 2>/dev/null | head -40
echo "== ours AX =="
osascript -e 'tell application "System Events"
tell (first process whose name contains "Clash")
get name of every UI element of window 1
end tell
end tell' 2>&1 | head -5
/tmp/probe2/win
echo "== quit ours =="
pkill -f "/Applications/Clash Verge.app/Contents/MacOS/ClashVerge" 2>&1
pkill -f "verge-mihomo" 2>&1
echo "== done =="
