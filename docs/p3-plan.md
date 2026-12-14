# P3 规划：订阅、规则、连接、设置、日志、测试与系统代理

本文是 P3 的只读规划（不包含代码改动）。上游基线是
`ext/clash-verge-native/Cargo.toml` 锁定的 `clash-verge-rev` rev
`56cae8e98621e87ea6c37953521162d9b1414790`（`~/Projects/clash-verge-rev`）；
Tauri 插件 fork 来自 `tauri-plugin-mihomo` 0.7.1（commit `7e4fa86`，入口
`ext/clash-verge-native/src/mihomo/`）。本仓库已有：P1 外壳、P2 运行时
（`store/`、`core/`、`render/`、`api/`）与设计三批（`docs/design-spec.md`）。

## 0. 总表

| # | 增量 | 依赖 | 风险 | 人时 | 建议顺序 |
|---|---|---|---|---|---|
| 1 | 订阅导入 / 更新 / 切换 | P2 `store/profiles.rs`、`render/`、`core::reload`；`clash-verge-subscription`（已声明）；新增 `url` 直接依赖（见下） | **高**：跨文件事务 + 与 `render::generate_at` 的“先 reload”交互 + 下载客户端需要系统 CA | 12–18 | 1（先做，并抽出公共“配置生效管线”） |
| 2 | 规则页 | `Native.mihomoRules()` 已有；`models::Rules` 已有 | 低：纯展示 + 过滤；大数据量列表需虚拟化 | 3–5 | 2（可与 5 并行） |
| 3 | 连接页 | fork 的 `ws_connections` / `close_connection` / `close_all_connections`、`models::Connections`、`tests/fixtures/connections.json`；P2 的 `api/streams.rs` | **中高**：每秒全量帧解析、与现有连接数流共用 socket、差距值（速率）要自己算 | 8–12 | 4（可并行） |
| 4 | 设置页 Clash 配置可编辑（已完成 2026-12-14） | 与 #1 共用“配置生效管线”；`store/clash.rs` 目前**没有** `patch_config` / `save_config`；渲染器 `merge_default_config` 的键白名单 | 中：两处保存（`config.yaml` + `verge.yaml` 的 `enable_external_controller`）、键不同则热载/重启语义不同 | 5–8 | 3（等公共管线落地后） |
| 5 | 结构化日志与级别过滤 | P2 `core/logs.rs`（stdout 逐行入 ring/文件）、真实 logrus 行（`.tmp/mihomo-fixtures/core.log`） | 低中：logrus 引号/转义解析、日志量、分类规则要对真实样例 | 5–8 | 2（可与 2 并行） |
| 6 | 测试页：全部组测速 + 网站连通性 | `mihomoDelay` / `api::delay` 已有；`IVerge::test_list` 已有；新增 rustls/tokio-rustls/webpki-roots 直接依赖 | 中：TLS 握手计时、代理条件（系统代理在 #7 推后）、访问外网不可在 CI 稳定测 | 7–11 | 5（可并行） |
| 7 | 系统代理开关 / 开机自启（最小 Linux 版已完成 2026-12-15） | `sysproxy` 0.7.3（已在 Cargo.toml，含 `guard` feature）、`sysopt.rs` / `proxy_control.rs`、`sysproxy-rs/src/linux.rs`；Linux autostart `.desktop` | 高：本机无桌面/无显示器，Linux 只验证 gsettings/dconf 状态而非真实用户可见效果；与 P4 的 service/TUN 生命周期耦合 | 8–12（若做） | 已做可本机验证的开关与端口同步，P4 再做完整生命周期 |

**P3 合计（1–6）：40–62 人时**（不含 #7；按一次会话 2–4 小时有效工作算约 12–20 轮）。

建议推进顺序：**先 #1（把“写盘 → 渲染 → 内核热载/重启”做成一个共用事务入口）→ #2/#5 并行 → #4 →
#3/#6 并行**；#7 单独立项到 P4。

## 0.1 跨增量公共设施（先于或随 #1 落地）

1. **配置生效管线**：现在只有 `store::patch_verge`（只写 `verge.yaml`）和
   `render::generate_at`（每次开头 `store.reload()` 从盘上重读三层）。#1 的选 profile、#4 的
   patch clash 都需要“改草稿 → 原子写盘 → 重新渲染 `clash-verge.yaml` → 内核运行中则
   `coreReload`，否则跳过”。建议抽成一个内部异步函数（例如 `store::apply::commit_and_reload`）：
   - 持有 `CONFIG_WRITE_LOCK`；
   - 先把对应层写盘（失败则 `DraftTransaction::rollback`，文件不动）；
   - 再渲染（注意：`render::generate_at` 会再次 `reload()`，会把未写盘的草稿冲掉，所以要么先写盘，
     要么给 render 加一个“不 reload、按当前草稿渲染”的入口，二选一，需明确）；
   - 渲染成功后，若 `core::status().mode == "sidecar"` 才调 `core::reload()`（当前
     `CoreManager::reload()` 在未运行时返回 `Err("the core is not running")`，不能直接无脑调用）。
   - 渲染失败要恢复上一份可用的 `profiles.yaml` / `config.yaml`（上游 `executor.rs` 用文件快照
     `capture_config_files` / `restore_files` 回滚；我们最小实现可在写盘前保留旧内容，失败时写回）。
2. **web target 同签名替身**：`lib.rs` 的每个新 module 函数在 `api/web.rs`、`render` 的 `web` 等
   必须给同名同签名实现（返回空数组/明确一句拒绝），这是项目既有约束（`web` target 用于截图，
   `mise run screenshot` 必须继续可编译）。#2/#3/#4/#5 的页面在 web 下仍要能渲染骨架。
3. **i18n**：新页面用到的上游 key 已在 `locales/{rules,connections,logs,tests}.yml`（由
   `mise run locales` 生成）；我们自己的提示/按钮（如“导入订阅”“新建订阅”）加到
   `locales/shell.yml`，**15 种语言都要有**（项目规则 #5457），页面建成后删除已被取代的
   `shell.comingSoon.rules` / `shell.comingSoon.connections`。
4. **Cargo 依赖增量**：
   - #1：`url = "2"`（`clash_verge_subscription::decode_subscription` 的参数类型是 `&url::Url`；
     当前只有传递依赖，直接命名类型应显式声明）；
   - #6：`tokio-rustls = "0.26.6"`、`rustls = { version = "0.23.49", features = ["aws_lc_rs"] }`、
     `webpki-roots = "1.0.12"`（与上游 `src-tauri/Cargo.toml:102-104` 同版本，用于复制
     `utils/network.rs::build_webpki_rooted_tls_config` 的静态根证书 TLS 配置）。
   - 其余增量零新增依赖。
5. **接入页面路由**：`app/src/pages/RoutePage.tsx` 目前把 connections/rules 当占位；新增
   `RulesPage.tsx`、`ConnectionsPage.tsx`，替换 `CoreLogs.tsx` 为结构化日志页（或改造它），
   并在 `RoutePage` 指定哪个页面自带 `PageHeader`。新增页面配 `mise run screenshot`（web 目标，
   骨架/空态）与 GTK 真机截图（真实内核数据）。

---

## 1. 订阅导入 / 更新 / 切换

### 上游依据

- 下载与构造条目：`src-tauri/src/config/prfitem.rs`
  - `build_remote_profile(url, name, desc, option)`（:129）：下载后生成 uid `R…`、文件
    `<uid>.yaml`，默认名取自响应 `Content-Disposition` 或 URL 路径末段，否则 `"Remote File"`；
  - `download_subscription(url, option, proxy)`（:172）：`NetworkManager::new().get(url, proxy,
    timeout, user_agent, accept_invalid_certs)`，默认超时 `timeout_seconds.unwrap_or(20)`，
    非 2xx 报 `failed to fetch remote profile with status …`；随后
    `clash_verge_subscription::decode_subscription(&url, headers, text)`；
  - `prepare_remote_refresh(...)`（:208）：`extra`（`subscription-userinfo` 的
    upload/download/total/expire）、`home`、`updated`（当前时间戳）、`update_interval`（响应头
    `profile-update-interval` 小时换算分钟，缺省用 option）、`allow_auto_update` 默认 `true`；
  - `fix_dirty_url`（:300+）处理查询参数被粘在 path 里的脏 URL（`path&a=b`）。
- 解码器（**直接可用的 crate**，本仓库已声明 `clash-verge-subscription`）：
  `crates/clash-verge-subscription/src/lib.rs`
  - `decode_subscription(&Url, &http::HeaderMap, &str) -> Result<SubscriptionDocument, SubscriptionError>`：
    去 BOM、`serde_yaml_ng::from_str::<Mapping>` 解析、要求存在 `proxies` 或 `proxy-providers`
    （否则 `MissingProviders`）；读取 `subscription-userinfo`（支持带前缀的
    `x-amz-meta-subscription-userinfo` 与小数）、`profile-update-interval`、
    `profile-web-page-url`（经 `normalize_profile_home_url`，仅 http/https）、
    `content-disposition` 文件名（含 `filename*`）；
    返回 `body`（原始 YAML 文本）、`filename`、`usage`、`update_interval_minutes`、`home`。
- 保存与刷新：`src-tauri/src/config/profiles.rs`
  - `append_profile` / `append_to_profile_index`、`save_remote_refresh(uid, url, refresh)`（:292）：
    在 `PROFILE_WRITE_LOCK` 保护下通过 `Draft::with_data_modify` 改 `IProfiles`，先确认条目仍是
    `remote` 且 `url` 未变，再写正文文件并 `save_profiles`；
  - 正文写入 `profiles/` 目录，索引写 `profiles.yaml`（首行 `# Profiles Config for Clash Verge`）。
- 选中切换：`src-tauri/src/cmd/profile.rs::patch_profiles_config`（:381）→
  `IProfiles::patch_current(current)` → `CoreManager::update_config_forced()`；
  失败时 `discard()` 回滚并恢复 previous profile（:260+）。
- 更新：`src-tauri/src/feat/subscription.rs::update_profile(uid, option, is_manual_trigger)`（:154）：
  下载 → `save_remote_refresh` → 若该 profile 是 current（或手动更新且未持久化）则强制刷新内核配置；
  失败语义是“订阅已保存，但未能确认已应用到内核”。上游还会按 `with_proxy` / `self_proxy` 走
  直连 / Clash 混合端口 / 系统代理三种策略重试（`try_strategies`）。
