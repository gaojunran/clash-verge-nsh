# 原生感重设计：B0–B5 最终实施记录

对应方案见 `docs/native-design-plan.md`（方案 A，用户 2026-12-15 确认）。本文记录 B0 基线、B1 外壳与平台 token、B2 控件层、B3 首页/设置页、B4 代理/规则/连接/订阅迁移、B5 动效与收尾审计的最终状态、验证证据和未验收项。`docs/design-spec.md` 保留为上游对照历史，其视觉方向已被本方案取代。

## 1. 范围与文件

B0–B5 只改 `theme.json`、TSX、应用图标、截图/对比度脚本和文档；不触及 `ext/clash-verge-native` Rust 实现与 NSH 上游。B5 最终改动集中在：

| 文件 | B5 变更 |
|---|---|
| `app/src/motion.ts` | 新增：动效 token（120 / 80 / 160 / 160ms、`cubic-bezier(0.2,0,0,1)`）与共享过渡 class，全部带 `motion-reduce:transition-none` |
| `app/src/pages/RoutePage.tsx` | 新增 `PageFade`：每次切页 160ms 淡入 + 4px 向上位移（无横滑），`reduceMotion()` 下直接静止挂载 |
| `app/src/components/Dialog.tsx` | 统一弹窗内容进入动效 160ms 淡入 + 4px 位移（`createMotion`）；`reduceMotion()` 下无动画；遮罩改用 `bg-overlay` |
| `app/src/components/{Button,IconButton,Input,FieldSelect,SegmentedControl,HomeCardsDialog,TypeBadge,Loading,Chip,SettingList}.tsx` | 过渡全部改由 `motion.ts` 驱动；弹层/提示 160ms 进入；分段指示条与开关滑块 160ms 滑动；Loading 在减少动态效果下停用动画 |
| `app/src/sidebar/Sidebar.tsx` | 侧栏行改为图标 + 标签左对齐（18px 图标、`gap-2` 间距、14/500 文字）；折叠态保持居中；选中态为 `bg-primary/12` 柔和底 + `tint-primary`/`text-primary` |
| `app/src/platform.ts` | 注入 `text-body`/`text-caption` 平台字号 token；开关轨道/滑块、徽章圆角改用共享动效与 token class |
| `app/src/pages/{Proxies,ProfilesPage,ConnectionsPage,RulesPage,TestsPage,TestCard,IpInfoCard,RoutePage,SettingsPage,...}.tsx` | 交互行统一 hover 120ms / press 80ms；移除 `text-[10/11/12/13px]`、`rounded-[4px]`、内联图标圆角及死 props |
| `theme.json` | 修正对比度 token；新增 `overlay`、`switch-thumb`、`text-body`、`text-caption`；删除已无引用的 `sidebar-accent`、`sidebar-accent-foreground`、`sidebar-primary`、`sidebar-primary-foreground`、`sidebar-ring` |
| `app/assets/logo/*`、`scripts/icons/build.mjs` | 用新强调色重新生成图标与亮/暗侧栏 SVG |
| `scripts/contrast.mjs` | 新增：WCAG 对比度核算脚本（亮/暗、正文 ≥4.5、控件/大字 ≥3） |
| `scripts/native-plan.py`、`scripts/native-shot.sh` | 新增 `frames PREFIX COUNT INTERVAL` 连拍命令与 `NSH_SHOT_REDUCE_MOTION` 测试开关 |
| `docs/native-design.md`、`docs/design-spec.md`、`README.md`、`docs/images/*` | 最终文档、历史状态说明、新截图 |
| `.github/workflows/native-design-shots.yml` | 推送分支触发 macOS/Windows 亮/暗截图 |

B0–B4 的完整实现记录见本文 §11 与 `docs/native-design-plan.md`。

## 2. 最终 Token 表

### 2.1 颜色（`theme.json`）

