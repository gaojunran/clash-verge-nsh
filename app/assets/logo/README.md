# Logo assets

The application icon is an original accent-colored mark: a rounded blue square
with a white V (`icon-source.svg`). It replaces the upstream clash-verge-rev cat
icon so the two apps are visually distinct. The wordmark (`wordmark.svg`) is
still the upstream text mark, listed in the repository `NOTICE`.

`scripts/icons/build.mjs` generates everything from `icon-source.svg` and the
accent colors in `theme.json` (`cssVars.light.primary` / `dark.primary`, or
`--accent` / `--accent-dark`):

- `icon.png` — 1024×1024 RGBA PNG, named by `nsh.json` for Linux, macOS and
  Windows. NSH 0.9 only accepts a square PNG source and derives the platform
  formats itself: Linux 256×256 PNG, macOS `AppIcon.icns` via
  `sips`/`iconutil`, and Windows `.ico` (16/20/24/32/40/48/64/256) plus the
  embedded executable icon.
- `icon.icns` — 16–1024 macOS ICNS derived from the same source.
- `icon.ico` — 16–256 Windows ICO derived from the same source.
- `icon-light.svg` / `icon-dark.svg` — the sidebar logo in the light (`#0759BD`)
  and dark (`#54A0FF`) accent.

Run `mise exec -- node scripts/icons/build.mjs` after changing the accent or
source art. The script finds a local Chromium/`chrome-headless-shell` (or `$CHROME`)
to rasterize the SVG with transparency.
