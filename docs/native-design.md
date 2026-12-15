# 原生感重设计：B0 + B1 + B2 实施记录

对应方案见 `docs/native-design-plan.md`（方案 A，用户 2026-12-15 确认）。本文记录 B0 基线、B1 平台 token 与外壳、B2 控件层的实现、验证证据和未完成项；B3/B4 页面迁移尚未开始。

## 1. 范围与文件

本批只改平台 token、字体栈、中性配色、窗口栏/侧栏/材质、滚动条、应用图标和设计文档。没有改动 Rust 扩展、NSH 上游、页面业务逻辑或 i18n 文案。

| 文件 | 变更 |
|---|---|
| `app/src/platform.ts` | 新增：`platform()` 归一化 `macos/windows/linux/other`，导出 `platformName`、`platformTokens`、`themeForPlatform()`、`shellChrome()` |
| `app/src/theme.ts` | `applyTheme()` 在首帧前合并平台 token 并 `setColorScheme`；`setThemeMode` 保持原有持久化 |
| `app/App.tsx` | 模块顶层调用 `applyTheme()`；`<Window>` 声明平台 `titleBar` 与 `backdrop` |
| `app/src/Shell.tsx` | 删除全局 `Scrollbar.setTheme`；根布局改全高侧栏 + 右侧内容列，应用平台材质 class |
| `app/src/sidebar/Sidebar.tsx` | 侧栏宽度/行高/圆角/图标尺寸走平台 token；Logo 行并入 `nsh/base` 的 `TitleBar`（避开系统窗口按钮）；选中项用蓝色强调 |
| `app/src/titlebar/TitleBar.tsx` | 使用平台标题栏高度和表面 class，作为右侧内容列的拖拽/控件让位区 |
| `app/src/pages/RoutePage.tsx` | 页面容器背景改用 `shellChrome().pageClass`（Windows 半透明叠加 Mica，其余实色） |
| `theme.json` | 字体栈改为 `system-ui, sans-serif` 与 `ui-monospace, monospace`；亮/暗中性色与单一蓝色强调；新增 `surface`/`surface-2`/`separator` 及数值 token |
| `nsh.json` | `window.titleBar.height` 从 36 改为 46（Linux 最小 header 高度；macOS/Windows 由 `<Window>` 覆盖） |
| `app/tsconfig.json` | 开启 `resolveJsonModule` 以在 TS 中读取 `theme.json` 作为基础主题 |
| `app/assets/logo/{icon-source.svg,icon.png,icon.icns,icon.ico,icon-light.svg,icon-dark.svg}` | 新强调色应用图标及派生产物 |
| `scripts/icons/build.mjs` | 从源 SVG + `theme.json` 生成全部图标产物 |
| `scripts/native-design-shots/{macos.mjs,windows.ps1}`、`.github/workflows/native-design-shots.yml` | CI 在 macOS/Windows runner 启动打包应用并截亮/暗图 |
| `scripts/native-shot.sh`、`scripts/native-plan.py` | 原生截图支持计划脚本（点击/缩放/多图）与可选冷启动连拍（`NSH_SHOT_BURST`） |
| `app/src/platform.test.ts`、`app/pages.test.tsx` | 平台映射/ token 单测；更新旧颜色断言 |
| `app/assets/logo/README.md`、`NOTICE`、`docs/design-spec.md` | 图标来源、第三方清单与文档状态更新 |
| `docs/native-design.md` | 本文 |

## 2. Token 层

### 2.1 颜色（`theme.json`）

| token | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `background` | `#F4F4F6` | `#111214` | 页面/内容底 |
| `sidebar` | `#ECECEF` | `#16171A` | 侧栏/标题区 |
| `card` / `surface` | `#FFFFFF` | `#1B1C20` | 卡片/表面 |
| `surface-2` / `muted` / `accent` | `#F0F0F3` | `#23252A` | hover、次级填充 |
| `popover` | `#FFFFFF` | `#24262B` | 弹层 |
| `foreground` | `#1A1A1D` | `#F2F2F4` | 主文字 |
| `muted-foreground` | `#6E6E76` | `#A0A2AA` | 次级文字 |
| `border` | `#E3E3E8` | `#2A2C31` | 边框 |
| `separator` / `sidebar-border` | `#00000014` | `#FFFFFF14` | 分隔线 hairline |
| `primary` / `ring` / `down` / `info` | `#0A66D8` | `#4C9AFF` | 单一克制的蓝：选中/焦点/主操作/下载 |
| `primary-foreground` | `#FFFFFF` | `#0A1220` | 强调色上的文字 |
| `secondary` / `up` | `#6E6E76` | `#A0A2AA` | 中性灰：上传与次要数据（不再用橙色） |
| `success` | `#1E8E3E` | `#5CCB7A` | 成功/低延迟 |
| `warning` | `#B26A00` | `#E0A040` | 警告/中延迟 |
| `destructive` | `#C5221F` | `#FF6B63` | 错误/高延迟 |
| `sidebar-accent` | `#0A66D824` | `#4C9AFF24` | 侧栏选中行柔和强调底 |
| `sidebar-accent-foreground` | `#0A66D8` | `#4C9AFF` | 侧栏选中行文字/图标 |

