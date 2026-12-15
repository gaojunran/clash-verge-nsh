# 原生感与简约化设计规划（Native Design Plan）

> 状态：方案，待用户决策。只涉及设计 token、外壳与控件外观，不改功能、信息架构和 Rust 逻辑。
> 当前基线：`main` / v0.2.1；NSH 0.9（`app/.nsh/types` 与 `~/Work/OSS/nsh`）。

## 结论（先行）

1. **现在像 web 的根因不是某一个颜色或圆角，而是整套「MUI 仪表盘」语言**：36px 自绘标题条与侧栏上下分离、MUI 浮动标签输入框、全站 16px 大圆角卡片加彩色图标底板、蓝色与橙色大面积填充、全局覆盖成 web 式滚动条、几乎没有过渡动效。逐条证据见 §1。
2. **推荐方案 A：一套中性、暗色优先的简约设计语言，加平台自适应的外壳与控件。** 不是做三套皮肤：颜色、层级、间距、图标和动效共用一套规则，只让窗口栏/材质、字体、圆角、控件高度和阴影随 `platform()` 变化。这样既解决「没有设计风格」，又避免三套视觉漂移。
3. **NSH 已经具备做原生感的关键能力**：隐藏标题栏下的系统窗口按钮（macOS 红黄绿、Windows caption 按钮、Linux GTK 按钮）、macOS 材质、Windows 11 Mica/Mica Alt、系统字体（`system-ui`）、平台原生滚动条、动效与 `motion-reduce`。**没有**的是逐平台主题文件、系统强调色读取、Linux 毛玻璃，以及应用可控的窗口圆角；这些要么由应用按 `platform()` 自行适配，要么不做。依据见 §2。
4. **范围与估时**：方案 A 约 **9–12 人日**（拆成 6 批，每批可独立验收，均出亮/暗原生截图），不含 macOS/Windows 实机校准（每平台再加 1–2 人日）。不需要改 Rust、不需要 fork NSH；主要改动在 `theme.json`、外壳 4 个文件和 20 多个组件/页面的 class。
5. **必须先说清的验证边界**：本机只有 Linux 原生截图链路（`mise run screenshot:native`，见 `mise.toml:43-45`；web 目标 `mise run screenshot` 见 `mise.toml:31-37`）。macOS 的 vibrancy/红黄绿、Windows 11 的 Mica/caption 按钮必须在各自真机上截图验收；没有实机证据前，方案里不宣称「三平台已完成」。
6. **需要用户拍板的 5 件事**见 §6：窗口栏形态与材质、暗色默认策略、强调色、是否正式放弃对上游的像素级还原、三平台验收节奏。

## 0. 证据、口径与硬约束

- 现状证据来自本仓库代码与 `theme.json`；能力证据来自 NSH 源码、文档和生成类型 `app/.nsh/types/**`。
- 平台规范只用来确定**方向**（窗口/材质/控件形态/密度），本方案里的像素值是**建议起点**，最终以三平台真机 1×/2× 截图校准；不把近似数值冒充 HIG/WinUI/Adwaita 的逐像素规范。
- 设计原则：**暗色优先设计、亮色同源导出**；中性表面靠亮度分层，边框只做分隔；单一强调色只用于选中/焦点/开关/主操作；信息密度接近原生桌面应用，而不是营销/仪表盘网页。
- 不在本方案内：改导航结构、增删功能、改脚本/配置逻辑、改 Rust 扩展、改 NSH 上游。`docs/design-spec.md` 当前「方向 A——对齐上游成品视觉」与本文方向冲突，落地前需更新该文档的状态说明（见 §6 Q4）。

## 1. 现状诊断：具体哪里像 web

### 1.1 外壳：一条独立的自绘标题条，而不是窗口的一部分

- `nsh.json` 用 `"titleBar": { "style": "hidden", "height": 36 }`，实际系统窗口按钮由 NSH 叠加（这是对的），但应用把顶部做成一条**横跨整窗、和侧栏不同纹理的空白条**：`app/src/titlebar/TitleBar.tsx` 只有 `<Bar class="h-9 bg-sidebar">`，高 36px，无标题、无工具栏、无分隔。
- `app/src/Shell.tsx` 把 `<TitleBar />` 放在最外层列布局顶部，下面才是 `flex-row` 的侧栏和页面，导致**侧栏从 y=36 才开始**。macOS 原生应用的侧栏通常贯穿到窗口顶部、与统一工具栏连成一体；Windows 11 应用的标题区与内容同材质；GNOME 的 header bar 是完整的一行 46px 工具栏。我们现在三者都不像，像网页的顶栏。
- Linux 上 NSH 的隐藏标题栏最小高度是 46pt（`~/Work/OSS/nsh/docs/dev/linux.md:113`，`crates/nsh-platform-linux/src/window.rs` 的 `HEADER_HEIGHT = 46.0`），我们只给 36px，窗口按钮悬在一条偏矮的条里。
- 窗口没有材质：macOS 没有 sidebar 材质，Windows 没有 Mica，整窗是实心 `#ECECEC/#1E1F27`。因此即便用了系统按钮，背景仍像一块网页画布。

### 1.2 字体：不是系统字体栈

- `theme.json` 的 `font-sans` 是 `-apple-system, BlinkMacSystemFont, "Microsoft YaHei UI", "Microsoft YaHei", Roboto, "Helvetica Neue", Arial, sans-serif`，**没有 `system-ui`**。
- NSH 解析字体列表的规则是「第一个已安装的具体家族；`system-ui` 等泛型才表示系统字体」（`docs/dev/components.md:801`；`crates/nsh-core/src/style.rs:247,292,354`）。于是：
  - macOS 上 `-apple-system` 被当作系统字体（`style.rs:247`），尚可；
  - 中文 Windows 上第一个存在的是 `"Microsoft YaHei UI"`，**正文拉丁字符也落到雅黑**，而不是 Segoe UI；
  - Linux 上通常落到 Roboto / Arial / DejaVu，和桌面环境（Adwaita Sans / Cantarell / Noto Sans）不一致。
- 字号/字重照搬 MUI：页面标题 20/700、侧栏项 16/700、卡片标题 18/500（`PageHeader.tsx`、`Sidebar.tsx`、`Card.tsx`）。这比原生桌面正文（macOS 13pt、Windows 14px、GNOME 14–15px）大一号且更粗，配上 200px 侧栏与 48px 行高，呈现明显的网页导航感。

### 1.3 卡片与表面：仪表盘式「白卡 + 图标底板 + 标题分隔线」

- `app/src/components/Card.tsx`：卡片 `rounded-2xl bg-card`（16px），卡头有 `size-[38px]` 的**彩色图标底板**（`bg-primary/12` 等六种色调）、`18px` 标题，下面一条 `border-b border-border`，再是内容。这是 Material/MUI 的 EnhancedCard 语言，不是任何桌面平台的原生分组样式。
- `app/src/pages/Home.tsx` 的九个卡片和 `SettingsPage.tsx` 的分组都靠「白卡浮在灰底」建立层级；`theme.json` 的深色是 `background #1E1F27 / card #282A36 / sidebar #2E303D`，带蓝紫倾向。原生暗色（GNOME Adwaita、Windows 深色设置、macOS 深色）大多是**中性石墨灰**，层级靠 `#111 → #1B → #24` 的亮度差，卡片本身不再描边或只保留极淡的 hairline。
- 许多地方同时用了底色、边框和阴影：`PageHeader.tsx` 的 `border-b`，`Sidebar.tsx` 的 `border-r border-sidebar-border`，`FieldSelect.tsx` 弹层 `shadow-lg`。桌面原生一般只保留其中一种手段。

