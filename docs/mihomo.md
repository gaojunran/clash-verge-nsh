# 内核 API 模块（P2-D）

P2 的第五步：让首页和代理页显示内核自己的数据。内核（`verge-mihomo`）是一个独立进程，
在 `<home>/verge-mihomo.sock` 上提供 mihomo 的 REST API 和 WebSocket；这个模块是它在
Rust 侧的客户端，TSX 只经过 `Native` 的 8 个函数。

规格见 `docs/p2-runtime.md` §1.5 与 §2 P2-D。本文只写实现里那些"看代码看不出来"的部分。

## 文件

| 文件 | 内容 |
|---|---|
| `mihomo/` | `tauri-plugin-mihomo` 0.7.1（commit `7e4fa86`）的 `mihomo.rs` / `models.rs` / `stream.rs` / `error.rs` 分叉，保留 GPL-3.0 头。改动只有三处：去掉 Tauri（`InvokeResponseBody`、`tauri::async_runtime`）、WebSocket 回调改成 `Fn(&str)`、`build_client` 不加载任何 CA（见下）。 |
| `api/mod.rs` | TSX 看到的类型（`ApiVersion` / `ApiConfigs` / `Traffic`）与两套实现的 `cfg` 分派。 |
| `api/endpoints.rs` | 一次请求一个函数：`version` / `configs` / `proxy_view` / `rules` / `delay` / `select` / `patch_config`。 |
| `api/view.rs` | `GET /proxies` + `GET /providers/proxies` 组装成上游的 `clash_verge_proxy_view::ProxyViewV1`，从 `src-tauri/src/feat/proxy_view.rs:14` 与 `feat/proxy_view/groups.rs` 抄来：同名节点归属哪个 provider、组的顺序、`use` 的作用域都在那里判断，重写一遍会让两个客户端对同一个内核显示不同的列表。 |
| `api/streams.rs` | 两条推送流：流量（`ws /traffic`）与连接数（`ws /connections`），写进 `Signal`。 |
| `api/web.rs` | web target 的替身：签名相同，返回空数据或"没有 socket"的一句话，页面因此仍能渲染骨架（`docs/p2-runtime.md` R1）。 |

`lib.rs` 里只有一行一个的委托：`mihomo_version` / `mihomo_configs` / `proxy_view` /
`mihomo_rules` / `mihomo_delay` / `mihomo_select` / `mihomo_patch_config` / `traffic` /
`connections_count`。

## 为什么客户端不加载 CA

`reqwest` 的 TLS 配置在 `Client::build()` 里就构建，没有系统 CA 的机器（最小容器、chroot、
两个截图脚本跑的那个 prefix）会以 `No CA certificates were loaded from the system` 失败。
这个客户端只走明文 HTTP 的 unix socket，所以它诚实的配置是一个信任锚都不装：
`tls_certs_only(empty())`（与 `core/ready.rs` 同一个理由，见 `docs/core.md` C0）。

## 两条流：为什么中间要过一个 channel

`Signal` 是引擎线程的（`Rc<RefCell>`），WebSocket 的读端是 tokio 任务。所以读端只把帧丢进
`mpsc`，由本模块的 `async fn`（在引擎线程上跑）写 signal。这是唯一一次跨线程，写 signal 的
永远是引擎线程。

页面侧只调一次、拿一个 `Accessor`：

```tsx
const traffic = await Native.traffic();
const connections = await Native.connectionsCount();
// …
<Text>{byteRate(traffic().down)}</Text>
```

写一次只更新读到它的那一个文本节点，不重绘页面。流断了（内核重启、退出）就每秒重连一次。

## 验收

1. `cargo test`（默认全绿）：`src/mihomo/models.rs` 用 `tests/fixtures/*.json` 解析真实内核的
   `/proxies`、`/providers/proxies`、`/connections`，断言 `history[].delay`、`providers[].vehicleType`、
   连接的 `metadata` / `chains` / `rule` 等字段；`src/api/view.rs` 断言组顺序与 provider 作用域。
   夹具由 `scripts/mihomo-fixtures.sh` 从本机的内核现场拍下来（内核在 `.tmp/core/verge-mihomo`，
   不进仓库）。
2. `cargo test -- --ignored live`：起一个真内核（自己的 home 在 `.tmp/api-live`），把页面会调的
   每个函数都走一遍并断言内核真的变了——`PATCH /configs` 改模式、`PUT /proxies/Select` 之后
   重新读到 `now` 变了、`GET /proxies/DIRECT/delay` 量到本机页面、`ws /traffic` 收到并解析一帧。
3. `nsh test`：`app/pages.test.tsx` 用 `modules` 替身跑首页与代理页——内核没起时卡片显示"没有
   内核"而不是假数字、有数据时五张卡各自显示什么、按"全局"发出的 `patchConfig` 恰好是
   `{"mode":"global"}`、代理页点一个节点发出 `mihomoSelect(group, node)`。
4. 人工 + 截图：`mise run screenshot:native`（真实内核在 app 的 socket 上），以及用 XTest
   点代理页的节点后用 `curl --unix-socket <home>/verge-mihomo.sock http://localhost/proxies/Select`
   看 `now` 已改。`mise run screenshot`（web target）必须仍然可编译、可出图。

## 与规格的偏差

- **没有 `GET /connections`**：规格列了它，但 P2-D 的两个页面都用不到它（连接数走 ws，`/traffic`
  自带总量），连接页是 P3。不写没有调用者的表面。
- **`delay` 多一个 `provider` 参数**：内核只在自己的 `/proxies/{name}/delay` 上量内核自有的节点，
  provider 里的节点要走 `/providers/proxies/{provider}/{name}/healthcheck`（404 实测），上游的
  `unifiedDelayCheck` 也是这么分的。
- **流量速率可能是 0**：本机内核（v1.19.35）对 `ws /traffic` 一直回 `{"up":0,"down":0,…}`（直接读
  socket 确认过），总量照常在涨。所以卡片同时显示"下载量/上传量"两个累计值。
