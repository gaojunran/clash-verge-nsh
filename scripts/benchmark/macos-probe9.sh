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
/tmp/probe9/benchctl drag 1023 300 983 300 || true
sleep 0.5
echo "== after right drag =="; W
/tmp/probe9/benchctl drag 0 300 42 300 || true
sleep 0.5
echo "== after left drag =="; W
/tmp/probe9/benchctl drag 500 708 500 706 || true
sleep 0.5
echo "== after bottom drag =="; W
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
pkill -f "verge-mihomo" || true
echo done
