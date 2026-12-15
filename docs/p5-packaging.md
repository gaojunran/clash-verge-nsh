# P5：打包与自动更新方案

> **P5-4 状态（第一批已实现，2026-12-15）**：`mise run package`（`scripts/package.sh`）出
> Linux `tar.gz` + `AppImage` + `deb`，产物在 `dist/`（文件名带版本号，已 ignore）；图标采用上游
> `~/Projects/clash-verge-rev/src-tauri/icons/icon.png`（512×512，复制到 `app/assets/logo/icon.png`）；
> 稳定版 mihomo v1.19.35 由 `build.rs` 内嵌进 Rust 扩展并在首次解析时释放到
> `<home>/core/verge-mihomo`（解析顺序与许可见 `docs/core.md`）；`checkUpdate()` 读取
> `nsh.json` 的 `update.manifest`（`NSH_UPDATE_URL` 可覆盖，默认
> `https://github.com/gaojunran/clash-verge-nsh/releases/latest/download/latest.json`，用户已确认发布仓库为
> `gaojunran/clash-verge-nsh`），
> 首页顶部有可关闭的更新卡片（15 语言），三态（有更新/无更新/网络错误）用本地 HTTP 服务
> 做了端到端截图。与 §0 建议的差异：自动更新第一批采用任务要求的自定义 i18n 更新卡片（不接
> NSH 内置 updater，也不下载/自替换）；文件仍通过 NSH 自带打包生成，未改 NSH。

依据：2026-12-15 在 `main` 上的只读摸底；`nsh 0.9.0 (24aaed6)`（mise 安装的 release；NSH 源码的
`v0.9.0` tag 为 `24aaed6ca`）；上游 `clash-verge-rev` 检出 rev `56cae8e9`（`src-tauri/tauri.conf.json`、
`src-tauri/src/core/updater.rs`）；全部产物放在 `.tmp/p5-package/`，未提交。

## 0. 结论摘要

- **推荐 Linux 产物**：`tar.gz` + `AppImage` + `.deb` 三件套，均由同源打包目录
  `<Name>/` 生成（每种格式一次 `nsh package` 调用），代价几乎为零。
  - **AppImage**：主推的“下载即用”格式，单文件、免 root、无需安装；适合 GitHub Release 直接下载。
  - **deb**：系统安装格式，桌面入口/图标/AppStream/依赖交给包管理器；适合 Debian/Ubuntu 用户。
  - **tar.gz 目录**：唯一能被 NSH 自带更新器原地自替换的 Linux 形态（目录两 rename 原子换入），
    也是 `nsh update-manifest` 要求的更新资产格式；发布包里必须保留。
  - RPM、Flatpak 第二批（NSH 能出 rpm；Flatpak 需要额外 runtime 与 flatpak-builder，且沙箱与后续
    TUN/服务模式有语义冲突）。当前主机未安装 `flatpak-builder`。
- **Windows / macOS 现状**：NSH 0.9.0 没有 NSIS、MSI、dmg。
  - Windows：`<Name>/` + `<Name>.zip` + `<Name>.iss`（Inno Setup 脚本）+ 有 Inno Setup 6 时的
    `<Name>-setup.exe`；MSIX 走 `--format msix`。跨平台打包可用仓库现有 `mise run windows:package`，
    但 `.exe` 图标嵌入和 `ISCC.exe` 编译 setup.exe 只能在 Windows 上做；代码签名也未接入。
  - macOS：`<Name>.app`（ad hoc 或 `--sign` 签名）+ 自更新用 `tar.gz`；`--format pkg` 只面向 Mac App
    Store；没有 dmg 生成器。真机签名/公证需要 Mac 与 Apple 开发者证书，本机无法验证。
- **内核分发**：现状只有**手动**下载按钮（首页 CorePanel / 设置页 Clash 卡片的 “Download core”），
  并非启动时自动下载；离线安装会卡在“无内核”。建议**第一批就把稳定版 mihomo 内嵌进包**：
  构建时下载并按目标架构 gzip 嵌入 Rust 扩展（约 +22.7 MB 压缩体积），首次解析内核时释放到
  `<home>/core/verge-mihomo`；保留 `NSH_CLASH_CORE` → `<home>/core/<core>` 的覆盖顺序和现有下载按钮
  （用于更新内核 / alpha）。理由：离线可用、避免 GitHub 下载在做网络受限地区失败、项目本身
  GPL-3.0 与 mihomo GPL-3.0 兼容；NSH 没有 Tauri `externalBin`，没有现成的外置二进制打包位。
- **自动更新**：**NSH 0.9.0 已经自带 `nsh/updater`**，不需要仿照上游自己写 GitHub API、TLS、下载和
  自替换。能力包括：GitHub Releases / 自有 URL、Ed25519 签名 manifest（`latest.json` +
  `latest.json.sig`）、断点续传、SHA-256/大小校验、可选 zstd delta、下载到应用数据目录、`promptForUpdate`
  内置提示、目录级原子换入、`installOnQuit`，以及 OTA `.nshpkg`（可选，不是本期必需）。
  - 限制：只有**用户可写的目录安装**（解压的 tar.gz）能可靠地 `canInstall=true` 原地替换；AppImage 的
    FUSE squashfs 挂载只读、deb 的 `/usr/lib/<id>` 归 root/包管理器管，正常情况二者 `canInstall=false`
    （例外/坑：AppImage 用 `APPIMAGE_EXTRACT_AND_RUN=1` 解到 `/tmp` 可写目录时 `canInstall()` 可能误报 true，
    但只替换临时解压目录而不是原 `.AppImage`，因此客户端必须识别安装形态，不能只看 `canInstall`）。
    内置 `promptForUpdate` 在 `canInstall=false` 时只会打开 `update.url`，而 `nsh update-manifest`
    写的 `update.url` 是 `.tar.gz` 归档，不是 AppImage/deb 或 Release 页面——这是必须补的体验缺口。
  - **推荐（P7 已落地为自有链路）**：`nsh.json` 只配置 `update.publicKey`（唯一公钥位置），CI 用
    `scripts/update-manifest.mjs` 生成签名 manifest（与 `nsh update-manifest` 同 framing，见 §3.6）；
    应用内用自定义更新 UI（调用 `Native.checkUpdate`/`downloadUpdate`/`installUpdate`/`restartUpdate`，15 语言 i18n）：
    - 可自更新（`canInstall === true` **且**不是 AppImage/deb/rpm/Flatpak 等系统/只读形态；例如 `$APPIMAGE`
      未设置且可执行文件不在 `/usr/lib/` 等系统路径）：下载进度 → 安装并重启 / 退出时安装；
    - 否则（AppImage/deb 等）：只用 manifest 的**已验签 `version`/`notes`**，按钮
      `openUrl("https://github.com/gaojunran/clash-verge-nsh/releases/tag/v<version>")` 打开发布页，
      不直接打开 `update.url` 的 tar.gz。
  - 过渡期可用内置 `promptForUpdate({ quiet: true })` 零 UI 快速接通（固定英文文案，且
    AppImage/deb 会打开 tar.gz 下载链接）；不建议把它当最终形态。
- **建议第一批范围（P5-A）**：Linux x64 三产物 + 应用图标/store 元数据 + 打包脚本与 CI +
  内嵌稳定版 mihomo 与离线验收（详见 §5）。自动更新放第二批（P5-B），因为它依赖 key/发布流程
  和格式定稿，且自定义多语言 UI 是本项目自己的工作量。

## 1. NSH 0.9.0 的打包能力

### 1.1 target × format 矩阵（源码 + `nsh package --help` 实测）