### 1.4 控件：形状和语义是 MUI 的，不是平台控件

- **开关** `app/src/components/ToggleSwitch.tsx`：`w-9`（36px）轨道、`p-0.5`、16px 白色圆钮，选中 `bg-primary`。尺寸和配色本身不算错，但它是 MUI 的小 Switch，缺少各平台不同的高度/滑块/按下反馈；`Proxies.tsx:1198-1199` 又复制了一份同样的 class，后续会出现两套不一致的开关。
- **下拉选择** `app/src/components/FieldSelect.tsx`：`h-10 rounded-lg border` 加上**浮在边框上的标签**（`absolute top-0 left-2 bg-card`），即 MUI OutlinedInput 的 floating label。macOS 的 pop-up button、Windows 11 的 ComboBox、GNOME 的 dropdown 都没有浮动标签；它们要么是左侧静态标签，要么是独立的下拉按钮。
- **按钮高度不统一**：`IconButton.tsx` 24/28px、`FieldSelect` 40px、`SettingsPage.tsx` 的输入框与按钮 `h-8`（32px）和 `h-7`（28px）混用、`ModeButton.tsx` 用 `rounded-xl` 大填充块并在选中时在下方画一条竖线。原生应用同一密度的控件高度是统一的（例如 macOS 28、Windows 32、GNOME 34–36 三档），我们目前是 24–40 的任意组合。
- **分段/模式选择** `app/src/components/ModeButton.tsx`：`rounded-xl bg-muted`，选中 `bg-primary`，悬停 `hover:-translate-y-px`，按下 `active:translate-y-px`。这种 1px 上下弹跳 + 大面积主色填充是网页卡片按钮的做法；macOS 用 joined segmented control，Windows 用 WinUI 的 TabView/ToggleButton，GNOME 用 linked buttons。
- **标签** `app/src/components/Chip.tsx`：`h-6 rounded-full`，六种 tone 的实色/半透明填充与描边，`bg-success` 还会在深浅色间翻转文字颜色。胶囊徽标本身不是问题，问题是**每种状态一个彩底**，颜色密度过高。
- **对话框** `SettingsPage.tsx:1269,1577,1618,1731` 等：`rounded-2xl bg-card p-5` 的手写弹窗样式重复四次；原生更接近 macOS sheet、Windows ContentDialog、GNOME AdwDialog 的标题/内容/操作三段式，圆角和内边距应由平台 token 决定而不是各处抄写。

### 1.5 颜色、边框、阴影、圆角：强调色被当成「装饰色」用

- 主色 `#007AFF/#0A84FF`，同时有橙色次强调 `#FC9B76/#FF9F0A` 和成功/警告/错误/信息四色。它们被用于：选中的模式按钮整块填充（`ModeButton.tsx`）、实心 Chip（`Chip.tsx`）、设置页主按钮 `bg-primary`（`SettingsPage.tsx:1326,1601,1786`）、图标底板（`Card.tsx` 的 `PLATE`）、勾选框（`HomeCardsDialog.tsx:41`）。
- 结果是没有「中性界面 + 一处强调」的层级：每个卡片都有一块彩色图标底板，每个页面都有大蓝块和橙色。原生平台强调色通常只出现在开关、选中行、焦点环、链接和极少数主操作上（macOS 的 default button、Windows Accent button、Adwaita suggested-action）。
- 圆角目前实际有 16（卡片/对话框/侧栏项）、12（图标底板/模式按钮）、8（输入/按钮/列表项）、6、4（类型章）多种，`theme.json` 的全局 `radius: 12px` 基本没统一控制力；Windows Fluent 的控件圆角更紧（约 4–8），GNOME 的卡片与窗口更圆（约 12），macOS 控件约 6–8。单一 12/16 的「网页卡片圆角」在三平台都不准。
- 阴影只有弹层 `shadow-lg` 与个别 hover 效果；没有按平台区分（macOS 弹层柔和、Windows 轻且靠 hairline、Linux 弱且平）。暗色下阴影几乎不可见，却仍在用。

### 1.6 滚动条：明确被换成了网页滚动条

- `Shell.tsx` 用 `effect` 全局调用 `Scrollbar.setTheme`：8px 宽、全圆角、`#90939980` / `#555555` 的滑块。这段代码覆盖了所有页面的平台滚动条，等于在所有平台强制画一个 macOS 风格的网页 overlay，和当前平台的真实指示器不一致。
- NSH 支持「不设置主题时保留平台指示器」（`docs/dev/components.md:1495-1523`，`app/.nsh/types/nsh/base.d.ts:2169,5023-5025`）。这里不需要替代品，删掉覆盖即可恢复原生；要统一的只是滚动条出现时机/间距，而不是滑块颜色。

### 1.7 间距与密度：网页留白

- `PageHeader.tsx` 固定 `h-[58px] px-5`；首页卡片间距 12–16px、卡内 `p-4`；侧栏项 `h-12`、`rounded-2xl`、`my-1`、`text-base font-bold`。整体比桌面原生松一档：原生列表行通常 28–36px，分组间距 12–16px，页头 44–52px。松本身不是错，但和 16px 大字、彩色卡片叠在一起就是「后台管理网页」。
- 页面宽度没有上限/栅格策略说明，窗口放大后卡片无限拉伸，也是 web 仪表盘常见问题。

### 1.8 动效：几乎没有状态连续性

- 全 `app/src` 里 `transition-` / `duration-` / `animate-` 只有寥寥几处：`Proxies.tsx:362,1198-1199`、`HomeCardsDialog.tsx:41`、`ModeButton.tsx` 的基础 `transition`。其余按钮/列表/标签页切换都是瞬间跳变；路由切换 `route.set(id)` 无过渡（`Shell.tsx`），弹窗/下拉基本靠组件默认。
- 原生感很大一部分来自「响应感」：hover 轻微提亮、按下轻微变暗/缩小、切页/切分组 150ms 内的淡入或位移、开关滑块 100–150ms 弹性移动。并且必须在 `motion-reduce` 下关闭（NSH 支持 `motion-safe:` / `motion-reduce:`，`docs/dev/styles.md:64`；动画 API 见 `docs/dev/js-modules.md:39`）。

### 1.9 逐页看：三个页面各自的 web 症状

- **首页**：页面由 9 张等高白卡组成，每张都有 38px 彩色图标底板和 18/500 标题（`Home.tsx` 引入各卡，`Card.tsx` 统一渲染）；状态卡（流量/测试/核心）大量使用 MUI 统计块与圆角徽标。视觉第一眼是「SaaS 监控面板」，而不是桌面客户端的概览页。
- **代理页**：节点行、分组头、延迟徽标和开关混用（`Proxies.tsx:362,1198-1199`），延迟/类型用六色 Chip（`Chip.tsx`），选中节点依赖 `bg-primary` 系列强填充；列表密度和行高偏大，缺少桌面列表的「行分隔 + 轻选中」层次。
- **设置页**：一个 2500+ 行的 `SettingsPage.tsx` 里混着 30 多处内联 class：`h-8 rounded-lg border`、`h-7 rounded-lg`、`h-10` 浮动标签、`rounded-2xl p-5` 自绘弹窗。页面没有统一表单组件语言，每个设置项都在重新决定输入框长什么样；这是「像手写网页表单」最集中的地方。

### 1.10 诊断归纳

