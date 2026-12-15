# 设计规范与差距清单（对照 clash-verge-rev `56cae8e6`）

> **视觉方向已被 `docs/native-design-plan.md` 取代（B0–B5 已完成，最终实现、token、动效与对比度记录见 `docs/native-design.md`）。** 本文只保留为上游对照与历史记录，其中的 MUI 颜色、圆角、字号与布局数值不再作为当前实现规范。

用户评价：「设计差一点」。本文把这个「差一点」拆成可执行的数值与结构，写清上游是什么、我们是什么、怎么改。

**方向已定：A——对齐上游成品视觉**（图标卡头、首页两列网格、流量面积图、侧栏底部流量与主题切换、顶部图标动作；
颜色/圆角/字号按上游 MUI 主题的实际值校准）。后文所有「怎么改」都是这个方向，不再列「另起一套设计语言」的选项。

## 0. 证据与读法

上游源码 `~/Projects/clash-verge-rev`（rev `56cae8e6`），视觉参考 `docs/preview_light.png`（代理页）、
`docs/preview_dark.png`（首页），二者为 1862×1994 物理像素（2×，逻辑约 931×997）。我们的截图在
`.tmp/shots/`（1100×720，1×，web target）。数值优先取源码，截图只用于核对比例与明暗关系——
两张 preview 的页面头量出来约 81 逻辑，与 `page.scss:6` 的 `58px` 不符，说明 preview 不是当前源码所截，
凡源码与截图冲突处以源码为准。

三处高频引用的上游文件：

| 关注点 | 文件 |
|---|---|
| 颜色/字号/阴影/页面底 | `src/pages/_theme.tsx`、`src/pages/_layout/hooks/use-custom-theme.ts` |
| 页面与外壳尺寸 | `src/assets/styles/page.scss`、`src/assets/styles/layout.scss` |
| 卡片/列表解剖 | `src/components/home/enhanced-card.tsx`、`src/components/proxy/proxy-item.tsx`、`src/components/proxy/proxy-render.tsx` |

## 1. 设计 token 对照

### 1.1 颜色

上游（`_theme.tsx:5-32`、`use-custom-theme.ts:161-177`、`base-page.tsx:37-42`、`enhanced-card.tsx:49`）：

| 语义 | light | dark | 说明 |
|---|---|---|---|
| 页面内容底 | `#ECECEC` | `#1E1F27` | `use-custom-theme.ts:211`、`base-page.tsx:37` |
| 侧栏/纸面底 | `#F5F5F5` | `#2E303D` | `palette.background.paper`，即整窗底色 |
| 卡片 | `#FFFFFF` | `#282A36` | 代理节点行未选中时为 `#24252F`（`proxy-item.tsx:76`） |
| primary | `#007AFF` | `#0A84FF` | 主按钮、选中态、下载色 |
| secondary | `#FC9B76` | `#FF9F0A` | **上传色**、次强调 |
| info / warning / error / success | `#007AFF` / `#FF9500` / `#FF3B30` / `#06943D` | `#0A84FF` / `#FF9F0A` / `#FF453A` / `#30D158` | 延迟档位、统计块 |
| 主文字 | `#000000` | `#FFFFFF` | |
| 次文字 | `#3C3C4399`（白底约 `#8A8A8E`） | `#EBEBF599`（约 `#9FA0AB`） | |
| 分隔线 | `rgba(0,0,0,0.06)` | `rgba(255,255,255,0.06)` | `use-custom-theme.ts:214`，全局 `--divider-color` |
| 窗口描边 | `#CCCCCC` | `#1E1E1E` | |

我们（`theme.json`）：

| 语义 | light | dark | 偏差 |
|---|---|---|---|
| 页面底 | `#F6F7F9` | `#111318` | 与侧栏 `#EEF1F5`/`#15181D` 的明暗关系**反了**：上游侧栏比内容区亮（相对亮度 0.913 vs 0.839），我们侧栏比内容区暗（0.867 vs 0.925） |
| 卡片 | `#FFFFFF` | `#191C22` | 白卡与 `#F6F7F9` 底的对比度只有 1.08:1（上游白卡压 `#ECECEC` 是 1.18:1），卡片「浮起来」的感觉消失 |
| primary | `#2563EB` | `#3B82F6` | 上游是系统蓝（Apple 系），我们的偏 indigo 且更灰：色相 221° vs 211°、饱和 83% vs 100%（`#3B82F6` 为 217°/91%，与 `#0A84FF` 的 210°/100% 差得更远） |
| 分隔线 | `#E0E4EA` | `#272C34` | 实色而非 alpha：浅色下 `#E0E4EA` 在白卡上是一圈看得见的线（上游是无边框 + 底色分层）；深色下 `#272C34` 与上游 `white/6%` 压 `#1E1F27`（≈`#2B2C34`）基本同值 |
| up / down | `#16A34A` / `#DC2626` | `#45D49A` / `#FF6B78` | 上游没有「绿上行红下行」；上行用 secondary 橙、下行用 primary 蓝、内存用 disabled 灰（`layout-traffic.tsx:127-166`）。我们这两个 token 目前在 TSX 里**一次都没用到**（`grep` 无匹配），流量卡是纯灰 label/value，连颜色语义也没有 |
| 缺 | success / warning / info / secondary | 同 | 延迟分档、统计块、Tabs 都需要 |

### 1.2 圆角、边框、阴影

| 项 | 上游 | 我们 | 结论 |
|---|---|---|---|
| 卡片 / 侧栏导航项 | `16`（`borderRadius: 2`，即 2×`shape.borderRadius`=8） | `10`（`--radius` 未设 → shadcn 默认 0.625rem） | 改 16 |
| 图标底板 / 模式按钮 / 小按钮 | `12`（`borderRadius: 1.5`） | 10 | 改 12 |
| 代理组头 / 订阅卡 / 节点行 | `8`（`'8px'` / `borderRadius: 1`） | 10 或 6 | 统一 8 |
| 徽标（类型章） | `4`（`'4px'` 写死，不走主题） | 10 | 改 4 |
| 边框 | 分隔线 1px alpha；卡片**无边框**（靠底色分层） | 卡片 1px 实色 `#E0E4EA` + 白底 | 去掉卡片边框，改底色分层 |
| 阴影 | 全局关闭（`shadows: Array(25).fill('none')`，`use-custom-theme.ts:178`） | 无 | 一致；只有浮起动画 `0 4px 8px rgba(0,0,0,.2)` 用于吸顶组头 |

