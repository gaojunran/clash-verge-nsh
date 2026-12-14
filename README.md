# Clash Verge Rev · NSH 原生客户端

用 [NSH (Native Shell)](https://nsh.dev) 重写的 clash-verge-rev 桌面客户端：UI 是 TSX，
运行时是 NSH 的 Rust 扩展（nshm），上游 `clash-verge-rev/crates/*` 通过 **Cargo git 依赖 + 固定 rev** 复用，
不依赖 Tauri。

当前进度：**P1 骨架 + P2-A 配置存储 + C0/P2-C 内核进程 + P2-B 配置渲染**。外壳（自绘标题栏、8 个路由的
侧边栏、主题 token、i18n）、托盘雏形与 `quitMode: explicit` 已打通；`ext/clash-verge-native/src/store/`
读写了 `verge.yaml` / `config.yaml` / `profiles.yaml`，首启生成默认文件，设置页显示它们的真实值
（`docs/store.md`）；`ext/clash-verge-native/src/core/` 解析内核二进制（环境变量 → `<home>/core` →
`PATH`）、可下载 mihomo release、并以系统级互斥锁起停这一个内核进程（`docs/core.md`），首页/设置页的
内核卡片显示路径、版本与状态；`src/render/` 把当前 profile 渲染成内核能读的
`<home>/clash-verge.yaml`，订阅页触发这次生成并显示链与键数（`docs/render.md`）。其余页面仍是占位。

## 目录

```
nsh.json                    应用清单：id、entry、隐藏标题栏、quitMode、nshm 依赖
theme.json                  主题 token（shadcn cssVars，light/dark；含 up/down 两色）
app/
  App.tsx                   入口：mount(<Window id="main">)
  tsconfig.json             只 extends ./.nsh/tsconfig.json（NSH 生成）
  src/
    Shell.tsx               外壳：标题栏 + 侧边栏 + 页面，托盘与关窗常驻在这里
    routes.ts               8 个路由（顺序与上游 src/pages/_navigation-meta.ts 一致）
    i18n.ts                 语言列表、启动语言（问 Rust 侧要系统语言）、切换
    titlebar/TitleBar.tsx   自绘标题栏：拖动区域 + 语言菜单
    sidebar/Sidebar.tsx     侧边栏，可折叠
    pages/RoutePage.tsx     页框：标题、占位卡片、设置页的 nshm 回报与配置存储真实值
    pages/CorePanel.tsx     内核卡片：状态、二进制路径、版本、启动/重启/停止/下载
    pages/ProfilesPage.tsx  P2-B 订阅页：current / 链 / 键数，并在进入时渲染一次运行时配置
    components/Field.tsx    一行“标签 + 值”，两个页面共用
  assets/icons/             8 个导航图标（来自上游）+ 托盘图标
ext/clash-verge-native/      Rust 扩展（nshm）：上游 crate 的 rev 只在这里声明一次
  src/lib.rs                module 函数：版本、系统语言、上游 rev、appInfo/verge/patchVerge/reloadConfig、core*、generateConfig/profileSummary
  src/store/                P2-A 配置存储：Paths、YAML 原子读写、IVerge/IClashTemp、Config 单例；profiles.rs 读当前 profile
  src/core/                 C0 + P2-C 内核：二进制定位/下载、guard、spawn、就绪探测、热载、日志
  src/render/               P2-B 渲染链：chain.rs（链项 + mtime 缓存）、mod.rs（组装 + 生成编排）、write.rs（写盘）
locales/                    rust-i18n 的 `_version: 2` 文件；shell.yml 手写，其余由脚本生成
docs/                       阶段文档：store.md（P2-A）、core.md（C0/P2-C）、render.md（P2-B），其余是运行时计划与截图方法
scripts/locales.mjs         上游 src/locales/*.json → locales/*.yml
scripts/upstream-bump.sh    把 rev 推进到 upstream/dev 的 HEAD 并重新解析
```

## 工具链（都在项目内，不装全局）

```sh
mise install          # rust 1.100.1 + node 26.15.0 + nsh 0.9.0（GitHub release）
mise run check        # nsh check（tsc + cargo check nshm）
mise run run          # nsh run：桌面开发宿主
mise run screenshot   # 把界面渲染成 .tmp/shots/*.png（web target，见 docs/screenshots.md）
mise run screenshot:native  # 用 GTK 原生宿主截图（真实窗口，见 docs/linux-screenshots.md）
mise run test         # nsh test
mise run locales      # 重新生成 locales/
mise run upstream:bump
```

## 上游 crate 的引用方式

`ext/clash-verge-native/Cargo.toml` 的 `[workspace.dependencies]` 是全项目唯一写 rev 的地方：

```toml
clash-verge-profile = { git = "https://github.com/clash-verge-rev/clash-verge-rev", rev = "56cae8e9…" }
```

- 同一 URL 下的 crate 必须同一个 rev，否则 cargo 视作不同 source，同一 crate 会编译两份、类型不兼容。
- 本地联调：`cp .cargo/config.toml.example .cargo/config.toml`，用 `[patch."<url>"]` 指向
  `../clash-verge-rev/crates`。此时 `ext/clash-verge-native/Cargo.lock` 里的 source 会消失，**不要提交**这种 lock。
- `mise run upstream:bump` 把 rev 换成 `upstream/dev` 的 HEAD，`cargo check` 过后一起提交 manifest 和 lock。

## i18n

上游是 i18next 的 `src/locales/<语言>/<命名空间>.json`，NSH 用 rust-i18n 的文件。`mise run locales` 做四件事：

1. 嵌套 JSON 拍平成 `<命名空间>.<键>` 的点分键（上游把所有命名空间合进 i18next 的 `translation`，
   所以 `t("layout.components.navigation.tabs.home")` 的写法不变）；
2. `{{name}}` → `%{name}`（rust-i18n 的插值）；
3. `jp` → `ja`、`zhtw` → `zh-TW`、`zh` → `zh-CN`（`nsh/i18n` 只接受 BCP 47）；
4. 某语言缺的键用上游的 fallback（中文）补齐，保证 15 种语言都是完整的键集，
   与 Tauri 版显示一致。占位符不一致时脚本会告警。

生成的 `locales/*.yml` 提交进仓库（打包时不需要 Node，也不需要上游检出）；
手写的 `locales/shell.yml` 是本客户端自己的文案，脚本不会碰它。

## 数据目录

独立 identifier：`io.github.clash-verge-rev.clash-verge-nsh`。NSH 的应用数据目录由 `nsh.json`
的 id 决定（Linux `$XDG_DATA_HOME/<id>`、Windows `%APPDATA%\<id>`、macOS `~/Library/Application Support/<id>`），
与 Tauri 版（`io.github.clash-verge-rev.clash-verge-rev`）互不影响。设置页显示的就是这个路径。
“从 Tauri 版导入”在 P6。

和 Tauri 版一样有三处系统级互斥，两个客户端不能同时跑内核：app home 的单例锁、service 的
`core-execution.lock`、service 只允许一个 active owner。内核启动前先拿 `CoreExecutionGuard`
（`clash_verge_service_ipc::execution::reserve_sidecar()`），拿不到就把“另一个客户端或 service 正在用内核”
报给界面，而不是静默失败（`docs/core.md`）。

## 内核二进制

NSH 没有 Tauri 的 `bundle.externalBin`，所以内核由应用自己找，顺序是：`NSH_CLASH_CORE` 环境变量 →
`<数据目录>/core/verge-mihomo` → `PATH`。没有的话在首页的内核卡片上点“下载内核”（下载 MetaCubeX/mihomo
release 到 `<数据目录>/core/`，校验版本后才替换；Linux amd64/arm64、macOS、Windows 的资产映射与上游
`feat/core_upgrade.rs` 一致）。

## Windows

NSH 的 Windows 后端是 Win32 + Direct2D。构建要求（`website/docs/windows.md`、`docs/dev/windows.md`）：

- VS Build Tools（Desktop development with C++）与 Windows SDK —— 编译 QuickJS 的 C；
- LLVM / libclang —— `nsh-js` 在所有 native target 上开 `rquickjs` 的 `bindgen`，
  交叉编译时**必然**跑 bindgen（只有 host == target 时才复用预生成的 bindings）。

所以：

| 方案 | 需要装什么 | 结论 |
|---|---|---|
| 在 Windows 上 `nsh run` / `nsh package` | Windows 侧 rustup + LLVM + VS Build Tools；`nsh`（或 mise） | 官方唯一端到端验证过的路径 |
| WSL 交叉编译 `x86_64-pc-windows-msvc` | `cargo-xwin` + `rustup target add` + clang/lld + libclang | NSH CLI 里唯一认的交叉路径（`runtime.rs` 的 `cross_build`），也就是 `nsh run/package --target windows` 在 Linux 上会走的路；产物通过 WSL interop 直接启动 |
| WSL 交叉编译 `x86_64-pc-windows-gnu` / gnullvm | mingw-w64 或 llvm-mingw | NSH 只对 gnullvm 做过 CI（Windows runner 上），对 `--target windows` 的 CLI 路径完全无效 |

Linux 侧**跑起来**还需要 GTK 4.14+ 运行时和开发包（Linux 宿主链接 GTK）；不装就只能
`--target tui`（终端渲染同一套 TSX）或 `--target web`。

## 已知限制

- `nsh run --target tui` 下没有托盘、标题栏和窗口控制（TUI 没有这些概念），
  外壳的其余部分（侧边栏、路由、主题、i18n）与桌面一致。
- 侧边栏拖拽排序、右键菜单、`menu_icon` 模式、迷你流量图在后续阶段。
- 主题切换（light/dark/system 跟随系统）由 NSH 负责，应用层只提供 token；
  用户选的 8 个主题色和自定义 CSS 需要在 P3 用 `setTheme` 实现。

## 许可

上游 `clash-verge-rev` 是 GPL-3.0，本仓库复用它的 crate 与图标资源，因此同样以 GPL-3.0 发布。
