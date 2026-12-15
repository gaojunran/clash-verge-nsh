#!/usr/bin/env bash
# macOS end-to-end acceptance for P9 (run by .github/workflows/service-e2e.yml on
# a GitHub-hosted macOS runner with passwordless sudo):
#   install LaunchDaemon -> launchd running -> service socket /version ->
#   app client starts a real mihomo core through the service -> core /version ->
#   status/logs/stop -> optional TUN attempt with ifconfig evidence ->
#   uninstall -> assert no LaunchDaemon, state, runtime or process remains.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

VERSION=v1.19.35
LABEL="io.github.clash-verge-rev.clash-verge-nsh-service"
PLIST="/Library/LaunchDaemons/$LABEL.plist"
STATE="/Library/Application Support/clash-verge-nsh-service"
RUNTIME="/var/run/clash-verge-nsh-service"
SOCKET="$RUNTIME/service.sock"
SERVICE_BIN="$ROOT/ext/clash-verge-native/target/debug/clash-verge-nsh-service"
WORK="$ROOT/.tmp/service-e2e-macos"
UPSTREAM_PATHS=(
  "/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-service.plist"
  "/Library/PrivilegedHelperTools/io.github.clash-verge-rev.clash-verge-service.bundle"
  "/Library/Application Support/clash-verge-service"
)

section() { printf '\n== %s ==\n' "$*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

upstream_fingerprint() {
  for path in "${UPSTREAM_PATHS[@]}"; do
    if sudo test -e "$path" || sudo test -L "$path"; then
      sudo stat -f '%N %HT %Lp %Su' "$path"
    else
      echo "$path absent"
    fi
  done
}

cleanup() {
  set +e
  sudo launchctl bootout "system/$LABEL" >/dev/null 2>&1
  sudo rm -f "$PLIST"
  sudo rm -rf "$STATE" "$RUNTIME"
}
trap cleanup EXIT INT TERM

[[ -x $SERVICE_BIN ]] || fail "missing service binary $SERVICE_BIN"
id
sudo -n true || fail "sudo is not passwordless on this runner"

section "upstream service paths before"
BEFORE_UPSTREAM=$(upstream_fingerprint)
printf '%s\n' "$BEFORE_UPSTREAM"

section "fetch the bundled mihomo release for this architecture"
rm -rf "$WORK"
mkdir -p "$WORK/home/core" "$WORK/tun-home/core"
case "$(uname -m)" in
  arm64) ASSET="mihomo-darwin-arm64-go122-$VERSION.gz" ;;
  x86_64) ASSET="mihomo-darwin-amd64-v2-go122-$VERSION.gz" ;;
  *) fail "unsupported macOS architecture $(uname -m)" ;;
esac
curl -fsSL --retry 3 -o "$WORK/mihomo.gz" \
  "https://github.com/MetaCubeX/mihomo/releases/download/$VERSION/$ASSET"
gzip -dc "$WORK/mihomo.gz" > "$WORK/home/core/verge-mihomo"
chmod 0755 "$WORK/home/core/verge-mihomo"
cp "$WORK/home/core/verge-mihomo" "$WORK/tun-home/core/verge-mihomo"
CORE_SOURCE="$WORK/home/core/verge-mihomo"
"$CORE_SOURCE" -v | head -1
CORE_SHA=$(shasum -a 256 "$CORE_SOURCE" | awk '{print $1}')
echo "core sha256: $CORE_SHA"

cat > "$WORK/home/clash-verge.yaml" <<'YAML'
mode: rule
log-level: info
mixed-port: 17890
allow-lan: false
ipv6: false
unified-delay: true
rules:
  - MATCH,DIRECT
YAML

cat > "$WORK/tun-home/clash-verge.yaml" <<'YAML'
mode: rule
log-level: info
mixed-port: 17891
allow-lan: false
ipv6: false
tun:
  enable: true
  stack: system
  auto-route: true
  auto-detect-interface: true
  dns-hijack:
    - any:53