- 类型的 crate：`crates/clash-verge-profile/src/lib.rs`：`IProfiles`（`current`, `items`）、
  `PrfItem`（`uid/type/name/file/desc/url/selected/extra/updated/option/home`，
  `file_data` 为 `#[serde(skip)]` 只在内存传递）、`PrfOption`（`user_agent`, `timeout_seconds`,
  `with_proxy`, `self_proxy`, `danger_accept_invalid_certs`, `allow_auto_update`,
  `update_interval`, `merge/script/rules/proxies/groups`）；方法
  `append_item`（当前没有 current 且类型为 remote/local 时自动设为 current）、`get_item[_mut]`、
  `patch_current`。
- 我们现有的读取链：`store/profiles.rs::current_body`、`render/mod.rs::collect_profile_items`
  （缺省回退固定 `Merge`/`Script` 等）、`render/write.rs`。

### 在 NSH / Rust 里怎么落

**Rust（新增 `store/subscription.rs` 或扩展 `store/profiles.rs` + `store` 门面）**

- 下载器：
  - `subscription::fetch(url, option) -> Result<Downloaded, String>`：
    `reqwest::Client::builder()` 配 UA（`option.user_agent` 否则默认
    `clash-verge/v<version>` 或 `clash-verge-nsh/<version>`，与上游
    `utils/network.rs:273-282` 的默认值二选一并在实现时固定）、
    `.redirect(limited(10))`、`.timeout(Duration::from_secs(option.timeout_seconds.unwrap_or(20)))`；
    获取 headers + body（限制 4 MiB，与上游 `network.rs` 的 `Limited::new(body, 4*1024*1024)` 一致）；
    调用 `clash_verge_subscription::decode_subscription`；`url` 用 `fix_dirty_url` 等价逻辑
    （解析失败或 path 含 `&` 且无 query 时拆分）后传入。
  - **本机 chroot 无 CA 的坑（必须写进实现注释与验收）**：`docs/core.md` 已记录 `reqwest 0.13`
    在 `Client::build()` 时同步建 TLS 配置，没有系统 CA 的最小容器/chroot 会以
    `No CA certificates were loaded from the system` 失败；`core/ready.rs` 的解决是
    `tls_certs_only(empty())`，因为它只走明文 unix socket。**订阅下载走真 HTTPS，不能照搬空证书**：
    真实用户机器有系统 CA，下载应使用默认信任库，并在 build 失败时给出与 `core/download.rs::client()`
    同款的明确错误（“cannot fetch subscription: no HTTPS client from this system's certificate
    store”）。验收测试因此用**本机明文 HTTP 测试服务器**（见下），不在测试里依赖系统证书；
    可选后续再照上游 `NetworkManager` 的 `StaticWebpkiRoots` 兜底，但那需要额外 TLS 依赖与
    reqwest 预配置 API 验证，不放进 P3 最小范围。
- 存储与状态：
  - 新增 `store::profiles` 的写原语（当前 `store/mod.rs::append_item` 是私有且只服务
    `ensure_defaults`）：
    - `pub async fn import_url(url: String, option: Option<PrfOption>) -> Result<PrfEntry, String>`；
    - `pub async fn update_uid(uid: String) -> Result<(), String>`；
    - `pub async fn select_uid(uid: String) -> Result<render::Generated, String>`；
    都在 `CONFIG_WRITE_LOCK` 下改 `Draft<IProfiles>`，写正文用原子替换（复用 `store/io.rs`
    的 tmp+rename 思路；订阅正文含注释，写原始 `body` 文本），再 `save_yaml(&paths.profiles_index(), …,
    Some("# Profiles Config for Clash Verge"))`；成功才 `commit`，失败 `rollback` 并删临时文件。
  - uid：上游 `help::get_uid("R")` 是 `nanoid!(11)`；本仓库已有 `uuid`（v4）依赖，可直接
    `format!("R{}", short_hex)`（例如取 simple uuid 前 10 位），不新增 nanoid。文件名
    `<uid>.yaml`，写入前校验只能是单文件名（照上游 `validate_profile_file`）。
  - 导入条目字段：`itype: "remote"`, `name`（响应 `filename` 去扩展名/默认）,
    `file`, `url`, `extra`（由 `usage` 映射）、`home`、`updated`（Unix 秒）、
    `option: Some(PrfOption { allow_auto_update: Some(true), update_interval: header 或 None,
    user_agent: 用户传入, timeout_seconds, ..Default })`。
    **有意偏离上游的裁剪**：不创建每个订阅的 5 个伴生条目（上游
    `prepare_profile_options` 会建 merge/script/rules/proxies/groups 伴生项并写入 option 的 uid）；
    我们的渲染器在 `option.*` 为 `None` 时会回退到固定的全局 `Merge`/`Script` 和空规则/代理/组
    （`store/profiles.rs::ChainUids::of` 与 `render::default_profile`），功能可用，先不翻倍 profile
    列表；如果后续要对齐上游卡片链，再在 P4 补伴生项。
  - `update_uid`：网络下载在锁外完成；写回前在锁内复核条目仍为 `remote` 且 `url` 相同（照
    `save_remote_refresh`），更新 `extra/updated/home/option` 并原子替换正文、保存 `profiles.yaml`；
    若是 current，再走公共生效管线重新生成并热载内核；保存成功但内核未确认生效时，错误消息明确
    “订阅已保存，但未能应用到内核”（照上游）。
  - `select_uid`：`IProfiles::patch_current(Some(&uid))` → 公共生效管线（写 `profiles.yaml` →
    `generateConfig` → 内核实为 sidecar 时 `coreReload`）；渲染失败必须恢复上一个 current 和
    `profiles.yaml`。**注意 `render/mod.rs::generate_at` 开头 `store.reload()` 会从盘上重读，
    因此必须先写盘或给它加不 reload 的入口**（见 §0.1-1）。
  - 自动定时更新（`Timer`/`clash-verge-task`）不在 P3，仅记录为 P4 候选。

**module 函数（`lib.rs` 委托 + web 替身）**

```ts
Native.profileSummary()                         // 已有，补上 remote 条目的 name/updated 即可
await Native.importProfile(url, optionJson?)    // Promise<ProfileSummary>：下载→保存→返回新摘要；
                                                // 首个 profile 成为 current 时同时生成并热载
await Native.updateProfile(uid)                 // Promise<ProfileSummary>；失败 reject（消息含状态码/证书）
await Native.selectProfile(uid)                 // Promise<Generated>（或 void）：切换并生成/热载
```

（签名可再收紧：`importProfile(url: String)`；option 如 UI 暂不暴露可省略，但后端保留
`PrfOption` 字段以读回 Tauri `profiles.yaml` 的已有 remote 条目。web 替身返回相同类型，
写操作返回 `Err("the profile import needs a native target…")`。）

**TSX（`app/src/pages/ProfilesPage.tsx`）**

- 页面头加“新建订阅”按钮 → 对话框输入 URL（可附可选 user-agent 等后续再说，P3 最小只 URL）；
  提交后 `importProfile`，更新 `summary` signal，显示错误（下载失败/非 2xx/YAML 缺 proxies）。
- 卡片：点击整卡 `selectProfile(entry.uid)`（非当前时），选中态用现有左侧主色条；当前卡片保留
  “生成”按钮；remote 卡片加“刷新”图标按钮 → `updateProfile(uid)`（busy/error 状态、显示
  更新时间变化）。导出/本地文件导入/删除卡片不在此增量（`test_list` 之外的卡片操作留 P4）。
- `HomeProfileCard.tsx` 仍读 `profileSummary()`；切换后需重新读取（其 summary 是同步快照，
  页面重新进入/或由 ProfilesPage 触发后刷新；必要时把 summary 改成 `Signal` 或把
  `HomePage` 的 2 秒轮询也覆盖 summary）。

### 依赖与风险

- 依赖：`store`（Draft/io/锁）、`render`、`core::reload`、`clash-verge-profile`（均已存在）；
  `clash-verge-subscription` 已声明；新增 `url` 直接依赖；`nsh_core::blocking` 用于 YAML/文件
  解析（避免占满共享 tokio 2 个 worker，照 `store/profiles.rs::current_body` 的做法）。
- 风险：
  1. **事务一致性**（最高）：`generate_at` 的 reload、写盘顺序、失败回滚、并发
     import/select/update 与设置页 patch；要统一一把写锁并写失败路径测试。
  2. **CA/证书环境**：真实用户机器有 CA；本机 chroot 无 CA 时下载必然在 `Client::build()`
     失败，不要把空信任库带进订阅下载；测试走本地 HTTP，验收时用 `SSL_CERT_DIR`/`SSL_CERT_FILE`
     空目录复现失败消息，确保错误可读。
  3. 上游 `with_proxy` / `self_proxy` 的三策略重试与“使用 Clash 代理更新”提示：P3 最小只走直连
     （`ProxyType::None`），如果 `option` 里已有 `with_proxy/self_proxy` 字段，读回但先不实施代理
     重试，文档标明。
  4. 订阅 body 可能很大（数千节点），解析/渲染必须走 `blocking`；YAML 注释保留（写原始 body，
     不要 serde 重序列化）。
  5. `PrfItem::file_data` 不会序列化进 `profiles.yaml`（`#[serde(skip)]`），正文必须落
     `profiles/<file>`。
  6. 现有 `ensure_defaults` 生成的 profiles.yaml 只含 Merge/Script，导入后 `items` 顺序与
     `append_item` 自动 current 语义要按 crate 实现核对。

### 可本地证明的验收

1. `cargo test`（tmp `Paths::at`）：
   - 用 `tokio::net::TcpListener` 起本地 HTTP 服务器返回带 `Content-Disposition`、
     `subscription-userinfo`、`profile-update-interval`、`profile-web-page-url` 头和一份合法
     `proxies:` + `proxy-groups:` + `rules:` YAML：`import_url` 后 `profiles/<uid>.yaml` 内容与
     响应一致、`profiles.yaml` 出现 `type: remote` 条目且 `extra/updated/option.update_interval`
     正确、首个条目自动成为 `current`；
   - 返回非 2xx 或缺少 `proxies/proxy-providers`：reject，`profiles.yaml` 与 `profiles/` 不留下
     条目/临时文件；
   - 同 URL 更新（服务器第二次返回不同 `proxies` 数量）：`update_uid` 后正文与新 YAML 一致、
     `extra` 更新、uid 不变；渲染后 `clash-verge.yaml` 的代理数跟着变；
   - 两个 profile 切换：`select_uid` 后 `profiles.yaml` 的 `current` 改变、`clash-verge.yaml`
     重新生成；故意把目标订阅写成坏 YAML：`select_uid` reject，`profiles.yaml` 与
     `clash-verge.yaml` 保持切换前状态；
   - 把 `SSL_CERT_DIR`/`SSL_CERT_FILE` 指向空位置（仿 `core/ready.rs` 的测试）断言 HTTPS 请求
     的错误消息包含明确的证书信任库提示（不 panic）。
