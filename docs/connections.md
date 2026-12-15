# 连接页

连接页（`app/src/pages/ConnectionsPage.tsx`）展示运行中内核推送的实时连接，并完成 P6 对齐上游
`src/pages/connections.tsx` / `src/components/connection/connection-table.tsx` 的交互。

## 数据与刷新

- 数据仍来自 `Native.connections()`（`ws /connections` 的 `Signal<ConnectionsSnapshot>`，见
  `docs/mihomo.md`），速率在 Rust 引擎线程按连续帧差分计算；页面只绘制快照。
- 搜索框按 `host` / `rule` / `chains` 做不区分大小写的子串过滤。
- 暂停/继续（页头按钮）：暂停时保存当前快照并返回冻结视图，底层 WebSocket 与 Rust 侧
  Signal 继续接收新帧；继续时丢弃冻结快照，立即显示最新帧。暂停期间搜索栏右侧显示
  `shell.connections.paused` 提示章。

## 表格交互

- 列：`host`（含 `type(network)` 徽章和 process）、`download`、`upload`、`dlSpeed`、
  `ulSpeed`、`chains`、`rule`、`time`，宽度固定合计适配 1100×720 窗口。时间仍为
  `MM-DD HH:mm:ss`，流量列箭头/颜色沿用现有二级/主色区分。
- 排序：点击任意列头切换排序，规则与上游 `connection-table.tsx::toggleSorting` 一致——
  新列先升序（▲），再点降序（▼），第三次清除排序回到默认开始时间降序。流量/速率/时间按
  数值比较，文本列按 `localeCompare`。
- 列设置：页头眼睛按钮打开列对话框，每个列一个开关（至少保留一列可见）。可见性映射以
  JSON 存进 NSH `Storage`，键名沿用上游 `connection-table-visibility`（web 端底层是
  `localStorage`，原生端落在应用数据目录）。对话框的“重置为默认值”清空映射并清除排序。
- 行详情：点击行内容打开详情对话框，列出 host/type/process/source/destination/rule/chains/
  upload/download/time，并带“关闭连接”按钮调用 `Native.closeConnection(id)`；行尾关闭图标
  仍可直接关闭单条。详情与单条关闭互不触发（关闭按钮在行点击区之外）。

## i18n

新增 `shell.connections.paused`、`shell.connections.detailTitle` 到 `locales/shell.yml`
（15 种语言齐全）；其余标签复用 `connections.components.*` 与 `shared.labels.*` 既有键。

## 验收

- `nsh test`：`app/pages.test.tsx` 覆盖列头排序切换、列隐藏/持久化/重置、暂停冻结后恢复、
  行详情打开并用详情按钮关闭连接，以及既有过滤/空态/错误态。
- 截图：`.tmp/shots/p6/connections-sorted-light.png`、`connections-sorted-dark.png`
  （1100×720 GTK 原生窗口 + 真实内核 CONNECT 连接，按列头排序；dark 由侧栏主题按钮真实切换）。