| 维度 | 现在的 web 特征 | 原生方向 |
|---|---|---|
| 窗口栏 | 36px 独立空白条、无材质、侧栏不贯通 | 平台工具栏/标题区、系统按钮、系统材质或实心平台分层 |
| 字体 | 非系统栈、MUI 大字号粗字重 | `system-ui`、13/14px 正文、少用 700 |
| 表面 | 16px 圆角白卡 + 彩色图标底板 + 分隔线 | 中性底色亮度分层、无卡片外框、图标单色 |
| 控件 | MUI 浮动标签、胶囊 Chip、任意高度 | 平台高度/圆角/形状，状态齐全且统一 |
| 颜色 | 蓝橙多色大面积填充 | 中性 + 单一强调色，只标状态与主操作 |
| 滚动条 | 全局 web 风格 8px 圆角 | 平台原生指示器 |
| 密度 | 58px 页头、48px 导航、16px 标题 | 平台行高与页头，信息更紧凑 |
| 动效 | 几乎无过渡 | 短时、克制、跟随系统减少动态效果 |

## 2. NSH 的能力边界（已核实源码/类型）

### 2.1 能力清单

| 能力 | 结论 | 依据 | 对我们的限制 |
|---|---|---|---|
| 系统标题栏（完整系统栏） | **支持** | `nsh.json` / `<Window>` 的 `titleBar.style: "default"`；`app/.nsh/types/nsh/desktop.d.ts:399-420` | 默认样式是一条独立的系统标题栏，不能和侧栏融合；外观由平台决定 |
| 隐藏标题栏 + 系统窗口按钮 | **支持** | `titleBar.style: "hidden"`；`height` 只移动按钮不改变按钮大小；`controlsOffset` 可调 macOS/Windows 按钮位置，Linux 由 `gtk-decoration-layout` 决定（`desktop.d.ts:403-406`） | 当前 36px 在 Linux 低于 NSH 最小 46pt 的 header（`docs/dev/linux.md:113`）；按钮自身样式不可改 |
| 自绘窗口按钮 | **支持但有边界** | `desktop={{ windowControl: "minimize" \| "maximize" \| "close" }}`（`desktop.d.ts:474-475`）；`windowDrag`、`windowResize` 支持拖动/边缘缩放（`desktop.d.ts:396-397`） | 仅在确实要画自己的按钮时用；Windows 的 snap layouts 能保留，但建议直接用系统按钮降低风险 |
| macOS 窗口/侧栏材质（vibrancy） | **支持** | `WindowAttributes.backdrop`：`window`→`WindowBackground`、`sidebar`→`Sidebar`（`crates/nsh-platform-macos/src/window.rs:1150-1151`）；视图级 `macos={{ backdrop }}` 用 `NSVisualEffectView`（`docs/dev/macos.md:736-741`） | 需要窗口 `transparent` 与前景表面搭配；材质在亮/暗下由系统决定，必须实机看对比度 |
| Windows 11 Mica / Mica Alt / Acrylic | **支持** | `WindowAttributes.backdrop`：`window`→Mica、`sidebar`→Mica Alt（`crates/gpui/nsh-platform-gpui/src/window.rs:1367-1368`）；视图级 `windows={{ backdrop: { material: "blur" } }}`（`docs/dev/windows.md:84-98`） | 仅 Windows 11；必须真机验证；窗口失焦/省电模式下材质会退化，不能把可读性建立在材质上 |
| Linux 毛玻璃/模糊 | **不支持** | Linux 窗口实现明确把 backdrops 列为 GTK 4 没有 API、静默忽略（`crates/nsh-platform-linux/src/window.rs:20-23`）；`backdropFilter` 不绘制（`docs/dev/linux.md:360,451-456`） | Linux 用不透明表面 + 平台分层/分隔线，不做假的模糊图 |
| 系统字体栈 | **支持** | `font-sans` 接受字体家族列表，`system-ui`/`sans-serif`/`-apple-system` 表示系统字体（`docs/dev/components.md:801`；`crates/nsh-core/src/style.rs:247,292,354`）；`font-sans` 是全局默认字体（`docs/dev/styles.md:123-124`） | Linux 的 `system-ui` 在 GPUI 文本后端可能落到 Noto Sans/DejaVu（变量字体 Adwaita Sans 的限制，`docs/dev/gpui.md:357`），需实机确认后决定是否显式前置 `Cantarell`/`Noto Sans` |
| 平台自适应控件/主题 | **不支持现成变体，需要应用适配** | `nsh/base` 组件「没有外观，只有行为」（`docs/dev/components.md:29-34`）；主题文件只有 `theme/light/dark`，没有 per-platform 段（`docs/dev/components.md:788-792`，`app/.nsh/types/nsh/index.d.ts:84-90`）；平台用 `nsh/os` 的 `platform()` 判断（`app/.nsh/types/os.d.ts:3-4`） | 平台差异必须由应用层做：`platform()` + 运行时 `setTheme()`（`index.d.ts:582-593`）或按平台选 class；不存在 `macos:`/`windows:`/`linux:` 变体类（只有 `ios:`/`android:`/`web:`，`docs/dev/styles.md:39`） |
| 跟随系统深浅色 | **支持** | `nsh.json` 的 `appearance: "system"`、`colorScheme()`、`setColorScheme("light"\|"dark"\|"system")`（`docs/dev/js-modules.md:39`；`index.d.ts:1301-1312`） | 当前已有 `themeMode` 持久化（`app/src/theme.ts`），只需决定默认策略；材质自身会跟随系统外观 |
| 读取系统强调色 | **不支持** | NSH 公开类型与文档中没有读取系统 accent color 的 API（`app/.nsh/types/**`、`docs/dev/js-modules.md` 只有应用主题 token） | 「跟随系统强调色」需要改 NSH 或各平台私有实现，本阶段不建议；可在 NSH 以后提供后接入 |
| 窗口透明、阴影、圆角 | **部分支持** | `WindowAttributes` 有 `transparent`、`shadow`、`frame`（`desktop.d.ts:415-469`）；窗口圆角由系统窗口管理器/GTK CSD 决定，无 `cornerRadius` 属性 | 应用不自己设置窗口圆角；Linux 取决于合成器和主题；不要用透明窗口假造圆角，会丢原生阴影/缩放边缘 |
| 滚动条 | **支持原生，也支持自绘主题** | 不设置 `Scrollbar.setTheme` 时保留平台指示器；设置后为自绘 `Scrollbar`，支持 per-axis、显示模式与淡出（`components.md:1495-1523`，`base.d.ts:2169,5023-5025`） | 我们应恢复平台默认；只有确实需要统一交互（如表格内滚动条）才局部自绘 |
| 光标 | **支持标准光标类** | 链接默认手型，`cursor-*` class 可替换（`base.d.ts:4454`）；系统光标由平台绘制 | 不需要自造光标；避免给普通卡片/整行加 `cursor-pointer` 扩大可点击暗示 |
| 动效、过渡、减少动态效果 | **支持** | `createAnimatedValue`、`Animated`、`Easing`、`LayoutAnimation`、style transitions（`docs/dev/js-modules.md:39`；`docs/dev/linux.md:75-78`）；`motion-safe:`/`motion-reduce:` 变体（`docs/dev/styles.md:64`）；`reduceMotion()`（`js-modules.md:39`） | 过渡要短、只做 opacity/translate/颜色；在 `motion-reduce` 下全部退化；不要做布局弹簧导致表格抖动 |
| 原生菜单栏（Windows/Linux） | **本版本不提供** | 窗口模型文档：Windows/Linux 的可见菜单栏是设计目标、当前不可用，应用需自绘（`docs/dev/window-model.md:482-484`） | 本应用没有菜单栏需求，维持侧栏 + 托盘即可；不要为「像原生」硬加一条假菜单栏 |
| 系统窗口控件避让 | **支持** | `nsh/base` 的 `TitleBar` 负责拖动窗口并只给系统按钮重叠部分让位（`components.md:15`）；`titleBar()` 返回按钮/条高（`desktop.d.ts:399-407,646-652`） | 侧栏贯通到顶部时仍用 `TitleBar` 或等价 insets，不能把 logo/按钮画到红黄绿或 caption 按钮下面 |