2. 真内核 `--ignored live`（沿用 `api/endpoints.rs` 的 `.tmp/api-live` 模式）：
   - 本地 HTTP 订阅 → `importProfile` → `selectProfile` → 内核 `GET /proxies` 出现订阅里的组/节点；
   - 更新订阅（服务器内容变化、端口不变）→ 更新后 `GET /proxies` 反映新节点，且内核 pid 未变
     （验证是热载而不是重启）。
3. `nsh test`（`app/pages.test.tsx` 用 `modules` 假造 `Native`）：
   - 导入成功出现新 card 并选中；导入失败显示错误文本；点刷新调用参数是 `uid`；点卡片调用
     `selectProfile(uid)`；未选中的卡片没有“生成”按钮等现有断言继续通过。
4. 截图：`mise run screenshot` 仍可编译（web 替身），`mise run screenshot:native` 真机点击后
   用 `curl --unix-socket <home>/verge-mihomo.sock http://localhost/proxies` 看到新节点。

### 粗估人时

**12–18 人时**（下载器 + 解码 + 存储原语 4–6；公共生效管线与回滚 2–3；ProfilesPage 导入/切换/
刷新 UI 3–5；测试与 live 验收 3–4）。风险最高。

---

## 2. 规则页

### 上游依据

- 页面：`src/pages/rules.tsx`：`BasePage` + 顶部搜索框 `BaseSearchBox` + `VirtualList`（每行高
  约 40），`filteredRules` 按 `rules[i].payload` 匹配（`usePageSearch('rules')`），空态 `BaseEmpty`，
  页头放 `ProviderButton`；页面可见时刷新 rules 与 rule providers。
- 行：`src/components/rule/rule-item.tsx`：行号（`lineNo = index + 1`）→ `payload || "-"` →
  `type`（字符串或 `type.Unknown`）→ `proxy`；颜色：`REJECT`/`REJECT-DROP` 用 error，
  `DIRECT` 用主文字色，其余按代理名字符码和取 `COLOR` 数组（`primary/secondary/info/warning/success`
  循环）。
- 规则提供者（可选）：`src/components/rule/provider-button.tsx`：列出
  `GET /providers/rules` 的条目、显示 updatedAt、单个/全部 `PUT /providers/rules/{name}` 更新；
  前端还调 `syncRuntimeProviders`（我们的内核本来就是运行时，无此步骤）。
- 数据形状：`mihomo/models.rs`：`Rules { rules: Vec<Rule> }`、`Rule { type: RuleType, index: i32,
  payload: String, proxy: String, size: i32, extra }`；`RuleType` 的 `string_enum!` 手写了
  `Serialize`，输出就是字符串（未知值原样保留 `Unknown(String)`）。`RuleProviders` 模型也存在。

### 在 NSH / Rust 里怎么落

- 后端：`Native.mihomoRules()`（`api::rules()`，`endpoints.rs:73`）已经返回 `Rules` 的 JSON
  字符串；无需新增 Rust 就能做表格/过滤。若要把 ProviderButton 一起做：
  - 新增 `Native.ruleProviders() -> Result<String, String>`（调用 fork 已存在的
    `Mihomo::get_rule_providers()`，序列化 `RuleProviders`）；
  - 新增 `Native.updateRuleProvider(name: String) -> Result<(), String>`（调用 fork 已有的
    `update_rule_provider`）。这两个只是薄壳，web 替身返回空/拒绝。
- TSX：新增 `app/src/pages/RulesPage.tsx`：
  - 进入/刷新调用 `mihomoRules()`，解析 `{ rules: Array<{ type: string; payload: string;
    proxy: string; index?: number; size?: number }> }`；
  - 搜索输入做不区分大小写的子串过滤（P3 不做正则/全词高级选项；上游也仅用 `match()`）；
  - 列表用 NSH 的 `List`（参考 `Proxies.tsx` 的列表用法；若 `List` 不虚拟化，需在实现时确认
    是否可按行高做窗口化，至少避免每次输入重建全部节点——规则数可达数万）；
  - 行组件：行号、payload（可选中文本）、类型徽标（`TypeBadge` 或等宽小字）、proxy（按上游
    `parseColor` 规则）；空态 `Empty`、加载 `Loading`、失败 `ErrorState`（可重试）；
  - 可选 provider 面板：页头按钮打开弹层/列表，列 provider 名/behavior/ruleCount/updatedAt，
    单个/全部更新后重新拉取 rules 与 providers；
  - 路由：`RoutePage.tsx` 把 `rules` 接入 `RulesPage`（不再走 `ComingSoon`），删除
    `shell.comingSoon.rules` 相关条目与条件。
- 复用：`models::RuleType` 的反序列化/序列化已经过真实核心夹具间接验证；仍建议为 rules 新增
  一份真实核心抓的 `tests/fixtures/rules.json`（`scripts/mihomo-fixtures.sh` 增加一步，
  项目规则要求夹具来自真实内核），在 Rust 测试中断言含 `type` 为字符串且 `payload/proxy/index` 齐全。

### 依赖与风险

- 依赖：仅 P2 `api::rules`；无新 crate。若含 provider 功能，fork 方法已存在、零新增依赖。
- 风险：低。主要风险是列表规模（规则可能 10⁴ 条）与真实截图验收；搜索输入每键过滤要轻量
  （避免 JS 里重复 `JSON.parse`，只解析一次存 signal）。i18n 使用现有 `rules.*` key，页面壳的
  新文案进 `shell.yml` 15 语言。

### 可本地证明的验收

1. `cargo test`：新增 `rules.json` 夹具解析测试（`Rules` 字段齐全、未知 `type` 不报错）；
   若加 provider 接口，加一条 `models::RuleProviders` 夹具解析（或复用上游形状构造）。
2. `nsh test`：fake `mihomoRules` 返回 3 条规则 → 渲染 3 行、行号 1..3、搜索 `github` 只剩
   匹配行、大小写不敏感；请求 reject → 显示错误态和重试按钮；web 替身下页面显示空态而非崩溃。
3. 手工/截图：`mise run screenshot:native` 在真实内核（带若干规则）下截 rules 页；用
   `curl --unix-socket <home>/verge-mihomo.sock http://localhost/rules` 核对行内容一致；
   `mise run screenshot`（web）仍编译出图。
4. 若含 provider：live `--ignored` 调 `PUT /providers/rules/{name}` 对真实 rule-provider
   生效（或断言返回成功/404 的明确错误）。

### 粗估人时

**3–5 人时**（表格 + 搜索 + 空/错态 + 路由 2–3；provider 弹层可选 +1–2；夹具与测试 1）。

---

## 3. 连接页

### 上游依据

- 页面与数据：`src/pages/connections.tsx`：
  - 数据来自 `useConnectionData`（`src/hooks/use-connection-data.ts`）：订阅 ws `/connections`，
    维护 `uploadTotal/downloadTotal/activeConnections/closedConnections`；节流 500ms；关闭的历史
    最多 500 条（`MAX_CLOSED_CONNS_NUM`）；每帧与上一帧比较算每条连接的 `curUpload` / `curDownload`
    速率（模型里没有速率字段）；
  - 列/行：`src/components/connection/connection-row-view.ts`：
    - host = `metadata.host || metadata.destinationIP || metadata.remoteDestination` + `:destinationPort`
    - process = `metadata.process || metadata.processPath`
    - type/network = `metadata.type(metadata.network)`
    - chains 反向用 ` / ` 连接
    - rule = 有 `rulePayload` 时 `rule(rulePayload)`
    - time = `start`（RFC3339 字符串，`Date.parse` 用于排序）
    - source = `sourceIP:sourcePort`，destination = `destinationIP:destinationPort`（缺省
      `remoteDestination:destinationPort`）
    - upload/download 总字节格式化为 `formatConnectionTraffic`；速率 `…/s`
  - 排序 default 按 `start` 倒序，另有按上传/下载速率；网络筛选 all/tcp/udp；搜索
    host/destinationIP/process；表格/列表两种布局（`ConnectionTable` 等组件）；关闭全部
    `closeAllConnections()`；关闭单条在详情里 `DELETE /connections/{id}`。
- 后端能力（fork 已全部具备，`mihomo/mod.rs`）：
  - `ws_connections(on_message: Fn(&str))`（:578，订阅 `/connections`，帧是完整连接列表 JSON）；
  - `get_connections() -> Connections`（:674，`GET /connections`，含 `downloadTotal/uploadTotal/
    connections/memory`）；
  - `close_all_connections()`（:691，`DELETE /connections`）；
  - `close_connection(id)`（:708，`DELETE /connections/{id}`）。
- 模型：`mihomo/models.rs`：`Connections { download_total, upload_total, connections:
  Option<Vec<Connection>>, memory }`（camelCase）；`Connection { id, metadata, upload, download,
  start, chains, provider_chains, rule, rule_payload }`；`ConnectionMetaData` 含
  `network`, `type`, `sourceIP`, `destinationIP`, `sourceGeoIP`, `destinationPort`,
  `remoteDestination`, `host`, `process`, `processPath` 等；`tests/fixtures/connections.json`
  已由真实内核抓取并有解析测试。
- 注意：`docs/mihomo.md` 记录 P2 有意**没有** `GET /connections` 端点；连接数只用了
  `ws_connections_count`（`api/streams.rs::connections_pump`），P3 要把完整流接出来。

### 在 NSH / Rust 里怎么落

- 类型（`api/mod.rs` 里的 `JsObject`，由 fork 模型转换）：
  - `ConnectionRow { id, host, process, network, kind (metadata.type), source, destination,
    chains: String（或 Vec<String>）, rule, start, upload, download, upload_speed,
    download_speed }`；`ConnectionsSnapshot { upload_total, download_total, active:
    Vec<ConnectionRow> }`。
  - 速率在 Rust 引擎侧/解析时按前后帧差值计算（`Δupload / Δt`，同一 `id`；新连接首帧速率 0），
    避免把上一帧 map 放 TSX；`start` 保留 RFC3339 原串，TSX 格式化显示。
  - 关闭历史（closedConnections）不是任务必需，P3 先只显示 active，后续补；如要做，和上游一样
    在 TSX 或 Rust 侧保留差集并限制 500 条。