| token | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `background` | `#F4F4F6` | `#111214` | 页面/内容底 |
| `sidebar` | `#ECECEF` | `#16171A` | 侧栏底 |
| `card` / `surface` | `#FFFFFF` | `#1B1C20` | 卡片/分组表面 |
| `surface-2` / `muted` / `accent` | `#F0F0F3` | `#23252A` | hover、次级填充、分段底 |
| `popover` | `#FFFFFF` | `#24262B` | 弹层/菜单 |
| `foreground` | `#1A1A1D` | `#F2F2F4` | 主文字 |
| `muted-foreground` / `secondary` / `up` / `chart-2` | `#5F5F67` | `#A0A2AA` | 次级文字、上传/次要数据 |
| `border` | `#E3E3E8` | `#2A2C31` | 控件边框 |
| `separator` / `sidebar-border` | `#00000014` | `#FFFFFF14` | hairline 分隔线 |
| `input` | `#D5D5DB` | `#3A3D44` | 输入框边框 |
| `overlay` | `#00000066` | `#00000080` | 弹窗遮罩 |
| `switch-thumb` | `#FFFFFF` | `#FFFFFF` | 开关圆钮（不随暗色变深） |
| `primary` / `ring` / `info` / `down` / `chart-1` | `#0759BD` | `#54A0FF` | 单一强调色：选中/焦点/开关/主操作 |
| `primary-foreground` | `#FFFFFF` | `#0A1220` | 强调色上的文字/图标 |
| `success` / `chart-3` | `#147432` | `#5CCB7A` | 成功/低延迟点 |
| `warning` / `chart-4` | `#8F5600` | `#E0A040` | 警告/中延迟点 |
| `destructive` / `chart-5` | `#C5221F` | `#FF6B63` | 错误/高延迟点 |
| `destructive-foreground` | `#FFFFFF` | `#0A1220` | 危险按钮文字 |
| `secondary-foreground` | `#FFFFFF` | `#111214` | 次要实底文字 |

选中态统一使用 `bg-primary/12` 柔和底 + `text-primary` / `tint-primary`，不再有单独的 `sidebar-accent*` token。亮色下 `primary` 由方案初值 `#0A66D8` 调为 `#0759BD`，暗色由 `#4C9AFF` 调为 `#54A0FF`，亮色 `secondary`/`muted-foreground` 由 `#6E6E76` 调为 `#5F5F67`，亮色 `success`/`warning` 由 `#1E8E3E`/`#B26A00` 调为 `#147432`/`#8F5600`：这些调整使暗/亮两套 token 在全部表面（含 `primary/12` 叠加底）满足 §7 的对比度阈值。

### 2.2 字体与字号

- `font-sans`：macOS/Windows 为 `system-ui, sans-serif`；Linux/other 为 `"Cantarell", "Noto Sans", system-ui, sans-serif`（`platform.ts` 注入；最小 GTK 前缀缺这两个字体时回退系统无衬线）。
- `font-mono`：`ui-monospace, monospace`。
- 平台字号 token：`text-body`（macOS 13px，Windows/Linux 14px）与 `text-caption`（macOS 11px，Windows/Linux 12px），由 `themeForPlatform()` 注入；代码里旧的 `text-[10px]`/`text-[11px]`/`text-[12px]`/`text-[13px]` 魔法数全部改为 `text-(length:--text-caption)` / `text-(length:--text-body)` 或标准 `text-xs`。标准 Tailwind 字号（`text-xs`/`text-sm`/`text-base`/`text-xl`）与行高（`leading-5`/`leading-6`）继续作为常规刻度使用；无 `text-[...]`、`font-bold` 或 `leading-[...]` 残留。

### 2.3 平台数值 token（`platform.ts`，首帧前生效）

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
| `text-body` | 13px | 14px | 14px |
| `text-caption` | 11px | 12px | 12px |

`theme.json` 保存 Linux 默认值；`applyTheme()` 在 `mount()` 之前的同一 JS turn 调用 `setTheme(themeForPlatform())` 与 `setColorScheme()`，首次 commit 即使用最终 token（首帧机制与旧证据见 §11）。圆角引用处一律使用 `rounded-(--radius-control)` / `rounded-(--radius-surface)`；徽章/复选框小圆角由 `controlChrome().badgeRadiusClass` 派生（macOS/Linux 4px、Windows 2px），无硬编码 `rounded-[4px]`。

