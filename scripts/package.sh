#!/usr/bin/env bash
# Builds the Linux release artifacts into dist/:
#   Clash-Verge-<version>-linux-x86_64.tar.gz
#   Clash-Verge-<version>-x86_64.AppImage
#   clash-verge_<version>_amd64.deb
#
# NSH's release runner needs GTK 4.14+/WebKitGTK 6.0 development packages, which
# the host (Ubuntu 22.04) cannot provide, so packaging runs inside the same
# cached Ubuntu 24.04 userland prefix used for native screenshots. The stable
# mihomo release is prefetched on the host and embedded by the Rust extension's
# build script (docs/p5-packaging.md, docs/core.md).
set -euo pipefail
cd "$(dirname "$0")/.."

ROOT=$PWD
CACHE=${NSH_SHOT_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nsh-native-linux}
ROOTFS=$CACHE/rootfs
TOOLS=$CACHE/tools
MIHOMO_VERSION=v1.19.35
MIHOMO_CACHE=${NSH_MIHOMO_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/clash-verge-nsh/mihomo}
APPIMAGETOOL_URL=https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage

PACKAGES=(
  libgtk-4-1 libwebkitgtk-6.0-4 libsoup-3.0-0 libjavascriptcoregtk-6.0-1
  libglib2.0-dev libgtk-4-dev libwebkitgtk-6.0-dev libsoup-3.0-dev
  libjavascriptcoregtk-6.0-dev pkg-config fonts-dejavu-core fonts-noto-cjk
  gcc libc6-dev binutils dash coreutils git
  gzip file
)
MIRROR=${NSH_SHOT_MIRROR:-http://mirrors.tencentyun.com/ubuntu}
SUITE=${NSH_SHOT_SUITE:-noble}

prefix_is_ready() {
  [ -f "$ROOTFS/.nsh-package-ready" ] &&
    [ "$(cat "$ROOTFS/.nsh-package-ready")" = "$SUITE ${PACKAGES[*]}" ] &&
    [ -x "$ROOTFS/usr/lib/x86_64-linux-gnu/webkitgtk-6.0/WebKitWebProcess" ] &&
    [ -x "$ROOTFS/usr/bin/gzip" ] &&
    [ -x "$ROOTFS/usr/bin/file" ]
}

# Re-executed under `unshare -r`, where it can mount and chroot: /usr and the
# libraries come from the prefix while /home, /data, /tmp, /proc, /sys and /dev
# are the host's, so the repository and the mise toolchain keep their paths.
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
  if [ -f /etc/resolv.conf ]; then
    [ -e "$ROOTFS/etc/resolv.conf" ] || : >"$ROOTFS/etc/resolv.conf"
    mountpoint -q "$ROOTFS/etc/resolv.conf" ||
      mount --bind "$(readlink -f /etc/resolv.conf)" "$ROOTFS/etc/resolv.conf"
  fi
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

prepare_prefix() {
  prefix_is_ready && { echo "prefix: $ROOTFS is up to date"; return; }

  local apt=$CACHE/apt
  mkdir -p "$apt"/{lists/partial,cache/archives/partial,etc,etc/preferences.d,etc/apt.conf.d}
  cat >"$apt/etc/sources.list" <<EOF
deb $MIRROR $SUITE main universe
deb $MIRROR $SUITE-updates main universe
EOF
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
  [ -e "$ROOTFS/usr/bin/cc" ] || ln -sfn gcc "$ROOTFS/usr/bin/cc"
  mkdir -p "$ROOTFS/var/lib/dbus"
  [ -s "$ROOTFS/var/lib/dbus/machine-id" ] || printf '0123456789abcdef0123456789abcdef\n' >"$ROOTFS/var/lib/dbus/machine-id"

  echo "prefix: building the fontconfig cache"
  unshare -r --mount --fork "$0" --enter-prefix /usr/bin/fc-cache -f -s

  echo "$SUITE ${PACKAGES[*]}" >"$ROOTFS/.nsh-package-ready"
  echo "prefix: ready ($(du -sh "$ROOTFS" | cut -f1))"
}

require_command() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "package: missing $1; install it on the host or add it to mise.toml tools" >&2
    exit 1
  }
}

NATIVE=${NSH_PACKAGE_NATIVE:-0}
for tool in node curl tar gzip cargo; do require_command "$tool"; done
if [ "$NATIVE" != 1 ]; then require_command unshare; fi

VERSION=$(node -p "require('./nsh.json').version")
NAME=$(node -p "require('./nsh.json').name")
echo "package: $NAME $VERSION"

ICON=app/assets/logo/icon.png
[ -f "$ICON" ] || { echo "package: missing $ICON" >&2; exit 1; }

# Stable mihomo release: prefetched on the host, embedded by build.rs.
case "$(uname -m)" in
  x86_64) MIHOMO_ASSET=mihomo-linux-amd64-v2 ;;
  aarch64|arm64) MIHOMO_ASSET=mihomo-linux-arm64 ;;
  *) echo "package: unsupported architecture $(uname -m)" >&2; exit 1 ;;