- 流（改造 `api/streams.rs`）：
  - 现状：`connections_count()` 用 `ws_connections_count` 自己开一条 `/connections` ws，只解析
    `connections.len()`。若连接页再开一条 ws，会有两条同路径连接，且各自 JSON 解析。
  - 建议：统一成一条 `connections_pump`：用 `ws_connections` 收全帧，在 tokio 读端只把文本
    `String` 放进 `mpsc`（保持和现在相同的“读端只转发、引擎线程写 Signal”边界），引擎侧的
    `async fn` 里 `serde_json::from_str::<models::Connections>`、算差分/速率、写两个 `Signal`：
    `Signal<ConnectionsSnapshot>`（供连接页）和 `Signal<u32>`（供首页/侧栏现有 `connectionsCount`
    调用，取 `active.len()`）；新增 `pub async fn connections() -> Signal<ConnectionsSnapshot>`，
    `connections_count()` 保留同签名。注意 `models::Connections` 有 `#[serde(flatten)] extra`，
    未知字段不丢；每帧解析在 2-worker 共享 runtime 上，连接多时用 `nsh_core::blocking` 或保证
    解析足够轻（纯 serde_json，通常可接受；评估后再决定）。
  - 关闭操作：新增 `Native.closeConnection(id: String) -> Result<(), String>`、
    `Native.closeAllConnections() -> Result<(), String>`，直接调 fork 的
    `close_connection` / `close_all_connections`，把 mihomo 的拒绝消息原样交给页面；关闭后
    下一帧 ws 自然反映（或页面立即重新拉一次 `get_connections`，按需加
    `Native.connectionsOnce()`，不强求）。
- TSX：新增 `app/src/pages/ConnectionsPage.tsx`：
  - `const snapshot = await Native.connections()`，用 `snapshot().active` 渲染；
  - 表格/列表列：host（含进程名/类型/网络）、rule、chains、upload/download（总量与速率）、
    start 时间；页头显示总下载/上传（`download_total`/`upload_total`）与“关闭全部”按钮；
  - 行操作“关闭”：调 `closeConnection(id)`；有 busy 防重复；
  - 过滤：搜索 host/destinationIP/process；网络筛选 all/tcp/udp；排序 default（start 倒序），
    可按需加速率排序；空态/错误态；未连接内核时显示明确提示（信号保持空或错误）；
  - P3 不做连接详情弹层、列管理、closed tab（作为 P4 可选）。
- 路由：`RoutePage.tsx` 接入 `ConnectionsPage`，删除 `shell.comingSoon.connections` 与占位分支。

### 依赖与风险

- 依赖：P2 `mihomo` 客户端 + `api/streams.rs` 的 Signal/mpsc 机制；`tests/fixtures/connections.json`；
  `scripts/mihomo-fixtures.sh`（如补抓帧）。零新增依赖。
- 风险：
  1. **ws 边界与高频更新**：每帧是全部连接，连接多时 JSON 大、每秒一次；解析与差分要在 tokio
     任务里做，写 Signal 必须回引擎线程（沿用 `docs/mihomo.md` 的“读端→mpsc→引擎 async fn”
     模式，不要从 reader 直接 `set`）。
  2. **mihomo 统计口径**（项目记忆 #5430）：直连项目的下载不会出现在 `/connections`，只有进入
     内核隧道（如 CONNECT 隧道）的连接才被统计；live 测试/夹具必须用 CONNECT 隧道制造连接，
     否则“连接页空白”会被误判为 bug。
  3. 现有 `connections_count` 与新流共用后要保证首页卡片/侧栏行为不变（信号类型、初始值 0、
     内核重启后重连 1s 的循环照旧）；若把 `ws_connections_count` 改为全解析，注意旧测试/性能。
  4. 连接 `id` 放进 `DELETE /connections/{id}` 的路径：fork 未做 percent-encode（会核对实际
     id 是否为 UUID/安全字符；如果有特殊字符，补 encode）。
  5. 内核重启/停止时 ws 断开 → 保持旧快照还是清空？建议断线时清空 active 或保留并在页面显示
     “内核未运行”（需在实现时定稿，避免显示过期连接）。

### 可本地证明的验收

1. `cargo test`：
   - 夹具 `tests/fixtures/connections.json` 反序列化仍通过；新增对“Snapshots 差分/速率/格式”
     的纯函数测试（给定两帧 fixture 的不同 byte 数，断言 upload_speed/download_speed 与
     chains 反向拼接、host/rule 展示字段）；
   - 帧解析失败（mihomo 错误文本/缺字段）不写无效 Signal、不崩；
   - 若改 `streams.rs`，单测 `parse` 路径与 `connections_count` 仍从同一帧得到数量。
2. `cargo test -- --ignored live`（真内核 + 本地 CONNECT 目标）：
   - 启动内核与本地 HTTP 目标，通过 mixed-port 发一个 `CONNECT` 请求保持连接 → 订阅
     `ws_connections` 收到该连接（字段 host/chains/rule/start 非空）；
   - 调 `closeConnection(id)` 后连接从下一帧消失；再制造多个连接后 `closeAllConnections()`
     后 active 为空；
   - 确认 `connections_count` 的信号数值同步变化。
3. `nsh test`：fake `Native.connections()` 返回两行快照 → 表格显示 host/rule/chains/速率/时间；
   按行关闭调用 `closeConnection(id)`、页头关闭全部调用 `closeAllConnections()`；搜索/网络筛选
   结果正确；空态和错误态渲染正确。
4. 手工/截图：`mise run screenshot:native` 用真实内核打开连接页，借 `curl --unix-socket …
   http://localhost/connections` 对照行数；`mise run screenshot`（web）可编译。

### 粗估人时

**8–12 人时**（类型/差分/流改造 3–4；TSX 表格/过滤/关闭/空错态 3–5；夹具与 live 测试 2–3）。

---

## 4. 设置页 Clash 配置可编辑

> **状态（2026-12-14，已完成）**：
> - 实现：`store/clash.rs::IClashTemp::patch_config` 做键白名单与值校验（并像上游 `guard_server_ctrl`
>   一样把 `:port` 地址归一化为 `127.0.0.1:port`）；`store/apply.rs::commit_clash` 负责写
>   `config.yaml` → `render_current` → 热载或重启内核 → 失败回滚；module 函数为
>   `Native.clashConfig()`、`await Native.patchClashConfig(json)`（wasm32 同签名替身）。
> - 语义：端口类键（`mixed-port` / `socks-port` / `port` / `redir-port` / `tproxy-port`）、
>   `external-controller`、`secret` 触发重启内核；其余白名单键触发热载。设置页
>   `ClashConfigCard` 已替换原只读行，外部控制启用失败会回滚 `enable_external_controller`。
> - 与计划的边界：UI 按最小版本只暴露混合端口，socks/http 端口及其 `verge_*_enabled`
>   开关未做（后端白名单已接受这些键）；首页模式卡仍走原有运行时 PATCH，未并入本增量；
>   TUN/service 按计划留给 P4。

### 上游依据

- 配置层：`src-tauri/src/config/clash.rs`：`IClashTemp(pub Mapping)` 是整个
  `config.yaml` 的 YAML mapping；`template()` 给出默认（`mixed-port 7897`, `socks-port 7898`,
  `port 7899`, `log-level info`, `allow-lan false`, `ipv6 true`, `mode rule`,
  `external-controller 127.0.0.1:9097`, `secret set-your-secret`, `tun`, `unified-delay` 等）；
  `patch_config(&mut self, &Mapping)` 逐键覆盖；`save_config()` 用 `mihomo_yaml::serialize` +
  `save_yaml_str(path, yaml, Some("# Generated by Clash Verge"))` 写 `<home>/config.yaml`。
- 设置页 UI：`src/components/setting/setting-clash.tsx` +
  `src/components/setting/mods/clash-port-viewer.tsx`（端口设置：mixed/socks/http/redir/tproxy，
  socks/http 由 `verge_socks_enabled` / `verge_http_enabled` 开关控制，上游端口存于
  `IVerge` 的 `verge_*_port`，再经渲染层落到运行时配置）、`controller-viewer.tsx`（外部控制：
  先 `patchVerge({ enable_external_controller })`，启用时再 `patchInfo({ "external-controller",
  secret })`，禁用时把地址置空）；`log-level`/`allow-lan`/`ipv6`/`unified-delay` 通过
  `useClash().patchClash({...})` 直接 PATCH 运行时并保存。
- 保存/生效链：`src-tauri/src/feat/clash.rs::patch_clash` →
  `feat/executor.rs::apply(Patch::Clash)`：在 `CONFIG_WRITE_LOCK` 下
  `DraftTransaction::begin([&clash, &runtime])`，patch draft，按 `feat/effects.rs::clash_effects`
  执行 before-commit 效果，成功后 `clash.save_config()` 再 commit；失败 `rollback` 并恢复文件快照。
  `clash_effects(patch)`（`feat/effects.rs`，:150+）分类：
  - `"secret"` / `"external-controller"` → `Effect::RestartCore`（需要重启内核，不是热载）；
  - `"allow-lan"` → `Effect::ClashConfig`；`"mode"` → `ClashConfig`（外加托盘）；
  - 其它未知键 → 警告 + `ClashConfig`；patch 为空也算 `ClashConfig`；
  - `ClashConfig` 在 `core/manager/config.rs::update_config_in_patch` 里调用 `Config::generate()`
    生成 `clash-verge.yaml` → 校验/应用（热载 `PUT /configs?force=true`，失败按既有语义处理）。
  - 上游 `IVerge` 的端口的 effect 是 `RestartCore`（`verge_effects`：`verge_mixed_port` /
    `verge_socks_port` / `verge_*_enabled` 等）。
- 渲染层对本层键的取舍（`crates/clash-verge-config-render/src/lib.rs`）：
  `merge_default_config`（约 :400）把 `clash_config` 合并进订阅配置；
  - `socks-port` 只在 `socks_enabled` 为真时保留，`port` 只在 `http_enabled` 为真时保留；
  - `redir-port` / `tproxy-port` 各受对应 enabled 控制；
  - `external-controller` 在 `enable_external_controller`（来自 `verge.yaml`）为假时写成**空串**
    （与 `docs/p2-runtime.md` R6 一致），为真时才用 `config.yaml` 的地址；
  - `secret`、`mixed-port`、`allow-lan`、`log-level`、`ipv6`、`unified-delay`、`mode` 等直接合并，
    但 `CONTROL_PLANE_KEYS` 在 merge/script 之后被 `AuthoritativeFields::enforce` 改回 GUI 侧值
    （见 `docs/render.md`）。
- 我们现状：`store/clash.rs` 只有 `load` / `template` / `guard` / `get_client_info` /
  `get_log_level`，**没有** `patch_config` / `save_config`；`store/mod.rs` 只有
  `patch_verge`；`render/mod.rs::settings()` 把所有开关从 `IVerge` 传入 `RenderSettings`，并把
  `clash.0` 原样作为 `clash_config`；设置页 `SettingsPage.tsx` 目前只有系统、显示、内核、关于四张卡
  （`CoreCard` 借用 settings.sections.clash.title 标题）。TUN 与 service 仍属 P4，不在本增量。