`theme.json` 里 `radius` 建议设为 `"12px"`（给 nsh/base 组件与输入框用）；卡片与侧栏行显式 `rounded-2xl`（16），
图标底板与模式按钮 `rounded-xl`（12），组头/节点行/订阅卡 `rounded-lg`（8），类型章 `rounded`（4）。

### 1.3 字号 / 字重 / 行高

上游没有自定义 `typography`，用的是 MUI 默认层级，再在局部覆写：

| 角色 | 上游 | 出处 | 我们 | 出处 |
|---|---|---|---|---|
| 页面标题 | 20 / **700** | `base-page.tsx:25-27` | 20 / 600 | `RoutePage.tsx:73` |
| 卡片标题 | 18 / 500 | `enhanced-card.tsx:91-97` | 14 / 500 | `Home.tsx:31` |
| 侧栏导航文字 | 16 / **700** | `layout-item.tsx:49-52`（ListItemText 默认 16） | 14 / 500 | `Sidebar.tsx:29-31` |
| 代理组名 | 16 / 700 | `proxy-render.tsx:317-324` | 14 / 500 | `Proxies.tsx:116-118` |
| 正文 / 行值 | 16（body1） | — | 14 | `Home.tsx:41`、`Field.tsx` |
| 次级行（节点名、说明） | 14（body2） | `proxy-item.tsx:107-110` | 14 | — |
| 说明文字 / 单位 | 12（caption） | `layout-traffic.tsx:73` | 12 | — |
| 类型徽标 | **10** | `proxy-render.tsx:339` | 12 | `Proxies.tsx:119` |
| 设置节标题 | 16 / 700 | `setting/mods/setting-comp.tsx:84-92` | 14 / 500 | `RoutePage.tsx:23` |

即：上游是 `20/700 → 18/500 → 16/700(可点项) → 16/400 → 14/400 → 12/400 → 10/400` 七级，
我们是 `20/600 → 14/500 → 14/400 → 12` 四级。层级坍塌是「不够精致」的主因之一：
**所有卡片标题、所有行、所有按钮都挤在 14pt**，视觉上没有主次。

映射到 Tailwind：`text-xl`(20) `text-lg`(18) `text-base`(16) `text-sm`(14) `text-xs`(12)；
字重只用 `font-bold`(700) / `font-medium`(500) / 默认 400。

字体：上游 `font_family` 是 `-apple-system, BlinkMacSystemFont, "Microsoft YaHei UI", "Microsoft YaHei", Roboto, "Helvetica Neue", Arial, sans-serif`（`_theme.tsx:15`）。我们在 `theme` 里加同一条 `font-sans`。

### 1.4 间距与尺寸

| 项 | 上游 | 出处 | 我们 | 出处 |
|---|---|---|---|---|
| 窗口 | 940×700，最小 520×520 | `utils/resolve/window.rs:16-20` | 1100×720，最小 880×560 | `nsh.json:14-15` |
| 标题栏高 | 36 | `layout.scss:201-208` | 38 | `nsh.json:16`、`TitleBar.tsx:25` |
| 页面头 | 58，左右 20，底 1px 分隔线 | `page.scss:6-17` | 无（标题直接在滚动体里） | `RoutePage.tsx:70-77` |
| 页面内容左右留白 | 10（`.base-content` 宽 `calc(100% - 20px)`） | `page.scss:34-37` | 24（`p-6`） | `RoutePage.tsx:71` |
| 页面内容上下留白 | 10 | `page.scss:31` | 24 | 同上 |
| 卡片间距 | 12（Grid `spacing: 1.5`） | `home.tsx:356`、`settings.tsx:93` | 16（`gap-4`） | `RoutePage.tsx:71` |
| 卡片内边距 | 16 | `enhanced-card.tsx:114` | 16 | `Home.tsx:30` |
| 卡片头 | `px16 py8` + 底分隔线 | `enhanced-card.tsx:53-62` | 无卡片头 | — |
| 卡片头图标 | 38×38，r12，`alpha(color,0.12)` 底，右距 12 | `enhanced-card.tsx:73-87` | 无 | — |
| 侧栏宽 | 200（展开）/ 72（折叠） | `layout.scss:15`、`:265-269` | 180 / 52 | `Sidebar.tsx:16` |
| 侧栏行 | 48 高，r16，左右 margin 10，padding 0 8 | `layout-item.tsx:36-49` | ~32 高（`py-1.5`），r6，padding 0 8 | `Sidebar.tsx:23` |
| 侧栏图标 | 24（MUI 默认），默认 `menu_icon: monochrome` | `verge.rs:341`、`layout-item.tsx:71-81` | 18，且是 36×36 彩色渐变徽章 | `Sidebar.tsx:26`、`app/assets/icons/*.svg` |
| 侧栏 logo 行 | 58 高，logo 36×36 + 字标 | `layout.scss:30-57`、`layout-sidebar.tsx:124-147` | 无 | — |
| 侧栏底部流量 | 60 高区：sparkline 60 + 上行/下行/内存三行（图标 16，单位 12） | `layout.scss:72-79`、`layout-traffic.tsx:117-166` | 无 | — |
| 代理组头 | 外 padding `4 8`，dense 两行（实测 ~64-68 高），r8 | `proxy-render.tsx:191-214` | 卡片头 `p-3` 内联 | `Proxies.tsx:114-124` |
| 代理节点行 | 40 高，下距 8 | `proxy-item.tsx:94-95` | `py-1.5` ≈ 32 | `Proxies.tsx:132` |
| 订阅卡 | padding `8 16`，r8 | `profile-box.tsx:43-55` | `p-4` | `ProfilesPage.tsx:54` |
| 设置行 | `pt/pb 5`（约 32 高） | `setting/mods/setting-comp.tsx:67-75` | 无控件行，只有 `Field` | `Field.tsx` |

### 1.5 `theme.json` 目标片段