### 2.2 容易误判的边界

- **「NSH 有主题 token」不等于「NSH 有平台主题」**：`theme.json` 只有 `theme/light/dark` 三段（`app/.nsh/types/nsh/index.d.ts:84-90`），没有 `macos/windows/linux` 变体；不写代码只改 `theme.json` 做不出平台差异。
- **`hidden` 标题栏不是「无系统装饰」**：NSH 仍保留系统窗口按钮，并让 `nsh/base` 的 `TitleBar` 自动避让（`docs/dev/components.md:15`）。我们之前把它当成一条普通 View，只给了 `h-9 bg-sidebar`，才会丢失窗口感。
- **系统材质是窗口底，不是给任意卡片加模糊**：`WindowAttributes.backdrop` 影响整个窗口背景；视图级 `macos=`/`windows=` 属性才控制局部材质，而 Linux 两者都不支持。不要设计「毛玻璃卡片」并在 Linux 用半透明色冒充。
- **`backdropFilter` 跨平台不一致**：Windows 绘制（`docs/dev/windows.md:522`），Linux 不绘制（`docs/dev/linux.md:360,451-456`），macOS 有原生支持；依赖它的布局在 Linux 会直接失去模糊，因此本方案不把它作为主视觉。
- **系统字体不是随便列一个已知家族**：只有 `system-ui`/`sans-serif`/`-apple-system` 这类泛型触发系统字体；把具体家族写在前面的结果是「第一个装了的字体赢」，在不同语言系统上行为不同。
- **动效不是自动的**：NSH 提供 transition/动画能力，但类名不写就没有过渡；同时必须用 `motion-reduce:` 尊重系统偏好（`docs/dev/styles.md:64`）。

**边界结论**：NSH 0.9 足以支撑「系统窗口按钮 + 平台材质 + 系统字体 + 原生滚动条 + 平台自适应外观」的方案 A；不需要新的 NSH 能力。唯一无法做到的是「跟随系统强调色」和 Linux 毛玻璃，这两项明确排除。

## 3. 「native 感」的来源拆解与三平台差异

### 3.1 七个维度

1. **窗口栏与窗口行为**：不只是按钮形状，而是标题区是否与侧栏/内容连续、是否有系统材质、按钮是否在系统习惯位置、双击/拖动/边缘缩放是否原生。NSH 的系统按钮 + 拖动已经解决行为，我们要改的是**视觉连续性**。
2. **系统字体与字号**：先用 `system-ui` 拿到平台 UI 字体，再按平台校准正文/说明/标题比例；少用粗体，正文不超过 14px（中文可保持 14px），标题用 600 而不是 700。
3. **控件形状与状态**：控件高度、圆角、内边距、滑块大小按平台一套表；每个控件必须覆盖 hover / pressed / focus-visible / disabled / selected（或 checked）五种状态，且焦点环用强调色、不是 outline 蓝色浏览器框。
4. **颜色与材质**：表面用中性灰亮度阶梯；强调色只做状态和主操作；暗色优先用中性石墨而不是蓝紫；macOS/Windows 可用系统材质做窗口底，Linux 用不透明分层。背景材质不能承担对比度，文字永远放在不透明或足够实的前景表面上。
5. **间距与密度**：4px 基准；页头、行高、控件高由平台 token 给；页面最大内容宽度或列数策略固定，窗口拉大时不是无限拉长卡片。列表行比卡片优先，分隔靠间距和 hairline。
6. **动效**：hover 100–120ms、press 70–90ms、页面/分组切换 140–180ms、弹层 150–200ms；只做颜色/透明度/小位移，`motion-reduce` 下 0ms。启动与切主题不允许中间帧（不做「先渲染默认主题再 setTheme」的闪烁）。
7. **图标与强调**：单色线性图标 16/18px，选中的图标用强调色；取消彩色图标底板和以颜色区分的卡片 tone。状态色（成功/警告/错误）只用于真正语义状态和延迟档位，不做装饰。

### 3.2 三平台差异表（本方案建议值，待真机校准）

| 项目 | macOS（HIG 方向） | Windows 11（Fluent 方向） | GNOME / Linux（Adwaita 方向） |
|---|---|---|---|
| 标题栏形态 | 隐藏标题栏 + 红黄绿；标题区与全高侧栏一体，工具栏控件放侧栏顶部 | 隐藏标题栏 + 系统 caption 按钮（右侧，带 snap layouts）；内容延伸到标题区 | 隐藏标题栏 + GTK 按钮（位置由桌面 decoration layout 决定）；header 高 46pt |
| 窗口材质 | 侧栏 `NSVisualEffectView` sidebar 材质，内容区实色/半透明分层 | 整窗 Mica（`backdrop: window`）或 Mica Alt（`sidebar`），仅 Win11 | 无材质，实色窗口 + 略深的侧栏/header 表面 |
| 标题栏高度 | 40 | 40 | 46（不低于 NSH 最小 header） |
| 正文字体/字号 | `system-ui`（SF Pro）13px；说明 11px | `system-ui`（Segoe UI Variable / Segoe UI）14px；说明 12px | `system-ui` 或显式 `Cantarell`/`Noto Sans` 14px；说明 12px |
| 页面/分组标题 | 18/600、15/600 | 20/600、16/600 | 18/600、15/600 |
| 控件高度 | 28（小号 22） | 32 | 34 |
| 列表/设置行高 | 30 | 32 | 36 |
| 控件圆角 | 6 | 4 | 6 |
| 表面/卡片圆角 | 10 | 8 | 12 |
| 页面内边距 / 分组间距 | 20 / 12 | 24 / 12 | 18 / 12 |
| 控件形状 | 开关紧凑胶囊、分段控件 joined、下拉无浮动标签 | 开关 40×20、按钮/输入框轻边框或 subtle fill、ComboBox 用 chevron 无浮动标签 | 开关胶囊、下拉/按钮可 pill 或 6–12 圆角、linked buttons |
| 主强调使用 | 选中行/开关/焦点/默认按钮 | 开关/选中/焦点/Accent 主按钮 | 开关/选中/焦点/suggested-action |
| 弹层阴影 | 柔和、较大模糊，0 8 24 | 轻、靠 hairline，0 4 8 | 弱，0 2 6，更多靠边框/表面差 |
| 动效 | 150–200ms ease-out，可弹簧但克制 | 150–167ms fast-out，强调进入 | 150–250ms ease-out |
| 滚动指示器 | 系统 overlay 自动隐藏 | 系统细滚动条 | 系统/主题滚动条（GTK overlay） |

### 3.3 平台维度到 NSH 实现手段的映射

