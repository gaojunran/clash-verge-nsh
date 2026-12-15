#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe9
swiftc scripts/benchmark/macos/benchctl.swift -O -o /tmp/probe9/benchctl
curl -fsSL --retry 3 -o /tmp/probe9/ours.tar.gz https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p /tmp/probe9/ours; tar -xzf /tmp/probe9/ours.tar.gz -C /tmp/probe9/ours
rm -rf "/Applications/Clash Verge NSH.app"
cp -R "/tmp/probe9/ours/Clash Verge.app" "/Applications/Clash Verge NSH.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge NSH.app" 2>/dev/null || true
open "/Applications/Clash Verge NSH.app"
sleep 3
W() { /tmp/probe9/benchctl screens | grep -E "^window .* 0 (ClashVerge|Clash Verge)" || /tmp/probe9/benchctl screens | grep "^window"; }
echo "== initial =="; W
osascript -e 'tell application "System Events" to tell process "ClashVerge" to set position of window 1 to {42, 31}' 2>&1 || true
osascript -e 'tell application "System Events" to tell process "ClashVerge" to set size of window 1 to {940, 677}' 2>&1 || true
sleep 0.5
echo "== after osascript resize =="; W
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
pkill -f "verge-mihomo" || true
echo done