dns:
  enable: true
  enhanced-mode: fake-ip
  listen: 127.0.0.1:1053
  nameserver:
    - 1.1.1.1
rules:
  - MATCH,DIRECT
YAML

section "install LaunchDaemon"
sudo "$SERVICE_BIN" install --core "$CORE_SOURCE" --sha256 "$CORE_SHA" --gid "$(id -g)"
[[ -f $PLIST ]] || fail "plist missing at $PLIST"
sudo test -x "$STATE/bin/clash-verge-nsh-service" || fail "service binary missing in $STATE"
sudo test -f "$STATE/cores/verge-mihomo" || fail "approved core missing in $STATE"
sudo test -f "$STATE/install.json" || fail "install manifest missing"
sudo test -S "$SOCKET" || fail "service socket missing at $SOCKET"
sudo launchctl print "system/$LABEL" > "$WORK/launchctl-print.txt"
grep -q "state = running" "$WORK/launchctl-print.txt" || {
  cat "$WORK/launchctl-print.txt"
  fail "launchd job is not running"
}
echo "launchd: $(grep -m1 'state =' "$WORK/launchctl-print.txt")"
echo "plist:"
cat "$PLIST"

section "service socket /version"
MAGIC="A thing of beauty is a joy for ever. Its loveliness increases; it will never pass into nothingness."
HTTP=$(curl -fsS --unix-socket "$SOCKET" \
  -H "X-IPC-Magic: $MAGIC" http://localhost/version)
echo "/version: $HTTP"
printf '%s' "$HTTP" | grep -q '"build_version"' || fail "/version did not return protocol info"
printf '%s' "$HTTP" | grep -q '"revision":6' || fail "/version protocol revision mismatch"

section "app client starts and stops the core through the service"
NSH_SERVICE_E2E_HOME="$WORK/home" \
  cargo test --manifest-path ext/clash-verge-native/Cargo.toml --features server --lib \
  app_service_round_trip_cross_platform -- --ignored --nocapture --test-threads=1

section "TUN attempt (recorded, not gating)"
set +e
NSH_SERVICE_E2E_TUN=1 NSH_SERVICE_E2E_HOME="$WORK/tun-home" \
  cargo test --manifest-path ext/clash-verge-native/Cargo.toml --features server --lib \
  app_service_round_trip_cross_platform -- --ignored --nocapture --test-threads=1 \
  | tee "$WORK/tun.log"
TUN_RC=${PIPESTATUS[0]}
set -e
if ! grep -q "TUN_RESULT:" "$WORK/tun.log"; then
  echo "TUN_RESULT: FAILED test did not complete (rc=$TUN_RC)"
fi
grep "TUN_RESULT:" "$WORK/tun.log" || true

section "uninstall LaunchDaemon"
sudo "$SERVICE_BIN" uninstall

section "verify no residue"
if sudo launchctl print "system/$LABEL" >/dev/null 2>&1; then
  fail "launchd job $LABEL is still loaded"
fi
[[ ! -e $PLIST ]] || fail "plist still exists"
sudo test ! -e "$STATE" || fail "state directory still exists"
sudo test ! -e "$RUNTIME" || fail "runtime directory still exists"
if pgrep -f "$STATE/bin/clash-verge-nsh-service" >/dev/null 2>&1; then
  fail "service process is still running"
fi
if pgrep -x verge-mihomo >/dev/null 2>&1; then
  fail "core process is still running"
fi
echo "launchd job, plist, state and runtime removed; no service or core process remains"

section "upstream service paths after"
AFTER_UPSTREAM=$(upstream_fingerprint)
printf '%s\n' "$AFTER_UPSTREAM"
[[ $BEFORE_UPSTREAM == "$AFTER_UPSTREAM" ]] || fail "upstream service paths changed"

echo "PASS: macOS service E2E succeeded"
