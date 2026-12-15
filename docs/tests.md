# 测试页（P3 #6）

测试页把侧栏 `unlock` 路由的空态替换成真正的测试页：上半部分是当前组/全部节点的
延迟列表，下半部分是 `verge.yaml` 里 `test_list` 的网站连通性列表；页头右侧的
「全部测试」同时测所有节点和所有站点。规格见 `docs/p3-plan.md` §6。

## 文件

| 文件 | 内容 |
|---|---|
| `ext/clash-verge-native/src/api/test.rs` | 网站连通性探测（`test_delay`）与全组节点并发测速（`delay_nodes`）。 |
| `ext/clash-verge-native/src/api/mod.rs` | `NodeDelay` / `SiteTestResult` 两个跨到 TSX 的类型；`api/test.rs` 只在 native 目标编译。 |
| `ext/clash-verge-native/src/api/web.rs` | web 替身：签名相同；`test_delay` 返回带 `NO_CORE` 错误的结果，`delay_nodes` 拒绝。 |
| `ext/clash-verge-native/src/api/endpoints.rs` | `delay` 拆出 `latency_settings` / `measure` 供 `test.rs` 复用，`proxy_view` 拆出 `load_view`；不改原有语义。 |
| `app/src/pages/TestsPage.tsx` | 测试页：页头「全部测试」、节点延迟卡片（带代理组下拉）、网站连通性卡片。 |
| `app/src/pages/RoutePage.tsx` | `unlock` 路由指向 `TestsPage`，删掉 `ComingSoon` 与 `comingSoonKey`（全部路由都已建成）。 |
| `locales/shell.yml` | 新增 `shell.tests.{nodes,group,allNodes,testNode,coreNotRunningHint}`（15 语言）；删除 `shell.comingSoon.{title,unlock}`。 |

## 后端

### 全组测速

- `collect_targets` 从 `ProxyViewV1` 收集指定组（空串表示全部可见组）的唯一条目：跳过
  `hidden` 组/记录与嵌套组成员，按 `(provider, proxyName)` 去重；未知组名报错。
- `delay_nodes` 对每个目标并发调用 `endpoints::measure`，并发上限 8；provider 节点走
  `/providers/proxies/{provider}/{name}/healthcheck`，其余走 `/proxies/{name}/delay`，与
  上游 `unifiedDelayCheck` 的分派一致，也沿用 `verge.yaml` 的 `default_latency_test`
  / `default_latency_timeout`。
- 每个节点一行 `NodeDelay { name, proxyName, provider, delay, error }`；`delay == 0` 是
  mihomo 的超时语义，调用失败时 `error` 带失败句子、`delay` 为 0。顺序按视图里的节点顺序
  返回（`buffer_unordered` 之后按索引排回）。

### 网站连通性

- `test_delay(url)` 解析 http/https URL（默认端口 80/443，非法 URL / 非 http(s) 协议返回
  `error`），然后把所有请求都打向内核的混合端口 `127.0.0.1:<mixed-port>`：
  - HTTP：直接向混合端口发 `HEAD <绝对 URL> HTTP/1.1`；
  - HTTPS：先 `CONNECT host:port`，检查代理回 `200`，再做 TLS 握手，随后在 TLS 上发
    `HEAD <path> HTTP/1.1`。
- TLS 配置与上游 `utils/network.rs::build_webpki_rooted_tls_config` 相同：`rustls` 0.23 +
  `aws_lc_rs` provider + `webpki-roots` 1.0.12 静态根证书，不读系统 CA；因此本机 chroot /
    无证书环境里 HTTPS 也能工作。依赖版本与上游 `src-tauri/Cargo.toml` 一致，避免双份
    rustls/crypto provider。
- 整体 `tokio::time::timeout(10s)`（上游同值）；成功返回 `SiteTestResult { url, status,
    delayMs, error: "" }`，失败 `status = 0`、`error` 写原因，超时 `delayMs = 10000` 且
    `error = "timed out after 10s"`。与上游 `cmdTestDelay` 的 10000 哨兵不同，这里保留真实
    状态码与失败信息，页面才能显示「状态码/错误 + 耗时」。

### web 替身

`api/web.rs` 给同签名实现：`delay_nodes` 返回 `NO_CORE` 的 `Err`，`test_delay` 返回
`status: 0`、`error: NO_CORE` 的 `SiteTestResult`。web 截图目标下 `coreStatus()` 是
`notRunning`，测试页显示空态。

## 页面

- 进入页面轮询 `coreStatus()`（1 秒）；内核运行中才调 `proxyView()` 加载节点，切到运行态时
  重新加载一次。未运行时正文是 `Empty`（「内核未运行」+ 提示），页头「全部测试」仍可见但
  结果区不渲染。
- 节点卡片：`FieldSelect` 选「全部节点」或某个可见组；列表用 `List` 虚拟化，行显示名称、
  provider 名（有则显示）、延迟胶囊（`delayTone` 阈值配色：<250 success、250–399 primary、
  ≥400 warning、0/≥10000 error）和「测速」按钮。单节点测速调已有的 `mihomoDelay(proxyName,
  provider)`；结果按 `(provider, proxyName)` 记在页面内，选择组或轮询不会丢。
- 网站卡片：从 `Native.verge()` 的 `test_list` 读取 `{uid,name,url}`；缺失时用上游默认四项
  （Apple / GitHub / Google / YouTube，不写回 `verge.yaml`）；显式空数组显示空态。每行显示
  名称、URL、状态胶囊（HTTP 状态码，2xx/3xx success，其余 warning；失败按 `error` 区分
  Timeout/Error）、耗时（`N ms`）与单独「测试」按钮；错误原因另起一行显示。
- 页头「全部测试」：调 `delayNodes("")` 测全部可见组的节点，同时为每个站点并发调
  `testDelay(url)`；运行期间相关按钮禁用、行显示「测试中」。节点或站点单个失败不使整批失败；
  `delayNodes` 整体失败时顶部显示 `ErrorState`（可重试加载）。

## 验收

1. `cargo test`：
   - `api/test.rs`：URL 解析（默认/显式端口、非法 URL）、HTTP 状态行解析、静态根 TLS 配置
     可构建、`SiteTestResult` / `NodeDelay` 的 camelCase JSON 形状与 `ProxyDelay` 解析、
     `collect_targets` 去重/隐藏过滤/按组筛选。
   - `cargo test -- --ignored api::endpoints::live`（真内核；现在可与设置页 live 测试同进程串行跑，
     `install_for_tests` 会切换全局 store/manager）：原有全部端点断言之外，新增 `delay_nodes("Select")` 返回三个
     节点且 DIRECT 延迟 > 0，以及 `test_delay` 经混合端口访问本地 HTTP 200 服务返回
     `status == 200`、`delayMs` 在 1..10000 且 `error` 为空。
2. `nsh test`（`app/pages.test.tsx`）：
   - 页面渲染节点延迟（42）、站点列表（来自 `test_list`）、未测试态；点单节点「测速」调
     `mihomoDelay(name, "")` 并更新胶囊；点站点「测试」调 `testDelay(url)` 显示状态码与耗时；
     点「全部测试」调 `delayNodes("")` 与每个站点 `testDelay`，显示 11 / Timeout / 10000 ms。
   - `test_list` 缺省时显示默认四项；内核未运行时显示空态提示且不渲染节点卡片。
3. 截图：原生 GTK 真内核数据下 `.tmp/shots/design/p3-tests-{light,dark}.png`（1100×720，
   dark 用页面主题切换真实点击）；`mise run screenshot`（web）仍可编译出图。
