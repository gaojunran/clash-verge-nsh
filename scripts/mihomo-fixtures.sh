#!/usr/bin/env bash
# Captures the core's own JSON into ext/clash-verge-native/tests/fixtures, from a
# real mihomo on this machine. `src/mihomo/models.rs`'s tests read those files, so
# the types that parse the API are checked against what the core actually sends
# rather than against themselves (docs/mihomo.md).
#
#   scripts/mihomo-fixtures.sh
#
# The core is `.tmp/core/verge-mihomo` (where P2-C0's downloader leaves it, never
# committed) or `NSH_CLASH_CORE`. It runs on a port of its own, on a temporary
# home under `.tmp`, and everything it starts is stopped again.
set -euo pipefail
cd "$(dirname "$0")/.."

core=${NSH_CLASH_CORE:-.tmp/core/verge-mihomo}
[[ -x $core ]] || {
  echo "no core at $core: run the app's coreDownload(), or point NSH_CLASH_CORE at one" >&2
  exit 1
}

work=.tmp/mihomo-fixtures
out=ext/clash-verge-native/tests/fixtures
port=18797
web=18080
tunnel=18081

# The core's unix socket path must stay under Unix's 108-byte limit; long
# worktrees fall back to a short directory outside the project.
abs_work="$(pwd)/$work"
if [ $(( ${#abs_work} + 18 )) -ge 108 ]; then
  work=/tmp/opencode/mihomo-fixtures
fi

rm -rf "$work"
mkdir -p "$work/providers" "$work/rules" "$work/www" "$out"
sock=$(cd "$work" && pwd)/verge-mihomo.sock

# A core with every shape the fixtures need: two proxies of its own, a select
# group over them, a group fed by a file provider (so `vehicleType` is real), and
# one rule. `MATCH,DIRECT` means the traffic below goes out directly, which is
# what makes the connection snapshot independent of the network.
cat >"$work/config.yaml" <<YAML
mixed-port: $port
mode: rule
log-level: debug
external-controller-unix: $sock
proxy-providers:
  fixture-provider:
    type: file
    path: ./providers/fixture.yaml
    health-check:
      enable: false
      url: http://127.0.0.1:$web/
      interval: 600
proxies:
  - {name: node-a, type: http, server: 127.0.0.1, port: $web, udp: true}
  - {name: node-b, type: socks5, server: 127.0.0.1, port: 1080, udp: true}
proxy-groups:
  - {name: Select, type: select, proxies: [node-a, node-b, DIRECT]}
  - {name: Auto, type: url-test, proxies: [node-a, node-b], url: "http://127.0.0.1:$web/", interval: 600}
  - {name: FromProvider, type: select, use: [fixture-provider]}
rule-providers:
  fixture-domain:
    type: file
    behavior: domain
    format: yaml
    path: ./rules/domain.yaml
  fixture-http:
    type: http
    behavior: classical
    format: text
    url: http://127.0.0.1:$web/rules/classical.txt
    path: ./rules/classical.txt
    interval: 86400
rules:
  - RULE-SET,fixture-domain,DIRECT
  - RULE-SET,fixture-http,DIRECT
  - MATCH,DIRECT
YAML

cat >"$work/providers/fixture.yaml" <<YAML
proxies:
  - {name: provider-node, type: http, server: 127.0.0.1, port: $web, udp: true}
YAML

cat >"$work/rules/domain.yaml" <<YAML
payload:
  - '+.example.com'
  - '+.example.org'
YAML

cat >"$work/rules/classical.txt" <<'TEXT'
DOMAIN,ads.example.com
DOMAIN-SUFFIX,tracking.example.org
TEXT

# The delay test reads one page from it; nothing else does.
printf '<!doctype html><title>fixture</title>\n' >"$work/www/index.html"

web_pid= core_pid= transfer_pid= tunnel_pid=
cleanup() {
  [[ -n $transfer_pid ]] && kill "$transfer_pid" 2>/dev/null || true
  [[ -n $tunnel_pid ]] && kill "$tunnel_pid" 2>/dev/null || true
  [[ -n $core_pid ]] && kill "$core_pid" 2>/dev/null || true
  [[ -n $web_pid ]] && kill "$web_pid" 2>/dev/null || true
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM

echo "http: serving $work/www on 127.0.0.1:$web"
python3 -m http.server "$web" --bind 127.0.0.1 --directory "$work/www" >"$work/http.log" 2>&1 &
web_pid=$!
# The delay test would otherwise race the server's first bind and read a refused
# connection (mihomo answers 503, and the fixture would record that).
for _ in $(seq 100); do
  curl -fsS -o /dev/null "http://127.0.0.1:$web/" 2>/dev/null && break
  sleep 0.1
done

echo "core: $core -d $work -f config.yaml"
"$core" -d "$work" -f "$work/config.yaml" >"$work/core.log" 2>&1 &
core_pid=$!

for _ in $(seq 100); do
  [[ -S $sock ]] && break
  kill -0 "$core_pid" 2>/dev/null || {
    echo "the core exited; $work/core.log:" >&2
    cat "$work/core.log" >&2
    exit 1
  }
  sleep 0.1
done
[[ -S $sock ]] || { echo "no socket at $sock after 10s" >&2; exit 1; }

# `/version` first: a core that answers it serves everything else.
curl -fsS --unix-socket "$sock" http://localhost/version
echo

# A delay test writes `history[].delay` on the node it measured. DIRECT reaches
# the local page without a proxy in between, so this needs no network, and it is
# the one node this machine can measure: an HTTP or SOCKS node here would need a
# real proxy behind it (mihomo sends `CONNECT` even for `http://` targets).
curl -fsS --unix-socket "$sock" -G \
  --data-urlencode "url=http://127.0.0.1:$web/" \
  --data-urlencode "timeout=2000" \
  http://localhost/proxies/DIRECT/delay
echo

# One connection, held open while it is read. mihomo tracks a CONNECT tunnel
# (`curl -p` forces one even for an `http://` target); a plain HTTP request through
# the proxy port is answered by the core's own handler and never enters the tracker,
# which is why this is a tunnel to a listener that never replies.
nc -l 127.0.0.1 "$tunnel" >/dev/null 2>&1 &
tunnel_pid=$!
curl -s -p --max-time 15 --noproxy "" -o /dev/null \
  --proxy "http://127.0.0.1:$port" "http://127.0.0.1:$tunnel/" &
transfer_pid=$!
sleep 2
curl -fsS --unix-socket "$sock" http://localhost/connections | jq . >"$out/connections.json"
kill "$transfer_pid" "$tunnel_pid" 2>/dev/null || true
transfer_pid= tunnel_pid=

curl -fsS --unix-socket "$sock" http://localhost/proxies | jq . >"$out/proxies.json"
curl -fsS --unix-socket "$sock" http://localhost/providers/proxies | jq . >"$out/providers.json"
curl -fsS --unix-socket "$sock" http://localhost/providers/rules | jq . >"$out/rule-providers.json"
# The logrus lines the core wrote during the run (debug includes `[Rule]` and `[TCP]`).
cp "$work/core.log" "$out/core.log"

for file in "$out"/*.json; do
  printf '%s: %s bytes\n' "$file" "$(wc -c <"$file")"
done
