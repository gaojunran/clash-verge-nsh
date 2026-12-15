#!/usr/bin/env bash
# P8 desired-state end-to-end acceptance (`docs/tun.md`):
#   install our uniquely named service -> start sidecar -> enable TUN through the
#   app config transaction (root service core + TUN device) -> `systemctl restart
#   clash-verge-nsh-service` -> assert the core is restored from desired-state.json
#   with a new root pid and the TUN device/routes/rules are back -> disable TUN
#   through the restored active session (back to sidecar) -> assert device/routes/
#   rules restored -> uninstall service -> assert nothing is left behind.
#
# The TUN window is kept under 60 seconds on this shared machine.
#
# Run from the repository root:
#   NSH_SUDO_PASSWORD=... scripts/desired-state-e2e.sh
# or after `sudo -v`:
#   scripts/desired-state-e2e.sh
#
# The password (when used) is only read from the environment and piped to sudo's
# stdin; it is never written to a file, logged or echoed.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$(pwd)

WORK="$ROOT/.tmp/desired-state-e2e"
EVIDENCE="$WORK/evidence"
XDG_ROOT="/tmp/clash-verge-nsh-desired-xdg"
HOME_DIR="$XDG_ROOT/io.github.clash-verge-rev.clash-verge-nsh"
SERVICE_UNIT="clash-verge-nsh-service.service"
SERVICE_ROOT="/var/lib/clash-verge-nsh-service"
SERVICE_RUNTIME="/run/clash-verge-nsh-service"
SERVICE_SOCKET="$SERVICE_RUNTIME/service.sock"
UPSTREAM_PATHS=(
  "/etc/systemd/system/clash-verge-service.service"
  "/var/lib/clash-verge-service"
  "/run/clash-verge-service"
)

if [[ -z ${NSH_SUDO_PASSWORD:-} ]]; then
  if ! sudo -n true 2>/dev/null; then
    echo "sudo needs credentials: export NSH_SUDO_PASSWORD or run 'sudo -v' first" >&2
    exit 2
  fi
fi

sudo_run() {
  if [[ $EUID -eq 0 ]]; then
    "$@"
  elif sudo -n true 2>/dev/null; then
    sudo -n "$@"
  else
    printf '%s\n' "$NSH_SUDO_PASSWORD" | sudo -S -p '' "$@"
  fi
}

if command -v cargo >/dev/null; then CARGO=(cargo); else CARGO=(mise exec -- cargo); fi