| 维度 | macOS 实现 | Windows 实现 | Linux 实现 |
|---|---|---|---|
| 标题栏高度/按钮 | `<Window titleBar={{ style: "hidden", height: 40, controlsOffset }}>`，按钮由系统画 | 同左，caption 按钮右侧，`controlsOffset` 内缩保证 hover 区不出窗 | `height: 46`；按钮由 GTK decoration layout 决定，不传 `controlsOffset` |
| 标题区背景 | 侧栏视图用 `macos={{ backdrop: ... }}`（`NSVisualEffectView` sidebar 材质），或整窗 `backdrop: "sidebar"`；内容区实色 `background` | 整窗 `backdrop: "window"`（Mica）或 `"sidebar"`（Mica Alt）；标题区透明、内容用 `background`/`surface` 叠加 | 不透明 `sidebar`/`background`，靠亮度差和 hairline 分层 |
| 滚动条 | 移除全局主题，使用平台 overlay 指示器 | 移除全局主题，使用系统指示器 | 移除全局主题，使用 GTK 主题指示器 |
| 字体 | `system-ui` → SF Pro；必要时 `font-smoothing` 不做额外处理 | `system-ui` → Segoe UI Variable/Segoe UI；不写 YaHei 在拉丁字体前 | `system-ui` 若落到不合适家族，平台分支显式 `Cantarell`/`Noto Sans` |
| 圆角/高度/密度 | `platformTokens.macos` 在启动前写入 theme | `platformTokens.windows` | `platformTokens.linux` |
| 阴影 | 弹层柔和阴影 | 弹层轻阴影 + hairline | 弱阴影 + hairline |
| 动效 | 160ms ease-out，`motion-reduce` 关闭 | 150ms fast-out | 180ms ease-out，`motion-reduce` 关闭 |

这张表也是实现边界：每一行都落在 NSH 已支持的窗口属性、主题 token、class 或组件上，没有需要自造的平台私有代码。

### 3.4 三个代表页面在方案 A 下的样子

- **首页**：窗口顶部不再是一条独立 36px 条，而是侧栏贯通 + 页面标题区（18–20/600）与右上角图标按钮。九个信息卡改成无外框的「分组表面」：内容直接放在窗口底或一层 `surface` 上，组与组之间靠 12–16px 间距和一条极淡 hairline；卡头只剩单色图标 + 标题，没有 38px 彩色底板、没有标题下的长分隔线。模式选择变成平台分段控件（macOS joined、Windows 紧凑 ToggleButton 组、GNOME linked buttons），选中只做浅强调色底 + 强调色文字/图标，不再整块蓝填充和 1px 弹跳。
- **代理页**：去掉彩色 Chip 墙；延迟数字用中性文字 + 小圆点状态（成功/警告/错误色只点状出现），当前节点行用 `accent-soft` 高亮 + 左侧 2px 强调条或强调色图标。分组头吸顶沿用现有结构，但表面/边距变紧（行高 30–36），选中态是行背景提亮而非整行蓝底。开关/排序/测速按钮统一到平台控件 token。
- **设置页**：MUI 浮动标签下拉改成「左侧标签 + 右侧下拉按钮/菜单」的原生表单行（`SettingItem`）；输入框高度统一到平台控件高度，边框只保留底边或单个 hairline，焦点用 2px 强调环。每个设置分组是一块 `surface` 或直接平铺在窗口底上，用 12px 间距分组；主按钮只在每个分组最多一个，小尺寸/次操作全部走中性按钮。弹窗统一成平台标题/内容/操作结构，圆角走 `radius-surface`。

## 4. 候选方案

### 方案 A（推荐）：一套简约中性设计 + 平台自适应外壳与控件

- **是什么**：共用一套中性/暗色优先 token 与组件状态规则；平台差异集中在 `platform()` 选出的数值表（字体解析、圆角、高度、间距、标题栏高度、阴影）和少量外壳分支（macOS 侧栏材质、Windows Mica、Linux 实色）。控件是同一批组件，只换 token，不维护三份实现。
- **三页效果**：见 §3.4。整体观感是「macOS/Windows/GNOME 上的一个安静的桌面工具」，而不是某个平台的克隆。
- **适合什么时候选**：既想摆脱 MUI 网页感，又不想维护三套产品外观；愿意接受平台之间有克制的差异（标题栏/材质/密度），但不要求每个控件都是系统控件克隆。
- **改动范围**：`theme.json`、`app/src/theme.ts`、新增 `app/src/platform.ts`；`app/App.tsx`（窗口属性）、`app/src/Shell.tsx`、`titlebar/TitleBar.tsx`、`sidebar/Sidebar.tsx`；组件 `Card/PageHeader/SettingItem/ToggleSwitch/FieldSelect/IconButton/ModeButton/Chip/TypeBadge/StatTile` 与四五个对话框；页面 `Home/Settings/Proxies/Profiles/Rules/Connections/RoutePage` 的 class 迁移。**不需要 Rust/NSH 改动**，`nsh.json` 只需确认默认 `titleBar.height` 与窗口属性。
- **估时**：9–12 人日（Linux + web 可验收部分）；三平台实机校准另计 2–4 人日。
- **风险**：中。class 迁移面较广，容易漏掉硬编码颜色/圆角；macOS/Windows 的材质与字体需实机；平台 token 若在首帧之后才应用会出现跳变（必须启动前完成）。
- **可逆性**：高。只改 TSX/`theme.json`，不碰协议/数据/Rust；每批可单独 revert；旧视觉 token 可保留一版做对照。

### 方案 B：三套平台皮肤（每个平台一套独立 token + 控件变体）

- **是什么**：macOS 完全按 HIG、Windows 完全按 Fluent、Linux 完全按 Adwaita，各自定义颜色、圆角、密度、控件（如 Windows 用 Fluent ToggleSwitch/ComboBox，GNOME 用 Adwaita 风格 header/dropdown），甚至布局密度也分别调。
- **三页效果**：在 macOS 上像系统设置/原生工具，在 Windows 上像 WinUI 应用，在 Linux 上像 GNOME 应用；三者放在一起不再像同一个产品。
- **改动范围**：在 A 之上，每个平台各有一套组件 class/变体分支和页面样式，至少 2–3 倍的组件文件和页面分支；仍不需要 Rust，但维护成本高。
- **估时**：16–22 人日，且必须有三个平台真机才能收敛。
- **风险**：高。三套视觉漂移、回归面大、每加一个控件要写三遍；没有真机的两个平台几乎无法验收。
- **可逆性**：中。分支散在组件里，回退需要按平台拆。

### 方案 C：只换外壳（标题栏/字体/滚动条），不动页面布局与卡片

- **是什么**：只做系统窗口按钮/材质、`system-ui` 字体、原生滚动条和窗口尺寸 token；Home/Proxies/Settings 的卡片、浮动标签、大圆角、Chip、按钮全部不动。
- **三页效果**：窗口边框和文字立刻更像原生，但里面仍是原来的 MUI 仪表盘：大片白卡、彩色底板、蓝色填充、网页表单。能解决「窗口像网页」，解决不了「应用没有设计风格」。
- **改动范围**：`theme.json`、`Shell.tsx`、`TitleBar.tsx`、`App.tsx`，约 0.5 天；不需要 Rust。
- **估时**：3–4 人日（含截图与平台校准）。
- **风险**：低；但很可能被用户判定「还是 web app」，返工成本更高。
- **可逆性**：高。

### 对比与建议