| target | 默认产物 | 额外 `--format` | 产物文件（Linux 实测） | 备注 |
|---|---|---|---|---|
| `linux` (GTK 4) | 目录 + `.tar.gz` | `appimage`、`flatpak`、`deb`、`rpm` | 目录 `<Name>/`；`<Name>.tar.gz`；AppImage `<Name>-x86_64.AppImage`；deb `<pkg>_<version>_amd64.deb`；rpm `<pkg>-<version>-1.x86_64.rpm`；flatpak `flatpak/<id>.yml`（有 flatpak-builder 才出 `.flatpak`） | 默认目录已有 `.desktop`、`<id>.metainfo.xml`、有 icon 时 `<id>.png` |
| `macos` (AppKit) | `.app`（ad hoc 签名；`--sign` 可 Developer ID/Apple Development） | `pkg`（Mac App Store，需 `--sign`/`--profile`/`--installer-sign`） | `<Name>.app`；`<Name>.pkg`；`--arch arm64\|x86_64\|universal` | **无 dmg**；自更新归档是 `tar.gz`（保留签名/链接/权限），公证/stapling 后要重新打包 |
| `windows` | 目录 + `.zip` | `msix`（+ `--sign cert.pfx` 可用 OpenSSL/osslsigncode） | `<Name>\`、`<Name>.zip`、`<Name>.iss`，有 `ISCC.exe` 时 `<Name>-setup.exe`；msix `<Name>.msix` | **无 NSIS、无 MSI**；Inno Setup 6 生成 per-user 安装器（无需管理员，装到 `%LOCALAPPDATA%\Programs\<Name>`，同 id 原地升级）；`.exe` 图标只在 Windows 上嵌入 |
| 其它 | iOS `.ipa`/`.app`、`ios-simulator .app`、Android `.apk`/`aab`、Web 静态站、TUI 目录+tar.gz | — | — | 本项目桌面端暂不需要；GPUI 打包已移除（用于嵌入） |

`nsh package` 使用预编译 runtime 或为本应用编译 release runner。**Rust 扩展（nshm）会被静态链进 runner**：
本仓库有 `ext/clash-verge-native`，因此打包机必须有 Cargo + GTK4/WebKitGTK 6.0 的 `-dev` 包才能构建
runner；打包机会先尝试“只链应用用到的部分”，失败时对无原生依赖的 TSX 应用回落预编译 runtime，但
本应用的 `clash-verge-native` 模块缺失不可接受（在 host 上直接跑会报
`failed to run custom build command for gdk4-sys` 然后 `error building the release runner for Linux failed`）。
所以 P5 的打包环境应固定为带 GTK4/WebKitGTK6 dev、gcc、Cargo、gzip、tar 的 Ubuntu 24.04 容器/前缀
（仓库已有 `scripts/native-shot.sh` 的 noble chroot 可复用；本次实测首次冷构建 runner 花了 11m 0s）。

### 1.2 元数据、图标、文件名从哪来

`nsh.json`（`nsh package` 读取；命令行参数覆盖同名项）：

| 字段 | 默认 | 作用 / 证据 |
|---|---|---|
| `name` | entry 所在目录名 | 显示名、输出目录/归档/AppImage 名、Linux 可执行名（去掉非字母数字：`Clash Verge` → `ClashVerge`）、Windows 安装目录/开始菜单、macOS `.app` 名 |
| `id` | 必填 | 反向域名：`<id>.desktop` 名、`StartupWMClass`、deb/rpm 安装到 `usr/lib/<id>`、Android 包名、MSIX identity 默认值 |
| `version` | `"1.0.0"` | 用户可见版本；必须合法 semver（启用 updater 时强制）；deb/rpm 文件名与版本、`CFBundleShortVersionString`、Inno Setup 版本、AppStream release、更新 manifest |
| `build` | `1` | 递增的构建号；`CFBundleVersion`、`versionCode`、`shellInfo().build`、OTA 包回滚基线 |
| `icon` | 无 | **必须是 PNG**（SVG 不支持；当前 `app/assets/logo/*.svg` 不能直接用，需渲染成 PNG）。单个正方形 PNG（理想 1024×1024）或按平台对象 `{macos,windows,linux,ios,android,web}`，路径相对 `nsh.json`；Linux 复制/缩放为 256×256 `<id>.png`；macOS 用 `sips` 转 `AppIcon.icns`（图案自动内缩到 1024 的 824 画布）；Windows 仅在 Windows 打包时嵌入 exe 并写 `nsh/icon.ico`；**AppImage 强制要求 icon**（缺失直接报 `an AppImage needs an icon: set \`icon\` in nsh.json`）。上游检出已有可用 PNG：`~/Projects/clash-verge-rev/src-tauri/icons/icon.png`（512×512 RGBA）及 `128x128@2x.png`（256×256）；也可从 `app/assets/logo/icon-light.svg`（512×512 viewBox）渲染 1024 PNG；macOS 若要严格保持圆角留白可另给 `icon.macos` PNG |
| `store` / 同目录 `store/` | 无 | `store.linux` 的 `license`、`developer`、`homepage`、`categories`、`screenshots`，以及各 locale 的 `subtitle`/`description`/`keywords`；写进 AppStream metainfo 和 deb 的 Maintainer/Description/Homepage；当前仓库没有，生成出来只有 `Summary/Description = Clash Verge`、`Maintainer: Clash Verge`（`linux_pkg.rs` 的 `Meta::of` 用 `store.developer.unwrap_or(app.name)`） |
| `updater` | 无 | 见 §3；设置后 `nsh package` 额外写资产 `nsh-updater.json` 并复制平台更新归档 `<sanitized-name>-<version>-<os>-<arch>.(tar.gz\|zip)` |
| `linux.flatpak` | GNOME runtime `49` | `runtimeVersion`、`finishArgs`（默认 `--share=ipc --socket=wayland --socket=fallback-x11 --device=dri --share=network`） |
| `windows.identityName` / `windows.publisher` / `windows.publisherDisplayName` | id / `CN=<name>` | MSIX 身份；签名证书 subject 必须等于 `publisher` |
| `macos.infoPlist` / `macos.entitlements` / `macos.extensions` / `macos.activationPolicy` | — | Info.plist 键、Hardened Runtime entitlements、嵌入 `.appex`、菜单栏应用 |
| `schemes` / `fileTypes` / `singleInstance` | — | 注册 URL scheme、文件类型、单实例（Linux/Windows 第二实例转交） |
| `dataDir` / `logDir` | — | 覆盖数据/日志目录；只在显式声明时写入 `app.json`（dataDir 支持 `${homeDir}` 前缀） |

**命名规则实测**：

- Linux 目录/归档用原始 `name`：`Clash Verge/`、`Clash Verge.tar.gz`、`Clash Verge-x86_64.AppImage`（含空格、无版本号）。
- deb 名用小写并把非法字符换 `-`：`Clash Verge` → `clash-verge_0.1.0_amd64.deb`；rpm
  `clash-verge-0.1.0-1.x86_64.rpm`；预发布 `1.2.0-beta.1` 变 `1.2.0~beta.1`（deb/rpm 排序）。
- 更新归档由 `updater::platform_archive_name` 把非字母数字换 `-`：
  `Clash-Verge-0.1.0-linux-x86_64.tar.gz`（macOS 是 `.tar.gz`，Windows 是 `.zip`）。
- 版本/构建号来自 `nsh.json`，也可 `--app-version 1.2.3 --build 42`；当前仓库 `version=0.1.0`, `build=1`。

### 1.3 Linux 实测产物

环境：主机 Ubuntu 22.04 没有 GTK4≥4.14 的 dev 包，所以在仓库已有的 noble 前缀里执行
（`unshare -r --mount --fork scripts/native-shot.sh --enter-prefix ...`，`/home`、`/data`、`/tmp` 绑进 chroot）。
noble 前缀缺 `gzip`，把宿主的 gzip 放到 `.tmp/p5-package/bin/gzip` 并加进 PATH 后 `tar -czf` 成功。
AppImage 需要 `appimagetool`：已下载到 `.tmp/p5-package/tools/appimagetool-x86_64.AppImage` 并设置
`NSH_APPIMAGETOOL`；NSH 调用它时自带 `APPIMAGE_EXTRACT_AND_RUN=1`（无 FUSE 也能构建）。

**最小 fixture（无 Rust 扩展、带 icon）验证格式文件名/结构**（`.tmp/p5-package/mini-out`、`mini-deb`）：

- `nsh package --target linux --format appimage --icon <png> --out ...` 产出：
  `Mini Test-x86_64.AppImage` 23,431,672 B、`Mini Test.tar.gz` 24,463,891 B、目录 `Mini Test/`（53 MB 解包，
  runner 54,747,192 B）、`Mini Test.AppDir/`（保留在输出目录）。
- AppDir 内容（`AppRun` + `usr/lib/com.example.mini/MiniTest` + `usr/bin/MiniTest` 符号链接 +
  `usr/share/applications/<id>.desktop` + `usr/share/icons/hicolor/256x256/apps/<id>.png` +
  `usr/share/metainfo/<id>.metainfo.xml` + 顶层 `.desktop`/`.png`/`.DirIcon`）；`AppRun` 是
  `exec "$HERE/usr/lib/<id>/<executable>" "$@"`。
- `--format deb` 产出 `mini-test_1.2.3_amd64.deb` 24,257,614 B，`dpkg-deb -I`：
  `Depends: libgtk-4-1, libwebkitgtk-6.0-4`，`Maintainer: Mini Test`，`Section: misc`，无 scripts；
  `dpkg-deb -c` 证实布局 `/usr/lib/<id>/{executable,nsh/…}`、`/usr/bin/<exe>` 指向
  `../lib/<id>/<exe>`、`.desktop`/图标/metainfo 在 `/usr/share` 下；`dpkg-deb -x` 解到临时根
  `.tmp/p5-package/mini-deb-root` 正常（53 MB）。
- 没有 icon 时实测：先正常产出目录和 `Mini Test.tar.gz`，随后报
  `error an AppImage needs an icon: set \`icon\` in nsh.json` 退出（输出目录会留下 `.AppDir`）；
  AppImage icon 不能缺。
- `--format rpm` 实测产出 `mini-test-1.2.3-1.x86_64.rpm`（`rpm -qip`：`Name: mini-test`, `Version: 1.2.3`,
  `Release: 1`, `Architecture: x86_64`, `License: Unspecified`（没有 `store.linux.license` 时）,
  `Signature: (none)`；`rpm -qlp` 文件布局同 deb：`/usr/bin/<exe>`、`/usr/lib/<id>/…`、
  `/usr/share/{applications,icons/hicolor/256x256/apps,metainfo}`）。
- `--format flatpak` 实测：无 `flatpak-builder` 时警告 `flatpak-builder is not installed: wrote .../flatpak/<id>.yml only`，
  只生成 `flatpak/<id>.yml`（`runtime: org.gnome.Platform`、`runtime-version: '49'`、`sdk: org.gnome.Sdk`、
  `finish-args` 默认 5 项、模块源码 `type: archive` 指向 `../<Name>.tar.gz`）。
- 最小 fixture 的 AppImage 与 deb 解包后的二进制都已在 noble chroot + Xvfb 下冒烟：
  `APPIMAGE_EXTRACT_AND_RUN=1 "./Mini Test-x86_64.AppImage"` 和
  `usr/lib/com.example.mini/MiniTest` 均成功映射 390×720 窗口 `"Mini Test"`（类名 `com.example.mini`），
  X11 截图 `.tmp/p5-package/mini-appimage-run.png`、`mini-deb-run.png`；日志只有非致命 GTK
  locale/at-spi 警告。证明 AppImage/deb 的布局和 runner 装载路径在无桌面 Xvfb 下可运行；未验证 FUSE
  挂载（用了 extract-and-run）、桌面集成、托盘/主题等。

**本仓库真实应用**（`.tmp/p5-package/plain/Clash Verge/`，已成功构建 release runner 后）：

- 目录 44 MB：`ClashVerge` 42,211,312 B（runner 按需链接后比预编译 54.7 MB 小，且只 NEEDED
  `libgtk-4.so.1`/Pango/Cairo/GLib 等，**不需要 WebKitGTK 6.0**）、`nsh/bundle.nshc` 2,620,284 B、
  `nsh/app.json`（name/id/version/appearance/window/application/singleInstance/schemes）、`nsh/assets/…`
  （SVG 图标资源）、`<id>.desktop`（`Exec=ClashVerge %u`，`MimeType=x-scheme-handler/clash`）、
  `<id>.metainfo.xml`（只有 name/summary/description=Clash Verge，因为没有 store 元数据）。
- 当前 `nsh.json` **没有 `icon`**，所以输出里没有 `<id>.png`，`--format appimage` 不能直接成功；
  实测时必须临时 `--icon .tmp/shots/clash-verge-native.png`。
- 可执行文件 `readelf --version-info` 最高要求 **GLIBC_2.39**（noble/Ubuntu 24.04 基线）；在 Ubuntu 22.04
  上跑会因 glibc/GTK 版本不满足而失败；官方文档建议在够老的发行版上打包，Noble 是当前现实基线
  （GTK 4.14 最早在 noble 提供）。
- deb 的 `Depends` 硬编码包含 `libwebkitgtk-6.0-4`，即使本应用没有链接 WebKitGTK（`linux_pkg.rs`
  `DEB_DEPENDS` 常量，NSH 0.9.0 行为）；会导致不必要的下载/依赖缺失风险，后续可给 NSH 上游反馈或接受。
- 带 `--icon` 重新打包的本应用默认产物（`.tmp/p5-package/main-out`）：`Clash Verge.tar.gz` 18,864,646 B，
  目录 44 MB（`ClashVerge` 42,211,312 B、`nsh/bundle.nshc` 2,620,284 B、`nsh/app.json`、`<id>.png`
  20,953 B、`<id>.desktop` 241 B（含 `Icon=<id>`；无 icon 时该行缺失）、`<id>.metainfo.xml` 514 B）；
  tar 内 67 个文件/目录项，顶层目录 `Clash Verge/`。
- 用 isolated `XDG_*`（不碰真实用户数据）在 noble chroot + Xvfb 下启动解包目录的
  `Clash Verge/ClashVerge`：成功映射 1100×720 窗口 `"Clash Verge"`（WM_CLASS
  `io.github.clash-verge-rev.clash-verge-nsh`），X11 截图 `.tmp/p5-package/main-dir-run.png`；日志有
  `cannot make the app open x-scheme-handler/clash (xdg-mime)` 警告（无桌面/无 mime 注册，不影响窗口启动）
  及 at-spi/locale 警告。
- 本应用 AppImage/deb 实测结果：见下方“主应用三格式”记录。

### 1.4 NSH 打包的坑与约束

- **没有 `bundle.externalBin`/自定义 `resources` 字段**：不能像 Tauri 的
  `"externalBin": ["sidecar/verge-mihomo", "sidecar/verge-mihomo-alpha"]` 那样声明内核二进制；
  `nsh.json` 也没有打包前后钩子。第三方二进制只能走“构建进 Rust 扩展”或改 NSH/自定义重打包。
- **icon 缺失是硬伤**：AppImage 直接 bail；Linux 其他格式虽能出，但没有桌面图标，desktop 文件的
  `Icon=<id>` 会指向不存在的 `<id>.png`。macOS/Windows 也各自依赖 icon。
- **AppImage 工具链外部依赖**：`appimagetool`（`NSH_APPIMAGETOOL` 或 PATH）；输出目录保留
  `<Name>.AppDir`（CI 要清理或发布时排除）；AppImage 不内置 GTK/WebKit，依赖目标系统库；
  AppImage 文件名带空格且不带版本号；没有 AppImage 签名。
- **tar.gz 调用外部 `tar`/`gzip`；AppImage 调用的 `appimagetool` 还需要 `file`（libmagic）**：
  打包环境必须装 `gzip`、`tar`、`file`（noble 最小前缀默认没有 gzip 和 file；本次 chroot 里 tar 因缺 gzip
  失败、appimagetool 因缺 file 失败，均需补装）。
- **deb/rpm 是未签名包**：NSH 只生成包，不签名、不建仓库；发布仓库需自己 `rpm --addsign`/
  `dpkg-sig`/`apt-ftparchive` + Release.gpg，临时目录安装/仓库升级语义都要另验。
- **Flatpak**：只写 `flatpak/<id>.yml`；有 `flatpak` + `flatpak-builder` 才构建 `.flatpak`，需要
  `org.gnome.Platform` 49 runtime；本机无这些工具，只能看 manifest 输出。App 需要网络权限（默认
  `finishArgs` 已含 `--share=network`），TUN/系统服务在沙箱不可用（项目本身 P2 范围已排除 TUN）。
- **macOS/Windows**：macOS 需 Mac + Xcode CLT（`codesign`/`sips`/`productbuild`），签名公证在 NSH 外
  用 `notarytool`/`stapler` 完成，然后重新 `tar -czf`（保留签名/硬链接/权限）给 updater；Windows
  `.exe` 图标嵌入与 Inno Setup 只能在 Windows 做（Linux 上可生成 `.zip`/`.msix`，但 exe 图标保持默认）。
- **打包耗时长 / 每次调用都重链**：冷构建 release runner（fat LTO/单 codegen，仓库有 upstream git 依赖）
  实测 11 分钟；`nsh package` 每次调用都会重写 `.nsh/rust-describe/<target>-app/main.rs`（即使内容不变，
  mtime 也更新），触发最终应用 crate 的 rustc/LTO 重编译（实测本次 mtime 11:40:51，初版产物 11:36:18，
  约 4–5 分钟/次）。CI 需缓存 Cargo 依赖与 `target/runner`，并把本仓库需要的
  `CARGO_NET_GIT_FETCH_WITH_CLI=true` 带入（本环境 libgit2 访问 GitHub 失败）；一次 `--format deb` 或
  `--format appimage` 都会顺带产出目录和 `.tar.gz`，所以 Linux 三格式只需跑 **2 次**（appimage + deb），
  不要额外跑一次默认格式。

### 主应用三格式记录

- 默认输出（`.tmp/p5-package/main-out`，带 `--icon .tmp/shots/clash-verge-native.png`）：目录 `Clash Verge/` 44 MB
  （`ClashVerge` 42,211,312 B、`nsh/bundle.nshc` 2,620,284 B、`nsh/app.json` 345 B、`<id>.png` 20,953 B、
  `<id>.desktop` 241 B 含 `Icon=<id>`、`<id>.metainfo.xml` 514 B）；`Clash Verge.tar.gz` 18,864,646 B
  （67 个 tar 条目）。名字仍为原始 name，不带版本。
- AppImage（`.tmp/p5-package/main-appimage`）：`Clash Verge-x86_64.AppImage` **18,151,928 B**。NSH 已生成完整
  `Clash Verge.AppDir/`（AppRun 129 B、顶层 `.desktop`/`.png`/`.DirIcon`、`usr/bin/ClashVerge` 符号链接、
  `usr/lib/<id>/ClashVerge` 42,211,312 B 及 `nsh/`、`usr/share/{applications,icons/hicolor/256x256/apps,metainfo}`）；
  NSH 在 chroot 调用 `appimagetool` 时因 chroot 缺 `file` 命令失败
  （`appimagetool failed: ... ERROR: file command is missing but required`），随后用与 NSH 相同的参数
  （`ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 appimagetool --no-appstream "Clash Verge.AppDir" "Clash Verge-x86_64.AppImage"`）
  在宿主机完成，产物为 static-pie ELF。**CI 打包环境必须安装 `file`（libmagic）**。
- 主 AppImage 冒烟：noble chroot + Xvfb，isolated `XDG_*`，`APPIMAGE_EXTRACT_AND_RUN=1` 启动，成功映射
  1100×720 窗口 `"Clash Verge"`（WM_CLASS `io.github.clash-verge-rev.clash-verge-nsh`），截图
  `.tmp/p5-package/main-appimage-run.png`（83 KB）；日志只有 `x-scheme-handler/clash` xdg-mime 注册失败
  （无桌面）与 locale/at-spi 警告。未验证 FUSE 挂载/桌面集成。
- deb（`.tmp/p5-package/main-deb`）：`clash-verge_0.1.0_amd64.deb` **18,695,958 B**；`dpkg-deb -I`：
  `Package: clash-verge`, `Version: 0.1.0`, `Architecture: amd64`, `Maintainer: Clash Verge`,
  `Installed-Size: 43890`, `Depends: libgtk-4-1, libwebkitgtk-6.0-4`, `Section: misc`, `Priority: optional`,
  `Description: Clash Verge`，无 maintainer scripts；`md5sums` 58 行。`dpkg-deb -c`：`/usr/bin/ClashVerge`
  → `../lib/<id>/ClashVerge`，`/usr/lib/<id>/{ClashVerge,nsh/...}`，`/usr/share/applications/<id>.desktop`、
  `/usr/share/icons/hicolor/256x256/apps/<id>.png`、`/usr/share/metainfo/<id>.metainfo.xml`（同 AppImage 的
  AppDir 布局）。对比：默认目录 tar.gz 18,864,646 B，AppImage 18,151,928 B；deb 18,695,958 B。
- 临时根安装验证（不改宿主系统）：
  `dpkg --root=$PWD/.tmp/p5-package/main-dpkg-root --admindir=... --force-not-root --force-depends --force-architecture -i clash-verge_0.1.0_amd64.deb`
  成功输出 `Setting up clash-verge (0.1.0) ... clash-verge 0.1.0 install ok installed`，`dpkg-query -W` 显示
  `clash-verge 0.1.0 install ok installed`；仅因临时根没有依赖包报 depends 警告、以及宿主 dpkg 的
  `touch /run/needrestart/unpacked` 噪声（无 maintainer scripts，不影响落盘）。从临时根
  `usr/lib/<id>/ClashVerge` 在 chroot+Xvfb 下启动，成功映射 1100×720 窗口 `"Clash Verge"`（截图
  `.tmp/p5-package/main-deb2-run.png`，83 KB）；日志同样只有 xdg-mime/locale/at-spi 警告。
- 三种真实形态（解包目录 / AppImage / deb 解出的二进制）都已在无桌面 chroot+Xvfb 下映射同一 1100×720
  窗口；用隔离的 `XDG_DATA_HOME`/`XDG_CONFIG_HOME`/`XDG_CACHE_HOME`，未触碰真实用户数据。只验证了窗口
  启动/装载，没有验证真实桌面单击、FUSE 挂载、菜单/图标缓存、系统代理、内核启动（本构建未内置内核且
  未下载）。

## 2. 内核（mihomo）分发

### 2.1 现状（`docs/core.md` + 源码核对）

- 定位顺序：`NSH_CLASH_CORE`（存在但不可执行直接报错）→ `<home>/core/<clash_core>`
  （`verge.yaml` 的 `clash_core`，稳定 `verge-mihomo` / alpha `verge-mihomo-alpha`）→ `PATH`。
- 下载器：`coreDownload()` → `core/download.rs`；读 GitHub Releases `version.txt`（alpha 用
  `Prerelease-Alpha/version.txt`）→ 按 `os/arch` 映射资产名（`mihomo-linux-amd64-v2` 等）→ 下载 `.gz`/`.zip`
  （上限 64 MB）→ 解包到同目录临时文件 `0755` + `sync_all` → 执行 `<staged> -v` 校验版本与 release 一致 →
  同目录 `rename` 原子替换。下载器使用真实 HTTPS + 系统 CA（与内核 client 的空 trust store 不同）。
- **实际 UI 触发**：`CorePanel`（首页、CorePanel.tsx:128）和 `SettingsPage.tsx:538` 都有
  “Download core” 按钮，调用 `Native.coreDownload()`；`App.tsx`/`Home.tsx` **没有启动时自动下载**，
  内核缺失时 `coreStart()` 失败、页面显示错误。所以 `docs/core.md` 说的“首次运行下载”实际是
  “首次运行时用户手动点按钮下载”；纯离线或 GitHub 不可达时无法起内核。
- 体积：`.tmp/core/verge-mihomo`（v1.19.35 linux amd64，Go 静态链接、stripped）60 MB；`gzip -9`
  22,617,244 B；GitHub 官方 `mihomo-linux-amd64-v2-v1.19.35.gz` Content-Length 22,771,378 B。
- 许可：本仓库 `LICENSE` 是 GPL-3.0，上游 MetaCubeX/mihomo 是 GPL-3.0（二进制 `-v` 显示
  `Mihomo Meta v1.19.35 linux amd64 with go1.26.12`），分发兼容；需要附带 GPL 文本/源码获取方式与
  mihomo 的版本/版权声明（及对应源码 tag）。

### 2.2 方案比较

| 方案 | 做法 | 优点 | 缺点/风险 | 结论 |
|---|---|---|---|---|
| A. 保持首启下载 | 现在的手动按钮，最多加启动提示/自动下载 | 包最小（+0 B）；内核可独立更新、alpha 免费 | 离线/墙内 GitHub 不可达时首启不可用；用户需先懂“下载内核”；与上游预置体验不一致 | 不单独作为 P5 方案 |
| B. 依赖 `externalBin` 内置 | Tauri 上游做法 | 安装即用、卸载同包、签名随包 | **NSH 0.9.0 没有 `externalBin`**；不能直接用；改 NSH 需上游评审与发版 | 不可行（除非推动 NSH 上游加字段） |
| C. **构建期把稳定版 mihomo 嵌入 Rust 扩展** | build-time 下载/缓存对应目标的 `.gz`（或 CI 提供 `NSH_MIHOMO_GZ`），`include_bytes!` 进 `clash-verge-native`；首次解析/启动时在后台解压到 `<home>/core/verge-mihomo.tmp`，校验 `-v` 等于内置版本后 rename；无网络依赖；`NSH_CLASH_CORE` 和 `<home>/core` 已有文件仍优先；保留 Download core 按钮用于升级/alpha | 所有 NSH 产物（tar.gz/AppImage/deb/Flatpak/Windows/macOS）自动带内核；离线可用；不改 NSH；只给稳定版，体积可控（+~22.7 MB 压缩，首次运行解压 60 MB 到数据目录）；已有下载器继续服务升级/alpha；可做 `NSH_BUNDLED_CORE=0` 开发构建不嵌入以保持 `nsh run` 快 | 需要 build.rs 按 target 映射资产并缓存/预取（仓库规定不提交二进制，CI 需把 mihomo 缓存进构建缓存/下载）；首次启动多 ~1s 解压 + 60 MB 数据目录占用；没有内置 alpha（仍走下载）；需加 GPL/NOTICE 与离线测试 | **推荐** |
| D. 打包后注入/二次封装 | `nsh package` 后往目录/AppDir/包里塞二进制 | 不用改 Rust 代码 | NSH 一次调用就同时生成目录+tar+AppImage+deb，没有插入钩子；要自己重做 tar/AppImage/deb/Flatpak 甚至 Windows/macOS；容易与 NSH 升级脱节 | 不推荐 |
| E. 当作 crate asset（`assets!()`） | 把 gz 放扩展 crate 的 `assets/`，`registry.assets()` 随包 | 看似“官方资产通道” | 资产是给图片/字体/`fetch("asset:/…")` 的静态文件抽象，运行期要拿到宿主上的真实路径并执行需要额外路径推断（Linux/macOS/Windows/AppImage/deb/Flatpak 各不相同）；且 `assets!()` 会整目录发布、跨平台架构选择麻烦 | 不如 C 直接，不推荐 |

**C 方案实现要点（建议，不改 NSH）**：

- 位置：`ext/clash-verge-native/build.rs` + 一个小模块；**只对桌面 target 嵌入**（wasm32 保持现有空实现，
  遵守项目 wasm32 可编译约束）。build.rs 只在缺缓存时按 `target_os`/`target_arch` 下载对应资产到
  `OUT_DIR` 或仓库缓存（不提交二进制），用 `CARGO_NET_OFFLINE`/CI 预取，`NSH_BUNDLED_CORE=0` 可关闭；
  固定 `MIHOMO_VERSION=v1.19.35` 并校验解压后 `-v` 输出。
- 资产映射：`x86_64-unknown-linux-gnu` → `mihomo-linux-amd64-v2-v<ver>.gz`，`aarch64-unknown-linux-gnu` →
  `mihomo-linux-arm64-v2-…`，Windows `mihomo-windows-amd64-v2-…`/`windows-arm64-v2-…`，macOS
  `mihomo-darwin-amd64-v1.19.35.gz` 等（以 mihomo release 实际资产名为准，需在 CI 校验 HTTP 200 与 SHA-256）。
- 运行期：解析 `<home>/core/<clash_core>` 时，若目标不存在，后台把内嵌 `gzip` 解到同目录临时文件
  `verge-mihomo.tmp-<pid>`，`chmod 0755`、`sync_all`，校验 `-v` 含 `MIHOMO_VERSION`，再 `rename` 原子落位；
  若用户已有该文件（含之前 Download core 更新到的新版本），**不覆盖**，避免内置旧版把用户新内核降级。
  并发启动由单实例保证；失败保留错误给 UI，不阻塞窗口首帧。
- 许可与说明：仓库已 GPL-3.0；随包附 `mihomo` GPL-3.0 文本、版本/tag、对应源码获取地址（发版页/关于页）。

### 2.3 离线与体验

- 采用 C 后：全新安装断网也能 `coreStart`；用户仍可在设置里点 “Download core” 主动更新到最新
  GitHub release（写入 `<home>/core` 覆盖优先），或使用 `NSH_CLASH_CORE` 指定自备内核。
- 若暂不做 C：至少要在启动时检测内核缺失并自动/引导下载，且给出离线安装说明（把 mihomo 放进
  `<home>/core/verge-mihomo` 或设 `NSH_CLASH_CORE`）；这仍无法满足真正离线首启。
- 内嵌版本策略：构建时固定 `MIHOMO_VERSION`（例如 v1.19.35）并校验下载资产版本；发布新应用才升级
  内置内核；单独下载内核不要求发版。

## 3. 自动更新

### 3.1 上游（Tauri 版）做法（源码核对）

`clash-verge-rev/src-tauri/tauri.conf.json`：

- `bundle.externalBin = ["sidecar/verge-mihomo", "sidecar/verge-mihomo-alpha"]`，`createUpdaterArtifacts: true`。
- `plugins.updater.pubkey`（minisign 公钥）+ `endpoints`：
  `https://github.com/clash-verge-rev/clash-verge-rev/releases/download/updater/update.json` 及两个镜像
  （`update.hwdns.net`、`gh-proxy.org` 前缀代理）；Windows `installMode: "passive"`。
- `core/updater.rs`：`SilentUpdater` 后台定时检查，缓存 `app_home/update_cache/pending_update.bin` +
  `pending_update.json`，按平台下载重试（多 source + 30 秒吞吐下限），安装并处理 Windows NSIS 参数；
  前端/命令有手动安装/取消。Linux 下由 `tauri-plugin-updater` 处理更新产物（upstream 的 AppImage
  是主要自更新形态）。

### 3.2 NSH 0.9.0 已有能力（源码 + `v0.9.0` 文档）

**结论：有更新器，而且是完整的签名更新链路，不需要从零写。**

- 配置 `nsh.json "updater"`：
  - `github: "owner/repo"`：manifest 固定在
    `https://github.com/<owner>/<repo>/releases/latest/download/latest.json`（**不用 GitHub API**，
    无 60 次/小时限流，自动跳过 draft/prerelease）。
  - `url: "https://…/latest.json"`：自有主机（必须 `publicKey`；HTTPS；载荷相对 URL 相对 manifest）。
  - `publicKey`: `nsh keygen keys/update` 生成 Ed25519 公钥（base64 32 字节，`.pub` 文件内容整段）；
    `github` 也建议配置，配置后拒绝未签名 manifest；不配置则 github 源接受无签名（不推荐）。
  - `channels`: 命名通道到 manifest URL（需 publicKey）。
  - `source: "runtime"` + `publicKey`：包内不写死来源，应用代码调用
    `checkForUpdate({ url })` / `checkForPackage({ url })` 在运行时传 manifest 地址（仍由包内公钥验签）；
    `allowHttp: true` 仅对 runtime 来源允许明文 HTTP（也可只用于本机测试）；有默认 `github`/`url`
    时仍可不传 `url` 用默认源。若以后要提供“自定义更新源/镜像”，这是 NSH 0.9.0 的官方入口。
  - `packages`: OTA `.nshpkg` 信任根（可选，后续只发 TSX/快速修复时用）。
- `nsh package`（配置了 `updater` 时）：
  - 把 `{id, version, build, github/url/channels/publicKey, packages…}` 写进包内资产
    `nsh/assets/nsh-updater.json`（运行时读它，不读代码传的地址）；
  - 额外复制更新归档 `<Sanitized-Name>-<version>-<os>-<arch>.(tar.gz|zip)`。
- `nsh update-manifest <archives…>`：
  - 读取 `nsh.json` 的 id/version/updater，写入 `latest.json` + `latest.json.sig`（用 `--key` 签；
    会校验收到的 key 是否与 `updater.publicKey` 匹配，否则报错）；
  - `--base-url https://github.com/<owner>/<repo>/releases/download/v<version>` 固定每个归档的
    绝对 URL（不传会警告：相对 URL 跟着 `releases/latest/download/` 飘，下一次发布可能 404）；
  - `--notes CHANGES.md` 写 release notes，`--notes zh-TW=…` 可写多语言（`notes.<tag>.md` + SHA-256）；
  - `--previous <旧归档>` 生成 zstd patch（`from-<ver>.patch`，写进 asset `deltas`；实测文档说
    NSH 自身发布相邻版本补丁约为归档 24–37%）。
  - 实测 fixture（`.tmp/p5-package/updater-fixture`，`nsh keygen` + 手工 nsh.json + 假归档）：
    产出 `latest.json`：`{id, version, notes, platforms: {"linux-x86_64": {url, sha256, size}}}` 与
    `latest.json.sig`（base64 Ed25519）；`--key` 校验通过；换成另一把 key 时实测报
    `error --key is not the key of nsh.json's updater.publicKey: update manifest: the signature does not match the app's publicKey`（注意此时已写出 `latest.json`，只是不写/不更新 `.sig`，CI 必须检查命令退出码）。
- 运行时 `nsh/updater`（TSX API 见 `website/zh-CN/modules/nsh-updater.md` 与 `app/.nsh/types/nsh/updater.d.ts`，0.9.0 已包含；实测安装的 `nsh-linux-host` 含 `promptForUpdate` 符号）：
  - `checkForUpdate({channel?, locale?, url?})`（`url` 仅 `source:"runtime"` 可用）：取 manifest + `.sig`，校验证书/签名/id/semver（只接受
    更新版本，不可降级）；返回 `{version, notes, url, canInstall, shell}`；开发运行/web/未配置时返回
    `null`；请求走平台 Network（不需要 `capabilities.network`）。
  - `downloadUpdate(onProgress, {signal?})`：流式下载到 `<data dir>/updates/download-<sha256>.part`，
    支持 HTTP Range 续传、大小/SHA-256 校验、delta 优先（失败自动回落整包）、并发互斥；完成后原子
    rename；`AbortSignal` 可取消。
  - `installAndRestart()` / `installOnQuit()`：解包到应用旁 staging、校验新应用、Linux/macOS 目录
    两 rename 换入（失败放回旧目录），然后重启或退出时 `run_at_exit` 完成换入；`installOnQuit`
    先 stage（可在仍运行时报告错误），退出只 rename。
  - `promptForUpdate({quiet?, channel?, locale?})`：NSH 内置提示窗（新版本、notes、Skip This Version、
    Remind Me Later、Install Update → 进度 → Install and Relaunch/Install on Quit）；跳过的版本/自动安装
    偏好存应用数据目录；`quiet:true` 用于启动时静默检查（无更新/失败/已跳过不弹）；**提示文案固定英文**。
  - `shellInfo()` / `runningPackage()` / OTA `checkForPackage`/`downloadPackage`/`restartToPackage`。
- **能否原地替换取决于安装形态**（`nsh-updater/src/install.rs`）：
  - `Installation::current(id, config)` 要求 `current_exe()` 所在目录含 `nsh/assets/nsh-updater.json`
    （内容字节与包内一致）和 `nsh/app.json` 的同一 id；插件/开发运行不匹配。
  - `can_install()` 在应用目录的父目录创建 staging 探针成功才行。`checkForUpdate` 会
    `Installation::current(...).filter(can_install)`，失败则 `canInstall=false`。
  - **目录安装（tar.gz 解到用户可写目录，如 `~/.local/share/Clash Verge` 或 `~/Applications/Clash Verge`）**：
    `canInstall=true`；`swap_directory` 在应用父目录用两次 rename 换整目录（先 root→`.nsh-updater-old-<pid>-<name>`，
    再 new→root；第二次失败回滚；成功后删除 old；极小崩溃窗口在两次 rename 之间）；保留用户给目录起的名字。
  - **AppImage**：正常 FUSE 挂载时 squashfs 在 `/tmp/.mount_*`，`current_exe` 是
    `/tmp/.mount_*/usr/lib/<id>/<exe>`；配置校验能过，但挂载只读，`can_install()` 在 `usr/lib` 下创建
    staging 失败 → `canInstall=false`。**注意**：若用户因无 FUSE 设置了 `APPIMAGE_EXTRACT_AND_RUN=1`，
    `current_exe` 变成 `/tmp/appimage_extracted_*` 下的可写目录，`can_install()` 可能返回 true，但安装只替换
    临时解压目录，不会替换用户磁盘上的 `.AppImage` 文件（下次挂载/解压仍可能是旧包）。因此客户端必须把
    AppImage 固定按“不可原地自更新”处理，不能只依赖 `canInstall` 判断格式。
  - **deb**：`/usr/lib/<id>` 归 root，普通用户 `canInstall=false`；即使 root 运行，NSH 只做目录替换，
    会绕过 dpkg 数据库，**不应**让其自更新。
  - **Windows zip**：不能 rename 持有运行 exe 的目录，改逐项 rename entries（失败回滚，旧 exe 下次启动
    再删；保留 Inno 的 `unins*.exe/.dat/.msg`）；**macOS .app**：校验 `codesign --verify --deep --strict`
    后整体换 `.app`，`tar.gz` 保留签名。
- **TLS 限制**（`docs/dev/updater.md` Limits）：桌面 updater HTTP 走 webpki roots，不读系统证书库；
  `github.com` / 公共 CA 链正常，但企业自签 CA/自建主机可能连不上（自定义 host 需用公共受信证书；
  runtime 来源若要 HTTP 必须显式 `allowHttp`，否则只接受 HTTPS）。
- **签名/防降级**：manifest Ed25519 签名 + id + 版本比较；archive SHA-256/size；没有内置密钥吊销；
  publicKey 固定在包内，换 key 需发新版应用（用户手动升级后才换信任）。
- **无镜像轮询**：NSH 更新源只有一个（github 或一个 url）；不像上游 `SilentUpdater` 多 mirror 重试。
  大陆网络如 GitHub release 不稳定，需要选一个受信镜像域名走 `url`（TLS 需公共证书）或在应用内
  给手动“去发布页下载”兜底。

### 3.3 更新方案选型与发布流程（历史方案，P7 落地见 §3.6）

> P7 实际落地采用应用自带 `checkUpdate()`/`update.publicKey` 的自有更新链路，没有启用 NSH 内置
> updater 的 `nsh.json updater` 配置块；公钥只在 `nsh.json update.publicKey` 一处（§3.6），清单由
> 唯一脚本 `scripts/update-manifest.mjs` 生成并签名（与 `nsh update-manifest` 同 framing）。下面
> §3.3 的 `nsh update-manifest`/`updater.publicKey` 为选型阶段对 NSH 原生能力的记录，不用于本仓库发布。

**原 P5 推荐配置（对 NSH 内置 updater 的研究记录）**：

```json
{
  "updater": {
    "github": "gaojunran/clash-verge-nsh",
    "publicKey": "<nsh keygen keys/update 生成的 keys/update.pub 内容>"
  }
}
```

（实际发布前确认目标仓库；当前 `origin` 是 `gaojunran/clash-verge-nsh`。私钥 `.secret` 只进 CI secret，
不提交。）

CI 发布步骤（每次版本递增 `version`；semver）：

```sh
# 各平台打包（Linux 在 Ubuntu 24.04 容器/前缀，含 GTK4/WebKitGTK6 dev、Cargo、gzip、tar、file、appimagetool）
nsh package --target linux --format appimage --out dist
nsh package --target linux --format deb      --out dist
# Windows: nsh package --target windows（zip + .iss；Windows/Inno 时出 setup.exe）
# macOS:   nsh package --target macos --sign …（再公证/staple/re-tar；见 §3.4）