```json
"cssVars": {
  "theme": {
    "radius": "12px",
    "font-sans": "-apple-system, BlinkMacSystemFont, \"Microsoft YaHei UI\", \"Microsoft YaHei\", Roboto, \"Helvetica Neue\", Arial, sans-serif"
  },
  "light": {
    "background": "#ECECEC", "foreground": "#000000",
    "card": "#FFFFFF", "popover": "#FFFFFF",
    "muted": "#F5F5F5", "muted-foreground": "#8A8A8E",
    "accent": "#0000000A", "accent-foreground": "#000000",
    "primary": "#007AFF", "primary-foreground": "#FFFFFF",
    "secondary": "#FC9B76", "secondary-foreground": "#000000",
    "success": "#06943D", "warning": "#FF9500", "info": "#007AFF",
    "destructive": "#FF3B30", "destructive-foreground": "#FFFFFF",
    "border": "#0000000F", "input": "#00000026", "ring": "#007AFF",
    "sidebar": "#F5F5F5", "sidebar-foreground": "#000000",
    "sidebar-accent": "#D0E3F6", "sidebar-accent-foreground": "#000000",
    "sidebar-border": "#0000000F",
    "up": "#FC9B76", "down": "#007AFF"
  },
  "dark": {
    "background": "#1E1F27", "foreground": "#FFFFFF",
    "card": "#282A36", "popover": "#2E303D",
    "muted": "#2E303D", "muted-foreground": "#9FA0AB",
    "accent": "#FFFFFF0F", "accent-foreground": "#FFFFFF",
    "primary": "#0A84FF", "secondary": "#FF9F0A",
    "success": "#30D158", "warning": "#FF9F0A", "info": "#0A84FF",
    "destructive": "#FF453A",
    "border": "#FFFFFF0F", "input": "#FFFFFF26", "ring": "#0A84FF",
    "sidebar": "#2E303D", "sidebar-foreground": "#FFFFFF",
    "sidebar-accent": "#214D81", "sidebar-accent-foreground": "#FFFFFF",
    "sidebar-border": "#FFFFFF0F",
    "up": "#FF9F0A", "down": "#0A84FF"
  }
}
```

`#D0E3F6` = `#007AFF` 15% 压 `#F5F5F5`；`#214D81` = 35% 压 `#2E303D`，与 `layout-item.tsx:55-58` 的
`alpha(primary, 0.15/0.35)` 等价。`up/down` 换掉绿红是最小改动换最大观感提升：流量卡与侧栏底部不需要改调用点。

## 2. 外壳

### 2.1 结构

上游（`_layout.tsx:190-199`、`layout-sidebar.tsx`）：

```
┌ 标题栏 36（仅无边框平台；拖拽区 + 窗口按钮，右侧）────────────┐
│ 侧栏 200（logo 58 ┤ 菜单 flex ┤ 流量 60） │ 内容区            │
└──────────────────────────────────────────┴───────────────────┘
```

我们（`Shell.tsx:49-54`）：标题栏 38（折叠按钮 + 应用名 + 「语言」）+ 侧栏 180（只有菜单）+ 页面。

### 2.2 侧栏逐条

| 项 | 上游是什么 | 我们是什么 | 怎么改 |
|---|---|---|---|
| 顶部 logo | 58 高行：36×36 猫头图形 + `Clash Verge` 字标（`layout-sidebar.tsx:124-147`）；折叠时只剩居中的图标（`layout.scss:287-314`） | 无 | 加 logo 行：图标 36 + `text-base font-bold` 字标；折叠时只留图标 |
| 行高 | 48，`mx 10`，`px 8`，r16 | ~32，`px-2 py-1.5`，r6 | 行 48、`mx-2.5`、`px-2`、`rounded-2xl` |
| 图标 | 24 monochrome（MUI outlined，颜色 `text.primary`），或彩色套（`menu_icon: colorful`） | 18 的 36×36 渐变徽章（`app/assets/icons/*.svg` 自带圆底） | 把现有 svg 的内部 path 抽成 24×24 单色文件（去掉 `<rect>` 与 `linearGradient`）后按 `tintColor` 上色；彩色套留作设置项（P3） |
| 文字 | 16 / 700；`textAlign: center`，图标存在时 `marginLeft: -35px` 使文字在行内居中（`layout-item.tsx:85-90`） | 14 / 500，左对齐贴图标 | 16/700，行内居中（图标绝对定位或负 margin），与上游一致；不要继续 14/500 左贴 |
| 选中态 | `alpha(primary,.15)` 底 + 文字 `#1F1F1F`/`#FFFFFF`（`layout-item.tsx:54-64`） | `sidebar-accent` 灰底 | 换 `sidebar-accent` = primary 15%（1.5 节已算好） |
| 折叠 | 72 宽，52×52 方块 r12，无流量区；入口在右键菜单（`layout-sidebar.tsx:200-204`） | 52 宽，图标缩到 18；入口是标题栏的 `«` 文本 | 宽 72/方块 52 r12；折叠按钮挪到 logo 行右端（hover 显示，`size-6`），而不是标题栏 |
| 底部流量 | sparkline 60 高 + 上行/下行/内存三行，图标 16、值居中、单位 12 灰（`layout-traffic.tsx:127-166`） | 无 | 加 `<TrafficFooter>`：`Plot` 双线 sparkline（60）+ 三行；折叠时隐藏。数据：`Native.traffic()` 已有；**内存没有**——Rust 侧只泵了 `/traffic` 与 `/connections`（`api/streams.rs:31-50`），要再加一个 `/memory` 泵 + `Native.memory()`（照 `traffic` 写法，~30 行），并遵循 `verge.yaml` 的 `enable_memory_usage` |
| 底部主题切换 | 上游把它放在设置→基础（`theme_mode`）。方向 A 要求侧栏底部直接有切换 | 没有：`nsh.json` 写死 `"appearance": "system"`，全应用没有任何 `setColorScheme` 调用 | `<TrafficFooter>` 里一行三个 20 图标（亮/暗/跟随系统）或一个循环按钮：`setColorScheme(..)` 即时生效（`index.d.ts:1312`，`colorScheme()` 响应式可读当前值）；持久化用现成的 `Native.patchVerge('{"theme_mode":"dark"}')`（`ext/clash-verge-native/src/lib.rs:83`，已写盘并刷新层），启动时读 `Native.verge()` 的 `theme_mode` 调一次——**不需要 Rust 改动** |
| 分隔 | 右侧 1px 分隔线（`layout.scss:28`） | `border-r border-sidebar-border` | 保留，但改成 alpha 分隔线 |

### 2.3 标题栏逐条