单测 `platform.test.ts` 检查三平台映射、token 数值、主题合并与 shell chrome；旧测试里硬编码的旧配色断言同步更新到新值。

### 2.2 字体

- macOS / Windows：`system-ui, sans-serif`，由 NSH 解析到平台 UI 字体，不再把 `Microsoft YaHei UI` 放在拉丁字体前。
- Linux：实测本机 `fc-match system-ui` 落到 `DejaVu Sans`，因此按方案 §5.1 在 `platform.ts` 的 Linux/other 分支显式写为 `"Cantarell", "Noto Sans", system-ui, sans-serif`；最小 GTK 前缀里没有 Cantarell/Noto Sans 时仍回退到系统无衬线字体，CJK 由系统字体回退负责。
- 等宽：`ui-monospace, monospace`。
- 字号/字重仍沿用现有页面的 class（属于 B2/B3），本批只保证字体族已通过 theme token 在首帧生效。

### 2.3 平台数值 token

| token | macOS | Windows | Linux / other |
|---|---|---|---|
| `radius-control` | 6px | 4px | 6px |
| `radius-surface` | 10px | 8px | 12px |
| `control-height` | 28px | 32px | 34px |
| `row-height` | 30px | 32px | 36px |
| `page-padding` | 20px | 24px | 18px |
| `group-gap` | 12px | 12px | 12px |
| `titlebar-height` | 40px | 40px | 46px |
| `sidebar-width` | 208px | 212px | 208px |

`theme.json` 里的 `theme` 段保存 Linux 默认值，`themeForPlatform()` 在启动时覆盖数值/font token，并保留 `light`/`dark` 颜色表。`radius` 固定 12px。

## 3. 首帧与 `setTheme` 验证

实现调用顺序（`app/App.tsx` 模块顶层，`mount()` 之前）：

```ts
applyLanguage(startupLanguage());
applyTheme(); // setTheme(themeForPlatform()) then setColorScheme(themeMode())
```

源码核实（NSH 0.9.0）：

- `crates/nsh-js/src/env.rs` 的 `setTheme` 同步校验主题并 `push_op(Prop::UiTheme)`；`crates/nsh-core/src/core/mod.rs` 在 `Prop::UiTheme` 上 `set_ui_theme`，核心用同一份 tokens 生成首帧样式。
- `crates/nsh-platform-web/src/browser/mod.rs` 的 op 406 把 `UiTheme` 放进同一个 bindings op 队列，`mount` 创建的节点 ops 排在它之后；JS 侧 `set_tokens` 在第一次 render 前已更新 `token()`。
- 因此 `setTheme` 与 `mount` 在同一 JS turn 内按队列顺序到达核心，首次 commit 使用最终主题；无需退化为静态 `theme.json` 方案。

实测证据（Linux 原生 GTK，冷启动连拍，约 10 fps scrot 采样）：

