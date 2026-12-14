# P2 运行时：设计与工作量评估

P2 的目标（`README.md`、`ext/clash-verge-native/src/lib.rs`）：**config store、core manager、mihomo API client、
启动内核前拿到 `CoreExecutionGuard`**，最终让首页与代理页显示真实数据而不是占位。

这份文档只描述设计与评估，不含代码改动。所有结论都标了上游/本仓库的文件路径与符号；读代码时的 rev 是
`ext/clash-verge-native/Cargo.toml` 里锁定的那个（`56cae8e9…`，上游 `2026-12-13`）。

---

## 0. 结论摘要

1. **能复用的比想象的多，但关键的两块在 `src-tauri` 里，不在 crate 里。** 上游把"业务逻辑"拆成了
   `crates/clash-verge-*`（纯 Rust、无 Tauri），把 `IVerge` / `IClashTemp` / `CoreManager` / `service` 留在
   `src-tauri/src`（Tauri 应用本体）。所以：配置的**类型与默认值**要抄，profile 的**类型与渲染器**可以直接依赖。
2. **`tauri-plugin-mihomo` 不能"部分依赖"**：它的 `Cargo.toml` 里 `tauri = "2"` 是无条件的、没有 feature 开关，
   `build.rs` 还依赖 `tauri-plugin`。但它的 `models.rs` / `stream.rs` / `error.rs` 三个文件**零 Tauri**，
   `mihomo.rs` 里只有 3 处 Tauri（一个 import、一个 `tauri::async_runtime::spawn`、ws 回调的
   `InvokeResponseBody` 类型）。结论是 **fork 三个文件 + 改造 ws 回调签名**（~0.5–1 天），比从零写省 3–4 天。
3. **service 不是 P2 必需品。** sidecar 模式（自己 spawn mihomo 子进程）在 Linux 上完全自洽：mihomo 用
   `external-controller-unix` 暴露一个 unix socket，客户端不经过 TCP、不需要 secret。TUN 才需要特权 service，
   而 P2 不碰 TUN。
4. **NSH 侧有一个必须先解决的构建约束**：另一个会话为了让 `nsh run --target web`（截图链路）能编译，已经把
   上游 crate 全部收进 `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`。这意味着 **P2 的运行时在 web
   target 上不存在**，截图不能拍到真实数据。P2 的验收必须换到 `nsh run --target tui` 或 `nsh test`（headless）+
   `cargo test`，见每层的"验收"小节。
5. 四个增量可以独立验收；**最危险的是 P2-C（内核进程与互斥）**，因为它同时牵涉子进程生命周期、三处锁、以及
   和 Tauri 客户端抢同一个端口/socket。
6. **`CoreExecutionGuard` 已经在我们手上**：`clash_verge_service_ipc`（`features = ["client"]`）是既有依赖，
   `reserve_sidecar()` 不需要凭证、锁的是 `/tmp/clash-verge-service.core-execution.lock`，系统级共享。
   所以"启动前拿 guard"不是工作量，是接线。

---

## 1. 事实基线（读代码得到，不含推测）

### 1.1 数据目录与文件名

| 项 | 值 | 依据 |
|---|---|---|
| app home | `dirs::data_dir()/<APP_ID>` | `src-tauri/src/utils/dirs.rs:28 app_home_dir()`；`APP_ID` 见 `:12` / `:17`（debug 用 `.dev` 后缀） |
| 主配置 | `<home>/config.yaml` | `dirs.rs:21 CLASH_CONFIG`、`:101 clash_path()` |
| 应用配置 | `<home>/verge.yaml` | `dirs.rs:22 VERGE_CONFIG`、`:105 verge_path()` |
| profile 索引 | `<home>/profiles.yaml` | `dirs.rs:23 PROFILE_YAML`、`:109 profiles_path()` |
| profile 正文 | `<home>/profiles/<file>` | `dirs.rs:50 app_profiles_dir()` |
| 生成的运行时配置 | `<home>/clash-verge.yaml` | `src-tauri/src/constants.rs:58 files::RUNTIME_CONFIG`、`config/config.rs:242 write_runtime_file()` |
| 图标 | `<home>/icons/` | `dirs.rs:54` |
| 日志 | `<home>/logs/`、`<home>/logs/sidecar/sidecar_latest.log` | `dirs.rs:77`、`:129`、`:143 clash_latest_log()`（按 `RunningMode` 选文件，`:144-147`） |
| 加密钥 | `<home>/.encryption_key`（32 字节随机） | `dirs.rs:155 get_encryption_key()` |
| Linux sidecar IPC | `<home>/verge-mihomo.sock` | `dirs.rs:196 sidecar_ipc_path_for()` |

本仓库的 app id 是 `io.github.clash-verge-rev.clash-verge-nsh`（`nsh.json`），所以数据目录和 Tauri 版
（`io.github.clash-verge-rev.clash-verge-rev`）天然隔离——**这也意味着 P2 不会读到用户在 Tauri 版里的配置**，
"从 Tauri 版导入"是 P6 的事，但 P2 的验收必须自己造数据。

NSH 自己也能给出这个目录（`nsh_core::app_dirs::data_dir()`，`~/Work/OSS/nsh` 的
`crates/nsh-core/src/app_dirs.rs:28`，语义是"平台数据目录/<app id>"），与 P1 里手算 `XDG_DATA_HOME` 的实现
（`ext/clash-verge-native/src/lib.rs: data_dir()`）一致，但用 NSH 的接口更省事，且能自动覆盖 Android 的
`filesDir/nsh/<id>`。

### 1.2 四层配置

上游把配置分成四层，每层一个 `Draft<T>`（`clash-verge-draft`，纯 Rust），由 `Config` 单例持有：

```rust
// src-tauri/src/config/config.rs:32
pub(crate) struct Config {
    clash_config: Draft<IClashTemp>,     // config.yaml：mihomo 的 GUI 侧设置
    verge_config: Draft<IVerge>,         // verge.yaml：应用设置
    profiles_config: Draft<IProfiles>,   // profiles.yaml：订阅索引
    runtime_config: Draft<IRuntime>,     // 内存：渲染出的运行时配置，不落盘到该结构
}
```

- `Config::global()`（`:45`）用 `tokio::sync::OnceCell` 懒初始化；`Config::clash()/verge()/profiles()`
  （`:59/63/67`）clone 出 `Draft<T>` 句柄。
- `CONFIG_WRITE_LOCK`（`:39`）是跨层事务锁；`DraftTransaction`（`crates/clash-verge-draft/src/lib.rs:200`）
  提供 `begin/commit/rollback`。
- 写盘是**原子替换**：`save_yaml_str`（`src-tauri/src/utils/help.rs:143`）先写 `path.tmp-<pid>-<nanoid>`，
  `fs::rename` 覆盖；读盘 `read_yaml`（`:14`）在 `with_encryption` 作用域里反序列化（`config/encrypt.rs:86`）。

**类型归属（关键）**：