### 2.4 阴影与动效 token

- 阴影只用于浮层（对话框/下拉/提示），由 `controlChrome()` 按平台给出：macOS `0 8px 24px rgba(0,0,0,.18)`，Windows `0 4px 8px rgba(0,0,0,.14)`，Linux `0 2px 6px rgba(0,0,0,.12)`；卡片/分组/分段指示条/开关滑块均无阴影（B5 移除了残留 `shadow-sm`）。
- 动效 token（`app/src/motion.ts`）：hover `120ms`、press `80ms`、切页 `160ms`、弹层 `160ms`、控件滑动 `160ms`；统一曲线 `cubic-bezier(0.2, 0, 0, 1)`；只做颜色/透明度/位移/旋转/缩放，不做布局弹簧。`MOTION_INTERACTIVE_CLASS`、`MOTION_OPACITY_CLASS`、`MOTION_SLIDE_CLASS`、`MOTION_POPOVER_CLASS` 均带 `motion-reduce:transition-none`。

## 3. 动效实现（以 NSH 0.9 源码为准）

核实 NSH 能力与限制：

- Tailwind class 层：`transition-colors` / `transition-transform` / `transition`、任意 `duration-[120ms]`、任意 `ease-[cubic-bezier(...)]` 与 `motion-reduce:` 变体都由 core 解析（`crates/nsh-core/src/tailwind`；`motion-reduce:transition-none` 在减少动态效果下清空 transition）。这是 hover/press/滑动的主要实现方式。
- JS 动效层：`createMotion({ enter })` + `Easing.bezier()` 由原生动画图执行（`crates/nsh-js/src/animated.rs`、`crates/nsh-core/src/animation/motion.rs`），`reduceMotion()` 可读系统偏好；motion 本身在 reduced 时落到终态，应用层还在 reduced 时直接不传 `enter`，保证挂载即静止。
- 弹层：`nsh/base` 的 `Select` / `Tooltip` 支持 `popupStartingClass` / `popupEndingClass`（`startingClass` / `endingClass`），`PopupPresence` 在 `reduce_motion()` 时不走进入/退出态；`nsh/base` 的 `Dialog` 只有 `animation="slide"|"fade"|"none"`，原生意象固定为 `FADE = 200ms`（`crates/nsh-core/src/navigation.rs:20,48`），无法改到 160ms 且 `fade` 不受 reduced 影响。因此 Dialog 统一改传 `animation="none"`，内容面板由应用侧 `createMotion` 做 160ms 淡入 + 4px 位移，reduced 时直接静止挂载。

落地方式：

| 类别 | 实现 | 文件 |
|---|---|---|
| hover / press（按钮、输入框、下拉触发器、列表行、侧栏行、分段按钮） | `MOTION_INTERACTIVE_CLASS`：`transition-colors duration-[120ms] ease-[...] active:duration-[80ms] motion-reduce:transition-none` | `motion.ts` 及各控件/页面 |
| 切页 | `PageFade`：`createMotion({ enter: { duration: 160, easing: Easing.bezier(0.2,0,0,1), keyframes: { opacity: [0,1], translateY: [4,0] } } })`，只淡入 + 4px 向上位移，不做横滑；`reduceMotion()` 时为 `createMotion({})` | `pages/RoutePage.tsx` |
| 弹层进入（下拉/提示） | `MOTION_POPOVER_CLASS`（160ms transition）+ `popupStartingClass` / `popupEndingClass` / `startingClass` / `endingClass = "opacity-0 -translate-y-1"`（4px+淡入） | `FieldSelect.tsx`、`IconButton.tsx` |
| 弹层进入（对话框） | Base `Dialog animation="none"` + `DialogBody` 的 `createMotion` 160ms opacity/translateY 4→0；`reduceMotion()` 时无 `enter` | `Dialog.tsx` |
| 开关与分段滑动 | `ToggleSwitch` 轨道用 interactive，圆钮用 `MOTION_SLIDE_CLASS`（160ms `transition-transform`）；`SegmentedControl` 指示条用 `MOTION_SLIDE_CLASS`；代理分组 chevron 旋转也用 `MOTION_SLIDE_CLASS` | `platform.ts`、`SegmentedControl.tsx`、`Proxies.tsx` |
| 减少动态效果 | 所有 transition class 带 `motion-reduce:transition-none`；`PageFade`/`DialogBody` 在 `reduceMotion()` 下省略 `enter`；Base Dialog/PopupPresence 本身尊重 reduced；`Loading` 在 `reduceMotion()` 下不设 `animationName` | 上列文件 |