- 干净冷启动连拍目录：`.tmp/shots/p13/cold-burst/`（`NSH_SHOT_BURST` 触发；`cold-plan.txt` 只等待 2s 后截稳定帧，不含点击/切页/切主题）。共 87 帧，frame-0000–0032 为窗口尚未映射的 Xvfb 黑屏。
- 首个出现应用窗口的帧 `frame-0033.png` 已经使用最终亮色：侧栏 `#ECECEF`、页面底 `#F4F4F6`、标题栏高度 46、侧栏宽度 208、选中行 6px 圆角与蓝色强调；不存在先默认主题再换色的帧，也没有标题栏高度或侧栏宽度或背景色的跳变。全段可见帧的侧栏/页面颜色始终为最终值（分析记录见 `.tmp/shots/p13/cold-burst/ANALYSIS.txt`）。
- `frame-0033` 与稳定帧 `.tmp/shots/p13/cold-settle.png` 的像素差异仅来自异步资源加载（Logo/图标图片在随后帧出现）和首页异步数据文字；没有实色→材质或布局高度中间帧（Linux 无材质）。
- 首个可见帧示例：`.tmp/shots/p13/cold-burst/frame-0033.png`；稳定帧：`.tmp/shots/p13/cold-settle.png`。
- 主题切换（应用内点击侧栏暗色按钮）：`.tmp/shots/p13/after/dark-settings.png`、`dark-home.png` 等全部由应用内按钮切换得到，无中间实色闪烁。

## 4. 窗口、外壳与材质

`<Window>`（`app/App.tsx`）通过 `shellChrome()` 声明属性：

- `titleBar: { style: "hidden", height }`：macOS/Windows 40，Linux 46（`nsh.json` 同步改 46，避免 Linux 创建后跳高；macOS/Windows 由 `<Window>` 在显示前覆盖）。
- macOS：`backdrop: "sidebar"`。根视图与侧栏透明，让窗口级 `NSVisualEffectView`（material `sidebar`）透出；右侧内容列 `bg-background` 实色保证文字对比；侧栏/内容列顶部各有一个 `nsh/base` `TitleBar`，base 组件按 `title_bar()` 自动为红黄绿留出左侧 inset，侧栏 Logo 行不会被按钮压住。未额外传 `controlsOffset`（NSH 在给定 `height` 时自行垂直居中按钮）。
- Windows：`backdrop: "window"`（`DWMWA_SYSTEMBACKDROP_TYPE = 2`，Windows 11 Mica；`Backdrop::Sidebar` 为 Mica Alt）。根透明；侧栏 `bg-sidebar/70`、页面 `bg-background/90` 叠加在 Mica 上，保证 Mica 可透出且文字仍落在足够不透明的表面上；无 Mica 的旧系统/远程会话下这层 70%/90% 实色即降级为分层实色（见 §7 风险）。caption 按钮由 NSH 绘制在右侧，base `TitleBar` 在右侧内容列自动留出右侧 inset。
- Linux：不传 `backdrop`、不传 `transparent`；根/内容/侧栏均实色（`background`/`sidebar`/`background`），GTK 窗口按钮位置由桌面 decoration layout 决定，左侧全高侧栏避开内容，侧栏 Logo 行与 GTK 按钮区不重叠。
- 侧栏贯通窗口顶部（`Shell.tsx` 根为 `flex-row`，`Sidebar` 自带顶部 `TitleBar` 与底部流量/主题切换），右侧内容列顶部为 `TitleBar`，下方为 `RoutePage`；窗口拖动区由 `nsh/base` `TitleBar` 提供。
- 滚动条：删除 `Shell.tsx` 全局 `Scrollbar.setTheme` 与 `cleanup`，恢复平台原生滚动条；长表格后续如需自绘只在局部 `Scroll` 设置（本批未设置）。

## 5. 应用图标

- 源图：`app/assets/logo/icon-source.svg`（简化圆角方块 + 白色 V，1024 画布含 64px 透明内边距，与上游猫图标明显不同）。
- 生成脚本：`scripts/icons/build.mjs`；默认从 `theme.json` 读取亮/暗 `primary`（`#0A66D8` / `#4C9AFF`），也支持 `--accent`、`--accent-dark`、`--out`。脚本用本机 Chromium/`chrome-headless-shell` 渲染透明 PNG，并写出：
  - `app/assets/logo/icon.png`：1024×1024 RGBA PNG（`nsh.json` 三平台 `icon` 字段均指向它；NSH 只接受方形 PNG 并在打包时派生平台格式：Linux 缩到 256×256、macOS 用 `sips`/`iconutil` 生成 `AppIcon.icns`、Windows 生成 16/20/24/32/40/48/64/256 的 `.ico` 并嵌入 exe）。
  - `app/assets/logo/icon.icns`：icp4/icp5/icp6/ic07/ic08/ic09/ic10（16–1024）的 ICNS 产物。
  - `app/assets/logo/icon.ico`：16/24/32/48/64/128/256 的 ICO 产物。
  - `app/assets/logo/icon-light.svg` / `icon-dark.svg`：侧栏 Logo 行使用的亮/暗强调色 SVG（已替换原上游猫图标），`wordmark.svg` 仍为上游文字标。
