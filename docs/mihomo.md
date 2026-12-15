# 内核 API 模块（P2-D）

P2 的第五步：让首页和代理页显示内核自己的数据；P3 连接页接入了完整连接流与关闭操作。
内核（`verge-mihomo`）是一个独立进程，在 Unix socket 上提供 mihomo 的 REST API 和 WebSocket：
Linux 是 `<home>/verge-mihomo.sock`，macOS 是每个用户的临时目录
`<confstr(_CS_DARWIN_USER_TEMP_DIR)>/verge-mihomo.sock`（debug 构建为 `verge-mihomo-dev.sock`），
Windows 是每用户命名管道 `\\.\pipe\clash-verge-nsh-mihomo-<key>`（`<key>` 为当前用户 SID 的
SHA-256，取不到 SID 时回退 `pid-<pid>`）。macOS 的 `sockaddr_un.sun_path` 只有 104 字节，应用数据目录下的路径
在九字符用户名时就会超限，因此 socket 不放在 `<home>` 下（详见 `docs/core.md` 的“平台 socket 路径”与
“Windows 命名管道”）。
这个模块是它在 Rust 侧的客户端，TSX 只经过 `Native` 的函数。

规格见 `docs/p2-runtime.md` §1.5 与 §2 P2-D。本文只写实现里那些"看代码看不出来"的部分。

## 文件

| 文件 | 内容 |
|---|---|
| `mihomo/` | `tauri-plugin-mihomo` 0.7.1（commit `7e4fa86`）的 `mihomo.rs` / `models.rs` / `stream.rs` / `error.rs` 分叉，保留 GPL-3.0 头。改动只有三处：去掉 Tauri（`InvokeResponseBody`、`tauri::async_runtime`）、WebSocket 回调改成 `Fn(&str)`、`build_client` 不加载任何 CA（见下）。Windows 的 `build_client` 用 `reqwest::ClientBuilder::windows_named_pipe(path)`（hyper-util 本地管道传输），WebSocket 用 `tokio::net::windows::named_pipe`。 |
| `api/mod.rs` | TSX 看到的类型（`ApiVersion` / `ApiConfigs` / `Traffic` / `Memory` / `ConnectionRow` / `ConnectionsSnapshot` / `NodeDelay` / `SiteTestResult`）与两套实现的 `cfg` 分派。 |
| `api/endpoints.rs` | 一次请求一个函数：`version` / `configs` / `proxy_view` / `rules` / `rule_providers` / `update_rule_provider` / `delay` / `select` / `patch_config` / `close_connection` / `close_all_connections`；`load_view` 与 `measure`/`latency_settings` 供测试页复用。 |
| `api/test.rs` | 测试页后端（`docs/tests.md`）：经混合端口的网站连通性探测（静态 webpki 根 TLS）与按组/全部节点并发延迟测量。 |
| `api/view.rs` | `GET /proxies` + `GET /providers/proxies` 组装成上游的 `clash_verge_proxy_view::ProxyViewV1`，从 `src-tauri/src/feat/proxy_view.rs:14` 与 `feat/proxy_view/groups.rs` 抄来：同名节点归属哪个 provider、组的顺序、`use` 的作用域都在那里判断，重写一遍会让两个客户端对同一个内核显示不同的列表。 |
| `api/streams.rs` | 三条推送流：流量（`ws /traffic`）、内存（`ws /memory`）与连接（`ws /connections`，一条 socket 同时喂完整快照和连接数两个 `Signal`），写进 `Signal`。 |
| `api/web.rs` | web target 的替身：签名相同，返回空数据或"没有 socket"的一句话，页面因此仍能渲染骨架（`docs/p2-runtime.md` R1）。 |

`lib.rs` 里只有一行一个的委托：`mihomo_version` / `mihomo_configs` / `proxy_view` /
`mihomo_rules` / `mihomo_delay` / `delay_nodes` / `test_delay` / `mihomo_select` /
`mihomo_patch_config` / `rule_providers` / `update_rule_provider` / `traffic` / `memory` /
`connections_count` / `connections` / `close_connection` / `close_all_connections`。

## 为什么客户端不加载 CA