## 4. 侧栏行布局

- 展开态：行高 `row-height`、左右 `mx-2.5`、`px-2`、`gap-2`；图标固定 18px（`tint-sidebar-foreground`），标签 `flex-1 text-left text-sm font-medium` 左对齐，不再使用旧版 `-ml-[3px] text-center text-base font-bold` 居中偏移；选中态 `bg-primary/12` + `tint-primary` + `text-primary`，hover `bg-foreground/4`，press 80ms。
- 折叠态：保持 18px 图标在行内居中（`mx-auto items-center justify-center`），选中态同样 `bg-primary/12` + `tint-primary`；收起/展开按钮保留原 `TitleBar` 避让与 hover 显示。
- 侧栏 Logo/折叠按钮、主题行等交互额外使用 `MOTION_INTERACTIVE_CLASS` / `MOTION_OPACITY_CLASS`。

## 5. 组件清单（最终）

| 组件 | 文件 | 说明 |
|---|---|---|
| `Card` / `CardRow` / `StatTile` | `components/Card.tsx`、`CardRow.tsx`、`StatTile.tsx` | 无外框分组表面/信息行/中性数字块；B5 删除无意义的 `Card.tone`、`StatTile.tone` 兼容 props；`Card.iconTone` 仅保留给信号条等状态图标 |
| `Button` / `IconButton` | `components/Button.tsx`、`IconButton.tsx` | 四变体，统一 `control-height`/`radius-control`/五态；纯图标按钮带 160ms 提示气泡 |
| `Input` / `FieldSelect` / `ToggleSwitch` / `SegmentedControl` | `components/Input.tsx`、`FieldSelect.tsx`、`ToggleSwitch.tsx`、`SegmentedControl.tsx` | 平台高度与圆角；下拉/分段/开关动效；静态左标签无浮动标签 |
| `Dialog` | `components/Dialog.tsx` | 标题/内容/操作三段结构；`popover` 表面、平台阴影、`overlay` 遮罩、160ms 进入 |
| `Chip` / `TypeBadge` | `components/Chip.tsx`、`TypeBadge.tsx` | 中性底/状态点；B5 删除无效 `Chip.soft`；徽章圆角由 `badgeRadiusClass` 派生 |
| `PageHeader` / `PageContent` / `PageScroll` / `SettingItem` / `SettingList` | `components/PageHeader.tsx`、`PageContent.tsx`、`SettingItem.tsx`、`SettingList.tsx` | 48px 页头、`page-padding`/`group-gap`、`row-height` 表单行与分组 |
| `Empty` / `ErrorState` / `Loading` / `Icon` | 同目录 | 空态/错误态/加载/Lucide 风格单色 SVG 图标 |
| `PageFade` | `pages/RoutePage.tsx` | 路由级 160ms 淡入 + 4px 位移 |
| `ControlsPage` | `pages/ControlsPage.tsx` | 开发用控件展台（`start_page: /__controls`，不在侧栏） |

旧组件 `ModeButton` 已在 B2 删除；全仓检查无未被引用的组件文件与 `app/assets/icons/**` 图标（导航/UI/托盘图标均有引用）。

## 6. 平台差异与降级