| 类型 | 在哪 | 能否直接依赖 |
|---|---|---|
| `IProfiles` / `PrfItem` / `PrfOption` / `SubscriptionSchedule` | `crates/clash-verge-profile/src/lib.rs:132/21/62` | ✅ 可以直接用 |
| `IVerge`（verge.yaml，~100 字段 + `patch_config`） | `src-tauri/src/config/verge.rs:16` | ❌ 在应用本体，要抄 |
| `IClashTemp`（config.yaml，`Mapping` 包装 + `guard_*` 端口归一化 + `ClashInfo`） | `src-tauri/src/config/clash.rs:16/272` | ❌ 要抄 |
| `IRuntime`（渲染结果：`config: Option<Mapping>`、`exists_keys`、`chain_logs`、`dns_override`） | `src-tauri/src/config/runtime.rs:6` | ⚠️ 30 行，抄 |
| `Draft<T>`、`DraftTransaction` | `crates/clash-verge-draft/src/lib.rs:35/200` | ✅ |

`IVerge::template()`（`verge.rs:323`）就是"默认值从哪来"的答案：118 行、几乎每个字段都是 `Some(默认值)`，
例如 `theme_mode: "system"`、`clash_core: "verge-mihomo"`、`verge_mixed_port: 7897`、`app_log_max_size: 128`。
`IClashTemp::template()`（`clash.rs:57`）给 mihomo 的 GUI 侧设置：端口 7895/7896/7897/7898/7899、
`log-level: info`、`mode: rule`、`external-controller: 127.0.0.1:9097`、`secret: "set-your-secret"`、
`external-controller-unix`/`-pipe` = IPC 路径（`:85-94`）、`external-controller-cors` 里写死了
`tauri://localhost`（`:99-110`，**我们在 NSH 里应该有自己的 origin 或不限**）。

`IClashTemp::new()`（`:19`）读盘后做两件事：缺的键用 `template()` 补齐（`:29-34`），空 secret 补成
`set-your-secret`（`:37-42`）；然后 `guard()`（`:117`）把所有端口归一化成有效值。`get_client_info()`
（`:163`）产出 `ClashInfo { mixed_port, socks_port, port, server, secret }`（`:272`）——**这就是客户端要的连接
参数**，但它只覆盖 TCP 一种方式。

### 1.3 profile → 可读配置的渲染链

```
profiles.yaml (IProfiles)
  └─ current uid → profiles/<file>（remote/local profile 的 YAML 正文，Mapping）
       ├─ 合并链：merge（YAML 合并）/ script（JS，boa_engine）/ rules / proxies / groups
       ├─ 全局 Merge / Script（固定 uid "Merge"/"Script"）
       └─ + config.yaml（IClashTemp，GUI 侧覆盖：端口、external-controller、tun…）
            + verge.yaml 的开关（enable_tun_mode / enable_builtin_enhanced / verge_*_enabled …）
            + 可选 dns_config.yaml
  ──► clash_verge_config_render::render()  ──► RenderedConfig { config: Mapping, exists_keys, logs, discarded_keys }
  ──► resolve_provider_path_conflicts()（远程 provider 的本地化/去重）
  ──► mihomo_yaml::serialize()（serde_yaml_ng::to_string + fake-ip-filter 通配符加引号）
  ──► <home>/clash-verge.yaml   ←── 内核读这份，不读 profiles/*.yaml
```

关键符号：

- `enhance::render_runtime_config(profiles)`：`src-tauri/src/enhance/mod.rs:248`，返回
  `(Mapping, HashSet<String>, HashMap<String, ResultLog>, DnsOverrideState)`；内部 `get_config_values()`
  （`:76`）从 `Config::clash()`/`Config::verge()` 取开关，`collect_profile_items()`（`:134`）把 profiles 与
  合并链组装成 `RenderProfile`。
- 链上每个 item 的 YAML/JS 由 `enhance/chain.rs: load_chain_item()`（`:23`）读，带 mtime+len 缓存。
- 渲染器本体：`clash-verge-config-render::render(profile, settings, dns_config, execute_script)`
  （`crates/clash-verge-config-render/src/lib.rs:637`），类型 `RenderSettings`（`:49`）、`RenderProfile`（`:63`）、
  `ChainItem`/`ChainType`（`:34/40`）、`SeqMap`。**它是 crate，可以直接依赖**，且 `render` 的第四个参数是
  `impl Fn(String, serde_json::Value, String) -> Fut`——脚本执行器是**注入**的，我们用
  `clash_verge_profile_script::execute`（`crates/clash-verge-profile-script/src/lib.rs:47`，boa_engine）。
- `Config::generate_with_profiles()`（`config/config.rs:252`）是上游把这些串起来的地方；
  `write_runtime_file()`（`:241`）落盘；`generate_and_validate()`（`:154`）还会用内核
  `-t`（`CoreConfigValidator`，`core/validate.rs`）先验一遍，失败则回退默认最小配置。

**P2 要不要跑脚本？** `enable_builtin_enhanced` 默认 `true`（`verge.rs:375`），内置脚本链（`apply_builtin_scripts`）
会对很多订阅做改写；跳过它会得到一份和 Tauri 版不一样的配置。建议 P2 就接上 `render` 全家（脚本执行器是依赖，
不是工作量），否则后面必返工。

### 1.4 内核进程与互斥

**状态机**：`RunningMode { Service, Sidecar, NotRunning }`（`src-tauri/src/core/manager/mod.rs:57-62`），没有
"Starting"；启动中由 `core_starting` + readiness generation 表示（`mod.rs:177`、`state.rs:27-55`）。
`CoreFailure { StartFailed, ServiceCoreStopped }`（`mod.rs:75-80`）。`CoreManager`（`mod.rs:82-97`）由
`singleton!(CoreManager, CORE_MANAGER)`（`mod.rs:291`）拿到 `global()`。

**生命周期 API**（`src-tauri/src/core/manager/lifecycle.rs`）：`start_core()`（`:347`）、`stop_core()`（`:735`）、
`restart_core()`（`:781`）、`change_core()`（`:811`）、`continue_with_sidecar()`（`:371`）。
启动决策是纯函数 `startup_decision(status, service_required)`（`:39-53`）+ `prepare_startup()`（`:826`），
其中 **`service_required = verge.enable_tun_mode`**——这就是"service 是不是必须"的答案。

**配置切换**（`src-tauri/src/core/manager/config.rs`）：`apply_config()`（`:388`）分两条路——Service 走
`apply_config_by_service()`（`:404`），Sidecar 走 `reload_or_restart()`（`:444`），后者先
`reload_config()`（`:467` = `mihomo.reload_config(true, path)`，即 `PUT /configs?force=true`），失败才停进程重起。
**"热载优先、失败回落重启"是体验的一部分，不能省略。**

**日志**：`CLASH_LOGGER: Arc<LogRing>`（`manager/mod.rs:21`，ring 实现 `crates/clash-verge-logging/src/lib.rs:98`）。
Sidecar 模式从子进程的 stdout/stderr 逐行读入（`state.rs:290-318`），同时写
`logs/sidecar/sidecar_latest.log`；对外 `get_clash_logs()`（`state.rs:187`）按模式分流。