| 项 | 上游 | 我们 | 怎么改 |
|---|---|---|---|
| 高度 | 36 | 38 | 36（`nsh.json` + `TitleBar.tsx:25` 兜底值） |
| 内容 | 只有窗口控制 + 拖拽区，`justify-flex-end`；左侧留空（`layout.scss:197-213`） | 折叠按钮 + `Clash Verge` + `语言` | 应用名移到侧栏 logo 行；标题栏只留拖拽区 + 右侧一个 16pt 地球图标（打开语言菜单） |
| 拖拽 | `app-region: drag` | `desktop={{ windowDrag: true }}` | 改用 `nsh/base` 的 `TitleBar`：它已处理系统窗口控件的左右内边距与全屏切换动画（`base.d.ts:5584-5590`），省掉手算 `area().left + 10` |
| 窗口按钮 | 自绘（三平台都画，`window-controller.tsx:80-155`） | 交给宿主（Linux 由 GTK 画） | 保持交给宿主：`titleBar().right` 已给出按钮占宽，别再自绘一套 |
| 语言 | 不在标题栏（设置→基础里有下拉） | 文字按钮「语言」 | 批次 3 迁到设置页并删除标题栏入口；批次 1 先缩成 icon-only |

## 3. 先做共享组件（页面只是套用）

现有 5 个页面各自手写控件，`nsh/base` 一次都没用（`grep "nsh/base"` 无结果）。同类东西已经抄了三份：
`Action`（按钮）在 `Home.tsx:49-73`、`CorePanel.tsx:25-40`、`ProfilesPage.tsx:16-28` 各写一遍，
三份的圆角、padding、字号（`text-xs` vs `text-sm`）都不一致；`Card` 在 `Home.tsx:28-35`、`RoutePage.tsx:22,37,91`、
`Proxies.tsx:114`、`ProfilesPage.tsx:54` 各写一遍，标题字号/内边距也不一致。
先把下面 6 个建在 `app/src/components/` 下，页面只组合：

| 组件 | 对应上游 | 契约 |
|---|---|---|
| `Card` | `EnhancedCard`（`enhanced-card.tsx`） | `title`、`icon`（24 svg）、`iconColor`、`action`（右侧节点）、`noPadding`；头 `px-4 py-2` + 底分隔线 + 图标底板 38×38 r12、`bg-{color}/12`；体 `p-4`；卡片 `rounded-2xl bg-card`（无边框） |
| `CardRow` | `Stack direction=row justify-between` + `Divider`（`clash-info-card.tsx:61-107`） | 左 14 灰、右 14/500、行间 `Divider`；这就是 `Field` 的替代（`Field.tsx` 升格） |
| `Chip` | MUI `Chip size="small"`：延迟用默认 filled + `color`，UDP/TFO 用 `variant="outlined"`（`current-proxy-card.tsx:1118-1136`） | `tone` = neutral/primary/success/warning/error；实心底 + 白字（延迟）或描边（UDP/TFO） |
| `TypeBadge` | `StyledTypeBox`（`proxy-render.tsx:333-343`） | 10pt、r4、1px `primary/50`、字 `primary/80`、`px-1` |
| `IconButton` | MUI `IconButton size="small" color="inherit"` | `nsh/base` 的 `Button` + `size-7 rounded-lg hover:bg-foreground/6`，带 `accessibilityLabel` 与 `Tooltip` |
| `PageHeader` | `BasePage` 的 header（`base-page.tsx:24-33` + `page.scss:6-17`） | 58 高、`px-5`、底分隔线、标题 20/700、`children` 作右侧动作；页面内容 `px-2.5 py-2.5` |

`Empty` / `Error` / `Loading` 也一并做（见 §5.3），它们现在分别是「一行灰字」（`Proxies.tsx:109`）与
「一行红字」（`Home.tsx:221-225`）。

## 4. 逐页差距

### 4.1 首页

骨架：上游是 `Grid columns=12 spacing=1.5`（`home.tsx:356`），四个关键卡各占 6 列成 2×2，流量卡占 12，
其余 6 列：

| 行 | 上游卡片 | 我们 | 差距 |
|---|---|---|---|
| 1 | `HomeProfileCard`（订阅）｜ `CurrentProxyCard` | 内核卡（`CorePanel`，页面顶部单列） | 卡片集合与顺序都不对；我们整体是单列，上游是 12 栏网格；首页首屏应是订阅 + 当前节点 |
| 2 | `NetworkSettingsCard`（系统代理/虚拟网卡）｜ `ClashModeCard` | Clash 信息 ｜ 代理模式（顺序反） | 模式卡应在第 2 行右；网络设置卡缺 |
| 3 | `EnhancedTrafficStats`（12 列） | 流量卡（4 行文字）｜ 连接数卡（独立一张） | 缺图表；连接数应并入流量卡的统计块 |
| 4-5 | 测试 ｜ IP ｜ Clash 信息 ｜ 系统信息 | 无 | 缺 4 张 |

页头动作（`home.tsx:327-353`）：右上三个 24 图标按钮——轻量模式（`HistoryEdu`）、手册（`HelpOutline`）、首页卡片显隐（`Settings`）。
我们首页没有页头，也没有这三个入口；批次 2 给首页 `PageHeader` 先加「卡片显隐」，其余两个等对应功能就位后再加。

卡片解剖（`EnhancedCard`）：图标底板 + 标题 18/500 + 右侧动作 + 底分隔线 + 内容 16。
我们（`Home.tsx:28-35`）是「14pt 标题 + 内容」，没有图标、没有分隔线、没有右侧动作——这是首页最扎眼的差距。

控件对应：