### 在 NSH / Rust 里怎么落

- 存储层（`store/clash.rs` + `store/mod.rs`）：
  - 给 `IClashTemp` 加 `pub fn patch_config(&mut self, patch: &Mapping)`（逐键覆盖，与上游同语义）
    与 `pub fn to_json_string(&self) -> String`（或给门面用 `serde_json::to_string(&self.0)`）；
  - 新 module 函数：
    ```ts
    Native.clashConfig()                      // 同步：config.yaml 整层 JSON 字符串（内存快照）
    await Native.patchClashConfig(json)       // 合并一个 JSON 对象（mihomo 键），写 config.yaml，
                                              // 重新生成并热载/重启内核；resolve 更新后的整层 JSON
    ```
  - `store` 门面加 `patch_clash(patch: String) -> Result<String, String>`：
    1. `CONFIG_WRITE_LOCK.lock().await`；
    2. 在 `Draft<IClashTemp>` 与 `Draft<IRuntime>` 上 `DraftTransaction::begin([&clash, &runtime])`；
    3. `IClashTemp::patch_config`，并用 `guard()` 归一化端口/外部控制地址（或保存前校验，
       防止非法端口写进配置；上游 `save_config` 直接写，但 UI 层会校验，后端也应拒绝明显非法值）；
    4. 写 `config.yaml`（复用 `io::save_yaml(&paths.clash(), &clash.0, Some("# Generated by Clash Verge"))`），
       失败 `rollback` 且不改文件；
    5. `commit`；随后走公共生效管线（§0.1-1）重新渲染 `clash-verge.yaml`；若内核在运行：
       patch 含需要重启的键（`secret` / `external-controller` / 端口类见下）→ 调
       `package::core::restart()`，否则 `core::reload()`（其内部失败已会回落重启）；内核未运行
       只生成配置不报错；
    6. 渲染或内核应用失败时：恢复旧 `config.yaml` 内容并回滚内存层（如果内核已部分应用则按
       上游 `executor.rs` 的语义记录错误并尽量恢复；P3 可先做“保存前快照、渲染失败回滚，
       内核失败保留新文件并返回错误+lastError”的明确语义，写进测试）。
  - 生效方式分类（对齐上游，写死在一处并配测试）：
    - 需要重启内核：`secret`、`external-controller`，以及**端口类** `mixed-port` / `socks-port` /
      `port` / `redir-port` / `tproxy-port`（上游这些端口在 `verge.yaml` 层是 `RestartCore`；
      我们端口目前在 `IClashTemp` 层，但为了同样的改端口行为选择重启，避免“热载成功但监听端口
      没变”的不确定行为）；
    - 可热载：`log-level`、`allow-lan`、`ipv6`、`unified-delay`、`mode` 等其余键（上游默认落入
      `ClashConfig` 热载；其中 `mode` 也可以按上游 `change_clash_mode` 走热载 + 保存）。
- 外部控制的特殊情况（两处配置）：
  - 打开外部控制需要同时满足 `verge.yaml` 的 `enable_external_controller: true`（否则渲染器会把
    `external-controller` 写成空串）。UI 保存顺序照 `ControllerViewer`：先
    `patchVerge({ enable_external_controller })` 再 `patchClashConfig({ "external-controller",
    "secret" })`（或合成一个事务，但先做两步并明确失败回滚）。
  - 内核客户端永远走 `external-controller-unix` 的 UDS，不需要 secret（`docs/p2-runtime.md`
    §1.5）；外部控制的地址/密钥只给第三方面板用，默认 `enable_external_controller: false`。
- TSX（`app/src/pages/SettingsPage.tsx` 新增 `ClashConfigCard`，放在 `CoreCard` 下方/右列）：
  - 端口：mixed-port 数字输入（1–65535，保存时校验，`patchClashConfig({"mixed-port": n})`）；
    socks/http 端口如要暴露，需同时提供 `verge_socks_enabled` / `verge_http_enabled` 开关
    （patchVerge + patchClash 两处），否则渲染器会丢掉 `socks-port`/`port`（见
    `merge_default_config`）——最小版本先只做 mixed-port，socks/http 作为可选 +1h；
  - 日志等级：Select（debug/info/warning/error/silent）→ `patchClashConfig({"log-level": ...})`；
  - 外部控制：Switch（写 `enable_external_controller`）+ 地址/密钥输入框（启用时写
    `patchClashConfig`，禁用时把 `external-controller` 置空）；保存后给出忙碌/成功/失败提示；
  - 可选顺手项：`allow-lan`、`ipv6`、`unified-delay` 开关（都热载，后端已支持，UI 加开关即可，
    约 0.5–1h）；
  - **不显示**：TUN 相关（`tun`）、service 状态/安装（P4）；系统代理开关见 §7（推 P4，因此
    设置页也不放无后端的开关，遵守“不提供没有真实能力的控件”）。
  - 刷新：调用后重新 `clashConfig()` / `verge()` 更新 signal，错误展示在卡片内。
- 相关既有缺口（可并入本增量，需确认）：首页模式卡目前 `mihomoPatchConfig({"mode"})` 只 PATCH
  运行时，没有持久化进 `config.yaml`；上游 `feat::change_clash_mode` 会同时写
  `Config::clash()`。若本增量把 mode 也按 patchClashConfig 路径保存，重启内核后模式不会丢。
  可作为 #4 的小改动（+0.5–1h）或记录为 P4。

### 依赖与风险

- 依赖：`store`、`render`、`core`（`reload`/`restart`）；公共生效管线来自 #1。`IClashTemp`
  已有模板/端口归一化/`guard()`，新增 patch/save 方法很小。
- 风险：
  1. **两处配置不一致**：外部控制依赖 `verge.yaml` 的 `enable_external_controller`，只 patch
     一处会“保存成功但运行时是空串”；端口 socks/http 依赖 `verge.*_enabled`。要把这层关系写进
     UI 与测试。
  2. **热载 vs 重启**：改端口/密钥/外部控制用重启，改日志等级等用热载；分类错了会出现“界面显示
     已改但内核仍用旧端口/旧 secret”，或反之为一点改动掉所有连接。照上游 `clash_effects` 与
     `verge_effects` 分类并加测试断言调用了 restart/reload。
  3. 渲染器的 `CONTROL_PLANE_KEYS` 会覆盖订阅里同名键；用户以为在设置页改的是 mihomo 运行时
     行为，实际以 `clash-verge.yaml` 为准——文档/提示可说明（已有 `docs/render.md`）。
  4. 外部控制地址格式校验（`host:port`，`0.0.0.0` 等由 `guard_server_ctrl`/`guard_client_ctrl`
     处理）与会话密钥敏感性（不要把 secret 写进日志）。
  5. 内核未运行时 patch 只落盘不报错（否则用户无法在启动前改端口）；与 #1 的公共管线一致。
  6. web target 替身必须同签名；设置页在 web 下显示当前模板值、保存被拒（或按现有模式显示错误）。

### 可本地证明的验收

1. `cargo test`（tmp home + `Config::at`）：
   - `patch_clash({"mixed-port": 7890, "log-level": "debug"})` 后 `config.yaml` 含新值且首行仍是
     `# Generated by Clash Verge`，未改键不变；`clashConfig()` JSON 读回一致；
   - 修改后再 `generate_at`：`clash-verge.yaml` 的 `mixed-port`/`log-level` 跟着变（证明经渲染层
     生效）；
   - 非法端口（0 / 70000 / 非数字）被拒绝且文件不变；未知键保留并写回（`IClashTemp` 是 Mapping，
     未知键不丢）；
   - 用 `coreStatus` 处于运行态的真内核（`--ignored live`）：
     - `patch_clash({"log-level":"debug"})` 后 `GET /configs` 的 `logLevel` 变为 debug 且 pid 不变
       （热载）；`proxyView`/状态正常；
     - `patch_clash({"mixed-port": 新空闲端口})` 后内核 pid 变化且新端口可连接（重启生效）；
     - 打开 `enable_external_controller` 后渲染出的 `clash-verge.yaml` 含配置的
       `external-controller` 与 `secret`，关闭后 `external-controller` 为空串（渲染器语义）。
2. `nsh test`：fake `patchClashConfig` 断言输入 JSON 恰为 `{"log-level":"debug"}`；外部控制
   先调用 `patchVerge({enable_external_controller:true})` 再调用 `patchClashConfig`；
   失败时卡片显示错误；web 替身下页面可渲染。
3. 手工：真机截图 settings 卡片；改端口后用 `curl --unix-socket` 查 `/configs` 与 `ss -ltn`
   （或连接新 mixed-port 的测试请求）确认生效；`mise run screenshot` 仍出图。

### 粗估人时

**5–8 人时**（存储 patch/save + 生效分类 + 公共管线对接 2–3；设置卡片/校验/两处开关 2–3；
测试 1–2；可选 socks/http、allow-lan 等开关 +0.5–1）。依赖 #1 的公共管线。

---

## 5. 结构化日志与级别过滤

### 上游依据

- 日志页：`src/pages/logs.tsx`：暂停/继续、倒序/正序切换、清空、级别筛选
  （all/debug/info/warn/err）、搜索框；`src/components/log/log-item.tsx` 每行显示
  `time`（灰）+ `type`（按类型着色：error/err 红、warning/warn 橙、info/inf 蓝）+ `payload`，
  搜索高亮；`src/hooks/use-log-data.ts`：
  - `MAX_LOG_NUM = 1000`，每 50ms 批量 flush；
  - `LOG_LEVEL_FILTERS`：DEBUG→全部，INFO→info/warning/error，WARNING→warning/error，ERROR→只 error；
  - 连接 `MihomoWebSocket.connect_logs(logLevel)`（即 ws `/logs?level=…`），消息
    `JSON.parse(data) as ILogItem`（形状 `{ type, payload }`，无 time，页面用当前接收时间
    `MM-DD HH:mm:ss` 补上）；首次连接用 `getClashLogs()` 拉快照（`cmd/clash.rs::get_clash_logs`
    → `CoreManager::get_clash_logs`，即内核 stdout 的 ring/文件）。
- 内核实际输出格式（本仓库真实样本 `.tmp/mihomo-fixtures/core.log`）：
  ```
  time="2026-12-14T17:56:34.024115897+08:00" level=info msg="Start initial configuration in progress"
  time="2026-12-14T17:56:34.024371163+08:00" level=info msg="Geodata Loader mode: memconservative"
  ```
  即 logrus TextFormatter：`key=value`，值含空格/特殊字符时带双引号并转义。连接/代理事件的行
  文本通常形如 `[TCP] 127.0.0.1:… --> host:443 match DomainSuffix(…) using Proxy[节点]`（具体样例
  需在实现时由真内核通过混合端口制造 CONNECT 连接抓取，加入夹具）。