| 平台 | 标题栏/窗口按钮 | 材质/表面 | 字体 | 降级/已知限制 |
|---|---|---|---|---|
| macOS | 隐藏标题栏 40px + 系统红黄绿；base `TitleBar` 左 inset 避让 | 窗口 `backdrop: "sidebar"`，侧栏透明叠加 `NSVisualEffectView` sidebar；内容列实色 `background` | `system-ui`（SF Pro）；正文 13 / 说明 11 | 材质不可用时由实色底层保证可读；系统强调色未读取（固定蓝）；冷启动材质闪烁 CI 未录屏 |
| Windows | 隐藏标题栏 40px + 系统 caption 按钮；右侧自动 inset | 窗口 `backdrop: "window"`（Win11 Mica）；侧栏 `bg-sidebar/70`、页面 `bg-background/90` 叠加 | `system-ui`（Segoe UI）；正文 14 / 说明 12 | 无 Mica 的 Win10/Server/远程会话退化为 70%/90% 实色分层（Windows runner 已验证这一降级）；Win11 真机 Mica 仍未验收 |
| Linux / other | 隐藏标题栏 46px + GTK decoration layout 系统按钮 | 无材质，实色 `sidebar`/`background` 分层；无 `backdrop`/`transparent` | `"Cantarell", "Noto Sans", system-ui, sans-serif`；正文 14 / 说明 12 | 无毛玻璃/backdropFilter；最小 GTK 前缀缺 Cantarell/Noto 时回退系统无衬线 |
| 所有平台（减少动态效果） | 不变 | 不变 | 不变 | 所有 transition 为 none；`PageFade`/`DialogBody` 不启动 motion；`Dialog` 用 `animation="none"`；`Loading` 停住；PopupPresence 跳过进入/退出；系统强调色不读取是产品既定取舍 |

## 7. 对比度核算

脚本：`node scripts/contrast.mjs`（`--json` 可输出机器可读结果）。算法为 WCAG 2.x 相对亮度对比度，`primary/12` 等半透明底先按 sRGB alpha 合成到目标表面；正文类 token（`foreground`、`muted-foreground`、`primary`、`success`、`warning`、`destructive` 对 `background`/`surface`/`surface-2`/`popover`/`sidebar`，`sidebar-foreground`、`primary-foreground`、`destructive-foreground`，以及选中态 `primary on primary/12 over <surface>`）要求 ≥ 4.5:1；控件/图形类（`ring`、状态点/图标对全部表面，以及大号 `primary-foreground`）要求 ≥ 3:1。细 hairline（`border`/`separator`/`input`）是装饰分隔线，不计入文本或控制色对。

结果（128 对，0 失败）：

| 模式 | 类别 | 对数 | 最低对比度 | 最低项 | 要求 |
|---|---|---:|---:|---|---:|
| 亮色 | 正文 | 38 | 4.70 | `primary` on `primary/12` over `sidebar`（#0759BD / #D1DAE9） | ≥ 4.5 |
| 亮色 | 控件/大字 | 26 | 4.92 | `destructive` on `sidebar`（#C5221F / #ECECEF） | ≥ 3.0 |
| 暗色 | 正文 | 38 | 4.64 | `primary` on `primary/12` over `popover`（#54A0FF / #2A3544） | ≥ 4.5 |
| 暗色 | 控件/大字 | 26 | 5.43 | `destructive` on `popover`（#FF6B63 / #24262B） | ≥ 3.0 |

核算中发现并修正的 token：亮色 `primary #0A66D8 → #0759BD`（选中行文字在 `primary/12` 侧栏底上仅 3.88）、暗色 `primary #4C9AFF → #54A0FF`（选中行在 popover/surface-2 上 4.42/4.48）、亮色 `muted-foreground/secondary #6E6E76 → #5F5F67`（surface-2 上 4.44、sidebar 上 4.29）、亮色 `success #1E8E3E → #147432`（bg 上 3.83）、亮色 `warning #B26A00 → #8F5600`（bg 上 3.86）。调整后 §2.1 全部数值通过脚本，亮色最深选中行仍为 4.70，暗色最低为 4.64。

## 8. 验收证据