nsh update-manifest dist/Clash-Verge-<ver>-linux-x86_64.tar.gz \
  dist/Clash-Verge-<ver>-windows-x86_64.zip … \
  --notes CHANGES.md --notes zh-CN=CHANGES.zh-CN.md \
  --key keys/update.secret \
  --base-url https://github.com/gaojunran/clash-verge-nsh/releases/download/v<ver> \
  --previous previous/*.tar.gz --previous previous/*.zip \
  --out dist
```

GitHub Release 必须上传：各平台更新归档（`Clash-Verge-<ver>-linux-x86_64.tar.gz`、Windows `.zip` 等
由 `updater.platform_archive_name` 生成的、带版本号且无空格的文件，**不是**普通打包输出的
`Clash Verge.tar.gz`）、AppImage、.deb、`.iss`/setup.exe（Windows）、`latest.json`、`latest.json.sig`、
`notes*.md`、delta patch；release 不能是 draft/prerelease（`latest` 读取会跳过）。

**应用内 UI（P5-B 推荐）**：设置页加 “更新 / About” 卡片（或复用现有设置卡风格）：

1. 启动后异步 `checkForUpdate()`/`promptForUpdate` 的静默行为：失败不打扰；有新版时展示
   version + notes（按当前语言传 `locale`，15 种语言文案补齐 `locales/shell.yml`）；设置按钮手动检查。
2. 可自更新（判定见 §0：`canInstall` true 且非 AppImage/deb 等）：`downloadUpdate` 显示进度（可取消）→
   按钮“安装并重启”`installAndRestart` / “退出时安装”`installOnQuit`；保持现有设置/状态。
3. 不可自更新（AppImage/deb）：显示“有新版本，前往发布页下载”按钮，用已验签的 `version`
   拼 `https://github.com/gaojunran/clash-verge-nsh/releases/tag/v<version>` 调 `openUrl`（不要直接
   打开 `update.url` 的 tar.gz）；不显示“自动替换”按钮。
4. 可选过渡：先调用内置 `promptForUpdate({ quiet: true })` 零 UI 接通（接受英文固定文案和
   AppImage/deb 打开归档链接的缺陷；`quiet: true` 下用户一旦选了自动更新，之后后台下载并在退出时安装，不再询问，
   这一点在 AppImage/deb 因 `canInstall=false` 不会触发）。

**不推荐自写 GitHub API 自更新**：

- 重复 NSH 已经做好的 Ed25519 签名、Range 续传、大小/SHA-256、delta、原子换入、平台重启链路，
  代码多且安全要求高；
- 静态根证书与系统 CA 的取舍（本仓库已有 webpki/rustls 依赖经验和 #5412 的教训）不如直接用 NSH；
- GitHub Releases API 有限流（60/h 未认证），而 NSH 用的 `releases/latest/download/latest.json`
  无此问题；Tauri 上游用 release 里固定 `updater/update.json` + 镜像也是同理。
- 唯一值得自写的是 **AppImage 文件自替换**（下节），但它需要 NSH manifest 增加 AppImage 资产/自定义
  manifest 格式，超出第一批，且不是必须（提示去下载即可）。

### 3.4 各格式的替换语义与边界

| 格式 | `canInstall` | 替换方式 / 限制 | 建议 |
|---|---|---|---|
| tar.gz 目录 | true（父目录可写） | `swap_directory` 两次 rename 换整目录（Linux/macOS）；失败回滚；旧目录 `.nsh-updater-old-*` 删除；保留目录名；同一父目录需要写权限；用户安装位置建议 `~/.local/share`/`~/Applications`，不要 `/opt` | 支持应用内更新，发布页明确说明更新能力 |
| AppImage | 正常挂载 false；extract-and-run 下可能误报 true（只改 `/tmp` 解压目录，不可用） | 单文件 AppImage 是运行中的 squashfs 挂载；真正的原子替换整个 `.AppImage` 文件理论可行（下载到同目录临时文件 → 校验 SHA-256/签名 → chmod 755 → fsync → rename 覆盖原文件；由 `$APPIMAGE` 环境变量或 `/proc/self/exe` 前定位原文件），但 NSH 0.9.0 不做，且 `nsh update-manifest` 没有 AppImage 资产位（`platforms.<id>.url` 是 `.tar.gz`）；运行中 rename 旧文件 Linux 可继续执行 | 第一批只做“有新版本 → 打开 Release 页”；应用层需识别 `.AppImage`（`$APPIMAGE` 非空/路径以 `.AppImage` 结尾）强制视为不可自更新，即使 `canInstall` 为 true 也不显示自动安装；以后若要自替换，给 manifest 增加签名保护的 AppImage 资产（或独立签名源）并实现文件级原子替换 |
| deb | false | `/usr/lib/<id>` 系统目录；不能绕过 dpkg；真正自动升级需签名 apt 仓库/`apt upgrade`；NSH `.deb` 未签名、无仓库 | 提示“前往发布页下载新 .deb 并 `sudo apt install ./file.deb`”；以后可建签名 apt 仓库 |
| rpm | false | 同 deb，需签名仓库/`dnf upgrade`（NSH 可 `rpm --addsign`） | 第二批，同 deb 提示 |
| Flatpak | false | Flathub/`flatpak update` 管理；NSH Flatpak 清单从 release archive 构建 | 若上 Flathub，由 Flathub 更新；否则同样提示 |
| Windows zip/setup | zip 目录为 true；Inno 安装目录也符合目录结构（`%LOCALAPPDATA%\Programs\<Name>`，可写） | NSH updater 对目录逐项 swap（保留 unins*）；Inno setup.exe 自己原地升级（AppId=id）；MSIX 由 Store/系统升级；未签名 exe 触发 SmartScreen | 第二批：优先 Inno setup.exe + 代码签名；验证 Windows 换入/重启 |
| macOS .app | true（用户可写的 .app 位置） | NSH 校验 codesign 后整体换 `.app`；archive 必须包含 stapled 公证票据，用 `tar` 保留签名/链接；ad hoc 签名的 app 在别人机器会被 Gatekeeper 拦 | 第二批：Developer ID 签名 + 公证 + staple + tar.gz，再跑同一 updater 流程 |

### 3.5 风险与缓解

1. **签名密钥丢失/泄露**：`.secret` 只放 CI secret；`publicKey` 写死包内，换 key 需发版；轮换流程先
   在旧版信任期内发布新 key 包（NSH 0.9.0 单 key 无多 key 列表，需提前设计或接受一次性手动升级）。
2. **更新链路被墙/GitHub 不可达**：NSH 无 mirror fallback；用 GitHub 直连 + 失败静默 + 手动下载页
   兜底；若要镜像，用 `url` 指向有公共 TLS 证书的自有/代理主机（webpki roots，企业自签 CA 不行）。
3. **AppImage/deb 用户被引导下载 tar.gz**：必须用自定义 UI 打开 Release tag 页（见 §3.3），不要直接
   调用内置提示的 `openUrl(update.url)`；发布页应明确每个格式的安装/升级方式。
4. **NSH 0.9.0 更新归档格式固定**：`nsh update-manifest` 只收 `.tar.gz`/`.zip`；AppImage/deb/RPM 资产
   只作为 Release 附件上传，不能写进 manifest.platforms（否则下载会失败）；如果需要 AppImage 自更新，
   要扩展 manifest/客户端（后续）。
5. **更新窗口/首次检查时机**：`nsh run` 返回 null；打包后才测得到；启动静默检查应异步、不得阻塞首帧
   或缺内核状态；UI 文案固定英文的内置 prompt 不符合本应用 15 语言；用户切语言需传 `locale` 读本地化
   notes。
6. **目录更新不是单 rename 原子**：两次 rename 之间崩溃会留下 `.nsh-updater-old-*` 且原路径缺失
   （概率低，发生在退出后/重启前）；可接受并记入故障排查，或在后续版本改 symlink 版本目录（非本次）。
7. **deb 依赖多余 WebKitGTK**：硬编码 `libwebkitgtk-6.0-4`；在无 WebKitGTK 的发行版会装不上，在
   Ubuntu 上多下 ~百 MB；建议记录并向上游 NSH 反馈（本应用当前未链接 WebKitGTK，NEEDED 可证）。
8. **GPL/体积**：内嵌 mihomo 使压缩包 +~22.7 MB，解包后数据目录 +60 MB；需附 GPL 文本/源码说明；
   不提交二进制，构建时下载/CI 缓存；`nsh run` 开发构建用 env 关闭内嵌避免拖慢编译/测试。

### 3.6 一键更新与签名发布流水线（P7，2026-12-15）

按任务要求，P7 在自有更新链路上补齐「下载并安装」，并把发布、清单生成与签名统一为一套：

- **公钥与验签（唯一公钥位置）**：`nsh.json` 的 `update.publicKey` 是唯一公钥配置（当前值
  `FtWEIB1EbSWdgUjKOapji5qOUMeZpdhN1LHZiVHwdoo=`）；应用 `checkUpdate()` 读它，
  `scripts/update-manifest.mjs` 也只读它，不配置 NSH 内置 updater 的 `nsh.json updater` 块。
  `checkUpdate()` 同时拉取 `<manifest>.sig`，用 `nsh-updater-manifest\0` + 清单字节（与
  `nsh update-manifest` 相同 framing）调 ed25519-dalek `verify_strict`；签名缺失、内容被改或
  公钥不匹配都会在解析版本号之前拒绝。`update.publicKey` 之外还可配置 `update.publicKeys`
  （base64 字符串数组）用于轮换过渡，验签依次尝试。
- **密钥生成与保管（绝不提交私钥）**：
  ```sh
  nsh keygen .tmp/keys/update          # 生成 update.pub 与 update.secret（0600）
  # 把 update.pub 整段 base64 写进 nsh.json 的 update.publicKey 并提交
  # 把 update.secret 内容整段存为 GitHub Actions Secret NSH_UPDATE_SIGNING_KEY
  # 并另存离线/密码管理器备份，然后删除本地临时密钥文件
  export NSH_UPDATE_SIGNING_KEY="$(cat .tmp/keys/update.secret)"
  ```
  私钥绝不入库（`/keys/` 与 `*.secret` 已在 `.gitignore`）；`scripts/update-manifest.mjs`
  **只从环境变量 `NSH_UPDATE_SIGNING_KEY` 读取** base64 32 字节种子，不读任何私钥文件，并核对
  派生公钥与 `nsh.json` 的 `update.publicKey` 一致；workflow 只通过同名 secret 传值。本仓库当前
  私钥未入库，保存在仓库外 `~/.config/clash-verge-nsh/update-signing.secret`（0600）。
- **轮换流程**（单签名清单没有多签）：先在下一版 `nsh.json` 的 `update.publicKeys` 同时保留旧、新公钥
  （清单仍用旧 key 签），发布并让用户升级到这个过渡版本；之后清单改用新 key 签名。仍只信任旧 key 的
  老客户端收不到新签名清单，需要手动装一次过渡版本；过渡版本之后的客户端同时信任两把 key，完成轮换后可
  在再下一版移除旧 key。`nsh.json` 中仍然只保留一个 `update.publicKey` 作为当前主公钥，不新增第二处配置。
- **清单格式**：同时满足应用 `checkUpdate()` 解析与 `nsh update-manifest` 兼容（`update.rs` 的
  `Manifest` 单测以脚本生成的 `latest.json` 字节和签名作为夹具）。顶层含
  `id`/`version`/`notes`/`platforms`（P8 起按脚本产物自动包含 `linux-x86_64`、`darwin-arm64`、
  `darwin-x86_64`、`windows-x86_64`，见 §5.3；`url`/`sha256`/`size` 指向 tar.gz/zip 更新归档），
  另加签名保护的 `assets` 列出 AppImage/deb（按 URL 后缀 `.tar.gz` / `.AppImage` / `.deb` 匹配，
  不依赖键名；键名只是可读约定）：
  ```json
  {
    "id": "io.github.clash-verge-rev.clash-verge-nsh",
    "version": "0.2.0",
    "notes": "…",
    "platforms": { "linux-x86_64": { "url": "…tar.gz", "sha256": "…", "size": 0 } },
    "assets": {
      "appimage": { "url": "…AppImage", "sha256": "…", "size": 0 },
      "deb": { "url": "…deb", "sha256": "…", "size": 0 }
    }
  }
  ```
  签名为 Ed25519（与 `nsh keygen` 同一密钥格式），载荷是 `nsh-updater-manifest\0` + `latest.json`
  精确字节，`latest.json.sig` 是 base64 签名。唯一生成/验签脚本为 `scripts/update-manifest.mjs`
  （不读任何私钥文件）：
  ```sh
  # 从 --dist 按版本自动发现产物（Linux tar.gz/AppImage/deb、macOS/Windows 归档）并写 --out
  NSH_UPDATE_SIGNING_KEY="…" node scripts/update-manifest.mjs \
    --dist dist --out dist --notes CHANGES.md \
    --base-url https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0
  # 也可显式传入产物路径
  NSH_UPDATE_SIGNING_KEY="…" node scripts/update-manifest.mjs \
    --version 0.2.0 --notes CHANGES.md \
    --base-url https://github.com/gaojunran/clash-verge-nsh/releases/download/v0.2.0 \
    --out dist dist/Clash-Verge-0.2.0-linux-x86_64.tar.gz \
    dist/Clash-Verge-0.2.0-x86_64.AppImage dist/clash-verge_0.2.0_amd64.deb
  # 验签：不传公钥时使用 nsh.json update.publicKey，也可显式传公钥
  node scripts/update-manifest.mjs --verify --out dist
  node scripts/update-manifest.mjs --verify <base64 public key> --out dist
  ```
  脚本会自检生成签名，并核对签名私钥派生公钥与 `nsh.json update.publicKey` 一致。`checkUpdate()`
  还会核对清单 `id` 与本应用一致、只接受 HTTPS（loopback HTTP 仅本机测试），并按当前安装形态选择
  对应资产；清单缺少该形态资产时 `canInstall=false`，卡片回退到「前往发布页」。
- **发布流水线**：版本号唯一来源是 `nsh.json` 的 `version`；`scripts/package.sh`、
  `scripts/release-notes.sh`、`scripts/update-manifest.mjs` 和 `.github/workflows/release.yml`
  都从这里读，workflow 校验 tag `v*` 必须等于 `v<version>`。workflow 由 push tag `v*` 或
  `workflow_dispatch` 触发；P8 起拆成 linux/macos/windows/release 四个 job（见 §5.3），
  下面是 P7 的 Linux 流程记录（P8 的 release job 仍沿用其中第 6/7 步）：
  1. checkout（`fetch-depth: 0`，changelog 和上一篇 tag 需要完整历史）；
  2. `jdx/mise-action` 安装 `mise.toml` 里的 rust/node/nsh；
  3. `apt-get` 安装 GTK4/WebKitGTK 6.0 开发包、gcc、gzip、tar、file；
  4. `scripts/release-notes.sh --out CHANGES.md` 从上一个 `v*` tag 到当前 tag 的非 merge 提交生成
     `CHANGES.md`；
  5. `NSH_PACKAGE_NATIVE=1 mise run package`：在 runner 自身上直接构建（runner 就是 noble，不需要
     本机 jammy 的 chroot 前缀），产物仍是 `dist/` 下带版本号的 `tar.gz`、`AppImage`、`deb`；
  6. 在 `NSH_UPDATE_SIGNING_KEY: ${{ secrets.NSH_UPDATE_SIGNING_KEY }}` 下运行
     `node scripts/update-manifest.mjs --dist dist --out dist --notes CHANGES.md --base-url
     https://github.com/<repo>/releases/download/<tag>` 生成并自检 `latest.json` +
     `latest.json.sig`，再用 `node scripts/update-manifest.mjs --verify --out dist` 复核；
  7. `gh release create`（tag 已有 release 时改为 `gh release upload --clobber`）创建正式
     Release（非 draft/prerelease），上传三格式产物、`latest.json`、`latest.json.sig`、`CHANGES.md`。
- **`downloadUpdate(url, sha256, onProgress?)`**：用 `webpki-roots` 静态根证书（不读系统 CA）流式下载到
  `<temp>/clash-verge-nsh-update-<pid>-<seq>/`，按块回传 `{ received, total }` 给 TSX；结束校验 SHA-256，
  失败（含网络中断、SHA 不符）删除临时文件并报错。成功返回 `{ path, sha256, size }`。
- **`installUpdate(path)`** 按启动形态替换（不收集密码）：
  - **tar.gz 目录安装**：在应用父目录解包到 staging，核对 `nsh/app.json` id 与可执行文件权限后，
    `remember_program()` 记住原可执行路径，再两次 rename 原子换入（失败回滚），清理旧目录与 staging。
  - **AppImage**：定位 `$APPIMAGE`；同目录创建临时文件并复制、`chmod 755`、`fsync`，再 `rename` 覆盖原
    `.AppImage`。目录不可写时报含手动替换指引的错误（UI 仍显示「前往发布页」）。
  - **deb**：先试 `pkexec dpkg -i <file>`，失败回退 `sudo -n dpkg -i <file>`（非交互，无终端提示）；
    都失败时错误里带 `sudo dpkg -i <path>` 手动命令，UI 显示错误与「前往发布页」。
- **重启**：`installUpdate` 成功后卡片进入「更新已安装，重启后生效」并显示「立即重启」按钮，调用
  `Native.restartUpdate()`：目录/deb 走 NSH `desktop::restart()`；AppImage 因当前可执行文件在旧挂载里，
  先起一个等待当前进程退出的 `/bin/sh` 执行被替换的 `$APPIMAGE`，再调 NSH `desktop::quit()`。
- **UI 状态**：`app/src/pages/UpdateCard.tsx` 新增下载进度条、安装中状态、已安装重启提示、失败错误 +
  「前往发布页」按钮，新增文案在 `locales/shell.yml` 的 `shell.update.*`（15 语言齐全，
  旧的 `shell.update.download` 已由 `releasePage` 取代并删除）。

**P7 验收记录（2026-12-15，worktree `p7-update`）**：

- `mise run check` 通过（wasm32 同签名替身随 `nsh package --target web` 实际编译成功）；
  `cargo test --manifest-path ext/clash-verge-native/Cargo.toml` 199 passed / 0 failed / 5 ignored；
  `nsh test` 274 passed / 0 failed / 5 skipped（含 Rust 204 项与 TSX 75 项）。
- 本地 HTTP 单测覆盖：签名通过且按安装形态选择资产、签名错/缺签名、SHA-256 不符、网络中断
  （截断响应）、连接被拒、清单损坏、版本不升、tar.gz 假应用目录端到端替换、AppImage 原子替换及
  只读目录手动提示、deb `pkexec`→`sudo -n` 回退与失败命令提示。端到端日志：
  ```text
  [e2e] manifest signature verified: v0.1.0 -> v0.2.0 (notes="New release", asset=http://127.0.0.1:38503/Clash-Verge-0.2.0-linux-x86_64.tar.gz)
  [e2e] download verified: 278 bytes, sha256=87c9860cecea529a3e0867058d35ec26fe7870bc55edcb185bbf05a8ef71facd (1 progress events, last=Some((278, Some(278))))
  [e2e] tar.gz replacement verified: /tmp/.tmpT6Jkhk/Clash Verge now runs "echo 0.2.0", new.txt=0.2.0, old.txt removed, staging leftovers=0
  ```
- 截图在 `.tmp/shots/p7/`（并复制到主 checkout 的 `.tmp/shots/p7/` 与 `.tmp/shots/design/p7/`）：
  `update-progress-light.png`、`update-progress-dark.png`、`update-installed.png`，另附
  `update-installing.png`。截图由真实 web 产物（`nsh package --target web`）渲染，测试夹具只在
  `clash-verge-native` facade 边界替换 `checkUpdate/downloadUpdate/installUpdate/restartUpdate`
  以驱动进度与完成状态；Rust 侧验签、下载与替换由上面的本地 HTTP 单测真实执行。
- 本仓库 `nsh.json` 的 `update.publicKey` 对应的签名私钥未入库，保存在仓库外
  `~/.config/clash-verge-nsh/update-signing.secret`（0600），发布时需移到 CI secret 并设置
  `NSH_UPDATE_SIGNING_KEY`。
- 合并 `p7-release` 与 `p7-update` 并统一后：`scripts/make-latest-json.sh` 已删除，唯一清单脚本
  `scripts/update-manifest.mjs` 支持 `--dist` 自动发现或显式产物参数、自检、`--verify`（默认读
  `nsh.json update.publicKey` 或显式公钥）；临时 Ed25519 测试 key 生成清单并 `--verify` 通过，
  篡改清单/错公钥/错签名 key/缺 `NSH_UPDATE_SIGNING_KEY` 均被拒绝。`update.rs` 新增
  `the_manifest_generated_by_update_manifest_script_is_accepted`，以脚本产出的 730 B 清单字节与
  `.sig` 为夹具验证 `checkUpdate()` 验签、id/版本/notes 解析及三种安装形态资产选择。
- 统一后验证：`mise run check` 通过；`cargo test --manifest-path ext/clash-verge-native/Cargo.toml`
  201 passed / 0 failed / 5 ignored；`nsh test` 282 tests：277 passed / 0 failed / 5 skipped；
  `.github/workflows/release.yml` 通过 `actionlint 1.7.12 -shellcheck=` 与 YAML 解析。
- 发布流水线实测（p7-release，产物在 `.tmp/p7-fixture/` 不进仓库）：真实 `mise run package` 约
  11 分 29 秒，产出 `Clash-Verge-0.1.0-linux-x86_64.tar.gz`（42,542,772 B）、
  `Clash-Verge-0.1.0-x86_64.AppImage`（41,765,368 B）、`clash-verge_0.1.0_amd64.deb`
  （42,375,210 B），release runner 二进制内可检出内嵌 NOTICE；临时 key 下脚本生成 `latest.json` +
  `.sig` 并验签通过（三个格式 `sha256`/`size` 与 `dist/` 一致），篡改/错 key 失败，与
  `nsh update-manifest` 的清单/签名双向一致。

## 4. 人时与分批

估算按“一人日 ≈ 6–8 小时”，仅含开发+本机验证，不含设计图标绘制、Apple/Windows 证书采购。

| 批次 | 范围 | 交付/验收 | 估算 |
|---|---|---|---|
| **P5-A（第一批，建议先做）** | 1) 补方形 PNG icon（1024×1024，或现有上游 512×512）进 `nsh.json`；2) 补 `store` 元数据（license/developer/homepage/description/categories）与 Linux `.desktop`/AppImage/deb 输出；3) 打包脚本（Ubuntu 24.04 环境：GTK4 dev、gzip、file、nsh 0.9.0、appimagetool 固定版本）+ CI；4) 内嵌稳定版 mihomo（构建期下载/缓存 + gzip include_bytes + 首次解压 + `-v` 校验 + 版本/许可说明 + resolve 顺序保护）；5) 本机验收：三种格式产物、AppImage/解压目录在 noble+Xvfb 启到主窗口、deb 临时根安装、断网首启内核可用 | 产物：`Clash Verge.tar.gz`、`Clash Verge-x86_64.AppImage`、`clash-verge_0.1.0_amd64.deb`；离线可启动内核；CI 可复现行 | 12–18 h（打包/脚本/icon/store 4–6h；内核内嵌+测试 5–8h；验证/文档 3–4h） |
| **P5-B（第二批）** | 1) `nsh.json` 加 `updater.github` + `publicKey`（key 生成/保管流程）；2) CI 生成 `latest.json`/`.sig`/notes/`--previous` delta 并上传 GitHub Release；3) 设置页更新卡片/提示（i18n 15 语言）+ 启动静默检查 + 取消/进度/安装并重启或退出安装；4) AppImage/deb `canInstall=false` 跳 Release 页；5) 本机验证 manifest 生成/篡改拒绝/目录安装自更新（测试构建可临时用 `updater: { source:"runtime", publicKey, allowHttp:true }` + 本地 loopback HTTP manifest/归档，测 check/download/install；生产配置保持 `github` + `publicKey`、不开启 allowHttp） | 目录安装可一键更新；其他格式提示去下载；签名校验/不降级；发布流程跑通 | 10–16 h（UI/i18n 5–8h；CI/manifest/key 3–4h；验证 2–4h） |
| **P5-C（后续，按平台）** | Windows：`mise run windows:package`/Windows runner、Inno setup.exe、代码签名、updater 换入/重启验证；macOS：Mac + Developer ID 签名/公证/staple + `tar.gz` updater；Linux RPM/Flatpak（flatpak-builder、Flathub 清单）、可选 OTA `.nshpkg`、可选 AppImage 文件自替换/签名 apt 仓库 | 跨平台可安装/可更新/签名通过 | Windows 3–6h + 证书；macOS 4–8h + 证书/公证；RPM 1–2h；Flatpak 4–6h；AppImage 自替换 4–6h |

## 5. 本机可验证范围（无桌面、有 sudo；本次已做/可做）

**本次已实测**（2026-12-15）：

- `nsh package --target linux`：host jammy 因缺 GTK4 dev 失败（`gdk4-sys`），改用
  `scripts/native-shot.sh` 的 noble chroot 成功构建 release runner（冷构建 11m 0s，之后每次重链 4m27s–5m18s）；
  noble 前缀缺 `gzip` 时 tar 失败，放入 `.tmp/p5-package/bin/gzip` 后成功；AppImage 在 chroot 因缺 `file`
  失败，用 NSH 生成的 AppDir + 宿主机 appimagetool 完成。
- 最小 fixture：`--format appimage`（需 `NSH_APPIMAGETOOL` + icon）与 `--format deb`、`rpm` 均成功，
  `flatpak` 只写出 `flatpak/<id>.yml`；得到 AppImage/AppDir 结构、deb/rpm 控制信息与文件布局、
  `dpkg-deb -x`、`dpkg --root` 临时根、AppImage `--appimage-extract`，以及两种格式的 Xvfb 冒烟。
- 主应用：默认 tar.gz 18,864,646 B、AppImage 18,151,928 B、deb 18,695,958 B；目录布局/体积/依赖
  （无 WebKitGTK）、GLIBC_2.39、`.desktop`/metainfo/app.json；AppImage/deb/解包目录三种形态都映射了
  1100×720 窗口（isolated `XDG_*`，见 §1.3“主应用三格式记录”）；无真实桌面 compositor/输入法/托盘/系统代理验证。
- `nsh keygen` + `nsh update-manifest`：生成并签名 `latest.json`/`latest.json.sig`；错误 key 能检出。

**本机还能做（无需桌面，有 sudo/chroot/Xvfb）**：

- AppImage 启动验证已用 noble chroot + 宿主 Xvfb（`GSK_RENDERER=cairo`、`APPIMAGE_EXTRACT_AND_RUN=1`）
  完成到窗口映射/截图；注意无真实桌面 compositor/FUSE/双击集成，只能证明二进制/GTK 装载和首帧。
- deb 临时根安装已用 `dpkg --root=.tmp/p5-package/main-dpkg-root --admindir=... --force-not-root
  --force-depends --force-architecture -i` 完成（无需 sudo、未改宿主），也可卸载验证。
  无法验证真实 apt 仓库升级/签名的用户体验。
- 离线首启（实现内嵌内核后）：`unshare -n` 或断开网络后启动包，确认不访问 GitHub 也能起内核。
- 本地更新链路：manifest 签名/拒绝校验可单测；`checkForUpdate` 只在打包后非 `nsh run` 生效。
  v0.9.0 支持 `updater.source:"runtime"` + `allowHttp: true` 让应用传 `{url}` 读取 loopback HTTP
  的签名 manifest（公钥仍验签），因此可在本机起本地 HTTP server + 临时测试构建跑通
  check/download/install/restart；生产配置不启用 allowHttp。真实 GitHub Release 的
  `releases/latest/download/latest.json` 校验只能在有发布仓库后做。

**本机无法验证 / 需要条件**：

- 真实桌面环境（GNOME/KDE Wayland/X11）下双击 AppImage、桌面菜单、图标缓存、FUSE 挂载（容器可能
  无 `/dev/fuse`；提取运行模式不等同 FUSE 挂载）、GTK 主题/输入法/托盘/系统代理（P4 已有独立验证）。
- Windows 安装器/签名/升级、macOS 签名公证/更新、Flathub 构建（本机无 flatpak-builder/runtime）、
  真实 Apple/Windows 代码签名证书。
- GitHub Release `latest.json` 实际可达性与 CDN 下载速度（需发布后测；大陆网络环境需真实验证）。

## 5.1 P5-4 第一批交付记录（2026-12-15，已实现并验收）

入口：`mise run package` → `scripts/package.sh`（在缓存的 Ubuntu noble 前缀里跑两次
`nsh package`：先 `--format appimage` 出 AppImage + tar.gz，再 `--format deb` 出 deb；两次都先清理
`.tmp/package-out/{appimage,deb}` 避免残留 `<Name>.AppDir`，最后一次复制到被 ignore 的 `dist/`）。

最终产物（`dist/`，`clash-verge` 0.1.0）：

| 产物 | 大小 | sha256 |
|---|---:|---|
| `Clash-Verge-0.1.0-linux-x86_64.tar.gz` | 41,658,970 B | `271740ebe358f2a1b1096baf1456c6d469bd824d2a6103895a24426fda8628cd` |
| `Clash-Verge-0.1.0-x86_64.AppImage` | 40,978,936 B | `8b86931083aa7a16d6863abe9225789f911113a37245ad47892fc8df51cea3cb` |
| `clash-verge_0.1.0_amd64.deb` | 41,499,232 B | `da2530bbe9397881a63d4ad1f57775a4a91ef778b19b43b1612286ac57c366b2` |

三格式都比 §1.3 的纯前端基线大约 +22.7 MB（内嵌的压缩 mihomo 大小），tar 67 个条目；
AppImage 是 static-pie ELF；deb `Installed-Size: 66211`、`Depends: libgtk-4-1, libwebkitgtk-6.0-4`、
`md5sums` 58 行。每次 `nsh package` 都触发 release runner 重链（实测两次各 3m23s–3m25s，共约 7 分钟
增量构建）；打包脚本只调用两次（不要额外跑一次默认格式）。

实现点：

- 图标 `app/assets/logo/icon.png`（512×512，上游 `src-tauri/icons/icon.png` @ `56cae8e9`，来源写在
  `app/assets/logo/README.md` 与 `nsh.json` `icon` 字段）；NSH 打包缩放成 256×256 `<id>.png`。
- 内嵌 mihomo：`ext/clash-verge-native/build.rs` 固定 `v1.19.35`，把 gzip 资产嵌入 Rust 扩展
  （`NSH_BUNDLED_CORE=1`），`core/bundled.rs` 在首次解析稳定内核且 `<home>/core/verge-mihomo` 缺失时
  解压、校验 `-v` 后原子发布；解析顺序和许可见 `docs/core.md`。`NSH_CLASH_CORE` 仍最高优先。
- 更新检查：`ext/clash-verge-native/src/update.rs` 的 `Native.checkUpdate()` 读 `nsh.json` 的
  `update.manifest`（`NSH_UPDATE_URL` 可覆盖，`nsh.json` 的 `update` 键会被 NSH 0.9.0 警告未知并忽略，
  这是预期：清单地址由我们自己的 Rust 读取，不经 NSH updater）；HTTPS 用内置静态 `webpki-roots`
  证书库（`no_proxy()`，不依赖最小 chroot 里的系统 CA），非 loopback 拒绝明文 HTTP；返回
  `{current, latest, notes, url}` 或 `null`。
- 更新卡片在**首页顶部**（`app/src/pages/UpdateCard.tsx`，Card 样式，右上角关闭按钮），三态：
  有更新（版本 + notes + Download 跳 Release 页）、已是最新、失败（错误信息 + Check again + 关闭）；
  15 种语言文案在 `locales/shell.yml` 的 `shell.update.*`。

本机验收（2026-12-15）：

- `mise run check` 通过；`mise run test`：200 tests，195 passed，0 failed，5 skipped（含
  `core::bundled::tests::*`、`core::binary::tests::the_bundled_stable_core_is_materialized_when_missing`、
  `update::native::tests::*` 与 `pages.test.tsx` 两条更新卡片用例）；
- `mise run package` 实测约 10 分钟（冷缓存首次 5m51s+3m23s，热缓存 3m25s+3m23s）；
- AppImage 在 noble chroot + 宿主 Xvfb 下运行并截图（本地 HTTP `latest.json` 服务、`NSH_UPDATE_URL`）：
  `.tmp/shots/p5/update-available.png`、`update-uptodate.png`、`update-error.png`、`appimage-run.png`；
  日志写 `core: extracted bundled mihomo v1.19.35 to <home>/core/verge-mihomo`，解开文件 `-v` 为
  `Mihomo Meta v1.19.35 linux amd64 ...`；
- deb 用 `dpkg --root=.tmp/deb-root --admindir=... --force-not-root --force-depends --force-architecture -i`
  安装到临时根（`dpkg-query -W` → `clash-verge 0.1.0`），从临时根 `usr/lib/<id>/ClashVerge` 启动截图
  `.tmp/shots/p5/deb-run.png`，同样释放内嵌内核；
- web target：`mise run screenshot`（`nsh package --target web`）编译通过并出 web target 截图；
  `wasm32` 上内嵌内核和 `checkUpdate` 保持同签名替身，不嵌入二进制。

未做/留待第二批：不实现下载并自替换的自动安装（`Download` 打开 Release 页）；真实 GitHub Release
`latest.json`、签名和 CI 发布矩阵、macOS/Windows 包未验证。

## 5.2 P7 发布流水线和第三方许可（2026-12-15）

发布流水线、清单格式、唯一公钥位置（`nsh.json update.publicKey`）、签名 secret
（`NSH_UPDATE_SIGNING_KEY`）与轮换流程统一记录在 §3.6；唯一清单脚本为
`scripts/update-manifest.mjs`。本机发布实测（临时 key 下脚本生成、`--verify` 通过、篡改/错 key
拒绝、与 `nsh update-manifest` 清单/签名双向一致；`mise run package` 实测约 11 分 29 秒，产出
`Clash-Verge-0.1.0-linux-x86_64.tar.gz`（42,542,772 B）、`Clash-Verge-0.1.0-x86_64.AppImage`
（41,765,368 B）、`clash-verge_0.1.0_amd64.deb`（42,375,210 B），release runner 二进制内可检出
内嵌 NOTICE；workflow 通过 `actionlint 1.7.12 -shellcheck=` 和 YAML 解析检查）记录在 §3.6。

### 许可与声明

- 仓库根 `NOTICE` 列出：内嵌 mihomo v1.19.35（MetaCubeX，GPL-3.0，源码 tag 与获取地址）、
  上游 clash-verge-rev 的图标/logo/主题/由上游生成的 locales 及复用的 `clash-verge-*` crates
  （GPL-3.0，固定 rev `56cae8e9`）、从 `tauri-plugin-mihomo` 0.7.1 分叉的四个文件
  （GPL-3.0）、`app/assets/icons/ui/*.svg` 的 MUI 图标路径（MIT，附 MIT 文本）、以及主要 Rust
  依赖和 SPDX 许可（nsh-core/nsh-base Apache-2.0，其余见 NOTICE）。
- `Native.thirdPartyNotices()` 用 `include_str!("../../../NOTICE")` 打包 NOTICE 原文（native 和
  wasm32 同签名），设置页 Verge 高级「关于」卡片新增「第三方许可」按钮，点击打开对话框滚动展示
  NOTICE 内容（15 语言文案在 `locales/shell.yml` 的 `shell.settings.thirdPartyLicenses`）。
- deb 的 `copyright` 文件：核对 NSH 0.9.0 `crates/nsh-cli/src/linux_pkg.rs`，`deb_bytes` 只写
  `DEBIAN/{control,md5sums}`，没有 copyright 字段/钩子，`nsh.json` 也没有对应配置项，因此当前
  `nsh package` 不支持填入；NOTICE 仍随二进制内嵌并可在应用内查看。

## 5.3 P8 macOS/Windows 打包、发布矩阵与跨平台自启（2026-12-15）

### NSH 0.9.0 在 macOS/Windows 上的产物与工具（核对 `~/Work/OSS/nsh`）

- **macOS (`--target macos`)**：默认产出 `out/Clash Verge.app`（`Contents/Info.plist`、`Contents/MacOS/ClashVerge`、
  `Contents/Resources/AppIcon.icns`；未传 `--sign` 时 ad-hoc `codesign` 签名），没有 `.dmg`；
  `--format pkg` 仅用于 Mac App Store 且需要 `--sign`/`--profile`/`--installer-sign`。
  依赖工具：`codesign`、`sips`、`iconutil`（`.icns` 由 `sips` 从图标 PNG 缩放全套尺寸再由 `iconutil` 打包）、
  `tar`（runner 打包用；NSH 不生成 dmg）。
- **Windows (`--target windows`)**：默认产出 `out/Clash Verge/`（含 `Clash Verge.exe` 与 `nsh/` 资源）、
  `out/Clash Verge.zip` 和 Inno Setup 脚本 `out/Clash Verge.iss`；如果 `ISCC.exe`（Inno Setup 6）在
  `Program Files (x86)\Inno Setup 6` 或 `Program Files\Inno Setup 6`，会编译出 `out/Clash Verge-setup.exe`。
  没有 MSI/NSIS；`--format msix` 可选（Microsoft Store/证书签名）。CI 用 `choco install innosetup` 提供 ISCC。
- **图标字段**：NSH 只接受 PNG（支持字符串或 `{linux, macos, windows}` 对象；`--icon` 可覆盖）。
  `nsh.json` 的三平台图标都指向 `app/assets/logo/icon.png`（512×512 RGBA，原样取自上游
  `src-tauri/icons/icon.png` @ `56cae8e9`，来源见 `app/assets/logo/README.md`）：Linux 由 NSH 缩放为 256×256 PNG，
  macOS 由 `sips`/`iconutil` 生成 `AppIcon.icns`，Windows 由 NSH 生成 `.ico` 并嵌入 exe；上游的
  `icon.icns`/`icon.ico`/`128x128@2x.png` 因格式或尺寸不需要单独使用。
- **更新归档**：NSH 只在 `nsh.json` 配了内置 `updater` 时生成 updater `.tar.gz`；本应用清单由
  `scripts/update-manifest.mjs` 生成，不启用 NSH updater，所以 macOS job 用 `tar -czf` 打包
  `Clash-Verge-<ver>-darwin-arm64.tar.gz`（内含 `.app`，`COPYFILE_DISABLE=1` 避免 `._` 资源分叉文件），
  Windows job 将 `Clash Verge.zip` 复制为 `Clash-Verge-<ver>-windows-x86_64.zip`。

### 内嵌内核按目标平台选择

- `ext/clash-verge-native/src/core/mihomo_asset.rs` 是唯一映射纯函数
  `release_asset_name(os, arch, alpha, version)`，`build.rs` 与 `core/download.rs` 共用，单测覆盖：
  Linux x86_64→`mihomo-linux-amd64-v2-v1.19.35.gz`、macOS arm64→
  `mihomo-darwin-arm64-go122-v1.19.35.gz`、macOS x86_64→`mihomo-darwin-amd64-v2-go122-v1.19.35.gz`、
  Windows x86_64→`mihomo-windows-amd64-v2-v1.19.35.zip`；alpha 的 darwin amd64 仍是上游 `v1` 资产。
- `build.rs` 用 `CARGO_CFG_TARGET_OS`/`CARGO_CFG_TARGET_ARCH` 选资产；Windows 无 `HOME` 时缓存目录回退
  `LOCALAPPDATA`；`NSH_BUNDLED_CORE=1` 时资产缺失/下载失败直接 panic（CI 的 macOS/Windows job 均设置），
  不会静默产出无内核的包。Windows 运行时由已有的 `bundled::unpack` zip 分支解包，并验证 `-v` 版本。
- 本机无法对 macOS/Windows 目标完成含 C 依赖的 `cargo check --target`（aws-lc-sys 需对应平台编译器/头文件），
  因此以 CI 实际打包验证；本机额外用 `NSH_BUNDLED_CORE=1 mise run windows:package`（cargo-xwin 交叉编译）
  构建成功：`Clash Verge.exe` 74,082,816 B、`Clash Verge.zip` 44,020,913 B，exe 中可检出 `v1.19.35`。

### 开机自启（macOS/Windows）

- 引入上游 `tauri-plugin-autostart` 2.7.0 内部同款 `auto-launch` 0.6.1（`ext/clash-verge-native/Cargo.toml`，
  wasm32 不编译）。`Native.enableAutoLaunch` 在 Linux 仍走 `.desktop`；macOS 用 `MacOSLaunchMode::LaunchAgent`
  写 `~/Library/LaunchAgents/<APP_ID>.plist`（`Label`/`AssociatedBundleIdentifiers` 为 `APP_ID`，
  `ProgramArguments` 为当前可执行文件绝对路径，`RunAtLoad=true`），Windows 用 `WindowsEnableMode::CurrentUser`
  写 `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` 的值 `APP_ID` = `"<exe 路径>"`；关闭时反向删除。
  写 `verge.yaml` 失败时按操作前 `is_enabled()` 回滚系统项。
- 可单测纯函数：`macos_launch_agent_path`、`macos_launch_agent_plist`（XML 转义）、`WINDOWS_RUN_KEY`、
  `windows_run_value_name`、`windows_run_command`（引号与非法字符校验）；单测均在 Linux `cargo test` 运行。
- **限制**：本机是 Linux，无法真机验证登录自启；macOS/Windows 的 `auto-launch` 调用及其依赖**只经 CI
  编译验证**，未在真机验证登录启动/注销行为。

### 发布流水线（`.github/workflows/release.yml`）

- 触发：push tag `v*`，以及 `workflow_dispatch`（不打 tag 也可手动出包；在非默认分支上
  `gh workflow run release.yml --ref <branch>` 可直接触发，无需临时加分支 push 触发）。
- Windows job 的 mise 由 PowerShell 下载官方 zip 并用 `Expand-Archive` 解压加入 PATH：
  `jdx/mise-action@v2` 在 windows-latest 上因找不到 `unzip` 命令失败（实测 `Unable to locate executable file: unzip`）。
- 四个 job：
  1. `linux`（ubuntu-24.04）：`mise run package` → 上传 `linux` artifact（tar.gz/AppImage/deb）；
  2. `macos`（macos-latest，arm64）：`nsh package --target macos --arch arm64` → 校验 `.app` → 打
     `darwin-arm64.tar.gz` → 上传 `macos` artifact；
  3. `windows`（windows-latest）：`choco install innosetup` → `nsh package --target windows` → 校验
     zip/iss/setup.exe → 复制并上传 `windows` artifact；
  4. `release`（needs 前三者）：下载全部 artifact，解包检查可执行文件 >20MB 且含内嵌版本串 `v1.19.35`，
     生成并签名 `latest.json`（校验含 `linux-x86_64`/`darwin-arm64`/`windows-x86_64`），上传 manifest artifact；
     仅 tag push 时创建/更新 GitHub Release（含 Linux/macOS/Windows 产物与 `latest.json.sig`）。
- `scripts/update-manifest.mjs`：从文件名的 `-<platform>.tar.gz/.zip` 推断 `platforms` 键（也支持
  `--platform` 兜底），支持 `linux-x86_64`/`darwin-arm64`/`darwin-x86_64`/`windows-x86_64`；`.AppImage`/`.deb`
  仍放 `assets`；无平台归档或重复平台报错。本机临时 key 实测生成并 `--verify` 通过。
- `ext/clash-verge-native/src/update.rs`：`platform_key_for` 将当前平台映射为 `linux-x86_64`/
  `darwin-arm64`/`darwin-x86_64`/`windows-x86_64`（macOS 还兼容旧键 `macos-aarch64`/`macos-x86_64`），
  `platform_archives_are_selected_by_current_platform` 单测覆盖四平台选择；非 Linux 的原地替换仍返回明确错误
  （`checkUpdate` 的 `canInstall=false`，卡片回退 Release 页），macOS/Windows 暂无自更新安装。

### CI 验证记录

本机验收（2026-12-15）：`mise run check` 通过；`cargo test` 211 passed / 0 failed / 5 ignored；
`mise run test`（`nsh test`）293 tests，288 passed / 0 failed / 5 skipped；`locales:check` 通过；
`actionlint 1.7.12 -shellcheck=` 通过。

最终 CI run（run [49506060654](https://github.com/gaojunran/clash-verge-nsh/actions/runs/49506060654)，
commit `c7559bc`，`gh workflow run release.yml --ref openchamber/p8-packaging`）：

- `Package Linux (tar.gz, AppImage, deb)`：success（10m46s）；
- `Package macOS arm64 (.app and tar.gz)`：success（12m12s）；
- `Package Windows (zip and Inno Setup)`：success（11m21s，含 `choco install innosetup` 编译 setup.exe）；
- `Sign manifest and publish release`：success（45s）；`Verify packaged artifacts include the bundled mihomo`
  与 `Generate and sign latest.json` 通过；因是分支 dispatch（非 tag）`Publish the GitHub Release` 步骤按设计
  跳过，manifest 作为 `release-manifest` artifact 上传。
- 下载的 macOS 产物（`.tmp/shots/p8/`，未提交）：
  `Clash-Verge-0.1.0-darwin-arm64.tar.gz` 38,594,986 B，sha256
  `6e5a401d13267bca4fff0d8469d4b6f867774de3a42d2a5c74bba95e03e2810f`；tar 77 个条目，解包后
  `.app/Contents/MacOS/ClashVerge` 57,106,960 B（Mach-O 64-bit arm64，含 `v1.19.35` 字符串）、
  `.app/Contents/Resources/AppIcon.icns` 566,395 B、`Info.plist` id `io.github.clash-verge-rev.clash-verge-nsh`
  版本 `0.1.0`；app 内 `_CodeSignature` 存在（ad-hoc 签名）。
- 同时下载核对 Windows 产物（`.tmp/shots/p8/windows/`）：
  `Clash-Verge-0.1.0-windows-x86_64.zip` 43,760,904 B（sha256
  `a9af14ad5f8386a2f154e9346683f45becd94df9a95106dba5ea01d705cab675`），内含 `Clash Verge/Clash Verge.exe`
  73,425,408 B（PE32+ x86-64，含 `v1.19.35`）；`Clash-Verge-0.1.0-windows-x86_64-setup.exe` 38,384,276 B；
  `.iss` 3,385 B。
- `latest.json`（`.tmp/shots/p8/manifest/dist/latest.json`，5,441 B）`platforms` 包含
  `linux-x86_64`/`darwin-arm64`/`windows-x86_64`，`assets` 包含 `appimage`/`deb`；
  `node scripts/update-manifest.mjs --verify --out .tmp/shots/p8/manifest/dist` 用 `nsh.json update.publicKey`
  验签通过。
- 前一次 run（49500789405）三个打包 job 均成功，但 release 校验步骤把 Windows 可执行文件路径写成
  `ClashVerge.exe`（实际是 `Clash Verge/Clash Verge.exe`）导致失败；修正为后者后上述最终 run 全绿。

## 6. 待确认决策（给主会话）

1. 是否同意第一批就内嵌稳定版 mihomo（+~22.7 MB 压缩体积、+60 MB 用户数据目录解压文件），还是先只
   做打包、把首启下载改成自动提示留到第二批？
2. 应用图标用哪份素材？当前 `nsh.json` 无 `icon`（且只有 SVG，NSH 只收 PNG），AppImage 不能
   构建。可直接复制上游 `~/Projects/clash-verge-rev/src-tauri/icons/icon.png`（512×512），或把
   `app/assets/logo/icon-light.svg` 渲染为 1024×1024 PNG；macOS/Windows 如需平台专属留白可再配
   `icon.macos` / `icon.windows`，两个都是 PNG。
3. 自动更新第一批用内置 `promptForUpdate` 过渡（英文文案、AppImage/deb 会打开 tar.gz 链接），还是
   直接做自定义 i18n 更新卡片（推荐，但 P5-B 工作量更大）？
4. GitHub 仓库/owner 以 `gaojunran/clash-verge-nsh` 为准发布更新 manifest 吗？是否有镜像/自有下载域名
   计划（影响 `updater.url` 与 webpki TLS 约束）？
   **已确认（2026-12-15）**：发布仓库就是 `gaojunran/clash-verge-nsh`，默认清单地址保持
   `https://github.com/gaojunran/clash-verge-nsh/releases/latest/download/latest.json`。
