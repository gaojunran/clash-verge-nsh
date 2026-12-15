#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe9
echo "== before =="
ps -axo pid,ppid,rss,command | grep -E "ClashVerge|Clash Verge|WebKit|verge-mihomo" | grep -v grep || true
curl -fsSL --retry 3 -o /tmp/probe9/ours.tar.gz https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p /tmp/probe9/ours; tar -xzf /tmp/probe9/ours.tar.gz -C /tmp/probe9/ours
rm -rf "/Applications/Clash Verge NSH.app"
cp -R "/tmp/probe9/ours/Clash Verge.app" "/Applications/Clash Verge NSH.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge NSH.app" 2>/dev/null || true
open "/Applications/Clash Verge NSH.app"
sleep 6
echo "== ours 6s after launch =="
ps -axo pid,ppid,rss,command | grep -E "ClashVerge|Clash Verge|WebKit|verge-mihomo" | grep -v grep || true
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
sleep 2
echo "== ours 2s after kill =="
ps -axo pid,ppid,rss,command | grep -E "ClashVerge|Clash Verge|WebKit|verge-mihomo" | grep -v grep || true
pkill -f "verge-mihomo" || true
pkill -f "com.apple.WebKit" || true
echo "== done =="