`reqwest` 的 TLS 配置在 `Client::build()` 里就构建，没有系统 CA 的机器（最小容器、chroot、
两个截图脚本跑的那个 prefix）会以 `No CA certificates were loaded from the system` 失败。
这个客户端只走明文 HTTP 的 unix socket / Windows 命名管道，所以它诚实的配置是一个信任锚都不装：
`tls_certs_only(empty())`（与 `core/ready.rs` 同一个理由，见 `docs/core.md` C0）。本地 IPC 也不带
secret：mihomo 的 `startUnix` 与 `startPipe` 都用空 secret 的路由（`hub/route/server.go`）。

## 三条流：为什么中间要过一个 channel

`Signal` 是引擎线程的（`Rc<RefCell>`），WebSocket 的读端是 tokio 任务。所以读端只把帧丢进
`mpsc`，由本模块的 `async fn`（在引擎线程上跑）写 signal。这是唯一一次跨线程，写 signal 的
永远是引擎线程。

页面侧只调一次、拿一个 `Accessor`：

```tsx
const traffic = await Native.traffic();
const connections = await Native.connectionsCount();
const snapshot = await Native.connections();
// …
<Text>{byteRate(traffic().down)}</Text>
```

写一次只更新读到它的那一个文本节点，不重绘页面。流断了（内核重启、退出）就每秒重连一次；
连接流断开时会把快照清空为 0/空列表并更新连接数，避免页面继续显示内核已经丢掉的连接。

### 连接流的帧与速率

- `connections()` 与 `connections_count()` 共用同一个 `ws /connections` 泵（`connections_signals`
  里的 `Once` 保证只开一条 socket），每帧同时写 `Signal<ConnectionsSnapshot>` 和 `Signal<u32>`。
- 每帧是完整连接列表；解析在 `nsh_core::element::blocking` 里做（共享 runtime 只有 2 个 worker，
  `docs/p2-runtime.md` §4 R7）。帧先经 `ConnectionsFrame`（要求存在 `connections` 键）再转成模型，
  因为分叉的 `models::Connections` 所有字段都有 `default`，错误对象 `{"message":"…"}` 会被它
  当成空列表从而清掉页面；`connections: null` 仍是合法的空列表。解析失败只跳过该帧，不改 Signal。
- 速率在 Rust 引擎侧算：同一 `id` 的 `Δupload / Δt`、`Δdownload / Δt`（`bytes/s`），Δt 是两帧
  到达的 `Instant` 差；新连接首帧速率为 0。行内的 host/process/network/type/source/destination/
  chains/rule 展示串也在 Rust 里按上游 `createConnectionRowView` 拼好，TSX 只格式化时间与字节。
- `closeConnection(id)` / `closeAllConnections()` 直接调 `DELETE /connections/{id}` 与
  `DELETE /connections`；mihomo 的连接 id 是 UUID（安全字符，路径无需再编码）。关闭后下一帧
  自然反映，页面不需要自己维护删除。
- 规则提供者（P6）：`ruleProviders()` 走 `GET /providers/rules`，把 `models::RuleProviders`
  原样序列化为 JSON；`updateRuleProvider(name)` 走 `PUT /providers/rules/{name}`（分叉客户端
  已有 `update_rule_provider`，30s 超时覆盖内核 20s 的拉取）。页面在更新后重新读两个接口，
  `updatedAt` 和规则数因此来自内核下一次回答，而不是本地猜测。
- 内核未运行时页面通过 `coreStatus()` 显示空态；Web 目标没有连接，替身返回空 `Signal`。

## 验收

1. `cargo test`（默认全绿）：`src/mihomo/models.rs` 用 `tests/fixtures/*.json` 解析真实内核的
   `/proxies`、`/providers/proxies`、`/connections`、`/providers/rules`，断言 `history[].delay`、
   `providers[].vehicleType`、规则提供者的 `behavior` / `format` / `type` / `vehicleType` /
   `ruleCount` / `updatedAt`、连接的 `metadata` / `chains` / `rule` 等字段；`src/api/streams.rs` 用 `connections.json` 验证行展示
   字段、两帧差分速率/新连接速率 0、非连接帧（错误对象/缺字段）被忽略；`src/api/view.rs` 断言组顺序
   与 provider 作用域。夹具由 `scripts/mihomo-fixtures.sh` 从本机的内核现场拍下来（内核在
   `.tmp/core/verge-mihomo`，不进仓库）。