- `NOTICE` 中移除了旧上游猫图标条目，并新增本项目自有的应用图标来源说明；`app/assets/logo/README.md` 同步更新。

## 6. 验证证据

- B0 基线（Linux 原生 GTK，1100×720，8 页亮/暗）：`.tmp/shots/p13/before/`（`light-*.png`、`dark-*.png`）。
- B1 之后（同一原生 GTK，1100×720，8 页亮/暗）：`.tmp/shots/p13/after/`（`light-*.png`、`dark-*.png`）。其中暗色页面均由应用内侧栏主题按钮切换得到。
- 最小窗口 880×560：`.tmp/shots/p13/after/{light,dark}-{home,proxies,settings}-880x560.png`（全部精确 880×560；亮色首轮边缘多 2px 已用重复 resize 后重拍）。
- 冷启动连拍：`.tmp/shots/p13/cold-burst/`（见 §3）；原始计划/日志：`.tmp/shots/p13/after-plan.txt`、`.tmp/shots/p13/cold-plan.txt`、`.tmp/shots/p13/after-run.log`、`.tmp/shots/p13/cold-run.log`。
- Web target：`mise run screenshot` 成功构建 wasm 并通过 `.tmp/shots/{shell,settings,profiles}.png` 回归；原生与 web 均使用新 token、字体、图标和外壳，无布局退化。
- 三平台：
  - Linux：已实测（上列截图）。
  - macOS / Windows：见 §8 CI 结果（待运行后回填）。
- 命令验收：`mise run check`、`nsh test`、`cargo test`、`mise run locales:check`、web target 编译结果见任务报告；CI 工作流 `.github/workflows/native-design-shots.yml` 在 `macos-latest` / `windows-latest` 启动打包应用并上传亮/暗截图 artifact。

## 7. 已知限制与后续

- Windows 旧版系统/无 Mica 的会话中 `DWMWA_SYSTEMBACKDROP_TYPE` 会被系统忽略，此时 70%/90% 叠加层充当最接近的实色分层；未在 Windows 10 真机单独验证。
- Linux 本机前缀缺少 Cantarell/Noto Sans，实测回退系统无衬线；真实桌面会优先使用 Cantarell/Noto Sans。系统强调色未读取（固定蓝色，按决策记录为已知取舍）。
- 页面内部卡片、页面头 58px、控件高度/圆角/状态和设置行仍为旧样式，留给 B2–B4；B1 完成后侧栏相邻区域使用新 token，页面头与页面卡片的密度差异会在 B3 收敛。
- 折叠侧栏在 macOS 上把宽度设为 120px 以避开交通灯按钮；折叠状态未作为本批截图验收项。

## 8. 三平台截图结果

