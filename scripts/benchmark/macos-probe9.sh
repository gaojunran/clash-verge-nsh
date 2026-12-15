#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe9
show() { echo "== $1 =="; ps -axo pid,ppid,rss,command | grep -E "ClashVerge|Clash Verge|WebKit|verge-mihomo" | grep -v -E "grep|probe9" || true; }
swiftc scripts/benchmark/macos/benchctl.swift -O -o /tmp/probe9/benchctl
curl -fsSL --retry 3 -o /tmp/probe9/ours.tar.gz https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0/Clash-Verge-0.2.0-darwin-arm64.tar.gz
mkdir -p /tmp/probe9/ours; tar -xzf /tmp/probe9/ours.tar.gz -C /tmp/probe9/ours
rm -rf "/Applications/Clash Verge NSH.app"
cp -R "/tmp/probe9/ours/Clash Verge.app" "/Applications/Clash Verge NSH.app"
xattr -dr com.apple.quarantine "/Applications/Clash Verge NSH.app" 2>/dev/null || true
HOME_DIR="$HOME/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh"
show before
open "/Applications/Clash Verge NSH.app"
sleep 5
show "first launch 5s"
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
sleep 1
pkill -f "com.apple.WebKit" || true
pkill -f "verge-mihomo" || true
echo "== verge.yaml =="; cat "$HOME_DIR/verge.yaml" 2>/dev/null || true
python3 - <<'PY'
import os,re
home=os.environ['HOME']
p=home+'/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh/verge.yaml'
if os.path.exists(p):
    s=open(p).read()
    if 'start_page:' in s:
        s=re.sub(r'start_page:.*', 'start_page: "/settings"', s)
    else:
        s += '\nstart_page: "/settings"\n'
    open(p,'w').write(s)
PY
open "/Applications/Clash Verge NSH.app"
sleep 4
show "settings launch 4s"
X=0; Y=31
/tmp/probe9/benchctl scroll $((X+500)) $((Y+400)) -100 24 || true
sleep 1
show "after scroll"
/tmp/probe9/benchctl click $((X+435)) $((Y+365)) || true
sleep 4
show "after start click 4s"
pkill -f "/Applications/Clash Verge NSH.app/Contents/MacOS/ClashVerge" || true
sleep 2
show "after kill 2s"
pkill -f "com.apple.WebKit" || true
pkill -f "verge-mihomo" || true
echo "== done =="
