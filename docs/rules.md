# 规则页

规则页（`app/src/pages/RulesPage.tsx`）展示运行中内核当前生效的规则，对应上游
`src/pages/rules.tsx` 与 `src/components/rule/rule-item.tsx`（rev `56cae8e9`）。

## 数据与交互

- 数据：页面挂载时调用 `Native.mihomoRules()`，即 `ext/clash-verge-native` 的
  `api::rules()`（`GET /rules`，`models::Rules`）。一次 `JSON.parse` 后转成带行号的
  行数组存进 signal；搜索只过滤这份数组，不会重复解析或请求内核。
- 过滤：输入框做不区分大小写的 `payload` 子串过滤，规则本身仍是内核返回的完整列表；
  清空搜索恢复全部行。
- 列表：使用 NSH 的 `List`（原生虚拟化），行高估计 52，规则数很大时只创建屏幕附近的
  行。每行按上游列：行号（过滤前的位置 + 1）、`payload`（空值显示 `-`，内容可选中）、
  `TypeBadge` 类型章、目标 `proxy`。`proxy` 颜色沿用上游 `parseColor`：`REJECT` /
  `REJECT-DROP` 为错误色，`DIRECT` 为主文字色，其余按字符码求和取
  `primary/secondary/info/warning/success` 循环。
- 状态：首屏 `Loading`；请求失败或内核未运行时显示 `ErrorState`（标题复用
  `proxies.page.empty.coreUnavailable.title`，带重试按钮）；无规则显示
  `shell.rules.empty`，搜索无结果显示 `shell.rules.noMatch`。web target 没有内核 socket，
  `api::rules()` 的同签名替身返回错误，页面显示错误态而不是崩溃。

## 规则提供者面板（P6）

- 页头按钮：仅当 `Native.ruleProviders()` 返回至少一个提供者时显示（对齐上游
  `provider-button.tsx` 在无提供者时返回 `null`）。按钮文案复用 `rules.page.provider.trigger`。
- 数据：页面加载时并行调用 `Native.ruleProviders()`，即 `api::rule_providers()`
  （`GET /providers/rules`，`models::RuleProviders`），序列化成 JSON 后由 TSX 按名称排序；
  读取失败只隐藏按钮，不影响规则列表。
- 对话框：列出每个提供者的 `name`、`ruleCount`、`type`、`vehicleType`、`updatedAt`
  （本地时间 `YYYY-MM-DD HH:mm:ss`）。每行一个「更新」按钮调用
  `Native.updateRuleProvider(name)`（`PUT /providers/rules/{name}`），成功后重新读取
  `ruleProviders()` 与 `mihomoRules()`，使 `updatedAt` 与规则数刷新；失败信息显示在对话框内。
  web target 的两个函数在 `api/web.rs` 有同签名替身，返回没有 socket 的错误。
- 夹具：`ext/clash-verge-native/tests/fixtures/rule-providers.json` 由
  `scripts/mihomo-fixtures.sh` 从真实内核抓取（file + HTTP 两种提供者），`models.rs` 的测试
  断言 behavior/format/type/vehicleType/ruleCount/updatedAt 全部按真实字段解析。

## i18n

页面标题用上游 `rules.page.title`；搜索框与两种空态文案在 `locales/shell.yml` 的
`shell.rules.search`、`shell.rules.empty`、`shell.rules.noMatch`（15 种语言）。
提供者面板的字段标签和状态在 `shell.rules.provider.{type,vehicle,ruleCount,updating,none}`
（15 种语言）。原先的 `shell.comingSoon.rules` 已随页面接入删除。

## 验收

- `nsh test`：`app/pages.test.tsx` 的规则页测试覆盖 3 条规则渲染与行号 1..3、
  大小写不敏感过滤、无匹配空态、请求失败后的错误态与重试、空规则列表，以及提供者对话框
  列出 name/type/vehicle/ruleCount/updatedAt、点击更新调用 `updateRuleProvider` 后刷新时间戳与规则数。
- `cargo test`：`models.rs` 用真实 `rule-providers.json` 快照解析 RuleProviders。
- 真内核 curl：`GET /providers/rules` 取 `updatedAt`，`PUT /providers/rules/p6-http` 返回 204 后
  再取，`updatedAt` 从 `2026-12-15T13:14:40.116596708+08:00` 变为
  `2026-12-15T13:14:41.395598001+08:00`，`ruleCount` 与 `vehicleType: HTTP` 不变。
- 截图：`.tmp/shots/p6/rules-providers-light.png`、`rules-providers-dark.png`（1100×720，
  GTK 原生窗口 + 真实内核，dark 由侧栏主题按钮真实切换）。web target 仍能编译并显示
  内核不可用错误态。
- 旧的 P3 规则页截图：`.tmp/shots/design/p3-rules-light.png`、`p3-rules-dark.png`。