| | A 中性设计 + 平台自适应 | B 三套平台皮肤 | C 只换外壳 |
|---|---|---|---|
| 解决「像 web」 | 是（外壳+控件+页面） | 是（最彻底） | 否（只解决外壳） |
| 保留统一产品气质 | 强 | 弱（三平台三套） | 强 |
| 维护成本 | 中 | 高 | 低 |
| 三平台验证要求 | 中（差异集中） | 高（每平台一套） | 低 |
| 估时 | 9–12 人日 | 16–22 人日 | 3–4 人日 |
| 推荐 | **推荐** | 仅在明确要做「平台原生克隆」时选 | 不满足目标，不建议单独做 |

推荐 A 的核心理由：用户要的是「看起来 native 且简约」，不是「在三个平台分别做成三个产品」。平台原生感来自窗口行为/材质、系统字体、平台控件比例和状态反馈，这些都能用一套组件 + 少量平台 token 达成；B 的成本和三平台验收风险不成比例，C 则解决不了主要症状。

## 5. 推荐方案 A 的落地计划

### 5.1 Token 层设计

**字体**：

- `theme.json` 的 `font-sans` 直接改为 `"system-ui, sans-serif"`，让 NSH 解析到当前平台 UI 字体；不再列 `Microsoft YaHei UI` 等具体家族，避免 Windows 拉丁字符落到雅黑。中文字形由系统字体级的 CJK fallback 负责。
- Linux 如原生截图显示 `system-ui` 落到不合适的字体，再在 `platform.ts` 的 Linux 分支显式用 `"Cantarell", "Noto Sans", system-ui, sans-serif`（按实机结果选，不预先猜）。`font-mono` 同理用系统等宽。
- 字号建议：macOS 正文 13/说明 11、Windows 正文 14/说明 12、Linux 正文 14/说明 12；标题最高 20/600，正文全部 400/500，不再用 `font-bold`。

**圆角、高度、密度（平台覆盖值，启动时在首帧前生效）**：

| token | macOS | Windows | Linux |
|---|---|---|---|
| `radius-control` | 6px | 4px | 6px |
| `radius-surface` | 10px | 8px | 12px |
| `control-height` | 28px | 32px | 34px |
| `row-height` | 30px | 32px | 36px |
| `page-padding` | 20px | 24px | 18px |
| `group-gap` | 12px | 12px | 12px |
| `titlebar-height` | 40px | 40px | 46px |
| `sidebar-width` | 208px | 212px | 208px |

其余间距固定为 4 的倍数（4/8/12/16/24），不再出现 58、38、36 这类逐处手写的魔法数。圆角在引用处写 `rounded-(--radius-control)` / `rounded-(--radius-surface)`（NSH 支持自定义数值 token 与 `rounded-(--name)` 写法，`docs/dev/styles.md:123-135`）。

**颜色（中性 + 单一强调，暗色优先）**：

| token | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `background` | `#F4F4F6` | `#111214` | 窗口/内容画布 |
| `sidebar` | `#ECECEF` | `#16171A` | 侧栏/标题区底 |
| `surface` | `#FFFFFF` | `#1B1C20` | 分组/输入/选中行的表面 |
| `surface-2` | `#F0F0F3` | `#23252A` | hover、次级填充、分段底 |
| `popover` | `#FFFFFF` | `#24262B` | 弹层/菜单 |
| `foreground` | `#1A1A1D` | `#F2F2F4` | 主文字 |
| `muted-foreground` | `#6E6E76` | `#A0A2AA` | 次级文字/占位符 |
| `separator` | `#00000014` | `#FFFFFF14` | 仅分隔线与弹层 hairline |
| `primary` | `#0A66D8` | `#4C9AFF` | 开关/选中/焦点/主操作 |
| `primary-foreground` | `#FFFFFF` | `#0A1220` | 强调色上的文字/图标 |
| `success` | `#1E8E3E` | `#5CCB7A` | 成功/低延迟点 |
| `warning` | `#B26A00` | `#E0A040` | 警告/中延迟点 |
| `destructive` | `#C5221F` | `#FF6B63` | 错误/高延迟点 |
| `secondary` | 中性灰 `#6E6E76` | 中性灰 `#A0A2AA` | 上传/次要数据，不再用橙色 |

约束：

- 不使用大面积 `bg-primary`；主色填充只允许每屏一个默认操作（若有）。模式选中、侧栏选中、开关轨道用 `primary`，选中行用 `primary/10–14` 的柔和底 + 强调色文字/图标。
- 暗色先按 `#111214` 设计并检查文字对比度（正文 ≥ 4.5:1，控件/大字 ≥ 3:1），再派生亮色；不再使用蓝紫偏移的 `#1E1F27`。
- 阴影只给浮层且按平台不同：macOS `0 8 24 rgba(0,0,0,.18)`，Windows `0 4 8 rgba(0,0,0,.14)` + hairline，Linux `0 2 6 rgba(0,0,0,.12)`；卡片/分组一律无阴影。
- 状态色只做小面积（圆点、文字、细条、图标），不做实心 Chip 背景。

**动效 token**：hover 120ms、press 80ms、page 160ms、popover 160ms，曲线用平台默认/近似 `cubic-bezier(0.2, 0, 0, 1)`；只在 opacity/颜色/translate 上用；`motion-reduce:` 全部设 0。切页只做 120–160ms 淡入/4px 位移，不做整页横滑（桌面侧栏切页不是移动端 push）。

**实现方式与首帧要求**：

- 新增 `app/src/platform.ts`：`platform()` 归一化成 `"macos" | "windows" | "linux" | "other"`，导出 `platformTokens` 与当前平台值。
- 在 `mount()` 之前（与 `App.tsx` 现有 `setColorScheme` 同一时机）同步调用 `setTheme()` 合并平台数值；保证第一次 commit 就使用最终圆角/字号/颜色，不允许出现「先按默认渲染、下一帧再变」的闪烁。若实测 `setTheme` 在首帧前无法生效，则把跨平台差异降到静态 `theme.json`（字体列表按首装家族排序），只保留纯布局分支并单独验证首帧。
- 窗口属性（`transparent`、`backdrop`、`titleBar.height`、`controlsOffset`）在 `<Window>` 上声明或在创建前设置，避免窗口显示后从实色跳成 Mica/vibrancy。Linux 不传 `backdrop`/`transparent`，避免无效属性和透明渲染副作用。
- 滚动条：删除 `Shell.tsx` 的全局 `Scrollbar.setTheme`，恢复平台指示器；如某个长表格需要一致交互，仅在该 `Scroll` 上局部设主题。

### 5.2 关键组件改造对照