**版本**：没有独立"版本"接口，就绪探测直接调 mihomo `GET /version`（`state.rs:320-328`，30 次 × 100ms、
每次 400ms 超时，参数在 `state.rs:54`）。

**二进制与启动参数**（`state.rs:219-241`）：

- 名字来自 `IVerge::get_valid_clash_core()`（`config/verge.rs:296`，只允许 `verge-mihomo` / `verge-mihomo-alpha`，
  `:235 VALID_CLASH_CORES`）。
- **路径完全交给 Tauri**：`app_handle.shell().sidecar(clash_core)`（`state.rs:226`），对应
  `src-tauri/tauri.conf.json:17` 的 `bundle.externalBin: ["sidecar/verge-mihomo", …]`。仓库自己**不拼路径**。
- 参数：`-d <app home>`、`-f <clash-verge.yaml>`、unix 用 `-ext-ctl-unix <sock>`、Windows 用
  `-ext-ctl-pipe <pipe>`。
- 细节：spawn 前后临时 `umask(0o077)`（`:224`）；Windows 未提权时强制把 `tun.enable=false` 写进运行配置
  （`:36-52`）并给子进程套 Job Object（`:634`）。
- 子进程输出**必须立刻排空**（`state.rs:286-289` 的注释就是这个坑），否则 pipe 满会把内核卡死。

**三处互斥**（互相独立，语义不同）：

| # | 名字 | 实现 | 路径 | 作用域 |
|---|---|---|---|---|
| a | App 单例 | `flock(LOCK_EX\|LOCK_NB)`，Windows `LockFile`（`src-tauri/src/utils/server.rs:313-345`），文件 0600 + `O_NOFOLLOW`（`:286-311`） | `<app home>/singleton-instance.lock`（`:23`），旁边 `<app home>/singleton-instance.json` 记 port+token | **每个 app home 一份** → 不同 identifier 互不影响 |
| b | core-execution | `flock` 于 `/tmp/clash-verge-service.core-execution.lock`（`clash-verge-service-ipc/src/execution.rs:150-170`，文件 0444、`O_NOFOLLOW\|O_NONBLOCK`，`:173-196`） | `/tmp`（Windows 在 `%WINDIR%\Temp`） | **全机一份**，Service 与任何 Sidecar 共享 |
| c | Service 单 owner | 进程锁 `flock`（`service-ipc/src/core/owner.rs:111-163`）；"只允许一个 active owner" 不是锁，是 `active-owner.json` 的接管语义 | 锁 `/run/clash-verge-service/clash-verge-service.owner.lock`；状态 `/var/lib/clash-verge-service/active-owner.json` | Service 进程唯一；owner 由 uid/SID 决定 |

**`CoreExecutionGuard` 在哪、是什么、保证了什么**：它是 **service-ipc crate 里的类型**
（`clash-verge-service-ipc/src/execution.rs:12-18`：unix 持一个 `File`，Windows 持 `Reservation`），不是上游应用自己的。

- 获取：应用侧在 `start_core_by_sidecar` 的**第一行**调 `clash_verge_service_ipc::execution::reserve_sidecar()`
  （`core/manager/state.rs:198`）；service 侧是 `CoreExecutionGuard::acquire()`（`service-ipc/src/core/manager.rs:378`）。
- `reserve_sidecar()`（`execution.rs:345`）是 `pub async fn`，**不需要任何凭证**，等于
  `check_sidecar_available()?` + `CoreExecutionGuard::acquire()?`；`check_sidecar_available()`（`:259`）会先探
  service 是否在线、是否 core_busy。
- 它保证的是**系统级"同时只有一个 core 执行者"**：Service 与任何 Sidecar 共用同一把文件锁。所以它同时挡住了
  Tauri 版客户端和 NSH 版客户端同时跑内核的情况（同机、任意 uid 只要对 `/tmp` 有访问权）。
- 释放：`release_after_exit(pid, oneshot)`（`:79-97`）——即使 kill 信号/事件失败，也要等 `kill(pid,0)==ESRCH`
  才 drop，每 50ms 轮询一次。
- **本仓库已经在依赖它**：`ext/clash-verge-native/Cargo.toml` 的
  `clash_verge_service_ipc = { rev = "a9fc7314…", default-features = false, features = ["client"] }`。
  也就是说 **P2 拿 guard 是零新增依赖、一行调用**。

**service 的形态**（P2 不用，但要知道边界）：独立进程，Linux 是 systemd unit（`service-ipc/src/bin/install_service.rs:847-871`，
模板 `Type=simple`、`RuntimeDirectory=clash-verge-service`、`Restart=always`），macOS launchd，Windows SCM。
IPC 是 HTTP over UDS / named pipe（`kode-bridge`），服务端 socket 固定 `/run/clash-verge-service/service.sock`
（`service-ipc/src/lib.rs:44-50`）——**编译期常量，不可改路径**。`client` feature 提供 `connect/get_version/get_status/
start_clash/stop_clash/get_clash_logs/stage_runtime/read_runtime_file/set_system_proxy/inspect_installation` 等
（`service-ipc/src/client/mod.rs:182-358`），**不依赖 Tauri，runtime 是 tokio**。
Service 模式下 mihomo 的 REST socket 在 `/run/clash-verge-service/users/<uid>/verge-mihomo.sock`
（`service-ipc/src/core/paths.rs:213-219`）。

**非 root 想用 TUN 就必须装 service**：`RunState::tun_capable() = is_admin || service_usable()`
（`src-tauri/src/core/runstate/health.rs:66-69`），不可用时启动前会 `Config::disable_tun_and_persist()`
（`lifecycle.rs:404-483`）。P2 不碰 TUN，所以这条不阻塞。

**`core/runstate/*` 是什么**：启动**决策输入 + UI 真相源**，不是互斥。`env.rs:9-23` 的 `RunStateEnv` trait 已经把
6 个外部副作用做成注入式（`RealEnv` 在 `:25-108`，`FakeEnv` 供测试）；`health.rs` 给出 `ServiceHealth`/`RunState`
与 `service_usable`/`tun_capable`；`probe.rs` 是纯函数分类（`:43-111`）；`owner.rs` 的 `OwnerWatch`（`:46-104`）
连续 3 次坏样本才判定丢所有权。**这些文件几乎零 Tauri，是整个 core 层最容易整体搬走的部分**——但 P2 只需要
`RunningMode` 这一个概念，不需要 runstate 全套。

### 1.4b 对 Tauri 的依赖点（决定能不能搬）

