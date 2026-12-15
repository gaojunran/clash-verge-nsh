# Logo assets

`icon.png` is a 512×512 RGBA PNG copied without changes from upstream
[clash-verge-rev](https://github.com/clash-verge-rev/clash-verge-rev)
`src-tauri/icons/icon.png` at commit `56cae8e98621e87ea6c37953521162d9b1414790`
(the same upstream revision pinned by the workspace dependencies). The upstream
project is licensed under GPL-3.0-only, matching this repository.

`nsh.json` names this same PNG for `icon.linux`, `icon.macos` and
`icon.windows` because NSH only accepts PNG sources and derives the platform
formats itself: Linux 256×256 PNG, macOS `AppIcon.icns` via `sips`/`iconutil`
(all icon sizes up to 1024×1024, upscaled from the 512 source), and Windows
`.ico` plus the embedded executable icon on Windows builds. Upstream's
`src-tauri/icons/` also has `128x128@2x.png` (256×256), `icon.ico` and
`icon.icns`, but NSH rejects non-PNG icons and resizes the PNG itself, so no
separate platform files are needed.