| 上游 | 关键视觉 | 我们 | 差距 |
|---|---|---|---|
| `ClashModeCard`（`clash-mode-card.tsx`） | 三个 12 圆角按钮，激活 `bg-primary` + 图标 + 600 字重；激活项下方 2×16 竖线连到说明框；说明框 95% 宽、`primary` 1px 边、caption 居中 | 三个 bordered pill，12pt 文本，说明在下方裸文本（`Home.tsx:170-185`） | 重画：图标 + 12 圆角 + 连接线 + 说明框 |
| `CurrentProxyCard`（`current-proxy-card.tsx:1068-1145`） | 顶部 inset 面板：`primary/5` 底 + `primary/10` 边、r8、p8；节点名 16/500 + 类型 caption + UDP/TFO/XUDP 描边胶囊 + 右侧延迟实心胶囊；下接「代理组」「节点」两个 fieldset 式下拉（标签浮在边框上，聚焦时边框转 2px primary；实现是 `ButtonBase` + `fieldset`（`role="combobox"`，`current-proxy-card.tsx:271-360`） | 三行文字 + 一个「延迟测试」小按钮（`Home.tsx:187-206`） | 重画（详见 §8 为什么先做它） |
| `EnhancedTrafficStats`（`enhanced-traffic-stats.tsx`） | 图表 130 高 r16；6 个统计块 4/12 列：圆 32 图标、`tone/5` 底 + `tone/15` 边、caption 标题 + 16 粗值 + 12 单位 | 4 行 label/value | 重画：`Plot` + 统计块 |
| `ClashInfoCard` | 5 行「左灰右中黑」+ 行间 `Divider`，右上 `RestartAlt` 图标按钮 | 3 行无分隔线 | 加分隔线、补系统代理地址/运行时长/规则数 |
| `HomeProfileCard` | 卡头 = 图标 + 订阅名 + 右侧「订阅」按钮；正文：来自（可点链接）/ 更新时间 / 已用流量 / 到期时间 4 行 + `x%` + 8 高进度条（轨道 `primary/12`）（`home-profile-card.tsx:89-225`） | 无 | 批次 2 新建 |

`shell.placeholder.home`（「九张卡片：…」）在首页**不显示**（`RoutePage.tsx:68` 的 `built` 含 home），
但要删掉这条文案——它描述的是上游的九卡，与实际实现无关。

### 4.2 代理页

上游（`proxies.tsx`、`proxy-render.tsx`、`use-render-list.ts`）：

- 页头右侧：`ProviderButton` + 三段 `ButtonGroup`（规则/全局/直连）+「链式代理」按钮（`proxies.tsx:142-175`）。
- 列表：**默认全部折叠**（`use-head-state.ts:28` `open:false`），一组一行：组图标（仅在 `enable_group_icon` 且 provider 给了 http/data/svg icon 时，32 宽、r6、右距 12，`proxy-render.tsx:74-94`）+ 组名 16/700 + `类型章` 10pt + 当前节点名 13 灰 + 右侧「N」计数 chip（`primary/10` 底 + primary 字）+ 一组 28 图标按钮 + chevron。展开后才是节点行（40 高、下距 8）。
- `GLOBAL` 只在**全局模式**出现，且是「扁平」形态：一行工具栏（定位/测速/排序/测试 URL/显示详情/过滤）+ 全部节点，
  没有折叠头（`use-render-list.ts:170-180`、`:333-341`）。规则模式里 GLOBAL 根本不进列表。
- 规则模式过滤 `hidden` 组（`use-render-list.ts:396`）；直连模式是空态（`proxy-groups.tsx:690-691`）。
- 节点行选中：`3px` 左条 + `primary/15`（浅）/`35`（深）底 + 名字变 primary + 右侧对勾；hover 把延迟换成「检测」。
- 延迟配色：`<250` success、`250-399` primary、`≥400` warning、超时/错误 error（`delay.ts:441-455`）。

我们（`Proxies.tsx`）：每组一张带边框卡片、**全展开**列出所有节点、类型章 border+12pt、延迟全灰、
末尾无条件追加 `GLOBAL`（`Proxies.tsx:79`）、无页头动作、无组工具栏。

怎么改：

1. 列表换 `List`（`nsh`）＋ `stickyHeaderIndices`（组头行号）——原生吸顶，`nsh-list.md:70,230`。
2. 组头行：`px-2 py-2`（dense 两行，约 64-68 高）、`rounded-lg bg-card`、`now` 作为副标题、chevron 翻转 200ms。组图标我们先不做：`ProxyViewV1` 没有 `icon` 字段，要做先加数据。
3. 节点行：`h-10 mb-2 rounded-lg`、选中 `border-l-[3px] border-primary bg-primary/15`、
   未选中深色 `bg-[#24252F]`、右侧延迟按阈值上色、hover 显「检测」。
4. 页头：模式三段按钮（复用 §3 的 `IconButton`/分段控件）+ 其余动作批次 3。
5. 数据层顺手修：过滤 `hidden` 组与节点；`GLOBAL` 只在 `mode === "global"` 时进列表（这两条是看得到的错）。

注意 `app/pages.test.tsx:148-153` 依赖「节点行默认可见」（`id:member-Select-node-b` 直接可点）。
改成默认折叠后，测试要先点组头展开；这是有意的行为变化，不是测试妥协。

### 4.3 设置页

上游两列（`settings.tsx:97-134`）：左列 `SettingSystem` + `SettingClash`，右列 `SettingVergeBasic` +
`SettingVergeAdvanced`，每张卡 r16；卡内 `ListSubheader` 16/700 + 行（`pt/pb 5`，label 14，
右侧 `Switch` / `Select` / `TextField` / chevron 进入对话框）（`setting/mods/setting-comp.tsx`）。

我们（`RoutePage.tsx:20-64`）：三张只读卡——`CorePanel`（内核）、`NativePanel`（原生侧）、`ConfigPanel`（配置），全是 `Field` 行，没有任何控件。

怎么改：

- 保留 `CorePanel` 的语义，重做成「内核」卡放进左列（对应上游 `ClashCoreViewer` + 重启能力）；
- 「原生侧」卡降级为「关于」（版本、系统语言、数据目录），放进右列「Verge 高级」；
- 「配置」卡拆成「Clash」（端口/日志等级/外部控制/DNS/TUN）与「Verge 基础」（主题/语言/启动页/系统代理）；
- 控件用 `nsh/base`：`Switch`、`Select`、`Input`、`Dialog`（对话框）、`Slider`（超时/端口）；
- 行 32 高、label 14、控件右对齐；节标题 16/700。

### 4.4 订阅页

上游（`profiles.tsx`、`profile-box.tsx`）：页头右侧一排 28 图标按钮（批量模式、更新全部、查看运行时配置、重新激活、帮助），
下一行是新建订阅表单（粘贴/清空 + 新建按钮）；列表是「订阅卡」：`padding 8 16`、r8、白/`#282A36`；
选中卡左侧 3px primary 条（`width: calc(100% + 3px); margin-left: -3px`）；
卡内 `h2` 名称（选中变 primary）+ 副行（URL、流量、到期）+ 右侧图标组（更多/刷新）。