- 我们现状：`core/logs.rs::append(line)` 把 stdout 每行写入 `clash_verge_logging::LogRing`
  和 `logs/sidecar/sidecar_latest.log`；`LogRing` 容量写死 **100**（`docs/core.md` 已记录）；
  `CoreLogs.tsx` 是 P2 的原始行列表页；fork 有 `ws_logs(level, on_message)` 和
  `models::Log { log_type, payload }`（对应 ws `/logs` 的 JSON 帧），但 P2 未使用。

### 在 NSH / Rust 里怎么落

**数据源决策（推荐）**：任务要求解析 mihomo 的 logrus 行（time/level/msg），而带完整时间/级别/
消息的格式就在内核 stdout（`core/logs.rs` 已经逐行收到）；因此**以 sidecar 日志解析为主**，
不另开 ws `/logs`（避免第二条流和 tokio 线程写 Signal 的复杂度，也保留启动阶段日志；上游 ws 的
`type/payload` 没有 time，是页面本地补的）。如果后续需要内核按级别在源头过滤，可再加
`ws_logs`，但不属于 P3 必需。

- 新模块 `logs/`（或扩展 `core/logs.rs`）：
  - `parse(line: &str) -> LogEntry`：解析 logrus 文本字段 `time` / `level` / `msg`，支持值带引号
    与 `\"`、`\\`、`\n` 等转义，以及无引号的裸值；`level` 归一化小写（`warning` 保留或映射
    `warn`，内部统一用 `debug|info|warning|error|fatal`，UI 再显示上游的 `warn` 筛选）；
    解析失败时不丢行：保留原始整行作为 `msg`，`level: "info"` 或 `"unknown"`，`time: ""`。
  - `classify(msg: &str) -> Category`：至少 `connection`（`[TCP]` / `[UDP]` 或有 ` --> ` +
    ` match ` / ` using ` 的隧道日志）、`proxy`（dial/proxy/provider/healthcheck/tunnel/rule
    相关，按真实样例补规则）、`core`（启动/配置/geodata/加载等）、`other`；
    分类函数集中一处，配真实样本单测；UI 提供“全部/连接/代理/内核/其他”筛选。
  - 存储：保留现有 `core_logs()` 的原始 100 行行为不变；另建结构化 ring（容量 1000，照上游
    `MAX_LOG_NUM`）保存 `LogEntry`（存最新 N 条，`time/level/msg/category`）；在
    `core/logs.rs::append` 时同时 `push`。日志量很大时解析为纯字符串操作，注意不要在
    `append` 里做重分配/全局锁震动；ring 用 `Mutex<VecDeque>` 或复用现有模式（需在实现时核对
    `core/logs.rs` 现有 `RING: OnceLock<LogRing>` 的测试与并发）。
  - 读取接口（避免跨线程写 Signal 的复杂度，选择轮询同步读）：
    ```ts
    Native.logs()  // 同步：最近最多 1000 条 LogEntry[]（{ time, level, msg, category }）
    ```
    日志页可见时用 `setInterval(…, 500)` 调 `Native.logs()`（或后续改 Signal）；`clear` 可加
    `Native.clearLogs()` 只清结构化缓冲/页面本地清空（需明确是否影响 `core_logs()`/文件；
    最小可只在前端清空显示，不删文件）。
  - web 替身：`logs() -> Vec<LogEntry>` 返回空数组。
- TSX：替换/改造 `app/src/pages/CoreLogs.tsx`（保留路由 `logs` 的 ownHeader 结构）：
  - 顶部工具栏：级别筛选（all/debug/info/warn/error）、分类筛选、搜索、正序/倒序切换、
    清空/暂停（可选，按上游有；暂停即冻结 signal 更新）；
  - 列表行：`time`（解析成功的原 time 字符串或格式化到本地）、level 徽标（按级别着色）、
    msg（可选中文本，搜索高亮可选）；使用 `logs.*` 现有 i18n key，新增类别标签进
    `shell.yml`（15 语言）；
  - 级别过滤在前端按 `LOG_LEVEL_FILTERS` 语义或“精确级别”筛选，明确交互（上游是“至少该级别 +
    过滤 tab 精确匹配”两套：`useClashLog.logLevel` 决定订阅级别，页面 `logFilter` 决定显示
    精确包含；我们因为不从源头过滤，用精确级别筛选即可，文档说明差异）。
  - 空态 `Empty`/加载态/内核未运行的状态提示（可读旧 ring 里上次运行被清空的语义：每次
    `core/logs::prepare` 会清空，所以“未运行且无日志”显示空态即可）。

### 依赖与风险

- 依赖：P2 `core/logs.rs` + `IVerge.log_level`（来自 `config.yaml` 的 log-level，经设置页 #4 可改）；
  无新 crate。真实日志夹具需从真内核抓取（`scripts/mihomo-fixtures.sh` 增加抓取 logrus 行与
  CONNECT 连接日志，遵守项目“夹具来自真实内核、不提交二进制”的规则）。
- 风险：
  1. logrus 解析边界（引号内空格、转义、`msg` 为空、额外字段如 `error=...`）：用真实样本 +
     手写边界用例覆盖；解析失败降级保留原文，保证不丢日志。
  2. 日志高频追加与页面轮询：1000 条每 500ms 复制一次给 JS 可能开销偏大，可在实现时给
     `Native.logs()` 加 `since`/增量或信号；先量再优化。`core/logs.rs` 当前每行一次写文件，
     若内核 debug 日志下写盘成为热点，可照上游加缓冲（`docs/core.md` 已留坑）。
  3. `LogRing` 只有 100 行，直接提高容量会影响现有 `core_logs()` 语义/测试，建议独立结构化
     ring 而不是改 `LogRing`。
  4. 分类关键字可能随 mihomo 版本变化，规则集中在单函数 + 夹具断言即可。
  5. `core/logs::prepare` 每次 start 清空 ring 与文件：切换内核/重启后历史日志丢失（与上游
     latest 语义一致），UI 需接受。

### 可本地证明的验收

1. `cargo test`：
   - 解析测试 fixture（含 `.tmp/mihomo-fixtures/core.log` 样例与手写的引号/转义/无 time/未知级别
     行）：断言 `time/level/msg` 字段、失败行降级保留原文；
   - 分类测试：真实抓取的 `[TCP] … --> … match … using …`、代理/provider/启动行分别归入
     `connection`/`proxy`/`core`；
   - 结构化 ring 超过 1000 条只保留最新 1000，`core_logs()` 仍按原 100 行/`prepare` 清空语义。
2. `cargo test -- --ignored live`：启动真内核，通过混合端口发 CONNECT 请求 → `logs()` 中出现
   `connection` 类别的 TCP 行且 level 为 info；改 `config.yaml` 的 log-level 为 debug（#4 或直接
   写文件）重启内核 → 出现 debug 行；断言时间字段是 RFC3339 且可解析。
3. `nsh test`：fake `Native.logs()` 给 4 条不同级别/类别 → 级别筛选只显示对应行、类别筛选正确、
   搜索命中、倒序切换、清空后为空、空态显示。
4. 截图：`mise run screenshot:native` 真内核日志页；web target 仍可编译出图。

### 粗估人时

**5–8 人时**（解析/分类/ring 2–3；原生模块接口与 web 替身 0.5–1；日志页 UI/过滤/轮询 2–3；
测试夹具 1）。

---

## 6. 测试页：全部组测速 + 网站连通性

### 上游依据

- **网站连通性（上游 home 的测试卡片）**：
  - `src/components/home/test-card.tsx`：`verge.test_list`（`IVergeTestItem { uid, name, icon,
    url }`）列出测试项，默认 4 项（Apple/GitHub/Google/YouTube）；点击单项调用
    `cmdTestDelay(url)`；页头“测试全部”通过事件总线触发所有项重新测试；可新增/编辑/删除/
    拖拽排序，改动 `patchVerge({ test_list })`。
  - `src/components/test/test-item.tsx`：状态 `-1` 未测、`-2` 测试中、`>=0` 显示延迟
    （`delayManager.formatDelay/formatDelayColor`：`<250` success，`250–400` primary，`>=400`
    warning，timeout/error 用 error）；`useTestAllCounter` 触发全部重测。
  - `src-tauri/src/cmd/clash.rs::test_delay(url)` → `feat/clash.rs::test_delay(url)`
    （:101-168）：解析 URL（`http`/`https`，默认端口 80/443）；若
    `verge.enable_system_proxy || enable_tun_mode` 则通过 `127.0.0.1:<MixedPort>` 走代理：
    HTTPS 先发 `CONNECT host:port HTTP/1.1` 并检查响应含 `200`，HTTP 用绝对 URL 的 `HEAD`；
    否则直连 `TcpStream::connect(host:port)`；HTTPS 再做 TLS 握手（
    `utils/network.rs::build_webpki_rooted_tls_config`：`rustls` + `aws_lc_rs` + `webpki_roots`
    静态根证书，不依赖系统 CA）；整体 `tokio::time::timeout(10s)`，超时/失败返回
    `Ok(10000)`；成功返回 `(elapsed_ms).max(1)`；HTTP 只发 `HEAD` 读一次；HTTPS 只量到握手完成
    （不发 HTTP 请求）。
- **代理组测速（已有基础）**：`src/services/delay.ts::DelayManager.unifiedDelayCheck(name, url,
  timeout, providerName)` 按有无 providerName 分派到 `delayProxyByName`（`GET /proxies/{name}/delay`）
  或 `healthcheckNodeInProvider`；我们的 `api::delay(name, provider)`（`endpoints.rs:94`）已经
  照这个分派实现，并使用 `verge.default_latency_test`（默认
  `http://cp.cloudflare.com/generate_204`）和 `default_latency_timeout`（默认 10000ms）。
  现有 `Proxies.tsx` / `Home.tsx` 已有单组/单节点调用 `mihomoDelay` 的逻辑。
  上游 proxies 只提供每个组头的延迟测试，没有全局“全部组测速”按钮；这里按本任务要求做一个
  汇总“全部组测速”动作（复用现有 `mihomoDelay`，也是我们相对上游的小扩展）。
- 我们现状：`IVerge` 已有 `test_list: Option<Vec<IVergeTestItem>>` 与 `IVergeTestItem
  { uid, name, icon, url }`（`store/verge.rs:143,200`）；`patchVerge` 已能持久化 test_list；
  首页 `Home.tsx` 没有 TestCard；Tauri 的 `test_delay` 尚未移植。