| 位置 | 依赖 | 性质 |
|---|---|---|
| `core/manager/state.rs:22,205,322,387` | `tauri_plugin_mihomo::{MihomoExt, Mihomo}` | **硬**：`Mihomo` 只能 `AppHandle::mihomo()` 取；但它语义上只是"走 UDS 的 REST 客户端"，可替换 |
| `state.rs:23,166,226-345` | `tauri_plugin_shell`：`sidecar()` 路径解析 + `CommandEvent` 流 + `child.kill()/pid()` | **硬（编译期）**，但只用了 4 个能力 → `tokio::process` 1:1 替换 |
| `state.rs:225,503`；`lifecycle.rs:846`；`service.rs:494` | `tauri_plugin_clash_verge_sysinfo`：`is_current_app_handle_admin`、`current_gid`、`umask`、`set_app_core_mode` | 可替换（`libc`/`nix`）；`set_app_core_mode` 只是 UI 通知 |
| `config.rs`、`lifecycle.rs`、`service.rs` 多处 | `Handle`（`core/notify/handle.rs:34-103`）：`app_handle/mihomo/notice/refresh_*/is_exiting` | 可替换：事件总线 + `AtomicBool` |
| `utils/dirs.rs:38` | `tauri::Manager::path().resource_dir()` | 可替换（只用于 mac/win 找 service 二进制）；`app_home_dir` 本身不依赖 Tauri |
| `owner_identity.rs` 全文 | 无 Tauri | 可直接抄 |
| `runstate/{health,probe,owner}.rs` | 无 Tauri（只有 `specta::Type` derive） | 可直接抄 |

### 1.5 mihomo API client

上游**不自己写 HTTP 客户端**，用 `tauri-plugin-mihomo`（`src-tauri/Cargo.toml:98`，rev `7e4fa86…`），
TS 侧还有一份 `tauri-plugin-mihomo-api`（`package.json:78`）直接从前端调。

- 传输：`Protocol::Http` 或 `Protocol::LocalSocket`（`src/models.rs:64`）。**上游只用 LocalSocket**
  （`src-tauri/src/lib.rs:70-74`：`.protocol(Protocol::LocalSocket).socket_path(IClashTemp::guard_external_controller_ipc())`）。
- LocalSocket 下 reqwest 的 `.unix_socket(path)` / `.windows_named_pipe(path)`（`src/mihomo.rs:217-236`），
  URL 固定 `http://localhost/<path>`（`:248-261`），**不带 secret**（`:263-274` 只在 HTTP 模式加
  `Authorization: Bearer`）。
- WebSocket 在 LocalSocket 模式下是"已连 socket 上做 ws 握手"（`:294-327`、`:463-479`）；HTTP 模式把 secret 放在
  query `?token=`（`:300-302`）。
- 端点覆盖面：`/version`、`/configs`（GET/PATCH/PUT reload）、`/proxies`、`/proxies/:name/delay`、
  `PUT /proxies/:group`（选节点）、`/group`、`/providers/proxies`（含 PUT 更新、healthcheck）、`/providers/rules`、
  `/rules`、`/connections`（GET/DELETE）、`/restart`、`/upgrade*`、`/cache/fakeip|dns/flush`，以及 4 条 ws：
  `/traffic`、`/memory`、`/connections`（含只取 count 的变体）、`/logs`。
- **它不能"部分依赖"**：`Cargo.toml:12` 的 `tauri = "2"` 无条件、无 `[features]`；`build.rs` 依赖
  `tauri-plugin`。零 Tauri 的是 `models.rs`（1121 行，全部响应类型）、`stream.rs`（172 行）、`error.rs`（80 行）；
  `mihomo.rs` 只有 3 处 Tauri（`:19` 的 import、`:518` 的 `tauri::async_runtime::spawn`、ws 回调签名里的
  `InvokeResponseBody`，见 `:405-416` 与 `:557-646`）。
- 上游的选择：代理页/首页**不直接**用 `/proxies`，而是走 `getProxyView` command
  （`src-tauri/src/cmd/proxy.rs:24`）→ `feat/proxy_view.rs:14 load_proxy_view()`，把 mihomo 的原始结构重排成
  `clash-verge-proxy-view::ProxyViewV1`（crate，`crates/clash-verge-proxy-view/src/lib.rs:46 into_view()`）。
  这个重排处理了 group 成员解析、provider 去重、排序——**复用它是省钱的关键**。

### 1.6 NSH 的调用边界（nsh 0.9.0，源码 `~/Work/OSS/nsh` 的 tag `v0.9.0`）

`#[module]` 的函数有**三种运行方式**，由签名决定（`crates/nsh-core/src/element/module.rs:1-9`，docs
`website/docs/rust.md:409-433`）：

| 签名 | TSX 看到 | 运行位置 | 用途 |
|---|---|---|---|
| `pub fn f(..) -> T` | 同步返回值 | 在 TSX 调用里 | 读缓存、拼字符串 |
| `pub fn f(.., cx: &mut ModuleCx) -> T` | `Promise<T>` | UI 之后按序（op） | 需要平台服务 |
| `pub async fn f(..) -> Result<T, E>` | `Promise<T>`，`Err` 变 reject | 引擎线程上的 task | I/O、等待 |
| `pub fn f(.., cx) -> Signal<T>` | `Accessor<T>`（`() => T`） | — | Rust 持有、TSX 只读的响应式状态 |

其它要点：

- **tokio 运行时是现成的**：`nsh-engine` 在没有外部 runtime 时用 `new_multi_thread().worker_threads(2).enable_all()`
  的共享 runtime（`crates/nsh-engine/src/lib.rs:1613 shared_runtime()`，`:2989-2992` 装配）。
  `nsh_core::background(fut)` = `tokio::spawn`、`nsh_core::blocking(f)` = `spawn_blocking`
  （`crates/nsh-core/src/element/ambient.rs:1757` 与 `:1775`）。**所以 reqwest/tokio-tungstenite/spawn 子进程都能用。**
- **`Signal` 是引擎线程绑定的**（`Rc<RefCell<…>>`，见 `crates/nsh-core/src/element/reactive.rs`），
  普通线程/tokio worker 里不能直接 `set`。跨线程拿到的数据要**回到引擎线程**：要么在 `async fn` 的
  `await` 之间（它就在引擎线程上）写，要么用 `Callback::post`（下一轮 JS turn）推给 TSX。
- **`nsh test` 是 headless 的**：真引擎（同一个 reactive graph / renderer / QuickJS），没有窗口，
  "runs anywhere Cargo or the CLI runs, including Linux CI machines"（`website/docs/testing-and-trace.md:10`），
  并且能用 `modules` 假造 native 模块的导出（`:225-262`）。
- **`nsh run --target tui` 不需要 GTK/显示器**：同一个 core、同一份 native module，渲染到终端
  （`website/docs/tui.md:10-35`）。这是本机（无桌面环境）看真实数据的手段。
- **web target 上没有我们的 Rust**：P1 遗留 + 另一会话的 `cfg(not(wasm32))` 改动决定了这一点。
  所以"用 web target 截图看真实数据"这条路 P2 走不通（见风险 R1）。

---

## 2. 分层：四个可独立验收的增量