esac
MIHOMO_GZ=$MIHOMO_CACHE/$MIHOMO_ASSET-$MIHOMO_VERSION.gz
if [ ! -s "$MIHOMO_GZ" ]; then
  echo "package: downloading $MIHOMO_ASSET $MIHOMO_VERSION"
  mkdir -p "$MIHOMO_CACHE"
  curl -fsSL --retry 3 -o "$MIHOMO_GZ.$$.tmp" \
    "https://github.com/MetaCubeX/mihomo/releases/download/$MIHOMO_VERSION/$MIHOMO_ASSET-$MIHOMO_VERSION.gz"
  mv "$MIHOMO_GZ.$$.tmp" "$MIHOMO_GZ"
fi
gzip -t "$MIHOMO_GZ"
check_core=$ROOT/.tmp/package-out/mihomo-check
mkdir -p "$ROOT/.tmp/package-out"
gzip -dc "$MIHOMO_GZ" >"$check_core"
chmod 0755 "$check_core"
core_version=$("$check_core" -v | head -n 1 | awk '{print $3}')
rm -f "$check_core"
[ "$core_version" = "$MIHOMO_VERSION" ] || {
  echo "package: $MIHOMO_GZ reports $core_version, expected $MIHOMO_VERSION" >&2
  exit 1
}
echo "package: bundled mihomo $MIHOMO_VERSION ($(stat -c %s "$MIHOMO_GZ") bytes gz)"

# appimagetool is required for the AppImage format; NSH extracts and runs it.
mkdir -p "$TOOLS"
APPIMAGETOOL=$TOOLS/appimagetool-x86_64.AppImage
if [ ! -x "$APPIMAGETOOL" ]; then
  echo "package: downloading appimagetool"
  curl -fsSL --retry 3 -o "$APPIMAGETOOL.$$.tmp" "$APPIMAGETOOL_URL"
  chmod 0755 "$APPIMAGETOOL.$$.tmp"
  mv "$APPIMAGETOOL.$$.tmp" "$APPIMAGETOOL"
fi

if [ "$NATIVE" = 1 ]; then
  echo "package: building natively on the host (NSH_PACKAGE_NATIVE=1)"
else
  prepare_prefix
fi

nsh_dir=$(mise where github:longbridge/nsh 2>/dev/null || true)
[ -x "${nsh_dir:-/nonexistent}/bin/nsh" ] ||
  nsh_dir=$(ls -d "$HOME"/.local/share/mise/installs/github-longbridge-nsh/* 2>/dev/null | tail -1)
[ -x "${nsh_dir:-/nonexistent}/bin/nsh" ] || {
  echo "package: nsh is not installed through mise" >&2
  exit 1
}
CARGO_DIR=$(dirname "$(command -v cargo)")
NODE_DIR=$(dirname "$(command -v node)")
export PATH="$CARGO_DIR:$NODE_DIR:$nsh_dir/bin:/usr/local/bin:/usr/bin:/bin"
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export NSH_BUNDLED_CORE=1
export NSH_MIHOMO_GZ="$MIHOMO_GZ"
export NSH_APPIMAGETOOL="$APPIMAGETOOL"
export LANG=C.UTF-8 LC_ALL=C.UTF-8

echo "package: fetching the extension's cargo dependencies"
cargo fetch --quiet --manifest-path ext/clash-verge-native/Cargo.toml

OUT=$ROOT/.tmp/package-out
rm -rf "$OUT"/appimage "$OUT"/deb
mkdir -p "$OUT/appimage" "$OUT/deb"

run_package() {
  local format=$1 out=$2
  if [ "$NATIVE" = 1 ]; then
    (cd "$ROOT" && nsh package --target linux --format "$format" --out "$out" --icon "$ROOT/$ICON")
  else
    setsid unshare -r --mount --fork "$0" --enter-prefix /bin/sh -c \
      "cd '$ROOT' && nsh package --target linux --format '$format' --out '$out' --icon '$ROOT/$ICON'"
  fi
}

echo "package: building AppImage + tar.gz"
run_package appimage "$OUT/appimage"
echo "package: building deb (re-links the release runner once)"
run_package deb "$OUT/deb"

mkdir -p "$ROOT/dist"
rm -f "$ROOT/dist"/*
cp "$OUT/appimage/$NAME-x86_64.AppImage" "$ROOT/dist/Clash-Verge-$VERSION-x86_64.AppImage"
cp "$OUT/appimage/$NAME.tar.gz" "$ROOT/dist/Clash-Verge-$VERSION-linux-x86_64.tar.gz"
cp "$OUT/deb/$(echo "$NAME" | tr '[:upper:] ' '[:lower:]-')_${VERSION}_amd64.deb" \
  "$ROOT/dist/clash-verge_${VERSION}_amd64.deb"

echo "package: artifacts in dist/"
(cd "$ROOT/dist" && ls -l --time-style=+ . && sha256sum *)