| 组件/位置 | 现在 | 方案 A | 涉及文件 |
|---|---|---|---|
| 窗口栏 | 36px 独立空白条 + 实心背景 | 平台高度 + 系统窗口按钮 + 材质/分层；侧栏贯通；标题区只放必要操作 | `TitleBar.tsx`、`Shell.tsx`、`App.tsx` |
| 卡片 | 16px 圆角白卡、彩色 38px 图标底板、标题分隔线 | 无外框分组表面、单色 16/18px 图标、标题与内容用间距分隔 | `Card.tsx`、`Home.tsx`、各卡片页 |
| 开关 | 36px 轨道 + 白钮，复制两份 | 一个 `ToggleSwitch`：平台高度、`primary` 轨道、按下/禁用/焦点态，`Proxies.tsx` 复用 | `ToggleSwitch.tsx`、`Proxies.tsx` |
| 下拉 | MUI 浮动标签 + 40px 边框盒 | 左侧标签 + 平台高度 dropdown 按钮；弹层无重阴影，选中项用柔和强调底 | `FieldSelect.tsx`、`SettingsPage.tsx`、`HomeCardsDialog.tsx` |
| 分段/模式 | 大圆角填充块 + 竖直下划线 + 1px 弹跳 | 平台 segmented/linked toggle：浅底、选中强调色文字/图标；取消位移弹跳 | `ModeButton.tsx`、`ClashModeCard.tsx` |
| 按钮 | 24/28/32/40 混用，多处内联 | `control-height` 统一；primary/secondary/ghost/danger 四类；hover/press/focus 明确 | `IconButton.tsx`、`SettingsPage.tsx` 及复用组件 |
| Chip/徽标 | 六色实心/半透明胶囊 | 中性底 + 文字；状态只用小圆点/文字色；类型章用 `radius-control` 内小圆角 | `Chip.tsx`、`TypeBadge.tsx`、`Proxies.tsx` |
| 滚动条 | 全局 8px 圆角 web 滑块 | 平台默认；仅局部表格按需自绘 | `Shell.tsx` |
| 页面头/设置行 | 58px 页头、边框、16px 粗侧栏文字 | 平台紧凑页头；设置行 `row-height`、12px 分组、左侧标签右侧控件 | `PageHeader.tsx`、`SettingItem.tsx`、`SettingsPage.tsx` |

### 5.3 分批次计划（每批独立验收，均出亮/暗原生截图）

| 批次 | 内容与涉及文件 | 估时 | 验收标准（Definition of Done） |
|---|---|---|---|
| **B0 基线** | 新增 `platform.ts`；确定截图/对比流程；把当前亮/暗页留档作 before；确认三平台截图获取方式 | 0.5d | `platform()` 在三目标返回正确值；before 截图齐全；确认 `setTheme` 在首帧前生效的验证方法 |
| **B1 Token 层 + 外壳** | `theme.json`、`theme.ts` 换字体与中性色；`App.tsx` 窗口属性；`TitleBar.tsx`/`Shell.tsx`/`Sidebar.tsx` 做平台标题栏、全高侧栏、macOS sidebar 材质、Windows Mica、Linux 实色；删除全局滚动条覆盖；平台高度/间距 token | 1.5–2d | 冷启动慢放无实色→材质/高度跳变；macOS 红黄绿、Windows caption、Linux GTK 按钮位置正确；侧栏贯通不压按钮；原生滚动条恢复；亮/暗截图 6 张（Linux 必出，mac/Win 有真机则出） |
| **B2 控件层** | `ToggleSwitch`、`FieldSelect`、`IconButton`、`ModeButton`（改分段控件）、`Chip`、输入框/复选框类；抽 `Button`/`Input`/`Select` 基础样式，消除 `Proxies.tsx` 重复开关；覆盖 hover/pressed/focus-visible/disabled/checked 五态；`SettingsPage` 内联控件改用统一组件 | 2.5d | 所有交互控件高度等于平台 `control-height`；圆角等于 `radius-control`；五态在亮/暗均有截图或可点验；无浮动标签残留（除非用户特别要求保留）；无重复控件实现 |
| **B3 首页 + 设置页迁移** | `Card.tsx` 去彩色底板/标题分隔线，改分组表面；`PageHeader` 降密度；`Home.tsx` 各信息卡去掉外框/颜色噪声；`SettingsPage` 分组改平铺/表面与原生表单行；弹窗统一标题/内容/操作结构和 token 圆角 | 2–2.5d | 首页/设置亮暗截图；页面不再有大面积蓝块和彩色图标底板；主操作每屏 ≤1；Windows/macOS/Linux 密度 token 正确生效；与 before 对比说明变化 |
| **B4 代理/规则/连接/订阅迁移** | `Proxies.tsx` 行/分组头/当前节点高亮/延迟点；`RulesPage`、`ConnectionsPage`、`ProfilesPage` 的卡片、标签、按钮、表头；普通行去掉 `cursor-pointer` 误用；选中的行用柔和强调底而不是实心蓝 | 2.5–3d | 四个页面亮/暗截图；长列表滚动/吸顶不回归；颜色只出现在状态点、选中态、焦点和主操作；无硬编码 16px 卡片/自定义 Chip 彩底残留 |
| **B5 动效与收尾审计** | 统一 hover/press/focus、切页淡入、弹层进入、开关/分段滑动；`motion-reduce` 退化；全仓审计硬编码圆角/颜色/阴影/字号；删除过期 token/class 与旧组件分支；更新设计文档 | 1–1.5d | 录屏验证 hover/press/切页/弹层连贯；`motion-reduce` 下无动画；亮/暗三平台（或已有真机平台）截图终验；grep 审计无遗留 `rounded-2xl` 卡片、`#007AFF` 等旧值；`mise run test` 通过 |

**总计**：约 10–12 人日（不含 macOS/Windows 真机校准）。建议顺序就是 B0→B5，其中 B1 结束后可以先让用户看「只换外壳/token」的中间效果，再决定是否继续 B2–B4；但方案 A 的价值在 B2–B4，单独停在 B1 等于方案 C。

### 5.4 验收证据清单

每批交付必须附带以下证据，缺一项视为未验收：

1. 亮/暗两张原生截图（Linux 用 `mise run screenshot:native`；macOS/Windows 用各自真机原生渲染，不接受 web 截图或 CDP 改色模拟）；暗色至少一张来自应用内主题切换，而不是只改系统外观。
2. 受影响页面的 hover / pressed / focus-visible / disabled / selected 状态截图或录屏；静态截图无法证明的状态用短录屏。
3. 冷启动与主题切换的连拍/录屏，证明没有实色→材质、高度、字体或圆角的中间帧。
4. 1100×720 与 880×560 两个窗口尺寸；长列表再附一轮滚动/吸顶后的截图。
5. 文件级变更摘要（改了哪些组件/页面、是否触及 Rust/NSH、是否有未迁移的旧 class 遗留）与 `mise run test` 结果。
6. 未获得真机截图的平台明确标注「未验收」，不混入已完成清单。

### 5.5 验证与风险控制

- **Linux 原生**：每批用 `mise run screenshot:native` 出亮/暗截图；同时保留 `mise run screenshot`（web target）做快速回归。截图需覆盖 1100×720 默认窗口和 880×560 最小窗口，长列表页额外截滚动后状态。
- **macOS / Windows**：B1 的材质/标题栏/字体是实机强依赖。必须在各自真实桌面（至少 macOS 14+/Windows 11）截图才算完成；截图前用系统设置切一次亮/暗并切一次窗口失焦，确认材质退化和文字对比度。没有真机的平台只能标「代码完成、未验收」，不进入发布说明的「已完成」。
- **首帧/闪烁**：UI 验收增加冷启动录屏/连拍检查，重点看 (1) 背景是否先实色再变材质，(2) 标题栏高度是否先 36 再跳 40/46，(3) 字体/圆角是否先默认再 setTheme。任一出现即阻断该批。
- **可读性**：macOS 材质/Windows Mica 在浅色和深色下都可能让文字对比不足，所以所有正文必须放在不透明 `surface` 或足够实的窗口底上；材质只做窗口最底层背景。对比度用工具/脚本核算，不靠肉眼。
- **上游对照冲突**：`docs/design-spec.md` 记录的「对齐上游」是 v0.2.1 之前的视觉方向，B5 需更新该文档或加注「被 native-design-plan 取代」；不删除历史记录。
- **范围蔓延**：B1 不顺手改页面业务布局；B2 不新增功能控件；平台差异只进 `platform.ts`/token，不往每个页面散落 `platform() === ...`。若发现某平台需要完全不同的组件结构（例如 Windows 的 ComboBox 必须重写），先记录并在 B2 评审，不在批次中临时扩大范围。

