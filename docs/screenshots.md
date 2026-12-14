# 界面截图

每轮 UI 交付都要有真实渲染的截图作为验收证据。本机没有桌面、也没有 GTK 4，所以截图走 NSH 的
**web target**：同一份 TSX、同一个引擎与布局，渲染在 headless Chromium 里，不是手绘也不是 mock。

```sh
mise run screenshot            # 先打包再截，产出 .tmp/shots/shell.png 与 settings.png
scripts/screenshot.sh --no-build --out .tmp/shots/x.png --size 1100x720 --scheme dark
scripts/screenshot.sh --no-build --out .tmp/shots/x-scrolled.png --scroll 520
```

`scripts/screenshot.sh` 负责打包（`nsh package --target web`）、起静态服务器（`scripts/serve-web.mjs`，
端口由系统分配）、调 `scripts/shoot.mjs` 用 DevTools 协议在应用画出第一帧后截图，退出时关掉服务器；
服务器另有 600 秒上限兜底。`--click '@N'` 按下第 N 个可点击控件（`@1` 是侧栏折叠按钮，`@2`–`@9` 是 8 个路由，
`@9` 是设置页；再往后是侧栏底部的亮/暗/跟随系统三个主题按钮 `@10`–`@12`），用来截非首页。
`--click` 可以重复，按顺序逐次点击，例如先点 `@9` 进设置页再点 `@11` 切到深色——截的是真实切换后的深色，
而不是 `--scheme dark` 的模拟。`--scroll PX` 在截图前把最大的可滚动视图（页面内容）滚到 `PX` 像素，
用来截长页面的下半部分。

截图要一个 Chromium：`$CHROME` 指定，否则用 `~/.cache/ms-playwright` 里现成的
（`npx playwright install chromium` 会装到那里），再否则找 `PATH` 上的 `chrome-headless-shell`、
`chromium`、`google-chrome`。本机 snap 版 chromium 因 mount namespace 权限跑不起来，用的是 Playwright 那份。

## 为什么本机跑不了原生 linux target

`nsh run`（默认 `--target linux`）执行的是预编译的 GTK 宿主
`$(mise where github:longbridge/nsh)/runtime/linux/nsh-linux-host`，它动态依赖 GTK 4.14+、
webkitgtk-6.0 与 libsoup3：

```
libwebkitgtk-6.0.so.4: cannot open shared object file: No such file or directory
```

本机是 Ubuntu 22.04（glibc 2.35，apt 里的 GTK 只有 4.6），且没有 sudo，装不了 GTK 4.14。宿主本身还要求
glibc 2.39 的弱符号（`weak version 'GLIBC_2.39' not found`，nsh CLI 每次也打印这一行，可忽略）。
所以原生宿主在这台机器上不可用，截图不能它来出。

## 为什么不是 `nsh run --target web`

`nsh run --target web` 是 dev 服务器，走 `nsh-platform-web` 的 `dev` 特性，会拉进 `nsh-testing` 0.9.0；
该 crate 在 wasm32 上编译不过——`Screen::chain` 带 `#[cfg(not(target_arch = "wasm32"))]`
（crates.io 源码 `nsh-testing-0.9.0/src/screen.rs:3128`），而同文件的 `hit_pointer_for` 无条件调用它
（同文件 `:2789` 的 `self.chain(target)`）：

```
error[E0599]: `&screen::Screen` is not an iterator
   --> nsh-testing-0.9.0/src/screen.rs:2789
error: could not compile `nsh-testing` (lib) due to 1 previous error
```

这是 nsh 0.9.0 的缺陷（本机 `~/Work/OSS/nsh` 的 nightly 检出里 `hit_pointer_for` 已重写掉），
不是本应用的问题。`nsh package --target web` 用的是 `browser,linkable` 特性，不含 `nsh-testing`，
所以截图走打包产物：`nsh package --target web` → `.nsh/out/Clash Verge/` → 静态服务 → 截图。
代价是每次改动要重新打包（增量时约 7 秒；首次编 wasm 约 4 分钟），没有热更新。

## 已经为 web 目标做的改动

- `ext/clash-verge-native/Cargo.toml`：上游 crate（`clash-verge-draft` 等，经 tokio 的 `net`/mio）
  在 `wasm32-unknown-unknown` 上编不过，故把它们放进 `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`；
  外壳目前只用到 `clash-verge-i18n`，它在 wasm 上可用。
- `app/src/Shell.tsx`、`app/src/titlebar/TitleBar.tsx`：浏览器里没有应用的窗口（`nsh/desktop` 的
  `isAvailable` 为 `false`，`currentWindow()` 会抛错），所以窗口引用改成 `isAvailable ? currentWindow() : null`，
  标题栏退到 `titleBar()`（浏览器里全为 0，保留 `nsh.json` 的 38 高）。

## 保真度差异

- 没有窗口：标题栏的窗口控制、拖动区域、关闭/最小化、托盘、`Application.on("reopen")` 在浏览器里不存在
  （代码里已是空操作）。原生 GTK 宿主下这些由宿主绘制。
- 字体与度量由 Chromium 的 fontconfig 决定，和 GTK 宿主量出来的可能差一两个像素；CJK 文本 run 会带
  字间空格（`设 置`），这是 NSH 的文本布局在两端都有的行为。
- 语言：web 上 `sys-locale` 没有 wasm 实现（`nsh-platform-web` 没开它的 `js` 特性），
  `clash-verge-i18n::system_language()` 落到上游的 fallback `zh`，所以设置页“系统语言”显示 `zh`。
  真机上它跟随系统。
- 截图尺寸取 `nsh.json` 的 `window.defaultSize`（1100×720）。Linux 上 `nsh run` 的开发宿主默认是
  390×844 的窗口（`nsh run --help`）。
- 主题：默认 light（headless 的 `prefers-color-scheme`），`--scheme dark` 用 CDP 模拟深色。

## 后续要补

- 有 GTK 4.14+ 的机器（或 CI 容器）上跑 `nsh run`，补一张原生宿主的截图做对照。
- nsh 修掉 `nsh-testing` 的 wasm 构建后，可以改回 `nsh run --target web`（热更新、不用打包）。
- 截图脚本已支持 `--size`、`--scheme`、`--click`（可重复）、`--scroll`，后续多路由、深色、窄窗口的截图都能直接用。