- Linux 原生 GTK 1100×720，8 页亮/暗（暗色由应用内侧栏主题按钮真实点击）：`.tmp/shots/b5/linux/{light,dark}-{home,proxies,profiles,connections,rules,logs,unlock,settings}.png`。
- Linux 原生 GTK 880×560 首页/代理/设置：`.tmp/shots/b5/linux/{light,dark}-{home,proxies,settings}-880x560.png`。
- 动效连拍：`.tmp/shots/b5/motion/`（hover 3 帧过渡、press 2 帧、分段滑动 5 帧、对话框进入 5 帧、切页 5 帧、下拉弹层 5 帧、开关滑块 4 帧；逐帧像素差见 `motion/ANALYSIS.txt`）；减少动态效果对照：`.tmp/shots/b5/motion-reduce/`（同一操作序列，状态在首个采样帧即为终态、单帧跳变，无中间过渡；见 `motion-reduce/ANALYSIS.txt`）；冷启动连拍：`.tmp/shots/b5/cold-burst/`（60 帧，frame-0018 为首个可见帧，全部 42 个可见帧侧栏/页面颜色恒为 #ECECEF/#F4F4F6，无旧主题/高度跳变帧；见 `cold-burst/ANALYSIS.txt`）。
- macOS / Windows CI 亮/暗截图：见 §9（workflow `Native design screenshots`，artifact `native-design-macos`、`native-design-windows`），本地副本 `.tmp/shots/ci-macos/{macos-light,macos-dark}.png`、`.tmp/shots/ci-windows/{windows-light,windows-dark}.png`。
- README 新截图副本：`docs/images/{home,proxies,settings}-{light,dark}.png` 与 `docs/images/connections-light.png`、`docs/images/rules-dark.png`（亮/暗各 4 张，来自本轮 Linux GTK 真实窗口）。
- 命令验收：`mise run check`（TSX + Rust check 通过）、`mise run test`（`nsh test` 338 tests: 333 passed / 5 skipped）、`cargo test --manifest-path ext/clash-verge-native/Cargo.toml`（231 passed / 5 ignored / 0 failed）、`mise run locales:check`（11 files × 1214 keys × 15 languages，366 literal keys ok）；web target `mise run screenshot`（wasm + Chromium）通过；`node scripts/contrast.mjs` 128 pairs / 0 failed。

## 9. 三平台截图结果

