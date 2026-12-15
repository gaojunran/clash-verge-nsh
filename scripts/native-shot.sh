#!/usr/bin/env bash
# Runs the app in nsh's GTK host on a machine without a desktop and without
# root, and saves a screenshot of the real window.
#
# The host wants GTK 4.14+ and WebKitGTK 6.0. The oldest Ubuntu that packages
# them is noble (24.04), while this machine runs jammy (22.04) and has no sudo.


set -euo pipefail
cd "$(dirname "$0")/.."

CACHE=${NSH_SHOT_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nsh-native-linux}
ROOTFS=$CACHE/rootfs
OUT=${NSH_SHOT_OUT:-.tmp/shots}
LOG=${NSH_SHOT_LOG:-.tmp/shots/nsh-run.log}
SCREEN=${NSH_SHOT_SCREEN:-1100x720x24}
READY_TIMEOUT=${NSH_SHOT_TIMEOUT:-1800}
SHOT=$OUT/clash-verge-native.png

# Everything the host needs at run time plus what it needs to compile itself.
# `nsh run` builds the GTK development host from source in this tree, so the
# -dev packages and pkg-config are as necessary as the runtime libraries.
# Two font sets for the UI: fonts-dejavu-core for Latin, fonts-noto-cjk for
# Chinese (61 MB to download, 91 MB unpacked). The host's own CJK fonts cannot
# be relied on: fontconfig's <dir prefix="xdg">fonts</dir> follows
# XDG_DATA_HOME, which the screenshot run points at the project's .tmp/home, so
# ~/.local/share/fonts is not even scanned. gcc/libc6-dev/binutils link the
# crates, dash and coreutils are the shell that build scripts expect, and git is
# there because cargo is told to fetch git dependencies through the CLI - the
# workspace nsh generates re-resolves them on every build, and libgit2 fails
# against GitHub here with "unexpected authentication failure".
PACKAGES=(
  libgtk-4-1 libwebkitgtk-6.0-4 libsoup-3.0-0 libjavascriptcoregtk-6.0-1
  libglib2.0-dev libgtk-4-dev libwebkitgtk-6.0-dev libsoup-3.0-dev
  libjavascriptcoregtk-6.0-dev pkg-config fonts-dejavu-core fonts-noto-cjk
  gcc libc6-dev binutils dash coreutils git
)
# noble's archive; the GPG keys are the host's own ubuntu-archive-keyring, so a
# package only lands in the prefix after apt has verified its signature.
MIRROR=${NSH_SHOT_MIRROR:-http://mirrors.tencentyun.com/ubuntu}
SUITE=${NSH_SHOT_SUITE:-noble}

prefix_is_ready() {
  [ -f "$ROOTFS/.nsh-shot-ready" ] &&
    [ "$(cat "$ROOTFS/.nsh-shot-ready")" = "$SUITE ${PACKAGES[*]}" ] &&
    [ -x "$ROOTFS/usr/lib/x86_64-linux-gnu/webkitgtk-6.0/WebKitWebProcess" ]
}

# Downloads noble's .debs into a private apt state and unpacks them into the
# prefix. Nothing is installed system-wide: apt only reads, the prefix is ours.
prepare_prefix() {
  prefix_is_ready && { echo "prefix: $ROOTFS is up to date"; return; }

  local apt=$CACHE/apt
  mkdir -p "$apt"/{lists/partial,cache/archives/partial,etc,etc/preferences.d,etc/apt.conf.d}
  cat >"$apt/etc/sources.list" <<EOF
deb $MIRROR $SUITE main universe
deb $MIRROR $SUITE-updates main universe
EOF
  # An empty dpkg status file makes apt see a machine with nothing installed,
  # so the dependency closure it resolves is noble's, not this host's.
  : >"$CACHE/empty-status"

  local opts=(
    -o "Dir::State::lists=$apt/lists"
    -o "Dir::Cache=$apt/cache"
    -o "Dir::Etc::SourceList=$apt/etc/sources.list"
    -o "Dir::Etc::SourceParts=$apt/etc/sources.list.d"
    -o "Dir::State::status=$CACHE/empty-status"
    -o "APT::Sandbox::User=$(id -un)"
    -o Acquire::Retries=3
  )
  echo "prefix: fetching $SUITE package lists"
  apt-get "${opts[@]}" update -qq
  echo "prefix: downloading ${#PACKAGES[@]} packages and their dependencies"
  apt-get "${opts[@]}" -d -y -qq --no-install-recommends install "${PACKAGES[@]}"

  mkdir -p "$ROOTFS"
  echo "prefix: unpacking into $ROOTFS"
  for deb in "$apt"/cache/archives/*.deb; do dpkg-deb -x "$deb" "$ROOTFS"; done

  # noble is merged-usr: /lib, /bin and /sbin are symlinks into /usr. dpkg-deb
  # recreates them as directories as soon as a package carries files there, and
  # then the dynamic loader (/lib64/ld-linux-x86-64.so.2 -> /lib/...) is gone.
  local pair link target
  for pair in lib:usr/lib bin:usr/bin sbin:usr/sbin; do
    link=${pair%%:*} target=${pair#*:}
    if [ -d "$ROOTFS/$link" ] && [ ! -L "$ROOTFS/$link" ]; then
      cp -a "$ROOTFS/$link/." "$ROOTFS/$target/"
      rm -rf "$ROOTFS/$link"
    fi
    ln -sfn "$target" "$ROOTFS/$link"
  done
  [ -L "$ROOTFS/lib64" ] || ln -sfn usr/lib64 "$ROOTFS/lib64"
  # Rust links through `cc`, which noble only ships as gcc.
  [ -e "$ROOTFS/usr/bin/cc" ] || ln -sfn gcc "$ROOTFS/usr/bin/cc"
  mkdir -p "$ROOTFS/var/lib/dbus"
  [ -s "$ROOTFS/var/lib/dbus/machine-id" ] || printf '0123456789abcdef0123456789abcdef\n' >"$ROOTFS/var/lib/dbus/machine-id"

  # dpkg-deb only unpacks, so nothing ran the fontconfig trigger the packages
  # would normally fire. Build the system-wide cache now, in the prefix, so a
  # render does not have to scan /usr/share/fonts itself: without it the first
  # frame can be drawn before the CJK faces are known. -s stays in
  # /var/cache/fontconfig and leaves the host's ~/.cache/fontconfig alone.
  echo "prefix: building the fontconfig cache"
  unshare -r --mount --fork "$0" --enter-prefix /usr/bin/fc-cache -f -s

  echo "$SUITE ${PACKAGES[*]}" >"$ROOTFS/.nsh-shot-ready"
  echo "prefix: ready ($(du -sh "$ROOTFS" | cut -f1), $(ls "$apt"/cache/archives/*.deb | wc -l) debs)"
}

# Re-executed under `unshare -r`, where it can mount and chroot: /usr, /etc and
# the libraries come from the prefix, while /home, /data, /tmp, /proc, /sys and
# /dev are the host's, so $HOME, the mise toolchain and the project keep their
# absolute paths.
enter_prefix() {
  local d
  for d in proc sys dev tmp home data run; do
    mkdir -p "$ROOTFS/$d"
    mountpoint -q "$ROOTFS/$d" || mount --rbind "/$d" "$ROOTFS/$d"
  done
  [ -f "$ROOTFS/etc/passwd" ] || cp /etc/passwd "$ROOTFS/etc/passwd"
  [ -f "$ROOTFS/etc/group" ] || cp /etc/group "$ROOTFS/etc/group"
  [ -f "$ROOTFS/etc/hosts" ] || cp /etc/hosts "$ROOTFS/etc/hosts"
  [ -f "$ROOTFS/etc/nsswitch.conf" ] || cp /etc/nsswitch.conf "$ROOTFS/etc/nsswitch.conf"
  # The prefix has noble's own /etc, so the host's resolver never reaches it.
  # mise's shims run inside and resolve their tool versions over the network;
  # without DNS each one fails and the shim reports the tool as uninstalled.
  if [ -f /etc/resolv.conf ]; then
    [ -e "$ROOTFS/etc/resolv.conf" ] || : >"$ROOTFS/etc/resolv.conf"
    mountpoint -q "$ROOTFS/etc/resolv.conf" ||
      mount --bind "$(readlink -f /etc/resolv.conf)" "$ROOTFS/etc/resolv.conf"
  fi
  # Same for HTTPS: ca-certificates only ships the sources, its postinst is what
  # builds /etc/ssl/certs/ca-certificates.crt, and nothing ran it here. The
  # host's bundle is plain PEM and serves both git and cargo.
  if [ -d /etc/ssl/certs ]; then
    mkdir -p "$ROOTFS/etc/ssl/certs"
    mountpoint -q "$ROOTFS/etc/ssl/certs" ||
      mount --bind /etc/ssl/certs "$ROOTFS/etc/ssl/certs"
  fi
  exec /usr/sbin/chroot "$ROOTFS" "$@"
}
if [ "${1:-}" = "--enter-prefix" ]; then
  shift
  enter_prefix "$@"
fi

# A free display of our own: other sessions on this machine keep Xvfb running,
# and killing theirs would be rude.
pick_display() {
  local n
  for n in $(seq 91 99); do
    [ -e "/tmp/.X11-unix/X$n" ] || { echo ":$n"; return; }
  done
  echo "native-shot: no free X display in :91-:99" >&2
  return 1
}

XVFB_PID= RUN_PID= BURST_PID=
cleanup() {
  [ -n "$BURST_PID" ] && kill "$BURST_PID" 2>/dev/null || true
  [ -n "$RUN_PID" ] && kill -- -"$RUN_PID" 2>/dev/null || true
  [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null || true
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM

prepare_prefix

# The Rust crates come from GitHub. cargo's libgit2 backend fails against it
# here ("unexpected authentication failure"), while the git CLI works, so fetch
# on the host first and let the build in the prefix find everything cached.
export CARGO_NET_GIT_FETCH_WITH_CLI=true
echo "cargo: fetching the extension's dependencies"
cargo fetch --quiet --manifest-path ext/clash-verge-native/Cargo.toml

# nsh's generated workspaces are one virtual workspace (`.nsh/rust`) with no lock of
# their own, and an upstream crate pins a git dependency by branch: resolving that
# needs GitHub, and the prefix has no git. Resolve here, where git works, so the
# build inside the prefix reads the lock and never resolves anything again.
if [ -f .nsh/rust/Cargo.toml ]; then
  echo "cargo: resolving the generated workspaces on the host"
  cargo metadata --quiet --format-version 1 --manifest-path .nsh/rust/Cargo.toml >/dev/null
else
  echo "native-shot: .nsh/rust is missing; run \`mise run check\` once first" >&2
fi

mkdir -p "$OUT" "$(dirname "$LOG")"

DISPLAY_NUM=${NSH_SHOT_DISPLAY:-$(pick_display)}
if [ -e "/tmp/.X11-unix/X${DISPLAY_NUM#:}" ] && [ -n "${NSH_SHOT_DISPLAY:-}" ]; then
  echo "x: reusing $DISPLAY_NUM"
else
  echo "x: starting Xvfb on $DISPLAY_NUM ($SCREEN)"
  Xvfb "$DISPLAY_NUM" -screen 0 "$SCREEN" -nolisten tcp >"$OUT/xvfb.log" 2>&1 &
  XVFB_PID=$!
  for _ in $(seq 50); do [ -e "/tmp/.X11-unix/X${DISPLAY_NUM#:}" ] && break; sleep 0.2; done
fi

export DISPLAY=$DISPLAY_NUM
export LANG=C.UTF-8 LC_ALL=C.UTF-8
# Optional reduced-motion run: GTK reads `gtk-enable-animations` from its
# settings.ini; a private config dir keeps the host's GTK settings untouched.
if [ -n "${NSH_SHOT_REDUCE_MOTION:-}" ]; then
  reduce_cfg=$OUT/reduce-config
  mkdir -p "$reduce_cfg/gtk-4.0"
  printf '[Settings]\ngtk-enable-animations=0\n' >"$reduce_cfg/gtk-4.0/settings.ini"
  export XDG_CONFIG_HOME=$reduce_cfg
fi
export XDG_RUNTIME_DIR=$OUT/xdg
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
# No GPU and no compositor: cairo draws the GTK window, WebKit skips its
# sandbox and its GL compositor, which cannot work without bubblewrap.
export GSK_RENDERER=cairo GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1
nsh_bin=$(mise where github:longbridge/nsh 2>/dev/null || true)
# Guard against an empty or garbled answer, which would leave PATH without nsh.
[ -x "${nsh_bin:-/nonexistent}/bin/nsh" ] ||
  nsh_bin=$(ls -d "$HOME"/.local/share/mise/installs/github-longbridge-nsh/* 2>/dev/null | tail -1)
export PATH="$(dirname "$(command -v cargo)"):${nsh_bin:+$nsh_bin/bin:}/usr/local/bin:/usr/bin:/bin"

echo "nsh: running the GTK host (log: $LOG)"
setsid bash -c 'exec unshare -r --mount --fork "$0" --enter-prefix /bin/sh -c "$1"' \
  "$0" "cd '$PWD' && exec nsh run --target linux" >"$LOG" 2>&1 &
RUN_PID=$!

# Optional cold-start burst: capture the whole X screen while the app starts so
# the first painted frame can be compared with the settled one.
if [ -n "${NSH_SHOT_BURST:-}" ]; then
  mkdir -p "$NSH_SHOT_BURST"
  rm -f "$NSH_SHOT_BURST"/frame-*.png
  screen=${SCREEN%x*}
  burst_width=${screen%x*}
  burst_height=${screen#*x}
  (
    frame=0
    while :; do
      file=$(printf '%s/frame-%04d.png' "$NSH_SHOT_BURST" "$frame")
      scrot -z -a "0,0,${burst_width},${burst_height}" "$file" >/dev/null 2>&1 || rm -f "$file"
      frame=$((frame + 1))
      sleep 0.05
    done
  ) &
  BURST_PID=$!
fi

# The first run compiles the host (about ten minutes on a cold cache), so wait
# for the window rather than for a fixed delay. The window titled after the app
# is what the host maps once the app has painted its first frame.
echo "nsh: waiting for the window (up to ${READY_TIMEOUT}s)"
deadline=$((SECONDS + READY_TIMEOUT))
while :; do
  if xwininfo -root -tree 2>/dev/null | grep -q '"Clash Verge"'; then break; fi
  kill -0 "$RUN_PID" 2>/dev/null || { echo "nsh: the host exited, see $LOG" >&2; exit 1; }
  [ "$SECONDS" -lt "$deadline" ] || { echo "nsh: no window after ${READY_TIMEOUT}s" >&2; exit 1; }
  sleep 1
done

# A plan file drives the window instead of the default single screenshot:
# clicks, resizes and named screenshots (scripts/native-plan.py).
if [ -n "${NSH_SHOT_PLAN:-}" ]; then
  python3 scripts/native-plan.py "$NSH_SHOT_PLAN"
  echo "✓ plan done"
  exit 0
fi

# Two identical frames mean the window has finished painting; a frame that is
# still animating or half-drawn would differ from the next one.
prev=
frame=$OUT/.frame.png
for _ in $(seq 30); do
  sleep 1
  rm -f "$frame"
  scrot -z "$frame" 2>/dev/null || continue
  cur=$(md5sum <"$frame")
  if [ "$cur" = "$prev" ] && [ "$(stat -c %s "$frame")" -gt 20000 ]; then
    mv -f "$frame" "$SHOT"
    echo "✓ $SHOT ($(stat -c %s "$SHOT") bytes)"
    exit 0
  fi
  prev=$cur
done
echo "nsh: the window never stopped changing, the last frame is $frame" >&2
exit 1