### 在 NSH / Rust 里怎么落

- 后端网站测试：
  - 新增 `api/test.rs`（或 `api/delay.rs`）：
    `pub async fn test_delay(url: String) -> u32`（或 `Result<u32,String>`；为对齐上游语义，
    超时/网络失败返回 `10000`，非法 URL 可返回 `10000` 或明确错误——建议保持上游
    `cmdTestDelay` 的“总是 10000”语义并在 UI 显示 Timeout，同时在日志里记录原因）；
    - 用 `reqwest::Url`/`url::Url` 解析（#1 已加 `url` 依赖），取 host/port/scheme；
    - 直连/TLS：`tokio::net::TcpStream` + `tokio::time::timeout(Duration::from_secs(10), …)`；
      HTTPS 用 `tokio_rustls::TlsConnector` + 复制
      `clash_verge_rev::utils::network::build_webpki_rooted_tls_config` 的配置（`rustls` 0.23 +
      `aws_lc_rs` provider + `webpki_roots`，TLS 1.2/1.3；注意 `rustls` 的版本/feature 与上游
      一致，避免编译出两个 crypto provider）；HTTP 发 `HEAD / HTTP/1.1\r\nHost: …\r\n
      Connection: close\r\n\r\n` 并读一次；
    - 代理分支：`verge.enable_system_proxy || verge.enable_tun_mode` 时使用配置的 mixed-port
      走 `127.0.0.1:<mixed-port>`（`store::config().clash_snapshot().get_client_info().mixed_port`；
      #7 推后所以目前系统代理开关始终 false，TUN 属 P4，条件保留以备后续；测试可通过直接写
      verge.yaml 的 enable_system_proxy=true 配合本地假代理验证 CONNECT 分支）；
    - 模块函数 `Native.testDelay(url: String) -> Promise<u32>`；web 替身返回 10000（或 reject）。
- 后端全部组测速：
  - 复用已有 `mihomoDelay(name, provider)`，**不需要新增 Rust 端点**；如果希望进度/并发控制放在
    后端，也可加 `Native.delayAllGroups()` 返回每节点结果，但最小方案是 TSX 编排：
    从 `proxyView()` 收集所有组中 `kind === "node"` 的记录，按 `(proxyName, providerName)` 去重，
    用有限并发（例如 8–16 个同时）逐个 `Native.mihomoDelay(record.source.proxyName,
    record.source.kind === "provider" ? record.source.providerName : "")`，完成后重新拉
    `proxyView()` 更新延迟；正在测试的节点显示占位（上游用 `-2` 态）。
  - 放在 `Proxies.tsx` 页头：一个“全部组测速”按钮（图标 `delay-test` 已有），busy/取消可选；
    `Home.tsx` 的 `CurrentProxyCard` 保持现有单组测速。
- TSX 网站测试卡片（放在 `Home.tsx`，对齐上游 `TestCard`，不在侧栏新增路由；“测试页”在
  上游就是首页的这张卡；若希望单独页面需确认）：
  - `TestCard` 读取 `JSON.parse(Native.verge()).test_list`；若缺省显示默认 4 项
    （Apple/GitHub/Google/YouTube，与上游同 URL），并可通过 `patchVerge({ test_list })` 初始
    写入或仅在内存使用默认；
  - 每项显示名称/图标（初始可只用名称/通用 globe 图标，避免新增图标资产；上游的 apple/github/
    google/youtube SVG 可后续拷入 `app/assets/icons/`）、测速结果（颜色分级照上游）、点击单项
    测速（测试中 loading，失败/超时显示 Timeout）；页头“全部测试”依次/并行调用所有项；
  - 新增/编辑/删除：用简单弹层编辑 name/url/icon（icon 支持 URL 或留空；P3 可不支持编辑 SVG
    原文的校验），完成后 `patchVerge`；拖拽排序 P3 不做（NSH 拖拽实现风险高，作为 P4 可选），
    默认列表初始化与增删即可满足“上游 test 页面逻辑”的主体。
  - 首页布局：`Home.tsx` 的 12 列网格中增加一张卡（例如 span 6 或 12，设计规范里新增卡片
    需要和 `docs/design-spec.md` 对齐尺寸/标题/空态；`tests.*` i18n key 已有）。

### 依赖与风险

- 依赖：`api::delay`（已有）、`proxyView`（已有）、`store::verge` 的 `test_list` / `patchVerge`
  （已有）；新增 `rustls` / `tokio-rustls` / `webpki-roots` 直接依赖（与上游同版本）；
  `url` 来自 #1（若 #6 先做则需自己先加）。
- 风险：
  1. **网络依赖**：网站连通性测试访问真实外网，CI/沙箱不可靠；验收以本地 HTTP 服务器（同
     `api/endpoints.rs` 的 `serve_a_page`）和不可达端口超时为主，外网 HTTPS 仅作人工/可选
     `--ignored` 验证。TLS 静态根证书不依赖系统 CA，因此 chroot 里也能做真实 HTTPS（若可达网）。
  2. **TLS 依赖与编译**：新增 `rustls` 的 `aws_lc_rs` crypto provider 会显著增加编译量与二进制
     体积；需确认与 `reqwest` 现有 rustls 依赖版本一致（避免两个 rustls/两个 crypto provider），
     并检查 wasm 目标下这些依赖仍在 `cfg(not(wasm32))` 里。
  3. **代理分支**：上游在检测到系统代理/TUN 开启时把测试流量绕经混合端口；P3 把系统代理推后，
     默认永远直连，测试结果代表的是“直连可达性”，与系统代理开启时的用户感知不同——要么在
     文档明确，要么等 #7/P4；函数内逻辑仍按上游保留。
  4. **全部组测速的并发与流量**：几十上百个节点同时 `mihomoDelay` 会压内核/上游测试 URL；
     必须有并发上限（如 8–16）与超时（内核已有 `default_latency_timeout`），避免 UI 卡死或
     被测试服务限流；失败节点保留上一结果或显示 timeout（开工时定稿）。
  5. `test_delay` 返回 10000 既表示超时也表示失败，UI 无法区分错误原因；如需更详细错误可在
     `logs` 输出或在 P4 扩展返回结构，先保持上游语义。
  6. 默认测试列表初始化会写 `verge.yaml`（`patchVerge`），注意与设置页其他 patch 并发（已有
     写锁）；图标 URL 加载（若实现图标）不要阻塞卡片渲染。

### 可本地证明的验收

1. `cargo test`：
   - URL 解析测试（http/https 默认端口、带显式端口、无 host 的非法 URL）；
   - 本地 HTTP 204 服务器（`serve_a_page` 模式）→ `test_delay("http://127.0.0.1:<port>/")` 返回
     `1..10000` 的毫秒数；指向一个已关闭端口/不可路由地址且总耗时约 10s → 返回 `10000`（测试可
     用 `tokio::time::pause` 或在实现里把超时常量设为可覆盖以缩短测试，需注意不要在生产改语义）；
   - （若提供代理分支测试）启动本地假 HTTP 代理监听、verge 设 `enable_system_proxy: true` +
     一个本地 mixed-port → 断言请求走代理并解析到 CONNECT/HEAD；不依赖真实系统代理。
   - `--ignored live`（真内核）：`mihomoDelay` 对本地 HTTP 204 目标测出 >0；全部组测速编排的
     Rust 单元（若放后端）或 live 调用两个节点验证按 provider 走不同路径（已有 P2 live 测试）。
2. `nsh test`：
   - fake `Native.testDelay` 分别 resolve 120、400、10000 → 卡片显示对应文字与颜色；
   - “测试全部”并发触发所有项且每个 loading 状态独立；新增/删除项调用 `patchVerge` 的
     `test_list` 参数正确；`test_list` 缺省时显示 4 个默认项；
   - 代理页“全部组测速”：fake `proxyView` 两个组三条节点（含 provider 源）→ 每个唯一节点
     只调用一次 `mihomoDelay`，provider 节点传 provider 名、普通节点传 `""`，完成后重新拉取
     `proxyView`。
3. 手工/截图：`mise run screenshot:native` 首页测试卡与代理页全部测速结果；用真内核+本地测试
   服务器验证延迟数字变化；`mise run screenshot` web 仍出图（测试卡显示初始状态）。

### 粗估人时

**7–11 人时**（test_delay 后端 + TLS 依赖 2–4；Home TestCard 展示/测速/增删 3–4；
Proxies 全部组测速 2–3；测试与截图 1–2）。

---

## 7. 系统代理开关（可行性评估，建议推到 P4）

> **状态（2026-12-15）**：已按“Linux-only 最小版”落地系统代理开关（`sysproxy` 全局代理、
> `127.0.0.1:<mixed-port>`、默认/自定义 bypass、写入 `verge.yaml` 的 `enable_system_proxy`、
> 混合端口变化时同步、Linux 写入后 `sysproxy::get()` 读回校验）与 Linux 开机自启
> （`$XDG_CONFIG_HOME/autostart/io.github.clash-verge-rev.clash-verge-nsh.desktop`，
> 写回 `enable_auto_launch`）；详见 `docs/system.md`。PAC / guard / 内核停止清理 / service / TUN
> 仍未做，留给 P4。

### 上游依据与真实行为

- 入口：`src-tauri/src/config/verge.rs` 的 `enable_system_proxy` / `enable_proxy_guard` /
  `use_default_bypass` / `system_proxy_bypass` / `proxy_auto_config` / `pac_file_content` /
  `proxy_guard_duration`；`feat/effects.rs` 把 `enable_system_proxy` 等映射到
  `Effect::SystemProxy`，`executor.rs` 里启用时走
  `manager.apply_proxy_after_start()`，关闭时走 `proxy_control::apply()` +
  `proxy_control::refresh_guard()`。
- 实现：`src-tauri/src/core/sysopt.rs`（`Sysopt` 单例、`Sysproxy` + `Autoproxy` 双目标、
  guard、失败恢复）与 `src-tauri/src/core/proxy_control.rs`（1300+ 行：区分 service 与本地
  后端、macOS per-protocol snapshot、Windows 事务/进度、权限与网络服务错误分类）。依赖
  `sysproxy` 0.7.3（`~/Projects/clash-verge-rev/src-tauri/Cargo.toml` → workspace；仓库
  `~/Projects/sysproxy-rs` 对应 cargo git checkout `995ad81`）。**本仓库
  `ext/clash-verge-native/Cargo.toml` 已经声明了 `sysproxy`（rev `995ad813…`，`features =
  ["guard"]`）**，但 Rust 代码里目前没有任何调用（grep 只有 `IVerge.sysproxy_tray_icon` 字段）。