section() { printf '\n== %s ==\n' "$*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

upstream_fingerprint() {
  for path in "${UPSTREAM_PATHS[@]}"; do
    if sudo_run test -e "$path" || sudo_run test -L "$path"; then
      sudo_run stat -c '%n %F %a %u %g %Y' "$path"
    else
      echo "$path absent"
    fi
  done
}

tun_device_names() {
  ip -o -d link show type tun 2>/dev/null | awk '{print $2}' | sed 's/:$//' | sort
}

cleanup() {
  set +e
  if [[ -f $EVIDENCE/ip-link-tun.txt && -f $EVIDENCE/ip-link-before.txt ]]; then
    during=$(awk '{print $2}' "$EVIDENCE/ip-link-tun.txt" | sed 's/:$//' | sort)
    before=$(awk '{print $2}' "$EVIDENCE/ip-link-before.txt" | sed 's/:$//' | sort)
    for dev in $(comm -23 <(printf '%s\n' "$during") <(printf '%s\n' "$before")); do
      [[ -n $dev ]] && sudo_run ip link delete "$dev" >/dev/null 2>&1
    done
  fi
  if [[ -x "$SERVICE_ROOT/bin/clash-verge-nsh-service" ]]; then
    sudo_run "$SERVICE_ROOT/bin/clash-verge-nsh-service" uninstall >/dev/null 2>&1
  fi
  sudo_run systemctl stop "$SERVICE_UNIT" >/dev/null 2>&1
  sudo_run systemctl disable "$SERVICE_UNIT" >/dev/null 2>&1
  sudo_run rm -f "/etc/systemd/system/$SERVICE_UNIT"
  sudo_run systemctl daemon-reload >/dev/null 2>&1
  sudo_run rm -rf "$SERVICE_ROOT" "$SERVICE_RUNTIME"
  pkill -f "$HOME_DIR/core/verge-mihomo" >/dev/null 2>&1
  rm -rf "$XDG_ROOT"
}
trap cleanup EXIT INT TERM

section "upstream service paths before"
BEFORE_UPSTREAM=$(upstream_fingerprint)
printf '%s\n' "$BEFORE_UPSTREAM"

if sudo_run test -e "/etc/systemd/system/$SERVICE_UNIT"; then
  fail "$SERVICE_UNIT is already installed; run scripts/desired-state-e2e.sh on a clean service install"
fi

section "locate a real mihomo core"
CORE_SOURCE="${NSH_CLASH_CORE:-}"
if [[ -z $CORE_SOURCE ]]; then
  for candidate in \
    "$ROOT/.tmp/core/verge-mihomo" \
    "$HOME/.local/share/io.github.clash-verge-rev.clash-verge-nsh/core/verge-mihomo"; do
    if [[ -x $candidate ]]; then
      CORE_SOURCE=$candidate
      break
    fi
  done
fi
if [[ -z $CORE_SOURCE ]]; then
  mkdir -p "$ROOT/.tmp/core"
  version=$(curl -fsSL https://github.com/MetaCubeX/mihomo/releases/latest/download/version.txt)
  asset="mihomo-linux-amd64-v2-${version}.gz"
  curl -fsSL -o "$ROOT/.tmp/core/verge-mihomo.gz" \
    "https://github.com/MetaCubeX/mihomo/releases/download/${version}/${asset}"
  gzip -dc "$ROOT/.tmp/core/verge-mihomo.gz" > "$ROOT/.tmp/core/verge-mihomo"
  rm -f "$ROOT/.tmp/core/verge-mihomo.gz"
  chmod 0755 "$ROOT/.tmp/core/verge-mihomo"
  CORE_SOURCE="$ROOT/.tmp/core/verge-mihomo"
fi
[[ -x $CORE_SOURCE ]] || fail "core binary is not executable: $CORE_SOURCE"
CORE_SOURCE=$(realpath "$CORE_SOURCE")
"$CORE_SOURCE" -v | head -1 || true
CORE_SHA=$(sha256sum "$CORE_SOURCE" | awk '{print $1}')

section "record system link/route/rule baseline"
rm -rf "$WORK" "$XDG_ROOT"
mkdir -p "$EVIDENCE" "$HOME_DIR/core"
cp "$CORE_SOURCE" "$HOME_DIR/core/verge-mihomo"
chmod 0755 "$HOME_DIR/core/verge-mihomo"
ip -o -d link show type tun > "$EVIDENCE/ip-link-system-before.txt" 2>/dev/null || true
ip route show table all > "$EVIDENCE/ip-route-system-before.txt"
ip rule show > "$EVIDENCE/ip-rule-system-before.txt"
BEFORE_PIDS=$(pgrep -x verge-mihomo | sort | tr '\n' ' ' || true)
echo "existing verge-mihomo pids before: ${BEFORE_PIDS:-none}"

section "build clash-verge-nsh-service (server feature)"
export CARGO_NET_GIT_FETCH_WITH_CLI=true
"${CARGO[@]}" build --manifest-path ext/clash-verge-native/Cargo.toml --features server \
  --bin clash-verge-nsh-service
SERVICE_BIN="$ROOT/ext/clash-verge-native/target/debug/clash-verge-nsh-service"
[[ -x $SERVICE_BIN ]] || fail "service binary was not built at $SERVICE_BIN"

section "build the Rust test binary"
"${CARGO[@]}" test --manifest-path ext/clash-verge-native/Cargo.toml --features server --lib \
  --no-run

section "install service (unique unit, paths and approved core)"
sudo_run "$SERVICE_BIN" install \
  --core "$HOME_DIR/core/verge-mihomo" \
  --sha256 "$CORE_SHA" \
  --gid "$(id -g)"
sudo_run systemctl is-active --quiet "$SERVICE_UNIT" || fail "unit is not active"
[[ -f /etc/systemd/system/$SERVICE_UNIT ]] || fail "unit file missing"
[[ $(stat -c '%a' "$SERVICE_SOCKET") == 666 ]] || fail "socket mode is not 666"
echo "systemd before: $(sudo_run systemctl is-active "$SERVICE_UNIT") ($(sudo_run systemctl show -p MainPID --value "$SERVICE_UNIT"))"

section "desired-state recovery across systemd restart (live test)"
XDG_DATA_HOME="$XDG_ROOT" \
NSH_TUN_E2E_HOME="$HOME_DIR" \
NSH_TUN_E2E_EVIDENCE="$EVIDENCE" \
NSH_CLASH_CORE_SOURCE="$CORE_SOURCE" \
  "${CARGO[@]}" test \
  --manifest-path ext/clash-verge-native/Cargo.toml --features server --lib \
  service::native::tests::live_tests::live_desired_state_restores_core_and_tun_after_service_restart \
  -- --ignored --nocapture --test-threads=1

section "evidence: TUN device before/after restart, route/rule diffs, systemd"
echo "-- TUN device before restart (ip -d link show type tun) --"
cat "$EVIDENCE/ip-link-tun.txt"
echo "-- TUN device after service restart --"
cat "$EVIDENCE/ip-link-after-restart.txt"
echo "-- systemd after restart --"
cat "$EVIDENCE/systemd-after-restart.txt"
echo "-- routes before vs during TUN --"
diff -u "$EVIDENCE/ip-route-before.txt" "$EVIDENCE/ip-route-tun.txt" || true
echo "-- ip rules before vs during TUN --"
diff -u "$EVIDENCE/ip-rule-before.txt" "$EVIDENCE/ip-rule-tun.txt" || true
echo "-- summary --"
cat "$EVIDENCE/summary.txt"
grep -q "last_recovery_at=Some(" "$EVIDENCE/summary.txt" || \
  fail "summary does not show last_recovery_at evidence"

section "system route/rule restoration (script-level before vs after test)"
ip route show table all > "$EVIDENCE/ip-route-system-after.txt"
ip rule show > "$EVIDENCE/ip-rule-system-after.txt"
ip -o -d link show type tun > "$EVIDENCE/ip-link-system-after.txt" 2>/dev/null || true
diff -u "$EVIDENCE/ip-route-system-before.txt" "$EVIDENCE/ip-route-system-after.txt" || \
  fail "route table changed across the desired-state test"
diff -u "$EVIDENCE/ip-rule-system-before.txt" "$EVIDENCE/ip-rule-system-after.txt" || \
  fail "ip rules changed across the desired-state test"
diff -u "$EVIDENCE/ip-link-system-before.txt" "$EVIDENCE/ip-link-system-after.txt" || \
  fail "TUN devices differ from the pre-test baseline"

section "uninstall service"
sudo_run "$SERVICE_ROOT/bin/clash-verge-nsh-service" uninstall
if systemctl cat "$SERVICE_UNIT" >/dev/null 2>&1; then
  fail "$SERVICE_UNIT is still known to systemctl"
fi
if sudo_run systemctl is-active --quiet "$SERVICE_UNIT" 2>/dev/null; then
  fail "$SERVICE_UNIT is still active"
fi
[[ ! -e /etc/systemd/system/$SERVICE_UNIT ]] || fail "unit file still exists"
[[ ! -e $SERVICE_ROOT ]] || fail "$SERVICE_ROOT still exists"
[[ ! -e $SERVICE_RUNTIME ]] || fail "$SERVICE_RUNTIME still exists"
if pgrep -f "$SERVICE_ROOT/bin/clash-verge-nsh-service" >/dev/null 2>&1; then
  fail "a service process is still running"
fi
if pgrep -f "$HOME_DIR/core/verge-mihomo" >/dev/null 2>&1; then
  fail "a test core process is still running"
fi
AFTER_PIDS=$(pgrep -x verge-mihomo | sort | tr '\n' ' ' || true)
if [[ $AFTER_PIDS != "$BEFORE_PIDS" ]]; then
  fail "verge-mihomo processes changed: before='$BEFORE_PIDS' after='$AFTER_PIDS'"
fi
echo "no service, test core or verge-mihomo process remains; unit/state/runtime removed"

section "upstream service paths after"
AFTER_UPSTREAM=$(upstream_fingerprint)
printf '%s\n' "$AFTER_UPSTREAM"
[[ $BEFORE_UPSTREAM == "$AFTER_UPSTREAM" ]] || fail "upstream paths changed during the test"

rm -rf "$XDG_ROOT"
trap - EXIT INT TERM
echo
echo "evidence kept in $EVIDENCE"
echo "PASS: P8 desired-state recovery E2E succeeded and left no service, TUN or route state behind"
