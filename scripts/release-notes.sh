#!/usr/bin/env bash
# Builds release notes / a changelog from git commits.
#
# The version comes from nsh.json (the single source of truth shared with
# scripts/package.sh). Without --from, the previous v* tag reachable from --to
# (excluding the tag of the current version) is used, so the first release lists
# every commit. Output goes to --out or stdout.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
  cat <<'EOF'
Usage: scripts/release-notes.sh [--version VERSION] [--from REF] [--to REF] [--out FILE]
EOF
}

VERSION=""
FROM=""
TO="HEAD"
OUT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION=${2:?--version needs a value}; shift 2 ;;
    --from) FROM=${2:?--from needs a value}; shift 2 ;;
    --to) TO=${2:?--to needs a value}; shift 2 ;;
    --out) OUT=${2:?--out needs a value}; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "release-notes: unknown argument $1" >&2; usage >&2; exit 1 ;;
  esac
done

[ -n "$VERSION" ] || VERSION=$(node -p "require('./nsh.json').version")

if [ -z "$FROM" ]; then
  current_tag="v$VERSION"
  previous=$(
    git tag --list 'v*' --merged "$TO" |
      while IFS= read -r tag; do
        [ "$tag" = "$current_tag" ] || printf '%s\n' "$tag"
      done |
      sort -V |
      tail -n 1
  )
  if [ -n "$previous" ]; then FROM=$previous; fi
fi

if [ -n "$FROM" ]; then
  range="$FROM..$TO"
  heading="Changes since $FROM"
else
  range=$TO
  heading="Changes"
fi

commits=$(git log --no-merges --pretty=format:'- %s (%h)' "$range")
if [ -z "$commits" ]; then
  commits="- No changes."
fi

notes=$(printf '# Clash Verge %s\n\n## %s\n\n%s\n' "$VERSION" "$heading" "$commits")

if [ -n "$OUT" ]; then
  mkdir -p "$(dirname "$OUT")"
  printf '%s\n' "$notes" >"$OUT"
else
  printf '%s\n' "$notes"
fi
