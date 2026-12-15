# 大订阅性能（P7）

复现入口：`mise run big-profile`（`node scripts/big-profile.mjs`）在 `.tmp/big-profile.yaml`
生成 3000 个节点（`Node-0001`…`Node-3000`）和 `Select` 组的 profile，不提交大文件。

## 环境

- 原生 GTK 宿主（`nsh run --target linux`，隔离 noble chroot，`:87` Xvfb，`GSK_RENDERER=cairo`）
- 真实内核 `verge-mihomo v1.19.35`（经 `NSH_CLASH_CORE`），一个 3000 节点的 `Select` 组
- debug 构建（未 `--release`），计时用 `requestAnimationFrame` + `performance.now()` 的首帧日志；
  滚动用 XTest 每 16 ms 一格滚轮 120 次，读数取自 `NSH_FPS=1` 面板
- 首帧日志由 `Proxies.tsx` / `TestsPage.tsx` 各打印一次：`[perf] … first frame: 3006 records,
  1055555 bytes, fetch …, parse …, … ms after mount`（3006 = 3000 节点 + 内置/组记录）

## 测得数字

| 指标 | 优化前 | 优化后 |
|---|---|---|
| 代理页首帧（mount → 首个 rAF） | 370.6 / 371.9 ms | 131.4–176.6 ms |
| 代理页 `proxyView()` 返回（fetch） | 318.9–329.3 ms | 111.9–156.6 ms |
| 代理页 JSON.parse | 15.1–17.0 ms | 10.2 ms |
| 测试页首帧 | 343.7 ms | 154.4 ms |
| 测试页 fetch / parse | 312.9 / 15.4 ms | 137.4 / 8.5 ms |
| Rust `proxyView` 分解（真内核直测） | `/proxies` 106–120 ms，`/providers/proxies` 197–220 ms，组装 25 ms，序列化 51–53 ms | `/proxies` 54–55 ms，`/providers/proxies` 80 ms，组装 13 ms，序列化 30–41 ms |
| 代理页滚动（展开 3000 行） | 60 fps，frame 4.22 ms，p95 5.70 ms | 59 fps，frame 3.38 ms，p95 4.11 ms |
| 测试页滚动 | — | 55 fps，frame 2.28 ms，p95 3.41 ms |

## 瓶颈与修复

1. **Rust 解析了视图不需要的字段（主要瓶颈）**。`mihomo::models::Proxy` / `ProxyProvider` 来自
   上游插件，带 `#[serde(flatten)] extra: HashMap<String, Value>`；serde 遇到 flatten 会把每个对象
   缓冲成 `Content` 再转字段，3000 个节点时占了大半解析时间。`api/view.rs` 现在用只读所需字段的
   轻量 `ViewProxies` / `ViewProxy` / `ViewProviders`，未知字段直接忽略；`ViewProvider` 手写
   `Deserialize`，遇到 `vehicleType: Compatible` 时用 `IgnoredAny` 跳过内核重复列出的全部组成员，
   不再为随后就丢弃的 6000 份代理建结构。探测显示 `proxyView()` 总耗时从 ~323 ms 降到 ~127 ms
   （debug）。
2. **列表/派生值重复计算**。`Proxies.tsx` 的 `listItems()` 与 `headerIndices()` 原来各自遍历
   全量数据（`headerIndices` 再调一次 `listItems`），且每次无关信号变化都重算；改为 `computed`
   缓存，`resolvedChain` 同样缓存。`TestsPage.tsx` 的 `collectNodeRows` 原来对 3000 行逐行
   `testing.includes(key)`（O(n²)）并每次无关信号重算；改为 `Set` + `computed`。
3. **首页每 2 秒无条件 `JSON.parse(proxyView)`**。`Home.tsx` 现在与代理页一样保留上一次原始串，
   相同就跳过解析和 `view.set`。代理页 2 秒轮询原本已比较原始串，不会重建列表。
4. 列表本身走 NSH 原生虚拟化 `List`（`estimatedItemSize` 已设）；滚动期间 `header`/`rows`
   构建只在数据变化时发生，实测帧率保持 55–60 fps。截图中保留 `NSH_FPS=1` 面板作为滚动读数证据
   （`.tmp/shots/perf/32-after-proxies-scrolled.png`、`34-after-tests-scrolled.png`）。

## 截图

- `.tmp/shots/design/big-subscription.png`：3000 节点展开的代理页（干净画面）；
  `big-subscription-scrolled.png` 为滚动到 `Node-0172` 后的画面。
- `.tmp/shots/design/chain-persist-light.png` / `chain-persist-dark.png`：
  链重启验证；dark 用侧栏主题按钮真实切换。

## 复现步骤

```sh
mise run big-profile                     # 生成 .tmp/big-profile.yaml
# 用该 body 作为 local profile（Merge 用默认模板），按需预渲染 clash-verge.yaml，
# 启动原生 GTK 宿主并点 Settings → Start 启动内核，再打开 Proxies 展开 Select 滚动。
# 日志里搜索 [perf]；滚动时看右上角 NSH_FPS 面板（设 NSH_FPS=1）。
```

## 路由切换延迟（P12）

用户在 Windows 点击侧栏「设置」/「首页」后要等一小会才切到对应面板。在 Linux 原生 GTK 宿主
（debug 构建 + 3000 节点 profile + 真实 `verge-mihomo`）上复现并量化：

- 内部计时：临时在 Shell 的 `onSelect` 记录 `route.set` 同步耗时、双击后首个 rAF、800 ms 内
  相邻 rAF 间隔（>25 ms 记一次卡顿）；页面内记录各 `Native.*` 同步调用耗时和 `proxyView` 解析耗时。