我们（`ProfilesPage.tsx`）：两张 Plain 卡：`profiles.yaml` 名 + 三行 `Field`；运行时配置 + 键数 + 生成按钮。
这是 P2 的调试视图，不是订阅页。

怎么改（批次 3）：先做卡列表骨架（卡 + 选中条 + 右侧图标组），内容接 `profileSummary()` 的
`items[]`（uid/name/type/updated）；「生成配置」移进卡上的图标按钮与页头动作；P3 再接导入/更新。

### 4.5 日志页

上游（`logs.tsx:100-180`）：`BasePage full` + 页头（暂停/继续、正逆序、清空）+ 一行过滤器
（级别 `Select` + 搜索框）+ 虚拟列表（行高 50）+ 空态。

我们（`CoreLogs.tsx`）：一张卡 + 「最近 100 行」提示 + 360 高 `Scroll` + 等宽 12pt 文本；
页面上还挂着「此页面在 P1 阶段仅为占位」和一张「实时日志流、级别过滤、暂停与搜索」的占位卡。

怎么改：删两处占位文案；页面改成 `full`（列表撑满、自己滚动）；过滤器行先只做级别（`Select`，值来自现有
`coreLogs()` 的文本前缀不可靠——按 `type` 过滤要等 P3 的结构化日志，本期只做「暂停/跟随」与「清空」两个按钮 +
「复制」；搜索用 `Input` 做本地子串过滤即可）。

### 4.6 连接 / 规则 / 测试 / 解锁（占位页）

现状：`RoutePage.tsx:74-77` 打一行「此页面在 P1 阶段仅为占位」，`:90-95` 再打一张卡：
标题是 `planned`（如「连接虚拟表格、过滤、列设置与详情面板。」），正文是「外壳、路由、主题与翻译已经接通；
页面内容将在后续阶段实现。」——这是**开发计划**，不该出现在产品里。

怎么改：换成空态（§5.3）：「此页面还在开发中」+ 一行说这个页面将来做什么（用户视角一句话，例如
「查看当前的每条连接及其走向」）。`shell.placeholder.*` 这批 key 连同 `routes.ts` 的 `planned` 字段一起删。

## 5. 明暗主题与状态

### 5.1 dark 从未验证

`docs/screenshots.md:72` 说 `--scheme dark` 可用，但 `.tmp/shots/` 里**没有一张深色截图**。按色值算，深色下最可量化的一处弱对比：

| 位置 | 我们 | 上游 | 比 |
|---|---|---|---|
| 卡片 vs 页面底 | `#191C22` on `#111318`（1.10:1） | `#282A36` on `#1E1F27`（1.14:1） | 差别不大，但上游靠更亮的卡 + 更大的面积；深色下最关键的不是这个比值，而是根本没看过 |
| 侧栏选中 vs 侧栏底 | `#22262E` on `#15181D`（1.17:1） | `#214D81` on `#2E303D`（1.52:1） | 确实偏弱：选中项在深色下几乎不显形 |

另：主按钮白字在 `#3B82F6` 上是 3.69:1（上游 `#0A84FF` 为 3.67:1），两边同样偏低，且有字重与尺寸补偿，不列为差距。

验收要求：批次 1 起每批都要出 light + dark 两张同页截图。

### 5.2 浅色下的层次

- 白卡 + `#F6F7F9` 底 + `#E0E4EA` 描边：卡片像表单，不像面板。改「无边框 + `#ECECEC` 底」即可。
- 14pt 全灰的 `Field` 行没有任何 16/500 的重点值，长页面（设置页 10+ 行）读起来是一片灰。
- 侧栏 `#EEF1F5` 比内容区更暗，视线被拉去左栏；上游相反。

### 5.3 空 / 错误 / 加载

| 状态 | 上游 | 我们 | 做法 |
|---|---|---|---|
| 空 | `InboxRounded` 4em + 1.25em 文本，`text.secondary/75`，居中（`base-empty.tsx`） | 一行 `text-sm text-muted-foreground` | `<Empty icon text hint>` |
| 错误 | 卡片内 `error.light` 底 + 48 图标 + 标题 + 消息 + 「重试/刷新」按钮（`enhanced-traffic-stats.tsx:158-185`） | 一行 12pt 红字贴在卡片底部（`Home.tsx:221-225`） | `<ErrorState title message onRetry>`；错误留在触发它的卡片内，不要贴页尾 |
| 加载 | 三个 6px 圆点跳动（`base-loading.tsx`） | 无（只有 `opacity-50` 和 `—`） | 首屏用 `animate-pulse` 灰色块（骨架）；动作中用三点；两者都别用 `—` 顶替 |

## 6. NSH 能力边界

已核对本机 `app/.nsh/types/nsh/*.d.ts`（nsh 0.9）与 `~/Work/OSS/nsh/website` 文档：

| 上游依赖 | NSH 对应 | 结论 |
|---|---|---|
| MUI `Button`/`IconButton` | `nsh/base` `Button`（无外观，自己给 class） | 直接用 |
| `Switch` / `Checkbox` / `Select` / `TextField` | `nsh/base` `Switch` `Checkbox` `Select` `Input` `NumberInput` `Slider` | 设置页控件齐了 |
| `Dialog` / `Tooltip` / `Menu` / `Popover` | `nsh/base` `Dialog` `Tooltip` `Menu`+`MenuItem` `Popover` `Sheet` | 齐 |
| `Chip` / `Skeleton` / `Grid` | 无 | 用 `View` + class 组合（`Chip` 见 §3；骨架用 `animate-pulse`；网格用 `grid grid-cols-12`） |
| MUI 图标 | 无图标库 | 单色 svg + `tintColor` 跟随主题（`images-and-assets.md:106,259`）。注意：现有 `app/assets/icons/*.svg` 与上游 `src/assets/image/itemicon/*.svg` 是同一批 36×36 渐变圆底图（`<rect rx=18>` + `linearGradient`），`tintColor` 只能整体改成单色，做不出 Upstream 的「单色 24 图标」。上游单色套是 MUI outlined 图标组件，不在这些 svg 里；所以要把图标内部 path 单独抽成 24×24 单色文件（去掉圆底与渐变），彩色套保留给未来的 `menu_icon: colorful` 设置项 |
| `VirtualList` + `StickyVirtualList` | `List`：虚拟化 + `stickyHeaderIndices` + `numColumns` + `ref.scrollToIndex`（`nsh-list.md:64-77,157-164`） | 代理页、连接页都用它；`numColumns` 即上游「节点网格」模式 |
| `EnhancedCanvasTrafficGraph` | `nsh/base/plot` 的 `Plot` + `Line`/`Area`（原生绘制，无每帧 JS）；或 `Canvas` + `token()` | 用 `Plot`：`interactive={false}` 即 sparkline；`token("down")` 上色 |
| MUI `alpha(color, x)` | Tailwind 透明度修饰：`bg-primary/15`、`border-primary/50` | 齐 |
| `boxShadow` 悬停 | `hoverStyle` / `transition`（`base.d.ts:2930`） | 齐 |
| dnd-kit 拖动排序（组头、订阅排序） | 只有 `PanResponder`（`index.d.ts:1494-1522`） | 本三期不做；上游这个是「锦上添花」 |
| `Menu` 常开 + 键盘（CurrentProxyCard 的 PersistentSelect） | `Select`（弹窗原生、键盘齐） | 用 `Select` 即可，不追平「常开列表」 |
| 滚动条样式 | `Scrollbar.setTheme`（`base.d.ts:5026`） | 批次 3 一行开启（8px、r4、`#90939980`） |