- Linux 实现（`sysproxy-rs/src/linux.rs`）：没有真正的“系统级网络栈”写入，而是：
  - 默认走 gsettings 操作 GNOME schema `org.gnome.system.proxy`：
    `mode` 设为 `'manual'`/`'none'`，`http`/`https`/`socks` 的 host/port，`ignore-hosts`
    的代理绕过列表；部分写入还调用 `dconf write /system/proxy/...` 兜底；
  - 当 `XDG_CURRENT_DESKTOP == "KDE"` 时改用 `kreadconfig`/`kwriteconfig` 写
    `kioslaverc`（`Proxy Settings/ProxyType`、`NoProxyFor`），同时尝试 gsettings/dconf；
  - 依赖 PATH 上有 `gsettings`（以及可能 `dconf`/`kreadconfig`）且存在可写的桌面设置后端
    （通常需要会话 DBus）；只影响遵守 GNOME/KDE 代理设置的应用，不影响 shell 环境变量、
    systemd 服务、curl（除非手动用环境变量）等；“系统代理”在无桌面环境上没有用户可感知的
    全局语义。
- 本机环境实测（本次只读检查）：`gsettings`、`glib-compile-schemas`、`dbus-send` 存在
  （linuxbrew），`DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1001/bus`；
  `gsettings get org.gnome.system.proxy mode` 成功返回 `'none'`；但
  `XDG_CURRENT_DESKTOP` 为空、`DISPLAY` 为空，没有桌面会话/浏览器可验证实际代理效果；
  KDE 路径（`kreadconfig`/`kwriteconfig`）没有验证条件。
- 另一层复杂度：上游把系统代理生命周期和 service/TUN、代理恢复（guard 定时重写）、退出清理、
  `enable_proxy_guard` 绑定在 `CoreManager` 与 `proxy_control` 里；P4 才做 service 与 TUN
  （项目记忆 #5438），现在单独做只能复制“本地 + Linux”这一小支，而且 macOS/Windows 分支无法在
  本机验证。

### 结论与建议

**建议把系统代理开关整体推到 P4（与 service/TUN 一起），P3 不在设置页放这个开关**
（遵守“不提供没有真实后端能力的控件”）。理由：

1. **无桌面环境无法做真实验收**：本机能证明的只有“调用 `gsettings`/`dconf` 后读回键值变化”，
   无法证明真实应用流量走代理、无法验证 KDE/无桌面场景；用户偏好“真实环境端到端验证”，
   静态/模拟校验不算完成。
2. **与 P4 强耦合**：上游的 `enable_system_proxy` 效果包含 guard 定时重写、内核启停时
   `apply_proxy_after_start`、失败恢复与 service 路径；单独在 P3 做完整版需要把
   `sysopt.rs`/`proxy_control.rs` 的可移植部分搬过来（去掉 Tauri/`Handle`/macOS 特性），成本
   超出一个设置开关，拆开做会与 P4 返工。
3. **前置依赖已在**：`sysproxy` 依赖已在 Cargo.toml，`IVerge.enable_system_proxy` 字段也在；
   P4 可以直接开始，不需要 P3 铺垫。

如果最终决定 P3 就做 **Linux-only 最小版**（作为决策项，不推荐），可行范围与成本：

- 只做本地 `Sysproxy` 路径（不含 PAC/guard/service）：读 `mixed-port`（或 `verge_mixed_port`
  若后续接入）、构造 `Sysproxy { host: "127.0.0.1", port: mixed, bypass:
  "localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1", enable }`（默认 bypass 与
  上游 `sysopt.rs` 的 Linux `DEFAULT_BYPASS` 一致），在 `spawn_blocking` 里调
  `set_system_proxy()`；关闭时调 `enable=false` 的同一调用；在 `patchVerge` 的
  `enable_system_proxy` 变化时触发，内核启动成功也应用一次；内核停止/应用退出时复位
  （用 `sysproxy` 的 `GuardMonitor` 或简单退出清理）。
- 新增模块函数（示意）：`Native.enableSystemProxy(enable: bool) -> Result<(), String>` 或并入
  `patchVerge` 的效果；web 替身拒绝。
- 可本地证明的验收仅限于：
  - 用隔离的 `GSETTINGS_BACKEND=keyfile`/`XDG_CONFIG_HOME`（或临时 HOME + dbus/dconf profile）
    让 `gsettings set/get` 读回 `mode='manual'`、`http/https/socks host=127.0.0.1 port=<mixed>`、
    `ignore-hosts` 列表；关闭后 `mode='none'`；若该隔离在实现时验证可行，作为强证据；否则只能
    在真实会话上做侵入式读回并复位，风险高；
  - KDE 分支只能用假 `kwriteconfig` 脚本在 PATH 上断言参数（属于替身，不满足真实环境验证）；
  - 无桌面 CI/nsh 测试无法验证真实应用走代理。
- 粗估 **8–12 人时**（本地 Sysopt 子集 + 错误处理 3–4；设置页开关/状态/失败提示 1–2；
  gsettings 隔离测试与清理 2–3；剩余在 KDE/guard/多平台对齐，若要求全部对齐会翻倍到 20+）。
- 因此推荐：**P3 不做；P4 与 service/TUN 一起做**，届时按上游 `sysopt.rs` + `proxy_control.rs`
  移植完整生命周期。

---

## 8. 建议的推进顺序与理由

1. **#1 订阅导入/更新/切换**（最优先）：它是唯一需要新建“写盘 → 渲染 → 内核热载/回滚”公共
   事务的增量；先做它能把后续 #4（设置 Clash 配置）的耦合点一次设计对，且能立刻让 P2 的
   代理页/首页看到真实订阅内容。内部先落地 §0.1 的配置生效管线、profile 存储写原语和本地 HTTP
   测试脚手架。
2. **#2 规则页 与 #5 结构化日志**（并行）：都是只依赖 P2 已有数据的读取型增量，文件互不重叠
   （`api/rules` 已存在，日志只扩展 `core/logs.rs`+页面），容易在一个轮次内各自独立验收，适合
   并行委派。
3. **#4 设置页 Clash 配置**（等 #1 的公共管线合并后）：复用同一事务入口；先做 mixed-port +
   log-level + 外部控制两处保存，再视时间补 socks/http 与 allow-lan/ipv6/unified-delay。
4. **#3 连接页 与 #6 测试页**（可与 #4 交叉并行，或顺序做）：
   - #3 需要改造 `api/streams.rs` 的 `/connections` 泵，和第 1 的 store 无交集，但要认真验证
     真内核 CONNECT 连接下的 live 流（项目记忆 #5430）；建议留给能长时间跑真内核验证的会话。
   - #6 的 `testDelay` 需要加 TLS 依赖并改 `Cargo.toml`；应与 #1 的 `url` 依赖改动错开或合并
     提交，避免 Cargo.toml 冲突；UI 卡片与代理页按钮可在后端就绪后独立做。
5. **#7 系统代理**：P4，不占 P3 排期。

**并行建议**：
- 可并行：`#2 规则页` ∥ `#5 日志` ∥（在公共管线/后端完成后）`#3 连接页`与 `#6 测试页` 的 UI；
- 不宜早期并行：`#1` 与 `#4` 在公共生效管线落地前不要各写一套写盘/热载逻辑；
- Cargo.toml 改动（#1 的 `url`，#6 的 TLS 依赖）建议串行或由同一人先落，避免冲突。

## 9. 最危险的点（按风险排序）

1. **订阅/配置变更的一致性事务（#1 与 #4 共用）**：`profiles.yaml` 索引、`profiles/<uid>.yaml`
   正文、`config.yaml`、`clash-verge.yaml`、内存 draft、内核运行时状态六者要在并发操作和失败路径
   上保持一致；且 `render::generate_at` 现在开头就会 `store.reload()` 把未落盘的草稿冲掉，
   必须先改清楚“草稿渲染”还是“先写盘再渲染”，并给每个失败点写回滚测试。这里做错的表现是
   “界面显示已切换但内核用旧订阅 / profiles.yaml 指向不存在的文件 / 写坏配置后内核起不来”。
2. **连接页的高频全量 ws 流与线程边界（#3）**：每秒整份连接列表的解析/差分/写 Signal 要与
   现有流量/内存/连接数流共用 2-worker 共享 tokio runtime，写 Signal 只能回引擎线程（沿用
   mpsc→引擎 async fn 的既有模式）；同时还要保证 `connections_count` 行为不变、真内核里只有
   CONNECT 隧道连接才出现（#5430），否则很容易在“测试里没有连接”或“真机上高频更新卡界面”
   之间反复。
3. （若把 #7 强行拉进 P3）**系统代理**在无桌面环境不可端到端验证，且与 P4 service/TUN 生命周期
   重复改造；因此作为风险控制直接推到 P4。

## 10. 待确认的决策点

- **D1（推荐：首页卡片）**：上游没有独立的“测试页”，网站连通性测试是首页的 `TestCard`；
  本规划把测试列表放首页，把“全部组测速”放代理页页头。若希望单独做成一个侧栏页面，需要
  改导航（上游 `_navigation-meta.ts` 无该路由）并额外增加页面壳，约 +1 人时。
- **D2（推荐：推到 P4）**：系统代理开关是否在 P3 只做 Linux/gsettings 最小版？按上述评估，
  无桌面环境只能证明 gsettings 键值读写，无法完成用户要求的真实端到端验证，且与 P4 耦合；
  建议 P3 不做、P4 与 service/TUN 一起做。
- **D3（推荐：P3 不做订阅代理重试与定时更新）**：导入/更新只走直连；`PrfOption` 的
  `with_proxy/self_proxy` 读回但不实施三策略重试；自动定时更新（`clash-verge-task`）推后；
  不创建上游的每订阅 5 个伴生 profile 条目（依赖现有全局 Merge/Script 回退）。这些都会让
  P3 工作量明显上升。
- **D4（推荐：先 mixed-port + log-level + 外部控制）**：设置页 Clash 配置的 socks/http 端口
  需要联动 `verge_socks_enabled`/`verge_http_enabled` 两处配置；是否 P3 一起暴露由时间决定
  （+0.5–1h）。TUN 字段与 service 一律不显示（P4）。
- **D5（推荐：把 mode 持久化并入 #4）**：首页模式卡现在只 PATCH 运行时，重启后回到
  `config.yaml` 的 `mode`；上游 `change_clash_mode` 会同时保存配置层。是否在 #4 顺手把
  `mihomoPatchConfig` 的 `mode` 也写到 `IClashTemp`（约 +0.5–1h），请在开工前确认。
