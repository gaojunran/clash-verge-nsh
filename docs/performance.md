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