四个增量按依赖顺序排列，每个都能单独交给一个人做完、单独验收。下面每一层都写了"做什么 / 动哪些文件 /
TSX 侧看到什么 / 验收怎么在本机证明"。

### P2-A：数据目录 + 配置存储（`verge.yaml` / `config.yaml` / `profiles.yaml`）

**做什么**

1. 把"目录"抽成可注入的值：`Paths { home, profiles, logs, runtime_config, core }`。生产用 NSH 的
   `nsh_core::app_dirs::data_dir()` 优先、回退到 P1 现有的手算逻辑；测试用 `Paths::at(tmp)`。
   **不要写成全局不可注入的常量**，否则每一层测试都只能靠改环境变量。
2. 配置四层：`Draft<IClashTemp>` / `Draft<IVerge>` / `Draft<IProfiles>` / `Draft<IRuntime>`，放在一个
   `Config` 单例里（`tokio::sync::OnceCell`），外加一个 `CONFIG_WRITE_LOCK: Mutex<()>` 做跨层事务。
   直接依赖 `clash-verge-draft`（`Draft` / `DraftTransaction`）。
3. 读写原语：`read_yaml<T>` / `read_mapping`（带 `apply_merge`）/ `save_yaml` / `save_yaml_str`，**原子替换 + 保留
   文件权限**。照抄 `src-tauri/src/utils/help.rs:143` 的做法（tmp 文件 + `rename`）。YAML 用 `serde_yaml_ng`
   （与上游同一解析器，避免"上游能读我们不能读"）。
4. `IVerge` / `IClashTemp` 的**裁剪副本**：只保留 P2 页面要用的字段（建议 `IVerge` 先留 ~35 个：
   `language/theme_mode/clash_core/enable_tun_mode/enable_system_proxy/verge_*_port/enable_external_controller/
   start_page/app_log_*/auto_close_connection/enable_builtin_enhanced/test_list/home_cards`），`template()` 里的默认值
   **逐字段对齐**上游（`config/verge.rs:323`），否则以后导入 Tauri 版配置会语义不一致。省略的字段读进来会被
   `serde(default)` 丢掉——这一点要在文件头注释里写清楚，P2 的保存会**丢未知字段**，所以 P2 阶段不要把一个真实的
   Tauri `verge.yaml` 拷进来用。
   `IClashTemp` 比 `IVerge` 重要：`guard()`（`config/clash.rs:117`）的端口归一化（0 → 默认、字符串端口）和
   `get_client_info()` → `ClashInfo`（`:272`）是 P2-C/D 的输入。
5. 首次启动初始化：`ensure_defaults()`（对应 `config/config.rs:132 ensure_default_profile_items()`）——profiles.yaml
   里补上固定 uid 的 `Merge` / `Script` 两条（`crates/clash-verge-profile/src/lib.rs:19` 的 `PrfItem`）。

**动哪些文件**（全在 `ext/clash-verge-native/src/`）

| 文件 | 内容 |
|---|---|
| `store/dirs.rs`（新） | `Paths`，路径常量与 `app_home_dir` 的回退 |
| `store/io.rs`（新） | `read_yaml` / `read_mapping` / `save_yaml_str`（原子写） |
| `store/verge.rs`（新） | `IVerge` 裁剪版 + `template()` + `patch_config()`（`patch_opt_field!` 宏，`config/mod.rs:22`） |
| `store/clash.rs`（新） | `IClashTemp` + `template()` + `guard_*` + `ClashInfo` |
| `store/mod.rs`（新） | `Config` 单例、`ensure_defaults`、`reload`、`save_all` |
| `lib.rs`（改） | `mod store;` + 新 module 函数（下表） |
| `app/src/pages/RoutePage.tsx` 或未来的设置页（改） | 展示这些值 |

**TSX 侧看到什么**

```ts
// 同步（无 I/O，读内存快照）
Native.appInfo()      // { dataDir, corePath, mixedPort, externalController, secret, clashCore, logLevel }
Native.verge()        // 当前 IVerge 的 JSON
// 异步（写盘）
await Native.patchVerge(JSON.stringify({ theme_mode: "dark" }))  // Promise<IVerge>
await Native.reloadConfig()                                      // 重新从盘上加载
```

**验收（本机可证）**

1. `cargo test --manifest-path ext/clash-verge-native/Cargo.toml`（新增 `tokio = { features = ["rt", "macros"] }`
   + `tempfile` 作 dev-dependency），用 `Paths::at(tmp)`：
   - 空目录 `ensure()` → 三个文件都出现，`verge.yaml` 首行是 `# Clash Verge Config`，`config.yaml` 里
     `mixed-port: 7897`、`external-controller: 127.0.0.1:9097`、`secret: set-your-secret`；
   - `patchVerge({"mixed-port":…})` 后 `reload()` 读回一致；未提供的字段不变（`patch_opt_field!` 语义）；
   - 把 `verge.yaml` 写成 `{{{` → `reload()` 不 panic、回退 `template()`，且**不覆写原文件**；
   - 同一个文件并发 8 次 `save_yaml_str` → 最后内容完整、无残留 `*.tmp-*`。
2. `nsh run --target tui` → 设置页显示真实路径；终端里 `sed -n '1,6p' ~/.local/share/io.github.clash-verge-rev.clash-verge-nsh/verge.yaml`。

**这一层不做的**：`webdav_*` 三个字段的 AES-GCM 加密（`config/encrypt.rs`）、`profiles.yaml` 里的 home URL 归一化、
迁移逻辑（`utils/init.rs`）。写进报告的"P2 未覆盖"清单即可。

### P2-B：profile → 可被内核读的 `clash-verge.yaml`

**做什么**

复制上游的"渲染链"三个文件 + 一个薄壳：

1. `store/profiles.rs`：`load_profiles`（`src-tauri/src/config/profiles.rs:72`）、`save_profiles`（`:118`）、
   `current_mapping`（`:217`）、`append_item` / `reorder` / `plan_delete_item`（`crates/clash-verge-profile` 已有）。
   P2 只需要"读现有 profiles.yaml + 当前 profile 的正文"，**远程下载（`config/prfitem.rs:172 download_subscription`）
   推到 P3**。
2. `render/chain.rs`：`load_chain_item`（`src-tauri/src/enhance/chain.rs:23`，带 mtime+len 缓存）——40 行，照抄。
3. `render/mod.rs`：`render_runtime_config`（`src-tauri/src/enhance/mod.rs:248`）的裁剪版：
   `default_profile()`（`:30`）、`collect_profile_items`（`:134`）、`get_config_values`（`:76`）→ `RenderSettings`。
   **全量调用 `clash_verge_config_render::render`**（`crates/clash-verge-config-render/src/lib.rs:637`），第四个参数传
   `clash_verge_profile_script::execute`（`crates/clash-verge-profile-script/src/lib.rs:47`）。
   去掉的只有：DNS 覆盖（传 `None`）、`Handle::notice`（改成写日志）。