- macOS / Windows：运行 `Native design screenshots` workflow [49630755604](https://github.com/gaojunran/clash-verge-nsh/actions/runs/49630755604)（提交 `3bc9cf1`，`macos-latest` 与 `windows-latest` 两个 job 均 success），artifact `native-design-macos` / `native-design-windows`；本地副本 `.tmp/shots/ci-macos/{macos-light,macos-dark}.png`（1024×677）、`.tmp/shots/ci-windows/{windows-light,windows-dark}.png`（984×671 客户区）。
  - macOS：侧栏行图标 + 标签左对齐（18px 图标 / SF Pro），红黄绿按钮位于左上且与侧栏 Logo/折叠按钮不重叠；亮/暗下侧栏透明叠加 sidebar `NSVisualEffectView` 材质、内容列实色，侧栏材质层次可见。
  - Windows：侧栏行左对齐、`system-ui` 落到 Segoe UI，caption 按钮位于右上并与页面操作图标错开；亮/暗配色与 70%/90% 叠加降级正确（Windows Server runner 无 Win11 Mica，见 §6）。
- Linux：本机实际截图（§8），暗色由应用内点击主题按钮切换；无桌面环境因此使用 `scripts/native-shot.sh` 的 Xvfb/GTK 宿主链路。
- Windows 材质验收限制同 §6：Windows runner 为 Windows Server，不含 Win11 Mica，CI 证明的是 70%/90% 实色降级；**Windows 11 Mica 本体未在真机验收**。
- macOS 冷启动录屏未在真机采集；Linux 冷启动连拍与 NSH 首帧 `setTheme`/backdrop op 顺序共同验证无中间帧（见 §11 B1 记录）。

## 10. 审计结果与保留项

- 硬编码圆角：`rounded-[4px]` 4 处 → `controlChrome().badgeRadiusClass`（0 残留）；`rounded-2xl/xl/lg/md` 0 残留；内联 `borderRadius` 2 处（分组图标 `borderRadius: 6` → `rounded-(--radius-control)`；`TypeBadge` → `badgeRadiusClass`）。
- 硬编码颜色/阴影：`bg-white`（开关圆钮）→ `bg-switch-thumb`；`bg-black/40`（弹窗遮罩）→ `bg-overlay`；`shadow-sm` 2 处（分段指示条、开关滑块）移除，仅保留 `controlChrome()` 的平台浮层阴影；旧 `#007AFF`/`#0A84FF`/`bg-blue-*`/`orange-*` 0 残留（`docs/design-spec.md` 作为历史对照保留旧值）。
- 字号/行高：`text-[10px]`/`text-[11px]`/`text-[12px]`/`text-[13px]` 17 处（11 个文件）→ `text-(length:--text-caption)` / `text-(length:--text-body)`；`font-bold` 4 处 → `font-semibold`/`font-medium`；无任意 `leading-[...]`；标准 Tailwind 刻度保留。
- `cursor-pointer`：0 处（B4 已清理普通行误用；B5 复查无残留）。
- 死代码/死 token：删除 `ModeButton`（B2 已删）、`Card.tone`、`StatTile.tone`、`Chip.soft`、`sidebar-accent*`/`sidebar-primary*`/`sidebar-ring`；经引用检查无未引用组件文件/图标。
- 保留项：`docs/design-spec.md` 的旧 MUI 上游 colors/数值仅作历史证据；`theme.json` 保留 shadcn 基础 token 名（如 `muted`/`accent`/`chart-*`）供基础组件或后续扩展使用；`rounded-full` 用于胶囊/圆点/开关是语义圆角，不是魔法数；`controls` 展台的固定像素尺寸是开发工具布局，保留。

## 11. B0–B4 历史记录（摘要）

- **B0/B1**：`platform.ts` 平台归一化与 token；`theme.ts`/`App.tsx` 首帧前 `setTheme`；全高侧栏与平台标题栏高度；macOS sidebar 材质、Windows `backdrop: "window"`、Linux 实色；移除全局 `Scrollbar.setTheme`；新应用图标。首帧验证：`crates/nsh-js/src/env.rs` `setTheme` 同步 push `Prop::UiTheme`，首次 commit 使用最终 token；Linux 冷启动连拍（`.tmp/shots/p13/cold-burst/`）首个可见帧即最终亮色，无高度/颜色跳变。
- **B2**：`Button`/`Input`/`Dialog`/`SegmentedControl` 控件层，`ToggleSwitch`、`IconButton`、`FieldSelect`（静态左标签，去浮动标签）、`Chip`/`TypeBadge` 中性化、`ModeButton` 删除；`controlChrome()` 承载平台阴影与开关五态；`ControlsPage` 展台；控件五态与 reduced-motion class 单测。
- **B3**：`Card` 无外框分组表面、`PageHeader` 48px、首页信息卡中性化、设置页平铺表面与 `SettingList`/`SettingItem`、弹窗统一结构，截图 `.tmp/shots/p13b/b3/`。
- **B4**：代理/规则/连接/订阅迁移——节点行 `row-height`/圆角/hover/press、当前节点 `bg-primary/12` 柔和底、延迟状态点、分组头吸顶保持不变、连接/订阅行统一、普通行无 `cursor-pointer`；提交 `39dcedc`。

## 12. 已知限制与未做到的点

- Windows 11 Mica 真机未验收（runner 无 Mica）；Windows 10/无 Mica 降级已由实色叠加验证。
- macOS/Windows 冷启动材质闪烁只能在 CI 或真机录屏进一步确认；现有 Linux 冷启动连拍与 NSH 首帧 op 顺序证明首帧 token 不跳变，但不等同于三平台录屏。
- 系统强调色读取（macOS accent、Windows accent、GNOME accent）在 NSH 0.9 无 API，固定蓝色是已记录的产品取舍。
- Linux 无合成器毛玻璃支持，不伪造模糊；最小截图前缀缺少 Cantarell/Noto 字体，实际桌面优先使用它们。
- 对比度脚本覆盖 token 级颜色对，不逐像素测量实际截图（抗锯齿/透明叠加由 token 合成保守估计）；hairline 边框不属于正文/控件色对。
- 动效连拍为 Xvfb + scrot 采样（受截图频率限制），不能替代真机 60fps 录屏；但可验证过渡存在、方向/时长与 reduced 下无中间帧（证据见 §8）。