- 运行记录：`Native design screenshots` workflow run [49608672242](https://github.com/gaojunran/clash-verge-nsh/actions/runs/49608672242)（macOS arm64 与 Windows 两个 job 均 success，前端分支 `0dd9f67`）；artifact：`native-design-macos`、`native-design-windows`；本地副本：`.tmp/shots/ci-macos/{macos-light,macos-dark}.png`（1024×674）、`.tmp/shots/ci-windows/{windows-light,windows-dark}.png`（984×671 客户区）。
- macOS（`macos-latest` 真机 runner）：窗口 1024×674，红黄绿按钮位于左侧且与侧栏 Logo 不重叠（base `TitleBar` 自动左 inset）；侧栏透明叠加 `NSVisualEffectView` sidebar 材质，亮/暗下均可见侧栏材质与内容区实色的层次；`system-ui` 落到 SF Pro 字体；暗色由应用内侧栏主题按钮切换得到（脚本确认 `verge.yaml` 的 `theme_mode: dark` 已写入）。
- Windows（`windows-latest` runner）：窗口按钮在右侧正确位置、不与页面操作图标重叠；`system-ui` 落到 Segoe UI；亮/暗配色、侧栏宽度 212/圆角 4 与内容 90% 叠加正确（截图按客户区裁剪，无桌面边缘）。
- Windows 材质验收限制：`windows-latest` 是 Windows Server runner，不含 Windows 11 22H2 的 Mica（`DWMWA_SYSTEMBACKDROP_TYPE` 被系统忽略）；CI 截图证明的是无 Mica 时的 70%/90% 实色分层降级，标题栏/按钮/字体/亮暗配色已验收；**Windows 11 Mica 本体尚未在 Win11 真机上验收**（代码已按 NSH `backdrop: "window"` 接入），列为唯一未验收项。
- macOS 冷启动实色→材质闪烁未录屏验证（CI 只截了稳定帧）；按 §3 的 NSH 首帧 op 顺序与 Linux 冷启动连拍推断窗口在首次显示前已应用 `backdrop`，但 mac 真机冷启动录屏留待后续真机校准。

## 9. B2 控件层实施记录

- 平台控件参数集中在 `platform.ts` 的 `controlChrome()`：平台弹层阴影、开关轨道/滑块尺寸与五态 class、类型章内圆角；`control-height`/`radius-control`/`radius-surface` 继续由 `platformTokens` 注入。
- 新增基础组件：`Button`（primary/secondary/ghost/danger，统一高度与 hovers/pressed/focus-visible/disabled）、`Input`、`Dialog`（统一标题/内容/操作区）、`SegmentedControl`（滑动指示条）。改造：`ToggleSwitch`（平台高度、primary 轨道、五态）、`IconButton`（平台尺寸）、`FieldSelect`（左侧静态标签 + 平台高度下拉，去掉浮动标签）、`Chip`/`TypeBadge`（中性底 + 文字/小圆点）。删除 `ModeButton`；代理页头部模式切换与首页模式卡共用 `SegmentedControl`；`Proxies.tsx` 重复开关改用 `ToggleSwitch`；`SettingsPage.tsx` 与各页按钮/输入/弹窗改用统一组件。
- 开发用控件展台：`app/src/pages/ControlsPage.tsx`，由 `start_page: /__controls` 打开，不进侧栏；展示全部控件与亮/暗状态。
- 截图（Linux 原生 GTK，1100×720）：`.tmp/shots/b2/{light,dark}-controls.png`、`light-dialog.png`、`light/dark-controls-{hover,pressed,focus}.png`、`light/dark-{settings,proxies}.png`；暗色均来自应用内侧栏主题按钮切换；代理页截图由真实本地内核返回 Select 组。
- 验证：`mise run check`、`nsh test`（337：332 passed / 5 skipped）、`cargo test`（236：231 passed / 5 ignored）、`mise run locales:check`、web target 构建均通过；控件五态、平台高度与 `motion-reduce` 有 class 断言和无头交互测试（`app/pages.test.tsx`、`app/src/platform.test.ts`）。
- 未做/限制：页面级布局与卡片风格仍留给 B3/B4；仅 Linux 原生截图已验收，macOS/Windows 待真机截图；设置页控件行间距/信息层级按 B3 迁移。

## 10. B3 首页 + 设置页迁移记录

- `Card` 改为无外框分组表面：`surface` 底、`radius-surface`、无边框/阴影，标题前为单色 18px 图标，标题与内容靠间距分隔，移除彩色图标底板与标题分隔线。
- `PageHeader` 从 58px 固定条降为 48px（20/600 标题、`page-padding` 内边距、无 border-b）；`PageContent`/`PageScroll` 使用 `page-padding` 与 `group-gap`。
- 首页信息卡统一为无外框表面：`CardRow` 用「标签 + 值」行、`SettingItem` 用 `row-height`；`StatTile` 改无边框中性数字块；`CurrentProxyCard`/`IpInfoCard`/`ClashModeCard`/`TrafficStatsCard` 去掉蓝色底板、彩色徽标块与重边框；`Empty`/`ErrorState` 降密度并去掉大面积色块。
- 设置页分组改为平铺表面与原生表单行：`SettingList` 标题 13/500 次级色，`SettingGroups` 间距 `group-gap`（12px）；`CoreButton` 全部为 secondary，设置页主操作按钮 ≤1（本页为 0，更新/保存主操作只保留在对应弹窗内）。
- 弹窗清理：`TunAdvancedDialog` 复用 `SettingItem`，`BypassDialog` 去掉内部边框分隔，`Dialog` 表面改用 `popover` token。
- 工具：`scripts/native-plan.py` 增加 `scroll X Y STEPS` 滚轮命令，用于设置页滚动截图。
- 验收截图（Linux 原生 GTK，1100×720 与 880×560）：`.tmp/shots/p13b/`，含亮/暗首页、设置页顶部与滚动到下方分组；暗色由应用内侧栏主题按钮切换。