- 外部计时：XTest 点击侧栏坐标，Python/Xlib 以 3–5 ms 轮询 XGetImage 截取内容区，测「点击到画面
  首次变化」和「点击到画面稳定」。

### 根因与逐个假设验证

| 假设 | 实验/实测 | 结论 |
|---|---|---|
| 页面挂载的同步 `Native.*` 读磁盘 YAML 阻塞引擎 | Linux 上 `verge()/appInfo()/clashConfig()/corePath()/systemInfo()/profileSummary()` 均在 store 缓存里，单次 0.0–0.2 ms；设置页挂载全部同步读合计 <1 ms，路由 `route.set` 同步耗时 5.6–7.1 ms，首帧 21.8–29.2 ms（冷启动首帧 95.4 ms） | 不是 Linux 首帧的主要来源，但它们在 Windows 上可能触碰文件/首次解包 bundled core，且同步接口会把这类 IO 留在引擎线程；改为异步 loaders |
| 设置页一次读多份配置 | 设置页并行挂载 5 个卡片，5 个同步读取合计约 0.5–1 ms | 改为 `Promise.all` 的异步 loaders，首帧先画骨架 |
| 首页同时发多个请求且串行等待 | `mihomoVersion/mihomoConfigs/proxyView` 原本已是 `Promise.all`；`profileSummary/verge/appInfo/corePath/systemInfo` 原本在 mount 同步读 | 首页保留并发，但把配置读取与 proxyView 加载都推迟到首帧后 |
| 首页 `proxyView` 大串与 Rust 组装 | 3000 节点时 `proxyView()` 返回 1,055,554 字节，load 在点击后约 120 ms 返回；Rust 在引擎线程做视图组装 + JSON 序列化（debug 约 44 ms），JS `JSON.parse` 10–21 ms；点击后 119–129 ms 处出现 56.4–63.4 ms 的帧间隔 | 真正造成切换/首屏后卡顿的 CPU 来源；Rust 组装与序列化移到 `nsh_core::element::blocking`，帧间隔降到 25.7–32.9 ms（剩余为 JS 解析 10 ms 与首页渲染约 15 ms） |
| `List` 一次性渲染大量子项 / Shell 路由 signal 整树重渲染 | 首页 `CurrentProxyCard` 只更新组与节点选择器；路由 `route.set` 同步 4.6–5.5 ms，首帧 17.9–20.6 ms，未出现整树重渲染阻塞 | 非主要瓶颈；通过首帧后再填数据避免首屏渲染叠加 |

### 修复

1. Rust `Native` 新增异步加载入口（`loadVerge/loadAppInfo/loadClashConfig/loadCorePath/loadSystemInfo/loadProfileSummary/loadSystemLanguage`），
   native 走 `nsh_core::element::blocking`，wasm 同签名直通，保持 web target 可编译。
2. `api/view.rs` 的视图组装与 `api/endpoints.rs` 的 JSON 序列化移到 `blocking`；`core::path()` 改为不触发
   bundled core 解包的 `binary::locate`；`core::version()` 的解析与探测、`serviceStatus` 的 Windows SCM/
   文件探测、`ipInfo`/更新客户端构建也移出引擎线程。
3. 设置页挂载只渲染骨架，`setTimeout(0)` 后用 `Promise.all` 并行取 5 份数据再渲染各卡片；卡片的
   `verge/clash/corePath/systemLanguage` 改由 props 传入，不再各自同步读。
4. 首页挂载先画页面框架和已有卡片；`profile/network/clashinfo/systeminfo` 依赖异步数据、加载完成后
   再挂载；`UpdateCard` 的更新检查推迟到首帧后；`SystemInfoCard` 轮询走异步 loader。

### 前后数字

| 指标（Linux 原生 GTK，debug，3000 节点） | 优化前 | 优化后 |
|---|---|---|
| 外部点击 → 画面首次变化（设置页） | 46.1 / 30.2 ms | 23.6 / 25.5 ms |
| 外部点击 → 画面首次变化（首页） | 27.2 / 25.3 ms | 24.8 / 25.5 ms |
| 外部点击 → 画面稳定（设置页） | 67.5 / 30.2 ms | 48.0 / 25.5 ms |
| 外部点击 → 画面稳定（首页） | 277.6 / 770.9 ms | 289.1 / 282.6 ms |
| rAF 点击 → 新页面首帧（设置页） | 21.8–29.2 ms（冷启动首轮 95.4） | 20.3–25.5 ms |
| rAF 点击 → 新页面首帧（首页） | 17.9–20.6 ms | 20.3–25.5 ms（负载下有 37.4/51.8） |
| 点击同步 `route.set`（设置/首页） | 5.6–7.1 / 4.6–5.5 ms | 3.5–5.6 / 3.0–5.5 ms |
| 首页点击后 >25 ms 帧间隔 | 56.4–63.4 ms | 25.7–32.9 ms（个别采样 46.5） |

全部采样点击到新页面首帧 < 100 ms。外部计时含 X11 截屏轮询开销（3–6 ms/次）与机器负载波动，
以同机同脚本的对照为准。

回归测试：`app/pages.test.tsx` 新增「switching to settings and home reads page data through the async
loaders, not the sync readers」，让同步 readers 返回独有的误导值、异步 loaders 返回正常值，断言设置页/
首页显示的是异步数据且切换时调用了对应 loaders；若回退到同步读取则卡片内容断言失败。

截图：`.tmp/shots/p12/settings-light.png`、`settings-dark.png`（真实点击侧栏深色按钮切换）、
`home-light.png`（1100×720）。
