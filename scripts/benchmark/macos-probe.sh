#!/usr/bin/env bash
set -u
echo "== uname =="
uname -a
sw_vers
echo "== display =="
system_profiler SPDisplaysDataType 2>&1 | head -20
echo "== screencapture =="
screencapture -x /tmp/probe-shot.png 2>&1
ls -l /tmp/probe-shot.png 2>&1
echo "== osascript =="
osascript -e 'tell application "System Events" to get name of every process' 2>&1 | head -5
echo "== footprint/pgrep =="
footprint -p $$ 2>&1 | head -10
echo "== download upstream =="
mkdir -p /tmp/probe
curl -fsSL --retry 3 -o /tmp/probe/upstream.dmg https://github.com/clash-verge-rev/clash-verge-rev/releases/download/v2.6.0/Clash.Verge_2.6.0_aarch64.dmg
ls -l /tmp/probe/upstream.dmg
hdiutil attach -nobrowse -quiet -mountpoint /tmp/probe/mnt /tmp/probe/upstream.dmg
ls -la /tmp/probe/mnt
du -sh /tmp/probe/mnt/*.app
find /tmp/probe/mnt/*.app -maxdepth 4 -type f -size +5M -exec ls -lh {} \;
/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "/tmp/probe/mnt/Clash Verge.app/Contents/Info.plist"
echo "== launch upstream =="
open "/tmp/probe/mnt/Clash Verge.app" 2>&1
sleep 8
ps -axo pid,ppid,rss,comm,args | grep -iE "clash|webkit|WebContent|Networking|GPU" | grep -v grep | cut -c1-300
echo "== windows =="
osascript -e 'tell application "System Events" to get {name, unix id} of every process whose visible is true' 2>&1 | head -5
screencapture -x /tmp/probe-shot-after.png 2>&1
ls -l /tmp/probe-shot-after.png 2>&1
echo "== footprint upstream =="
for pid in $(pgrep -f "Clash Verge.app/Contents/MacOS/clash-verge"); do footprint -p "$pid" 2>&1 | head -30; done
echo "== quit upstream =="
osascript -e 'tell application "Clash Verge" to quit' 2>&1
sleep 2
pkill -f "Clash Verge.app" 2>&1
pkill -f "com.apple.WebKit" 2>&1
hdiutil detach -quiet /tmp/probe/mnt 2>&1
echo "== download ours =="
curl -fsSL --retry 3 -o /tmp/probe/ours.tar.gz https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p /tmp/probe/ours
tar -xzf /tmp/probe/ours.tar.gz -C /tmp/probe/ours
du -sh "/tmp/probe/ours/Clash Verge.app"
find "/tmp/probe/ours/Clash Verge.app" -maxdepth 4 -type f -size +1M -exec ls -lh {} \;
/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "/tmp/probe/ours/Clash Verge.app/Contents/Info.plist" 2>&1
echo "== launch ours =="
open "/tmp/probe/ours/Clash Verge.app" 2>&1
sleep 5
ps -axo pid,ppid,rss,comm,args | grep -iE "clash|ClashVerge" | grep -v grep | cut -c1-300
echo "== ours launch output =="
ls -l "/tmp/probe/ours/Clash Verge.app/Contents/MacOS/"
echo "== quit ours =="
pkill -f "ours/Clash Verge.app" 2>&1
pkill -f "ClashVerge" 2>&1
pkill -f "verge-mihomo" 2>&1
echo "== done =="