4. `render/write.rs`：`Config::generate_with_profiles()`（`config/config.rs:252`）的等价物 ——
   `resolve_provider_path_conflicts`（`clash-verge-runtime-bundle`）→ `sanitize_tunnels_proxy`（`config.rs:325`，60 行）→
   序列化（`mihomo_yaml::serialize` = `serde_yaml_ng::to_string` + fake-ip-filter 引号修复，`config/mihomo_yaml.rs:5-53`）
   → 写 `<home>/clash-verge.yaml`。

**动哪些文件**：`store/profiles.rs`、`render/{mod,chain,write}.rs`（新），`lib.rs` 加 `generateConfig()`。
依赖全部已在 `ext/clash-verge-native/Cargo.toml` 里（`clash-verge-profile` / `-config-render` / `-profile-script` /
`-runtime-bundle`），**这一层零新增依赖**。

**TSX 侧看到什么**

```ts
await Native.generateConfig()   // Promise<{ path, keys, logs: Record<string, string[]> }>  失败时 reject，消息里带
                                // 是哪一步（读 profile / 跑脚本 / 写文件）
Native.profileSummary()         // 同步：{ current, items: [{uid, name, type, updated}], chain: {merge, script} }
```

**验收**

1. 单测：tmp home 里手写一份"订阅"（2 个 proxies、1 个 proxy-group、2 条 rules）+ `Merge`（`mode: global`）+ `Script`
   （`main` 里把 `log-level` 改成 `debug`），调用 `generate_config()`：
   - 输出里 `proxies` 长度 2、`proxy-groups` 长度 1、`rules` 长度 2；
   - `mixed-port` 等于 `config.yaml` 里的值（证明 GUI 侧覆盖生效）；
   - merge 与 script 都跑过：它们各自设的**非 app 拥有**键出现在输出里（`mode`/`log-level` 不在这类里——
     它们是 `CONTROL_PLANE_KEYS`，会被改回 GUI 的值并在该链项的日志里留 warn，见 `docs/render.md`「渲染结果的归属」）；
   - 换掉 `config.yaml` 的端口再生成一次 → 输出跟着变。
2. 端到端（需要内核二进制，见 P2-C0）：`<core> -t -d <tmp home> -f <home>/clash-verge.yaml` 退出码 0。
3. `nsh run --target tui` → profiles 页显示 current 与链；点"生成"后终端能看到 `clash-verge.yaml` 的 mtime 变化
   与键数。

### P2-C：内核进程管理与互斥（最危险的一层）

**先说 C0（半小时，前置）**：内核二进制定位。NSH 没有 Tauri 的 `bundle.externalBin`，所以要自己定：
`<home>/core/verge-mihomo`（P2 默认），并支持 `NSH_CLASH_CORE` 环境变量覆盖 + PATH 查找。
下载器（复用上游的 asset 映射与解包逻辑：`src-tauri/src/feat/core_upgrade.rs:175 package_url()`、
`:187 asset_base_name()`、`:313 stage_core()`）可以放到 C0.5——**但 B 的端到端验收需要它**，所以建议提前到 B 之前做。

**做什么**

1. `core/guard.rs`：启动第一行 `clash_verge_service_ipc::execution::reserve_sidecar().await?`，把
   `CoreExecutionGuard` 存进 `CoreManager`；停止时 `guard.release_after_exit(pid, oneshot_rx)`（`execution.rs:79`）。
   失败时把 `explain_core_occupancy()`（`state.rs:27-34`）的文案翻译成用户能懂的一句（"另一个客户端或 service
   正在使用内核"）。**零新增依赖。**
2. `core/mod.rs`：`CoreManager` 单例 —— `state: ArcSwap<RunningMode>`、`child: Mutex<Option<Child>>`、`pid`、
   `started_at`、readiness generation（照 `state.rs:27-55` 的位运算）。公开 `start/stop/restart/status`。
3. `core/spawn.rs`：`tokio::process::Command` spawn，参数与上游一致（`state.rs:230-241`）：
   `-d <home> -f <clash-verge.yaml> -ext-ctl-unix <home>/verge-mihomo.sock`（Windows 用 `-ext-ctl-pipe`）。
   要点：
   - **立刻起两个 reader task 排空 stdout/stderr**（`state.rs:286-289` 的坑），逐行喂 `LogRing` + 落盘
     `logs/sidecar/sidecar_latest.log`；
   - unix 下 spawn 前后临时 `umask(0o077)`（`state.rs:224`）；
   - 监听退出：`child.wait()` 回到 `NotRunning` 并记录 `CoreFailure`；
   - 重启前先移除旧 socket 文件（`PathBufExec::remove_if_exists`，`dirs.rs:322-336`）。
   ⚠️ `tokio::process` 需要在本 crate 显式开 feature（nsh-core 只开了 `net/io-util/sync/macros`）：
   `tokio = { version = "1", features = ["process", "rt", "time", "sync"] }`。
4. `core/ready.rs`：轮询 `GET /version`（30 次 × 100ms，单次 400ms 超时，照 `state.rs:320-328`），成功即
   `RunningMode::Sidecar`；超时则 kill + 释放 guard + 报 `StartFailed`。
5. `core/apply.rs`：`PUT /configs?force=true {path}` 热载，失败回落 `stop + start`（`config.rs:444-469` 的语义）。
6. `core/logs.rs`：`LogRing`（可直接依赖 `clash_verge_logging::LogRing`，`crates/clash-verge-logging/src/lib.rs:98`）。

**动哪些文件**：`core/{mod,guard,spawn,ready,apply,logs}.rs`（新），`lib.rs` 加 `coreStart/coreStop/coreRestart/coreStatus/
coreLogs`。

**TSX 侧看到什么**

```ts
Native.coreStatus()          // 同步：{ mode: "sidecar"|"notRunning", pid, since, version, lastError }
await Native.coreStart()     // Promise<void>，失败 reject（消息已翻译）
await Native.coreStop(); await Native.coreRestart()
Native.coreLogs()            // 同步：string[]（ring 最近 200 行）
```

首页/标题栏显示一个状态条；日志页先接 `coreLogs()`。

**验收**

1. `cargo test`（真内核，需要先跑 C0 下载到 tmp）：
   - `start()` → `mode == Sidecar`，`version()` 返回非空；
   - **第二个 `reserve_sidecar()` 必须失败**（证明互斥真的生效）；
   - `stop()` 后 `CoreExecutionGuard::is_held() == false`（`execution.rs:99`），且能再次 `start()`；
   - 把 core 路径指到一个不存在的文件 → `StartFailed`，且 guard 已释放（**不泄漏**，这条最容易写错）；
   - 这些测试必须串行（一把 `#[serial]` 或单个 `#[tokio::test]`），因为它们共用一个 `/tmp` 锁。
2. 手工：`nsh run --target tui` → 启动内核 → `curl --unix-socket <home>/verge-mihomo.sock http://localhost/version`
   返回 JSON；同时用 Tauri 版客户端启动一次 → NSH 侧应报"被占用"而不是两个内核抢 7897。