注意两条硬约束：

- 新加的 class 必须是内置 scale 或 `theme.json` 的 token：不存在的名字在 `nsh build`/`dev`/`test` 里是 **warning**（`unknown class`，不终止构建），运行时才首次看到的只记一次日志（`tailwind.md` 的「The class check」一节）。新增 `success/warning/info` 后 `text-success` 才成立。
- `List` 的行是复用的：行内不能放「属于某一行」的 signal，状态要放数据里按 id 存（`nsh-list.md:52-53`）。代理页的 `headStates`（展开/排序/过滤）必须留在页面级 Map 里。

### 6.1 流量面积图的配方

上游 `EnhancedCanvasTrafficGraph` 是「下载 primary / 上传 secondary 两层渐变面积 + 240 采样点」。
NSH 的 `Plot` + `Area` 能直接表达：两个 `Area` 各用自己的 `y1` 字段，`backgroundClass` 给渐变（`fill` 置 `none`），
`interactive={false}` 时不接管指针与键盘（当 sparkline 用就是靠这个）；`Area` 的 `y1/y0/fill/backgroundClass`
字段见 `base/plot.d.ts:121-147`：

```tsx
<Plot data={samples()} x="t" yScale={{ type: "linear", domain: [0, peak()] }} interactive={false}
      class="w-full" style={{ height: 130 }}>
  <Area y1="down" curve="natural" fill="fill-none"
        backgroundClass="bg-linear-to-b from-down/40 to-transparent" />
  <Area y1="up" curve="natural" fill="fill-none"
        backgroundClass="bg-linear-to-b from-up/35 to-transparent" />
</Plot>
```

（形状参考，实际 class 名以 `nsh build` 的 class check 为准；`fill-none` 与 `bg-linear-to-b` 都在文档的
支持列表里。）采样点在 TSX 侧维护一个定长环形数组（240 个），每收到一次 `traffic` 推一个，
与上游一致；不做 canvas 逐帧重绘。

## 7. 差距分级

**A 结构性缺失**（没有就不像成品）

| # | 差距 | 批 |
|---|---|---|
| A1 | 侧栏无 logo 行、无底部流量/内存、无主题切换 | 1 |
| A2 | 卡片没有「图标 + 标题 + 右侧动作 + 分隔线」的头 | 1 |
| A3 | 首页是单列流水，不是 12 栏两列网格 | 2 |
| A4 | 首页缺订阅、网络设置、流量图、测试/IP/Clash/系统信息卡 | 2 |
| A5 | 代理页默认全展开、无折叠组头、无组工具栏、GLOBAL 无条件出现 | 2 |
| A6 | 设置页没有任何可操作控件 | 3 |
| A7 | 订阅页不是订阅卡列表 | 3 |
| A8 | 日志页无级别/暂停/清空/搜索，且带占位文案 | 3 |
| A9 | 空/错误/加载三态缺失 | 3 |
| A10 | 页面无 58 高标题区与右侧动作区 | 1 |

**B 明显不够精致**（比例、层次、留白）

| # | 差距 | 批 |
|---|---|---|
| B1 | 圆角 10 一档通吃（应 16/12/8） | 1 |
| B2 | 主色 `#2563EB` 而非系统蓝；深色 `#3B82F6` | 1 |
| B3 | 浅色下侧栏比内容区暗（关系反了），卡片与底色对比只有 1.08:1（上游 1.18:1） | 1 |
| B4 | 边框实色描边卡片 | 1 |
| B5 | 字号层级坍塌（卡片标题 14、行 14、按钮 12） | 1 |
| B6 | 字重：标题 600、导航 500（应 700） | 1 |
| B7 | 页面留白 24 vs 10；卡片间距 16 vs 12 | 1 |
| B8 | 侧栏行 32/图标 18/宽 180（应 48/24/200） | 1 |
| B9 | 流量卡无色语义（`up`/`down` token 已定义但未使用），应上行橙、下行蓝、内存灰 | 2 |
| B10 | 延迟无颜色分档 | 2 |
| B11 | 类型徽标 12pt 带边框、计数 chip 无底色 | 2 |
| B12 | 按钮无 hover 位移/阴影、disabled 只有 `opacity-50` | 1 |

**C 锦上添花**

| # | 差距 | 批 |
|---|---|---|
| C1 | Tooltip（图标按钮说明） | 2 |
| C2 | 模式按钮的连接线 + 抬起动画 | 2 |
| C3 | 滚动条主题 | 3 |
| C4 | 骨架屏 | 3 |
| C5 | 首页卡片显隐对话框（`home_cards`） | 后续 |
| C6 | 侧栏拖动排序 / 右键菜单 / 折叠记忆 | 后续 |
| C7 | 无边框窗口的缩放边（Linux `frame: none` 时需要） | 后续 |

## 8. 三个实施批次

### 批次 1：地基 + 外壳 + 当前节点卡（约 14-18 文件，700-900 行）