### 5.6 三平台验收操作清单

**Linux（当前可执行）**：

1. `mise run screenshot` 先做 web target 快速回归，确认布局和文案没有退化。
2. `mise run screenshot:native` 在真实 GTK 宿主出图，覆盖首页/代理/设置三页的亮、暗版本。
3. 检查 GTK 窗口按钮是否按桌面 decoration layout 分布、侧栏是否避开按钮、header 高度是否为 46pt；切换系统暗色后重启，确认颜色与系统一致。
4. 检查 `Scrollbar.setTheme(null)` 后滚动条是否为平台指示器；长列表滚动/吸顶是否正常。

**macOS（需真机）**：

1. 在 macOS 14+ 真机启动，确认红黄绿位置和 hover 区不被侧栏 logo/按钮遮挡；全屏下标题栏按钮和高度正常。
2. 分别截取亮色/暗色、窗口聚焦/失焦四张图，检查 sidebar 材质和内容区对比度；材质退化时文字仍可读。
3. 切换系统 accent color（系统设置 → 外观），确认我们的固定蓝不会和系统强调色冲突到看不清选中态（当前不跟随系统 accent 是已知取舍）。
4. 冷启动录屏检查没有实色→vibrancy 的闪烁。

**Windows 11（需真机）**：

1. 在 Windows 11 真机启用 Mica/Mica Alt，确认标题区内容延伸、caption 按钮位置、hover 填充不越出窗口；最大化/还原后材质不丢。
2. 检查窗口失焦、省电模式、远程桌面下材质退化为实色时文字仍可读。
3. 检查 `system-ui` 中文 Windows 上拉丁字符为 Segoe UI，不被雅黑取代；中文正文行高正常。
4. 同 Linux 的键盘焦点/Tab 顺序与控件状态检查；附亮/暗截图。

## 6. 需要用户决定的问题（每项给推荐）

| 问题 | 推荐 | 影响范围 |
|---|---|---|
| Q1 窗口栏与材质 | 隐藏栏 + 系统按钮 + 平台材质/实色分层 | 外壳与整体第一印象，B1 |
| Q2 暗色默认 | 暗色优先设计，默认跟随系统 | 全部 token，B0–B1 |
| Q3 强调色 | 单一克制蓝，仅用于状态/主操作 | 全部着色与控件，B2–B4 |
| Q4 上游像素还原 | 正式放弃，只保留信息架构/功能 | 设计文档与页面布局，B3–B5 |
| Q5 三平台验收节奏 | Linux 先验收，mac/Win 真机补齐后才算完成 | 发布口径与批次排期 |

### Q1. 窗口栏形态与材质

- 选项：
  - **A（推荐）**：保留 `hidden` 标题栏，但做成平台一体化——macOS 全高侧栏 + 系统红黄绿（sidebar 材质）、Windows 11 内容延伸到标题区 + 系统 caption 按钮（Mica/Mica Alt）、Linux 46pt header + GTK 系统按钮（实色，无毛玻璃）。
  - **B**：改用 `titleBar.style: "default"` 完整系统标题栏；最保守、系统行为最标准，但多一条独立标题栏，macOS/Windows 不再有侧栏贯通的原生工具窗口效果，和简约一体化目标有距离。
  - **C**：保留 `hidden` 但全部实色、不启用任何系统材质（三平台完全一致）；最稳、无材质可读性和验收风险，但 macOS 会少掉最明显的原生特征。
- **推荐 A**，并把材质仅用于窗口底层；Linux 本来就只能实色。

### Q2. 暗色是否作为默认

- 选项：
  - **A（推荐）**：设计以暗色为基准（所有 token 先定暗色，再导出亮色），但默认仍 `system` 跟随系统；首次启动/新用户不强行切暗。
  - **B**：默认固定暗色（新安装 `theme_mode = "dark"`），用户可手动改亮/跟随。
  - **C**：默认跟随系统，且不做暗色优先设计（亮暗同时拍脑袋）；不推荐。
- **推荐 A**：满足「暗黑、克制」的设计导向，同时尊重桌面应用跟随系统外观的惯例；如果产品定位是深色工具，可改选 B，只需改默认值一处。

### Q3. 强调色

- 选项：
  - **A（推荐）**：单一「克制蓝」`#0A66D8`（亮）/`#4C9AFF`（暗），只做选中/开关/焦点/主操作，不做大面积填充和装饰。
  - **B**：中性单色强调（黑白灰 + 选中用亮度/描边/反色）；最克制、最不挑平台，但选中态辨识度和品牌感更弱。
  - **C**：跟随系统强调色（macOS 系统 accent、Windows accent color、GNOME accent）；最原生，但 **NSH 0.9 没有读取 API**，需要改 NSH 或写平台特判，超出本方案范围与估时。
- **推荐 A**；等 NSH 提供系统强调色 API 后再把 A 的 `primary` 换成系统值（token 结构不用改）。

### Q4. 是否正式放弃对上游的像素级还原

- 选项：
  - **A（推荐）**：放弃像素级还原，保留信息架构、功能、文案、图标识别与上游一致；视觉语言按本方案 A 重做。`docs/design-spec.md` 标记为历史/被取代。
  - **B**：保留上游布局和卡片结构，只做「换皮」（类似方案 C + 轻度颜色/圆角调整）；对上游差异最小，但达不到「不像 web app」。
  - **C**：保留上游还原作为可选主题，native 设计作为另一套主题并存；实现成本和测试矩阵翻倍，不推荐。
- **推荐 A**。用户当前反馈明确是「没有设计风格、像 web app」，像素级还原上游 MUI 正是这个观感的来源之一。

### Q5. 三平台验收节奏

- 选项：
  - **A（推荐）**：Linux 按 B0–B5 先完成并验收；macOS/Windows 的平台适配代码同一批写好，但必须等各自真机截图补齐后才标记该平台完成。没有真机时不能发布「三平台 native 完成」的结论。
  - **B**：等 macOS/Windows 真机/CI 都就绪再开始 B1，避免先合入未验收分支；整体启动更慢。
  - **C**：先做跨平台公共层（字体、颜色、圆角、控件、页面），把 macOS 材质/Windows Mica 等外壳差异推迟到有真机后的独立批次；风险最低但首轮看不到「最 native」的部分。
- **推荐 A**，前提是能在合理时间内拿到 macOS 与 Windows 真机（或可截图的 runner）。如果短期拿不到，改选 C，明确把三平台材质列为首轮之后的工作，而不是假装已完成。

## 7. 决策记录（2026-12-15，用户已确认）

- 方案：**A**（一套简约中性设计 + 平台自适应外壳与控件），按 B0→B5 一口气做完。
- 窗口栏：保留隐藏标题栏 + 系统窗口按钮，按平台做材质（macOS 半透明侧栏、Windows Mica、Linux 实色）。
- 默认主题：暗色优先设计，新安装默认跟随系统外观。
- 强调色：单一克制的蓝，只用于开关/选中/焦点/主操作。
- 对上游：放弃像素级还原，只保留信息架构与功能。
- 追加：**应用图标也换成强调色**，以便与上游区分；B1 内完成（macOS `.icns`、Windows `.ico`、Linux PNG 均从同一张源图生成）。
- 派发时机：等当前进行中的子代理（Windows 内核、切换延迟、样式统一、性能追查）完成后再派发本方案。