### P2-D：mihomo client + 首页/代理页真实数据

**做什么**

1. fork `tauri-plugin-mihomo` 的三个零 Tauri 文件到 `ext/clash-verge-native/src/mihomo/`：
   `models.rs`（1121 行，原样）、`stream.rs`（172 行，原样）、`error.rs`（80 行）。保留 GPL-3.0 文件头并注明来源
   commit。
2. 把 `mihomo.rs` 裁成 `mihomo/mod.rs`：删 `use tauri::ipc::InvokeResponseBody`（`:19`）、删 tests（`:1207-1523`）、
   把 4 条 ws 的回调从 `Channel<InvokeResponseBody>` 改成 `Fn(&str)` / `Fn(Vec<u8>)`（`:405-416`、`:557-646`），
   `:518` 的 `tauri::async_runtime::spawn` 换成 `tokio::spawn`。保留 `MihomoContext`（`:185`）与
   `update_socket_path`（`:375-402`）——内核重启后 socket 路径要同步给 client。
3. `api/mod.rs`：`#[module] Api`，先暴露首页需要的 7 个端点 + 2 条流（见 §1.5 的表）：
   `version / configs / proxiesAndProviders / rules / delay / selectNode / patchConfig / connections`。
   代理页的数据**走 `clash-verge-proxy-view`**（`crates/clash-verge-proxy-view/src/lib.rs:46 into_view()`），
   组装逻辑照抄 `src-tauri/src/feat/proxy_view.rs:14 load_proxy_view()`。
4. 流量与连接数：**不要**试图从 tokio 线程写 `Signal`（它是引擎线程绑定的 `Rc<RefCell>`）。两种可行写法，
   推荐后者：
   - (a) TSX 用 `timer` 每秒调一次 `Native.traffic()`（同步读最后一条缓存，WS 在后台跑）；
   - (b) `pub fn traffic(cx: &mut ModuleCx) -> Signal<Traffic>`：首次调用时 `spawn` 一个引擎侧 task，内部
     `tokio` ws 流 `await` 之间（仍在引擎线程）写 signal，TSX 用 `{traffic().down}` 直接响应。
5. TSX：首页 5 张卡（clashinfo / mode / current-proxy / traffic / connections-count），代理页 group 列表 +
   节点点击。**不要**在 P2 做：profile 卡（要订阅刷新）、ip 卡（第三方服务）、test 卡（自建 TCP 探测）、systeminfo 卡。

**动哪些文件**：`mihomo/{mod,models,stream,error}.rs`（新）、`api/{mod,signals}.rs`（新）、
`app/src/pages/Home.tsx`、`app/src/pages/Proxies.tsx`、`app/src/routes.ts`（占位改真页）。

**验收**

1. `cargo test`：`models.rs` 的反序列化用**真实抓的 JSON 快照**（`/proxies`、`/providers/proxies`、`/connections`
   各一份放 `tests/fixtures/`），断言字段齐全（尤其 `history[].delay`、`providers[].vehicleType`）。
   这份快照从真内核抓，避免"模型写了但字段名错"。
2. `nsh test`（headless，不需要 GTK）：用 `modules` 的 fake 导出（`website/docs/testing-and-trace.md:225-262`）
   断言：内核未启动时首页显示"未运行"；fake `version/configs/proxies` 后卡片显示真实数值；切 mode 触发
   `patchConfig` 调用参数正确。
3. 手工：`nsh run --target tui` + 一份真实订阅 → 首页显示版本、模式、当前节点、上下行速率；代理页点一个节点 →
   再用 `curl --unix-socket` 查 `/proxies/<group>` 的 `now` 已变。

---

## 3. 复用 vs 自写

| 能力 | 复用 | 自写 | 依据 |
|---|---|---|---|
| 配置草稿/事务 | ✅ `clash-verge-draft` | | `Draft`/`DraftTransaction`，纯 Rust |
| profile 类型 | ✅ `clash-verge-profile` | | `IProfiles`/`PrfItem`/`PrfOption` |
| 配置渲染（merge/script/seq/tun） | ✅ `clash-verge-config-render` + `clash-verge-profile-script` | | `render()` 的脚本执行器是注入的 |
| provider 路径冲突 | ✅ `clash-verge-runtime-bundle` | | `resolve_provider_path_conflicts` |
| 代理页视图重排 | ✅ `clash-verge-proxy-view` | 组装壳（~80 行，抄 `feat/proxy_view.rs`） | `ProxyViewInput::into_view` |
| 日志环形/落盘 | ✅ `clash-verge-logging` | | `LogRing`/`LoggerConfig` |
| 定时/重试/合并任务 | ✅ `clash-verge-task` | | `countdown`/`retry`/`scheduled_task` |
| 互斥（core 执行权） | ✅ `clash_verge_service_ipc::execution` | | `reserve_sidecar`/`release_after_exit` |
| mihomo 模型与 ws 传输 | ✅ 从 `tauri-plugin-mihomo` fork | ws 回调签名改写（~200 行） | 它的 `tauri` 无 feature 开关 |
| `IVerge` / `IClashTemp` | ❌ 在 `src-tauri`，不在 crate 里 | 裁剪副本 | 见 §1.2 |
| 内核进程管理 | ❌ `tauri_plugin_shell` 拿不到 | `tokio::process` + reader + readiness | 见 §1.4/§1.4b |
| 内核二进制定位/下载 | 抄上游 asset 映射与解包 | 自己定路径 | NSH 无 `externalBin` |
| service 管理 | 不需要（P2 不碰 TUN） | | `service_required = enable_tun_mode` |
| 事件总线（notice/refresh） | ❌ `Handle` 绑 Tauri | 用 `Signal` / `Callback::post` 推给 TSX | 见 §1.6 |

---

## 4. 风险清单（按"会不会让 P2 卡住"排序）

**R1（会卡验收，不卡实现）web target 上没有我们的 Rust。**
另一个会话已经把上游 crate 收进 `cfg(not(target_arch = "wasm32"))`（未提交的
`ext/clash-verge-native/Cargo.toml` 改动），因为 tokio 的 `net` 在 `wasm32-unknown-unknown` 上不编译。
后果：`nsh run --target web`（截图链路）里不存在这个 native module，**真实数据永远拍不到截图**。
替代：P2 的验收改用 `nsh run --target tui`（真引擎、真模块、只要终端）+ `nsh test`（headless）+ `cargo test`；
截图只用于 UI 视觉，不承诺真实数据。要拍真实数据截图，就得给 web 端写一个纯 TSX 的假数据源（P5 再说）。

**R2（会卡，但影响面清楚）内核二进制分发。** NSH 没有 `bundle.externalBin`，也没有 sidecar 概念。
P2 必须在 `<home>/core/` 自己放文件。替代方案（推荐组合）：优先 `NSH_CLASH_CORE` 环境变量 → `<home>/core/verge-mihomo`
→ PATH；首次启动从 GitHub Releases 下载（复用 `feat/core_upgrade.rs` 的 `asset_base_name`/`package_url`/`stage_core`，
`.gz`/`.zip` 解包 + 版本校验）。打包（P5）时再决定是预置、还是首次运行下载、还是让用户自己指定。