其中 8 个新文件是单色图标（从现有 36×36 渐变圆底图里抽出内部 path，去圆底与渐变）。
Rust 侧唯一新增：`/memory` 泵 + `Native.memory()`（侧栏底部第三行需要；照 `api/streams.rs:31-50` 的已有写法）。

共享组件先行：`theme.json` 重写（§1.5）、`Card`、`CardRow`、`Chip`、`TypeBadge`、`IconButton`、`PageHeader`、
`Empty/ErrorState`（只建不铺）、`TrafficFooter`（侧栏）。

页面套用：`Shell`/`Sidebar`（logo 行、48 行、24 单色图标、primary 15% 选中、72 折叠、底部 `<TrafficFooter>` = sparkline + 上行/下行/内存 + 主题切换）、
`TitleBar`（36、去应用名、`nsh/base TitleBar`、语言图标化）、`RoutePage`（58 页头 + `px-2.5 py-2.5`）、
首页的「当前节点」卡与「代理模式」卡（重画，其余卡暂留旧样）。

主题切换落地：`Shell` 启动时读 `verge.yaml` 的 `theme_mode` 调 `setColorScheme`，切换时写回去；
`nsh.json` 的 `appearance` 保留 `"system"` 作为首启默认。

验收截图：`b1-shell-light.png`、`b1-shell-dark.png`、`b1-shell-collapsed.png`、`b1-home-node-light.png`、
`b1-home-node-dark.png`（`.tmp/shots/design/`，1100×720）。dark 那张要来自**真实切换**（点侧栏的主题按钮后截图），
不是 `--scheme dark` 的 CDP 模拟——两者都要看：CDP 验静态配色，真实切换验状态流转。
截图脚本的 `--click` 序号会因外壳改动变化，批次 1 之后要重新数一遍（`docs/screenshots.md:13`）。

### 批次 2：首页其余卡 + 代理页（约 10 文件，900-1200 行）

共享组件先行：`StatTile`、`ModeButton`、`Select` 包装（浮标签 fieldset 样式）、`Progress`（订阅用量）。

页面套用：首页 12 栏网格（订阅/当前节点/网络设置/模式/流量 12 栏/测试/IP/Clash/系统），
流量卡用 `Plot` + 6 个统计块；代理页换 `List` + 吸顶折叠组头 + 节点行 + 页头模式分段按钮 + 数据层过滤
`hidden` 与 `GLOBAL` 条件。

验收截图：`b2-home-full-light/dark.png`、`b2-proxies-collapsed.png`、`b2-proxies-open.png`、
`b2-proxies-dark.png`、`b2-home-scrolled.png`。

### 批次 3：设置 / 订阅 / 日志 + 三态（约 8 文件，700-900 行）

共享组件先行：`SettingItem`/`SettingList`（32 行、16/700 节标题、右侧控件）、`Empty` 全面铺开。

页面套用：设置四卡两列（系统/Clash/Verge 基础/Verge 高级，含 `Switch`/`Select`/`Input`/`Dialog`；「Verge 基础」里的主题下拉
与侧栏切换按钮读同一份 `theme_mode`）、
订阅卡列表、日志页 `full` 布局（暂停/清空/搜索 + `List`）、四张占位页换空态、
删除 `shell.placeholder.*` 与 `routes.ts` 的 `planned`、`Scrollbar.setTheme`。

验收截图：`b3-settings-light/dark.png`、`b3-profiles.png`、`b3-logs.png`、`b3-empty.png`。

## 9. 验收清单（每批逐条打勾）

- [ ] light + dark 两套截图都在，且是同一页同一尺寸
- [ ] 与 `preview_light.png`/`preview_dark.png` 并排看：卡片底色分层、圆角三档、字号四档能对上
- [ ] 侧栏：logo 行、48 行、24 图标、primary 15% 选中、底部流量三行 + 主题切换（切换即时生效且写回 `verge.yaml`）、折叠 72/52
- [ ] 标题栏 36 高，无应用名、无「语言」文字
- [ ] 页面 58 页头 + 10 左右留白 + 12 卡片间距
- [ ] 卡片有图标底板 38、标题 18/500、底分隔线、右侧动作
- [ ] 代理页默认折叠；点开一组看到 40 高节点行与阈值配色；GLOBAL 只在全局模式
- [ ] 空/错误/加载三态都有图标 + 文本 + 动作
- [ ] 无残留「P1」「九张卡片」「外壳、路由、主题与翻译已经接通」
- [ ] `app/pages.test.tsx` 全绿（含折叠后先点组头的新步骤）

## 10. 报告（给决策用）

**最关键的 5 条**

1. 卡片没有「图标 + 18pt 标题 + 右侧动作 + 分隔线 + 16 内距」的头。首页 8 张卡全都没有卡头（上游 9 张卡都用 `EnhancedCard`）；
   设置/代理虽有自己的一行头，但标题只有 14pt/500、没有图标与右侧动作——三处同时缺的是同一套「卡头」语言。
2. 首页是单列流水，参考是 12 栏两列网格（订阅/当前节点 → 网络/模式 → 流量 → 测试/IP/Clash/系统）。
3. 代理页默认全展开、无折叠组头、无组工具栏，GLOBAL 无条件出现——参考里这是一列可折叠的组，一屏看 12 组。
4. 外壳缺 logo 行与侧栏底部区的流量/内存/主题切换；侧栏行 32/图标 18/宽 180，参考是 48/24/200。
5. 配色与层级整体偏一档：系统蓝变靛蓝（且更灰）、圆角 10 通吃、字号挤在 14、侧栏与内容区的明暗关系反了。

**第一批范围**：`theme.json` + 6 个共享组件 + 外壳（侧栏含底部流量与主题切换 / 标题栏 / 页面骨架）+ 首页「当前节点」「代理模式」两卡；
dark 截图必须同批出，且一张来自真实切换。

**最值得先做的一张卡：当前节点卡（`CurrentProxyCard`）**。理由：
它在一张卡里同时用到卡片头（图标/动作/分隔线）、inset 面板（`primary/5` + `primary/10`）、
三个描边胶囊 + 一个实心延迟胶囊、两个浮标签下拉、图标按钮组、延迟阈值配色——做完这一张，
§3 的组件全部被真实场景验证过，后面 5 张卡只是拼装；而且它是首屏视觉重心，数据（`proxyView`、`configs`、
`delay`）P2-D 已就位，不需要新的 Rust 能力。
