# 代理页工具栏与组头工具

代理页（`app/src/pages/Proxies.tsx`）在 P2 折叠分组的基础上补齐了上游
`proxies.tsx` / `proxy-group-tools.tsx` / `use-filter-sort.ts` 的工具栏与组头入口，
以及组图标渲染。规格见 `docs/design-spec.md` §4.2。

## 交互

- 页头下方工具栏：
  - 搜索框（`proxies-search`）：按代理组名或成员名做不区分大小写的子串过滤。组名命中时
    保留整组；只有成员命中时只保留命中的成员，并自动展开该组。无命中显示
    `shell.proxies.noMatch`。
  - 排序下拉（`proxies-sort`）：默认顺序、按延迟、按名称。延迟排序沿用上游
    `compareByDelay` 的分档：实测值升序，其后依次是 timeout（`0` 或 `>= 10000`）、
    error（`> 1e5`）、testing（`-2`）、未测（`< 0`）。
  - 显示隐藏组开关（`proxies-show-hidden`）：默认过滤 `hidden: true` 的组；打开后隐藏组
    也进入列表。隐藏节点始终不显示，与上游一致。
- 组头「测速全部」按钮（`delay-{组名}`）：调用 `Native.delayNodes(组名)`，由
  `ext/clash-verge-native/src/api/test.rs` 的 `collect_targets` / `delay_nodes` 对该组去重后的
  节点并发测速（provider 节点走健康检查端点），完成后重新拉取 `proxyView()`，延迟胶囊按
  阈值刷新：`< 250` success、`250–399` primary、`>= 400` warning、超时/错误 error。
- GLOBAL：全局模式下仍是扁平列表（无折叠头），与普通组共用页头的搜索与排序；其下的当前
  组仍按普通组头渲染。
- 组图标：读取 `verge.yaml` 的 `enable_group_icon`（缺省 `true`，与上游
  `proxy-render.tsx:58` 一致）。`ProxyViewV1` 的 `group.icon` 为 `http(s)` / `data:` 时直接
  作为图片地址，为原始 `<svg` 文本时转成 `data:image/svg+xml;charset=utf-8,<encodeURIComponent>`
  图片，渲染为 32×32、右距 12、圆角 6。没有图标或值为其他字符串时不渲染。

## 链式代理与 provider 对话框

- 页头「链式代理」进入链式模式（`Native.proxyChain()` 恢复已连接状态；Storage 保存 `proxy-chain-*`
  的节点/组选择）。点「连接」调 `Native.updateProxyChain(names)`：Rust 把 `dialer-proxy` 链写进
  `clash-verge.yaml`，同一次事务把链写入 `<home>/runtime.yaml` 的 `proxy_chain`，并热加载运行中的内核；
  「断开」/清空/关闭链式模式调 `updateProxyChain([])` 同时清掉两边。
- 重启后 `App.tsx` 根部 effect 调 `Native.replayProxyChain()`：读 `runtime.yaml`，即使
  `clash-verge.yaml` 里链丢失也重新写入 `dialer-proxy`；没有链时是空操作。代理页打开时用
  `Native.proxyChain()` 与 Storage 中链项比对，恢复「已连接（断开按钮）」状态。
- 代理 provider 对话框和规则 provider 对话框共用 `app/src/provider.ts` 的 `formatProviderTime()`；
  `Native.proxyProviders()` 与 `Native.ruleProviders()` 都返回排序后的结构体数组
  （`ProxyProviderInfo` / `RuleProviderInfo`），不再让 TSX 解析 `models::RuleProviders` 的原始 JSON。

## i18n

新增文案在 `locales/shell.yml` 的 `shell.proxies.{search,sort,showHidden,testAll,noMatch}`
（15 种语言齐全）；排序选项标题复用上游 `proxies.page.tooltips.sort*`。

## 验收

- `nsh test`（`app/pages.test.tsx`）：
  - 页头搜索按节点/组名过滤并自动展开命中组、无命中空态；排序在默认/延迟/名称间切换并
    改变行顺序；隐藏组开关往返；两组和一组无图标及 `enable_group_icon: false` 的图标
    显隐与 32×32 尺寸。
  - 组头「测速全部」调用 `delayNodes("Select")`，延迟数值与阈值配色随新结果变化
    （primary → success / warning / error）。
  - 全局模式 GLOBAL 扁平列表按页头排序与搜索过滤。
- `cargo test`：后端复用既有 `delay_nodes` 与 `ProxyViewV1`，无新增 Rust 代码；既有测试
  保持通过。
- `mise run screenshot`：web target 仍可编译出图。
- 原生 GTK 截图：`.tmp/shots/design/p3-proxytools-{light,dark}.png`（1100×720，真实内核 +
  本地测速目标；dark 用应用内主题按钮真实切换）。