**R3（会卡，且难查）子进程生命周期与孤儿。** 宿主崩溃后 mihomo 可能继续跑：guard 的 flock 会随进程退出释放，
但内核还占着 socket 与 7897 端口，下一次启动会在 readiness 探测上看到一个"别人的"内核。替代：启动前检查
`<home>/verge-mihomo.sock` 是否有活进程 + 写 `<home>/core.pid`；探测到残留时明确提示而不是静默继续。
**不要**默认 `pkill verge-mihomo`——那会误杀 Tauri 版或 service 正在用的内核。

**R4（会卡调试）两个客户端互相踢。** guard 是系统级、且 Service 的 owner 只认 uid/SID（`structure.rs:77-81`），
与 app identifier 无关。同机上 Tauri 版与 NSH 版不能同时跑内核——这是**正确行为**，但用户会看到"启动失败"。
替代：把 `explain_core_occupancy` 的语义翻译成 UI 文案，并在设置页提供"服务状态"一行。

**R5（会慢慢坏）`IVerge`/`IClashTemp` 副本漂移。** 上游一改字段，我们的副本就落后，且 `mise run upstream:bump`
不会提示。替代：在这两个文件顶部记录上游路径 + 字段数；`upstream:bump` 脚本增加一步
"`git diff` 上游 `config/verge.rs` 的字段行数"并打印差异。

**R6（不会卡，但要提前决定）`enable_external_controller` 会把 TCP 端口渲染成空串**
（`crates/clash-verge-config-render/src/lib.rs:448-456`）。如果我们想用 `127.0.0.1:9097` 调试，要么在
`RenderSettings.enable_external_controller` 里传 `true`（与上游默认 `false` 不一致），要么调试时直接走 UDS。
推荐后者（`curl --unix-socket`），不要在渲染层开例外。

**R7（不会卡）NSH 共享 tokio 只有 2 个 worker**（`crates/nsh-engine/src/lib.rs:1613`）。YAML 解析、
脚本渲染、配置下载都是 CPU 活，必须走 `nsh_core::blocking`（= `spawn_blocking`），否则会饿死流量的 ws。

**R8（不会卡）端口默认值 7897/7898/7899 是全局可见的**。NSH 版与 Tauri 版用同一组端口；P2 已经有 guard 兜底，
但如果用户手动改端口，要在 `patchVerge` 时校验范围并提示占用。

---

## 5. 工作量

按"一个人、熟悉这份报告、本机可验收"估；会话轮次按一次会话 2–4 小时有效工作算。

| 增量 | 人时 | 会话轮次 | 风险 |
|---|---|---|---|
| P2-A 数据目录 + 配置存储 | 6–9 | 2–3 | 低。都是照抄 + 一个可注入的 `Paths` |
| P2-B profile 渲染 | 8–12 | 3–4 | 中。渲染器是现成的，坑在 `RenderProfile` 组装与 `settings` 取值 |
| C0 内核二进制定位（+可选下载器） | 2–4（下载器再加 3–5） | 1 | 中。解包/版本探测要照抄 |
| P2-C 内核进程管理与互斥 | 12–18 | 4–6 | **最高**。见 R3/R4，且测试必须串行 |
| P2-D mihomo client + 首页/代理页 | 10–16 | 3–5 | 中高。fork 的 ws 改写 + `Signal` 的线程边界 |
| 合计 | **38–59**（不含下载器） | 13–19 | |

**最危险的是 P2-C**：它同时涉及子进程生命周期、系统级锁、以及和其他客户端共享同一份资源；
而且它的失败模式（"内核起来了但客户端连不上"、"guard 泄漏导致再也起不来"）需要真实的失败复现，不能靠读代码发现。

建议顺序：A → C0 → C → B → D。把 C 提到 B 之前，是因为 **B 的端到端验收要用内核做 `-t` 校验**，
而 C 的守卫逻辑（互斥、孤儿）是最容易返工的部分。

---

## 6. 给用户的决策点

**D1（推荐：不包含）P2 是否包含 service / TUN？**
推荐 P2 只做 Sidecar，service 与 TUN 推到 P4。理由：`service_required = enable_tun_mode`，P2 不显示 TUN；
而 service 需要安装写 systemd unit / launchd / SCM，与 P2 的四个增量完全解耦。
代价：P2 首页的"TUN 模式"开关只能显示为"不可用（需 service）"。

**D2（推荐：`<home>/core/` + 首次下载，允许环境变量覆盖）内核二进制来源。**
备选：随包预置（仓库里不放 30MB 二进制，但 P5 打包脚本可以拉）；由用户手动指定（最省工作量，但验收要靠人手）。
推荐组合是因为它同时满足"本机能立刻验收"和"打包时不用改代码"。

**D3（推荐：fork 三个文件 + LocalSocket）mihomo 客户端怎么做。**
备选：从零写（3–5 天，且 `PATCH /configs` 的宽松反序列化容易踩坑）；用 TCP + secret（要多维护一条
`enable_external_controller` 的例外，见 R6）。
推荐 fork，因为 `models.rs` 1100 行就是协议本身，重写没有任何收益；LocalSocket 与上游一致，不需要 secret。

**D4（推荐：tui + headless 验收）P2 的验收标准。**
备选：等桌面环境就绪后再验收（会把 P2 卡在环境上）；或者给 web 端造假数据源（等于写两套）。
推荐 `cargo test`（Rust 层，含真内核）+ `nsh test`（headless UI）+ `nsh run --target tui`（人工看真实数据），
截图留在 P3 只做视觉回归。

---

## 附：开工顺序与每一步的产出

| 步 | 产出 | 能独立验收的点 |
|---|---|---|
| 1 | `store/`（Paths + io + verge + clash + Config） | `cargo test` 全绿；tui 里设置页显示真实路径与端口 |
| 2 | C0：内核定位（+下载） | `cargo test` 能拿到一个可执行的 `verge-mihomo -v` |
| 3 | `core/`（guard + spawn + ready + apply + logs） | 双 `reserve` 失败、stop 后 `is_held()==false`、socket 上 `/version` 可读 |
| 4 | `render/` + `store/profiles.rs` | 生成 `clash-verge.yaml` 且 `-t` 校验通过 |
| 5 | `mihomo/` + `api/` + 首页五卡 | tui 里看到真实版本/模式/节点/流量 |
| 6 | 代理页 + 节点切换 | `curl` 查 `now` 已变；`nsh test` 的 fake 用例覆盖切换调用 |

这份报告写完时，1 → 6 里第 1、4 步的依赖已经在 `ext/clash-verge-native/Cargo.toml` 里声明好了，
第 3 步的 guard 依赖也已存在；唯一需要新加的是 `tokio` 的 `process` feature 和两个 dev-dependency。