2. `cargo test -- --ignored live`：起一个真内核（自己的 home 在 `.tmp/api-live`），把页面会调的
   每个函数都走一遍并断言内核真的变了——`PATCH /configs` 改模式、`PUT /proxies/Select` 之后
   重新读到 `now` 变了、`GET /proxies/DIRECT/delay` 量到本机页面、`ws /traffic` 与 `ws /memory`
   收到并解析一帧；通过混合端口建 `CONNECT` 隧道让内核登记连接，`ws /connections` 收到后
   `close_connection(id)` 从 `/connections` 与下一帧消失，两个隧道后 `close_all_connections()` 清空。
3. `nsh test`：`app/pages.test.tsx` 用 `modules` 替身跑首页、代理页与连接页——内核没起时卡片/
   连接页显示空态而不是假数字、连接页按 mock 快照渲染行并按 host/rule/chains 过滤、单条/全部关闭
   调用对应的 Native 函数、错误态显示 ErrorState。
4. 人工 + 截图：`mise run screenshot:native`（真实内核在 app 的 socket 上），以及用 XTest
   点代理页的节点后用 `curl --unix-socket <Paths::core_ipc()> http://localhost/proxies/Select`
   看 `now` 已改；连接页截图里能看到真实 CONNECT 连接行，`DELETE` 后 `/connections` 里该 id 消失。
   `mise run screenshot`（web target）必须仍然可编译、可出图。
5. 跨平台真实验证：`.github/workflows/macos-live.yml` 在 `macos-latest` 上设置 `NSH_BUNDLED_CORE=1`，
   下载对应架构的 mihomo 资产并缓存给 `build.rs` 内嵌，运行 `cargo test -- --ignored live`：
   `api::endpoints::live` 与 `store::apply::tests::patch_clash_live_changes_a_real_core` 经客户端访问
   `/version`、`/proxies`，`live_macos_sidecar_core_binds_a_sun_path_sized_socket` 断言解出的内嵌内核在
   104 字节旧路径上被 macOS 拒绝（stderr 有 `External controller unix listen error` / `bind:`），而在
   `Paths::core_ipc()` 的短路径上启动成功并被 client 访问 `GET /version`、`GET /proxies`，同时验证
   `update_socket_path` 跟随新路径。
6. 跨平台 Windows 验证：`.github/workflows/windows-live.yml` 在 `windows-latest` 上以
   `NSH_BUNDLED_CORE=1` 内嵌 `mihomo-windows-amd64-v2-v1.19.35.zip` 并运行
   `cargo test -- --ignored live`：除 `api::endpoints::live` 与 `store::apply::tests::patch_clash_live_changes_a_real_core`
   外，`live_windows_sidecar_core_serves_its_named_pipe_from_a_spaced_path` 验证
   `C:\Program Files\Clash Verge\data` 下解出的 `verge-mihomo.exe` 经命名管道应答 `/version`、`/proxies`，
   `live_windows_start_core_on_launch_serves_the_app_clients` 验证 `%TEMP%\Clash Verge 测试\data`
   （空格 + 中文）的启动路径（`render::generate()` → `core::start()` → 应用 client）。

## 与规格的偏差

- **没有 `GET /connections` 的 `Native` 函数**：规格列了它，但连接页只读 `ws /connections`
  推送，关闭操作走两个 `DELETE`；没有调用者的拉取表面没有暴露（分叉客户端里的 `get_connections`
  仍在，live 测试与内核原生 API 用它核对关闭结果）。
- **`delay` 多一个 `provider` 参数**：内核只在自己的 `/proxies/{name}/delay` 上量内核自有的节点，
  provider 里的节点要走 `/providers/proxies/{provider}/{name}/healthcheck`（404 实测），上游的
  `unifiedDelayCheck` 也是这么分的。
- **流量速率可能是 0**：本机内核（v1.19.35）对 `ws /traffic` 一直回 `{"up":0,"down":0,…}`（直接读
  socket 确认过），总量照常在涨。所以卡片同时显示"下载量/上传量"两个累计值。
