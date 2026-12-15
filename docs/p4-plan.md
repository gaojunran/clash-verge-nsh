# P4 规划：TUN 模式与 clash-verge-service 服务

本文是 P4 的只读规划（规划阶段不改代码；后续实现按本文件分批）。上游基线是
`ext/clash-verge-native/Cargo.toml` 锁定的 `clash-verge-rev` rev
`56cae8e98621e87ea6c37953521162d9b1414790`（`~/Projects/clash-verge-rev`），以及
`clash-verge-service-ipc` rev `a9fc7314802ded05fef1a5e3e6860365983ac64e`
（版本 2.8.2，本仓库已以 `default-features = false, features = ["client"]` 依赖，
cargo 源码在 `~/.cargo/git/checkouts/clash-verge-service-ipc-168b4730fc111068/a9fc731`）。
本机事实（2026-12-15 只读检查）：`systemctl is-system-running = degraded` 但 systemd
运行时存在（`/run/systemd/system`），`/dev/net/tun` 存在（`crw-rw-rw-`），
`ip` 为 iproute2 5.15，`sudo` 与 `pkexec` 都存在，当前用户 uid/gid = 1001/1001
（组 `nebula`），无桌面；`clash-verge-service.service` 的 `LoadState` 为
`not-found`，`/var/lib/clash-verge-service` 不存在，`clash-verge-nsh-service.service`
也不存在。本机是共享机器，下文所有测试与命名都不能碰上游 `clash-verge-service` 的任何路径。

## 0. 总表

| # | 增量 | 依赖 | 风险 | 人时 | 批次 |
|---|---|---|---|---|---|
| 1 | 自带最小 Rust 服务二进制（`server` feature）+ 安装/卸载 CLI + 唯一 unit 文件 + 协议子集与安全校验 | `clash_verge_service_ipc` 类型、`kode-bridge` 0.6 `server`、`CoreExecutionGuard::acquire/is_held`（`client` feature 已导出） | **高**：root 权限边界、peer 认证、runtime 资产拷贝、approved core 根所有权链、无桌面下 systemd 实测 | 12–20 | 第 1 批 |
| 2 | 服务客户端与状态模块：`serviceStatus()`、`installService()`、`uninstallService()`、版本/协议/摘要比对、会话与日志 | #1；现有 `core/guard.rs`、`core/manager.rs` | 中高：与 2.8.2 协议头/信封形状对齐，版本不符判定不能只看 socket 存在 | 4–6 | 第 1 批 |
| 3 | TUN 配置渲染与切换事务：`verge.enable_tun_mode` → 渲染 `tun.enable`/DNS fake-ip → 启用重启、禁用回收、服务不可用自动关闭并回退 Sidecar、失败回滚 | 现有 `render`（已传 `enable_tun`）、`store/apply.rs`；#2 | **高**：`patch_verge` 目前只写 `verge.yaml`，要接上渲染与内核生命周期；失败必须恢复配置与运行状态 | 5–8 | 第 2 批 |
| 4 | 内核“服务模式”生命周期：`CoreManager` 增加 `Service` 模式，服务 start/stop/restart、运行时 bundle 上送、服务侧配置 staging/热载、服务 socket 路径贯穿 API/流/日志、状态与锁顺序 | #1 #2 #3；现有 `core/manager.rs`、`api/endpoints.rs`、`api/streams.rs`、`mihomo/mod.rs`、`core/logs.rs` | **高**：现有代码处处假设 sidecar 子进程与 `<home>/verge-mihomo.sock`；TUN 模式下流量/连接/规则页都必须换 socket，热载语义不能退化 | 7–12 | 第 2 批 |
| 5 | 设置页「系统」卡：TUN 开关、服务状态（未安装/已安装/版本不符）、安装/重新安装/卸载按钮；全局 `mode === "service"` 的运行态显示；i18n 15 语言；web 替身 | #2 #3 #4；`SettingsPage.tsx`、`locales/shell.yml` | 中：状态轮询、按钮 busy/错误、安装提权提示；截图环境（chroot）不能访问宿主 systemd | 4–7 | 第 3 批 |
| 6 | 本机真实 TUN 端到端验收脚本与清理：装服务→服务拉起带 TUN 内核→`ip tuntap/ip addr/ip route`→curl 经 TUN→`/connections` 出现连接→停用/卸载并断言上游未被触碰 | #1–#5 | 中高：共享机器上 TUN auto-route 会改全机路由，测试窗口与 trap 清理必须严谨 | 4–6 | 第 3 批 |
| （可选 7） | 系统代理开关（P3 #7 推到 P4）：Linux `sysproxy` 最小路径，与 TUN 开关并存 | `sysproxy` 已声明、`enable_system_proxy` 字段已有 | 高：本机无桌面，只能证明 gsettings 读写，不能证明真实应用走代理 | 6–10 | 第 3 批并行或另立 |

**P4 主范围（1–6）合计 36–59 人时**（若含可选 7：42–69 人时）。粗估 5–8 个会话
（按每会话 6–8 小时有效工作）。三个批次建议串行：#1 → #2 → #3；#5 的静态页面骨架
可在 #2 期间并行准备，但联调要等 #2 的 `Native.*` 签名定稿。

**推荐方案：B（自带最小 Rust 服务二进制，同一 crate 的 `server` feature，
唯一 unit/socket/state 命名）**。理由与对比见 §2。

---

## 1. 上游 TUN 链路与 service 证据

### 1.1 `enable_tun_mode` → 渲染出的 mihomo 配置

1. `verge.yaml` 的 `enable_tun_mode: Option<bool>`：上游 `src-tauri/src/config/verge.rs:68`，
   本仓库 `ext/clash-verge-native/src/store/verge.rs:84`（模板默认 `false`，行 265；
   `patch_config` 已接受该字段，行 344）。**本仓库已有这个字段与补丁白名单。**
2. `get_config_values` 把它放进渲染设置 `RenderSettings.enable_tun`（上游
   `src-tauri/src/enhance/mod.rs:87-118`；本仓库 `render/mod.rs:286-296` 已经传入
   `verge.enable_tun_mode.unwrap_or(false)`）。
3. 真正改写 mihomo 配置的是上游 `clash-verge-config-render`（本仓库已依赖）：
   - `tun.rs::use_tun(config, enable)`：先取 `tun` mapping；
     - `enable = true` 时若 `dns.enhanced-mode`（默认 `fake-ip`）为 fake-ip，则强制
       `dns.enable: true`、`dns.ipv6: <ipv6 顶层值>`，补 `dns.enhanced-mode: fake-ip`、
       `dns.fake-ip-range: 198.18.0.1/16` 以及 IPv6 fake-ip range（`tun.rs:10-45`）；
     - 无论开关都写 `tun.enable = enable`；
   - `GUI_KEYS` 白名单包含 `stack`、`device`、`auto-route`、`route-exclude-address`、
     Linux `auto-redirect`、`auto-detect-interface`、`dns-hijack`、`dns-mode`、
     `strict-route`、`mtu`（`tun.rs:53-68`）；
   - `AuthoritativeFields` 在 merge/script 之后再把 GUI 管理的 `tun.*` 键快照强制写回，
     merge/script 对这些键的覆盖会被丢弃并记 warning（`lib.rs:192-270, 311-343`）。
4. `config.yaml` 模板（上游 `src-tauri/src/config/clash.rs:59-68,95`；本仓库
   `store/clash.rs:289-297,325`）已经包含默认 `tun` 段：
   `enable: false`、`stack: mips`（上游 `constants.rs:65` `DEFAULT_STACK`）、
   `auto-route: true`、`strict-route: false`、`auto-detect-interface: true`、
   `dns-hijack: ["any:53"]`。**因此渲染所需的 tun 配置骨架现成，P4 不需要先实现完整
   TUN 高级设置对话框**；但本仓库 `IClashTemp::PATCH_KEYS`（`store/clash.rs:50-65`）不含
   `"tun"`，所以目前设置页不能编辑 `tun.stack/device/...`，P4 最小范围也不放开（见 D6）。
5. 开关变化的上游效果（`src-tauri/src/feat/effects.rs:80-87, 242`）：
   `enable_tun_mode => Tun`，而 `Tun` 宏展开为 `[ClashConfig, TrayMenu, TrayTooltip,
   TrayIcon]`，并在 **Linux 上当新值等于 `Some(true)` 时额外加入 `Effect::RestartCore`**。
   即：启用 TUN 在 Linux 走“重新渲染 + 重启核心”，禁用走 `ClashConfig`（重新渲染 +
   `update_config_in_patch`，即热载/必要时重启）。
6. 服务不可用时的调和：
   - 启动前 `reconcile_startup_tun_availability`（`feat/tun.rs:42-55`）：若
     `enable_tun_mode=true` 且服务状态是 `NotInstalled`，在生成 runtime 配置前把
     `enable_tun_mode` 写成 `false`（只写偏好，不走 patch/启动），让核心能以 Sidecar 启动；
   - 运行中 `reconcile_tun_availability`（`feat/tun.rs:57-101`）：当前运行态不能支持 TUN
     就自动写回 `false` 并发通知；
   - `prepare_startup`（`core/manager/lifecycle.rs:826-845`）：`service_required =
     enable_tun_mode`，服务不满足时 `startup_decision` 返回 `Wait`/`Sidecar` 有明确定义
     （`lifecycle.rs:39-51`）。
7. `verge.yaml` 的渲染/生效入口：上游 `feat/config.rs:20-27` 的 `patch_verge` 在
   `apply_verge_patch` 之后，若补丁含 `enable_tun_mode` 还要调用
   `reconcile_tun_availability`。**本仓库 `store/mod.rs:321-340` 的 `patch_verge` 目前
   只写 `verge.yaml`，没有渲染与重启效果**——这是 P4 第 2 批必须补上的公共链路（见 §3.3）。

### 1.2 为什么需要 root 与服务

mihomo 的 TUN 需要创建 tun 设备（`/dev/net/tun` 上 `TUNSETIFF`）、配置地址与路由、
`auto-route` 修改系统路由/策略路由、`dns-hijack` 拦截 53 端口。上游把内核跑在
`clash-verge-service` 系统服务里（systemd 单元模板没有 `User=`，默认 root），由服务以
受控方式拉起受信任目录里的核心二进制。父进程（GUI）以普通用户运行，只通过 Unix socket
IPC 请求服务。

服务单元模板（service-ipc `resources/systemd_service_unit.tmpl`）：

```ini
[Unit]
Description=Clash Verge Service helps to launch Clash Core.
After=network-online.target nftables.service iptables.service

[Service]
Type=simple
ExecStart={exec_start}
Group={group}
Restart=always
RestartSec=5
RuntimeDirectory={runtime_directory}
RuntimeDirectoryMode=0755

[Install]
WantedBy=multi-user.target
```

### 1.3 上游服务端二进制从哪来、装了什么

- 包名/版本：`clash_verge_service_ipc` 2.8.2，`edition = 2024`，`rust-version = 1.95`。
  三个二进制（`Cargo.toml` 的 `[[bin]]`）：
  - `clash-verge-service`（`required-features = ["standalone"]`，`src/bin/service.rs`）；
  - `clash-verge-service-install`（`standalone, client`，`src/bin/install_service.rs`）；
  - `clash-verge-service-uninstall`（`standalone`，`src/bin/uninstall_service.rs`）。
- 上游打包脚本 `scripts/service-release.mjs` 从 GitHub release 下载
  `https://github.com/clash-verge-rev/clash-verge-service-ipc/releases/download/v2.8.2/clash-verge-service-ipc-v2.8.2-${host}.{{tar.gz,zip}}`，
  其中 Linux 的 `host` 是 rustc host triple（本机即 `x86_64-unknown-linux-gnu`，
  见 `scripts/prebuild.mjs:35-68, 540-570, 617-650`）。**本次规划已用 `curl -I -L`
  验证该 URL 返回 302 → 200，资产存在。** 上游 `src-tauri/src/core/service.rs:523-555`
  通过 `clash_verge_service_ipc::management::install(installer, cores, false, gid, prompt)`
  调安装器；`management.rs:185-330` 的安装流程是：先以普通用户跑
  `<installer> --prepare-install ...`，把服务与核心复制到 0700 临时目录、算 sha256，
  再 `elevate()`（macOS `osascript`；Unix 先 `pkexec` 再回退 `sudo`）运行安装器本体
  `--install-service --install-core <name> <path> --sha256 <digest>`。
- 安装器落点（`src/bin/install_service.rs:840-889` + `src/core/paths.rs`）：
  - 服务二进制：`/var/lib/clash-verge-service/bin/clash-verge-service`
    （`prepare_service_install_directory()`，`persistent_state_dir = /var/lib/<SERVICE_SLUG>`，
    文件 0550/root）；
  - 已批准核心：`/var/lib/clash-verge-service/cores/verge-mihomo`（来自
    `prepare_core_install_directory()`；`install_core` 用 `--sha256` 或受信源校验后
    0550 发布）；
  - unit：`/etc/systemd/system/clash-verge-service.service`，`SERVICE_SLUG =
    "clash-verge-service"` 编译期常量（`src/channel.rs`，无环境变量覆盖）；
  - `systemctl daemon-reload` → `enable` → `start` → `wait_for_service_ready()`；
  - OpenRC 分支写 `/etc/init.d/<SERVICE_SLUG>`（本机是 systemd，不需要）。
- 卸载器（`src/bin/uninstall_service.rs:150-205` Linux 分支）：`systemctl stop/disable`、
  删固定 unit 文件、`daemon-reload`、删 `/var/lib/<SLUG>/bin/clash-verge-service`
  与 `cores/`。
- `/var/lib/<SLUG>/users/<uid>/` 是每个所有者的持久运行目录：
  `runtime/`、`logs/`、`desired-state.json` 等（`core/paths.rs:80-110`）；
  systemd `RuntimeDirectory=clash-verge-service` 创建 `/run/clash-verge-service`。

### 1.4 IPC 协议、认证、版本检查

证据：service-ipc `src/lib.rs`、`src/core/command.rs`、`src/core/structure.rs`、
`src/core/auth.rs`、`src/core/server.rs`、`src/client/mod.rs`、`src/execution.rs`。

- 传输：Unix domain socket，Linux 固定 `/run/clash-verge-service/service.sock`
  （`src/lib.rs` `IPC_PATH`），监听权限 `0o666`（`server.rs:560-570`）；
  `kode-bridge` 0.6 的 `IpcHttpClient` / `IpcHttpServer` 在其上跑 HTTP。
- 握手与版本：
  - `GET /magic`：必须带请求头 `X-IPC-Magic: A thing of beauty is a joy for ever.
    Its loveliness increases; it will never pass into nothingness.`，返回文本 `Tunglies!`；
  - `GET /version`：同样带 `X-IPC-Magic`，返回 `Response<ProtocolInfo>`：
    `{ build_version: "2.8.2", protocol: { epoch: 2, revision: 6 },
    min_client_revision: 5 }`（`PROTOCOL_EPOCH=2`, `PROTOCOL_REVISION=6`,
    `MIN_SUPPORTED_CLIENT_REVISION=5`, `MIN_REQUIRED_SERVICE_REVISION=5`）；
  - 客户端 `connect` 会先请求 `/magic` 并校验 `X-IPC-Magic`（`client/mod.rs:194-220`）；
    `is_reinstall_service_needed()`（`:243-255`）在 socket 存在且
    `!ProtocolInfo::supports_client(ProtocolVersion::current(), 5)` 时判定需要重装。
- 受保护请求：
  - 请求头 `X-Clash-Verge-Service-Protocol: <epoch>.<revision>`（客户端总是发 `2.6`）；
    服务端要求 `epoch` 相等且 `revision >= MIN_SUPPORTED_CLIENT_REVISION(5)`，否则
    `ServiceErrorCode::ProtocolMismatch = 1007`（`server.rs:584-600`）；
  - JSON 信封：`AuthenticatedRequest<T> { credentials: OwnerCredentials, payload: T }`，
    session 路由为 `AuthenticatedSessionRequest<T> { credentials, session:
    OwnerSessionProof { generation, token }, payload }`；
  - `OwnerCredentials { identity: Unix{uid,gid} | Windows{sid}, app_data_dir: String,
    token: Option<String> }`；Unix 认证（`auth.rs:100-170`）：
    1. 声明的 `uid/gid` 必须等于内核 peer credentials（`SO_PEERCRED`，由
       `kode-bridge` 请求上下文提供），否则 `UnauthorizedOwner = 1001`；
    2. `app_data_dir` 必须能 canonicalize、是目录、且属主 uid 等于声明 uid，
       否则 `AppDataRootNotOwned = 1012`；
  - session：客户端在 `/clash/start` 里提交 `proposed_session_token`（64 位小写 hex，
    服务端存其 sha256，`auth.rs:66-76`），响应的 `OwnerSessionHandle.generation`
    与 token 组成 `OwnerSessionProof`；`/clash/stop` 等 session 路由校验它，不匹配报
    `StaleOwnerSession = 1008`；
  - 其它错误码（`structure.rs:221-234`）：`NotActive=1002`, `InvalidInstallLocation=1003`,
    `InvalidRuntimeAsset=1004`, `LegacyCleanupFailed=1005`, `OwnerSwitchFailed=1006`,
    `InvalidProxyConfig=1009`, `ProxyClearFailed=1010`, `ProxyApplyFailed=1011`。
- 路由（`command.rs`，均为 `Response<T> { code: u16, message: String, data: Option<T> }`）：
  `GET /magic`, `GET /version`, `POST /installation`, `GET /status`,
  `POST /clash/start`, `DELETE /clash/stop`, `GET /clash/logs`,
  `GET /clash/log-snapshot`, `PUT /clash/stage-runtime`, `GET /clash/runtime-file`,
  `PUT /system-proxy`, `PUT /writer`。
- `/clash/start` 的负载与校验（`structure.rs:109-180`，`server.rs:642-790`）：
  `StartClashRequest { runtime: RuntimeBundle { yaml, assets: Vec<RuntimeAsset{source,
  destination}>, remote_providers, core_path }, proposed_session_token,
  macos_proxy: Option<MacosProxyConfig> }`。
  服务端：
  - `core_path` 必须是管理员批准的 `/var/lib/<SLUG>/cores/verge-mihomo`
    （`runtime_generation/assets.rs:423-500` 的 `validate_core_path`，只允许
    `verge-mihomo`/`verge-mihomo-alpha`，拒绝 symlink、暂存后缀 `.next`/`.old`；
    `trusted_core_location.rs` 在 Linux 要求从核心到 `/` 每一级组件 root 所有且
    非 group/other 可写）；
  - runtime 资产源必须在已认证的 `app_data_root`（canonical、非 symlink、普通文件）之内，
    `yaml` 由服务写入 root 自己的 runtime generation 目录
    `/var/lib/<SLUG>/users/<uid>/runtime/config.yaml`（`assets.rs:202-...`,
    `staging.rs`）；
  - 启动核心参数（`core/manager.rs:241-256`）：
    `<approved core> -d <users/<uid>/runtime> -f <.../config.yaml>
    -ext-ctl-unix /run/<SLUG>/users/<uid>/verge-mihomo.sock`；
  - 服务端通过 `CoreExecutionGuard::acquire()` 持有系统级锁（见下），成功后把
    `ActiveOwnerState`（owner key、generation、session token hash）持久化到
    `active-owner.json`，并支持 `restore_desired_state` 等恢复逻辑；
  - 换 owner 时先清旧代理、停旧核心、再启动新核心（`server.rs:118-170`）。
- 客户端函数（`client/mod.rs`）：`get_version`, `get_status(credentials)`,
  `start_clash(credentials, &StartClashRequest)`, `stop_clash(credentials, &session)`,
  `get_clash_logs`, `get_clash_log_snapshot`, `stage_runtime`, `read_runtime_file`,
  `inspect_installation(&[CoreRequirement])`, `is_ipc_path_exists`,
  `is_reinstall_service_needed`；其 `IpcConfig` 默认超时 50ms、8 次重试、150ms 间隔，
  生命周期调用（start/stop）单次 30s。
- `CoreExecutionGuard`（`src/execution.rs`）：
  - 锁文件固定 `/tmp/clash-verge-service.core-execution.lock`（0444 读锁文件 + `flock`）；
  - 客户端 sidecar 路径：`guard.rs::reserve()` → `reserve_sidecar()` →
    `check_sidecar_available()`（1 秒超时 `inspect_installation(&[])`，若 IPC 失败再
    `ps` 检查 `verge-mihomo*` / `clash-verge-service*` 进程）→
    `CoreExecutionGuard::acquire()`；
  - 服务端路径：启动核心前 `CoreExecutionGuard::acquire()`，核心存活期间持有，
    停止并确认进程退出后才释放；因此客户端、Sidecar、上游服务（以及我们未来的服务）
    互斥，同一台机器不会出现两个核心。注意本仓库 `core/guard.rs:24` 的持有者进程名列表
    是 `verge-mihomo`/`clash-verge-service`，如果我们的服务叫别的名字，`ps` 报错措辞
    需同步（见 §3.2）。

### 1.5 我们现有代码的接入点与缺口

| 位置 | 现状 | P4 需要 |
|---|---|---|
| `ext/clash-verge-native/Cargo.toml` | 依赖 `clash_verge_service_ipc`（仅 `client`）；`sysproxy` 已有但 Rust 未调用；无 `kode-bridge` 直接依赖 | 加 `server` feature 与 `clash-verge-nsh-service` bin（可选 `kode-bridge` server、`sha2` 等）；保持 web target 不编译 server |
| `store/verge.rs` | `enable_tun_mode` 字段、模板、patch 白名单齐全 | 无需改字段；由 apply 管线加效果 |
| `store/clash.rs` | `tun` 默认段齐全；`PATCH_KEYS` 不含 `tun` | 保持默认模板；不放开 `tun` 编辑（或后续单独做） |
| `render/mod.rs` | 已向 config-render 传 `enable_tun` | 加断言测试 `clash-verge.yaml` 中 `tun.enable`/`dns.fake-ip-*` 随开关变化 |
| `store/apply.rs`、`store/mod.rs::patch_verge` | 当前 `patch_verge` 只合并写 `verge.yaml`；`patch_clash` 走 commit → render → `core::reload` | `enable_tun_mode` 变更需触发渲染、效果与回滚（§3.3）；`status().mode == "sidecar"` 判断（`apply.rs:126`）要覆盖 `service` |
| `core/manager.rs` | `Mode { NotRunning, Sidecar }`；start 只接 `reserve()`+spawn 子进程；socket 固定 `paths.core_ipc()` | 加 `Service` 模式：向服务发 start/stop/restart/stage；核心 socket 按模式切换；`CoreStatus.mode` 增加 `"service"` |
| `core/logs.rs` | 只从 sidecar 子进程 stdout/stderr 收取日志 | 服务模式下从服务 `/clash/logs` 拉取或共享日志文件，仍填充同一 `LogEntry` |
| `api/endpoints.rs:313`、`api/streams.rs`、`mihomo/mod.rs:1259`、`store/dirs.rs:67` | API/流/WS 都固定读 `store::paths().core_ipc()`（`<home>/verge-mihomo.sock`） | 抽象 `core::ipc_path()`：sidecar 用 `<home>/verge-mihomo.sock`，service 用 `/run/<our-slug>/users/<uid>/verge-mihomo.sock`；所有消费者改走它 |
| `app/src/pages/{SettingsPage,CorePanel,ConnectionsPage,TestsPage,ClashInfoCard}.tsx` | 多处 `status().mode === "sidecar"` 判断“运行中” | 改为 `mode !== "notRunning"` 或判断集合 `sidecar/service`；设置页显示服务模式 |
| `app/src/pages/SettingsPage.tsx::SystemCard` | 只有主题/语言/启动页 | 加网络（TUN + 系统代理若纳入）与安装服务状态/按钮行 |
| `docs/p3-plan.md §7` | 系统代理推到 P4，尚未实现 | 见 D4；TUN 开关必须与系统代理开关布局、生命周期并存 |

---

## 2. 落地方案选项比较

### 方案 A：完整移植上游服务（下载 release 二进制 + 安装 unit + IPC 客户端）

- 做法：下载 `clash-verge-service-ipc-v2.8.2-x86_64-unknown-linux-gnu.tar.gz`，解出三个二进制；
  由我们调用 `clash-verge-service-install`（提权）安装，运行时用现有
  `clash_verge_service_ipc::client` 的 `get_version/start_clash/stop_clash/status` 等。
- 优点：功能最全（owner 切换、desired-state 恢复、runtime staging/file/geo、日志、
  性能与安全细节经过上游测试）；不需要自己维护协议实现。
- 致命问题（与任务要求直接冲突）：
  1. 所有路径/进程名都是编译期常量 `SERVICE_SLUG = "clash-verge-service"`
     （`src/channel.rs`），unit 固定 `/etc/systemd/system/clash-verge-service.service`，
     socket 固定 `/run/clash-verge-service/service.sock`，状态目录固定
     `/var/lib/clash-verge-service`；没有任何环境变量/参数可改成
     `clash-verge-nsh-service`。
  2. 本机虽当前未安装上游服务，但任务要求“unit 名要唯一、不要碰上游可能已装的
     clash-verge-service”。用方案 A 安装/卸载会覆盖或删除上游同名的 unit/二进制/核心目录，
     且两个程序的客户端也会连到同一个 socket。
  3. 安装器需要三个二进制（或复用我们主程序的 `--prepare-install` 模式），上游
     `management::install` 还会在提权后用 `pkexec`（无桌面 polkit agent 时失败）再回退 `sudo`。
  4. 若为了改名而 fork/vendor 整个 service-ipc 仓库（约 1.4 万行、含其独立测试与发布），
     维护与升级成本高于方案 B；这就是“改名后的 A”，可归为 A′，不推荐。
- 估算：原样集成 8–12 小时，但不满足唯一命名要求，**不可直接交付**；fork 改名 A′ 约
  18–28 小时，且后续每次上游升级要重新合并。

### 方案 B：自带最小 Rust 服务二进制（同 crate 的 `server` feature）

- 做法：在 `ext/clash-verge-native` 增加 `server` feature 与
  `[[bin]] name = "clash-verge-nsh-service"`（默认 `run`，另有 `install`/`uninstall`
  管理子命令）。复用 `clash_verge_service_ipc` 导出的 wire 类型与常量
  （`OwnerCredentials`、`ProtocolInfo`/`ProtocolVersion`、`StartClashRequest`、
  `RuntimeBundle`、`ServiceStatusSnapshot`、`ServiceErrorCode` 等）与
  `CoreExecutionGuard`，但自己定义唯一路径：
  unit `clash-verge-nsh-service.service`、socket `/run/clash-verge-nsh-service/service.sock`、
  state `/var/lib/clash-verge-nsh-service`。
- 优点：
  - 完全不碰上游 `clash-verge-service`；unit/socket/state/进程名全部唯一；
  - 代码量可控（只实现我们需要的端点与校验），同 crate 编译、共享我们的日志解析
    与路径类型，无需三套独立二进制；安装/卸载由同一个二进制的 CLI 完成；
  - 可以在本机用真实 sudo/systemd/内核做完整端到端验证；
  - 以后若要切回上游服务，只需替换客户端路径/实现，配置层与 UI 状态机可复用。
- 缺点：需要自己实现并证明安全边界（peer 认证、app_data 属主、runtime 资产拷贝、
  approved core 路径/摘要校验、进程回收、会话 token）；没有上游的 desired-state
  跨服务崩溃恢复与 runtime-file/geo 等高级能力（P4 最小范围可裁剪，明确记录）。
- 安全关键点必须照抄上游规则而非简化：见 §3.2。
- 估算：服务与客户端相关合计 23–38 小时（总表 #1–#4），加 UI/验收共 36–59 小时。

### 方案 C：不装服务，用 sudo/pkexec 临时提权启动内核

- 做法：`clash-verge-nsh` 在启动核心时用 `sudo`/`pkexec` 拉起 `verge-mihomo`（带 TUN 配置）。
- 优点：工作量最小（3–5 小时），无需 systemd/IPC。
- 问题：
  - 每次启动都要交互式输入密码（GUI 无终端、pkexec 无 polkit agent 时不可用）；
  - 核心进程由临时提权命令产生，不是受监督服务：退出/崩溃后无 `Restart=always`，应用退出难以
    可靠停止；TUN 设备/路由残留风险高；
  - root 核心直接读用户可写目录里的配置与资产，违反最小权限边界（上游正是为此引入服务 +
    受信拷贝 + approved core）；
  - 无法支撑设置页“服务状态（未安装/已安装/版本不符）”与“安装服务”语义，也无法与系统代理
    服务路径、后续开机自启对接。
- 结论：**不推荐，仅作为极端裁剪时的临时手段，不进入 P4 交付。**

### 对比表

| 维度 | A 原样上游 | A′ fork 改名 | B 最小自研 | C sudo 直接提权 |
|---|---|---|---|---|
| 唯一单元名/不碰上游 | ✗ 固定 slug | ✓ | ✓ | n/a（无 unit） |
| 安全性 | 高（但权限与上游共用） | 高 | 中高（需严格移植校验规则） | **低**（root 读用户目录/密码交互） |
| 与上游行为一致性 | 最高 | 高 | 核心语义对齐（裁剪 staging 高级能力） | 低 |
| 工作量 | 8–12h（不可交付） | 18–28h | 23–38h（含客户端/生命周期） | 3–5h |
| 本机端到端可验证性 | 可（但污染上游路径） | 可 | 可 | 差（需每次提权、无守护） |
| 维护成本 | 低 | 高（追上游） | 中（小代码面） | 低但功能不完整 |

**推荐 B**。若未来明确要求与上游服务完全同构（包括跨服务重启恢复、runtime 文件同步、
Windows/macOS），再评估把 B 的路径/协议扩展或迁到 A′。

---

## 3. 推荐方案 B 的设计

### 3.1 命名、路径与仓库落点

**唯一命名约定**（避免与上游 `clash-verge-service` 的任何路径重叠）：

| 用途 | 路径（Linux） |
|---|---|
| systemd unit | `/etc/systemd/system/clash-verge-nsh-service.service` |
| 服务二进制（部署后） | `/var/lib/clash-verge-nsh-service/bin/clash-verge-nsh-service`（0550 root） |
| 持久状态根 | `/var/lib/clash-verge-nsh-service`（0700 root） |
| 已批准核心 | `/var/lib/clash-verge-nsh-service/cores/verge-mihomo`（0550 root） |
| 安装清单 | `/var/lib/clash-verge-nsh-service/install.json`（服务版本、协议版本、服务/核心 sha256） |
| 运行时目录 | `/run/clash-verge-nsh-service`（RuntimeDirectory，0755 root，socket 目录） |
| IPC socket | `/run/clash-verge-nsh-service/service.sock`（0666，认证靠 peer credentials + token） |
| 每用户 runtime | `/var/lib/clash-verge-nsh-service/users/<uid>/runtime/`（root 0700；含 `config.yaml` 与资产副本） |
| 服务侧核心 API socket | `/run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` |
| 每用户日志 | `/var/lib/clash-verge-nsh-service/users/<uid>/logs/`（service 自身日志与核心行日志） |

服务仍复用全局执行锁 `/tmp/clash-verge-service.core-execution.lock`（由
`clash_verge_service_ipc::execution::CoreExecutionGuard` 实现）——**锁是“系统只有一核”
的语义，不重命名**，这样 Sidecar、我们的服务和上游 TUN 客户端也不会同时跑两个核心。

仓库内落点建议：

| 文件 | 职责 |
|---|---|
| `ext/clash-verge-native/Cargo.toml` | 增加 `server` feature（启用 `kode-bridge` 0.6 的 `server` 与 `sha2` 等；`tokio` 增加 `signal`/`fs` 等所需 feature）；`[[bin]] name = "clash-verge-nsh-service", path = "src/bin/nsh_service.rs", required-features = ["server"]`；web 目标不编译 |
| `src/service/mod.rs`、`paths.rs` | 服务路径常量/可注入 `ServicePaths`（测试用临时根目录）；与上游 `core/paths.rs` 同语义但换 slug |
| `src/service/auth.rs` | peer uid/gid 校验、`canonicalize(app_data_dir)` 属主校验、session token 生成/哈希/比较（照上游 `auth.rs`） |
| `src/service/protocol.rs` | 复用的 `Response<T>`、受保护请求信封、协议头解析、错误码映射（`clash_verge_service_ipc` 导出类型直接引用；不导出 `Response` 则本地定义同形结构） |
| `src/service/runtime.rs` | 校验/拷贝 RuntimeBundle（yaml/assets）到 root runtime，拒绝 symlink/越界/保留名；approved core 路径与 sha256 校验；stage-runtime 原子更新 |
| `src/service/core.rs` | 启动/停止核心、`CoreExecutionGuard` 持有与释放、进程组清理、就绪探测、日志 ring 与行文件、会话/active owner 状态 |
| `src/service/server.rs` | `kode-bridge` Unix HTTP 路由：`/magic`、`/version`、`/installation`、`/status`、`/clash/start`、`/clash/stop`、`/clash/stage-runtime`、`/clash/logs`、`/clash/log-snapshot`；生命周期锁与请求超时 |
| `src/service/install.rs` | `install`/`uninstall` 子命令：根用户检查、复制自身与核心（校验 sha256）、写 unit、`daemon-reload/enable/start`；卸载先停核心与服务、删 unit/二进制/state、`daemon-reload`；提权由客户端 `elevate()`（pkexec→sudo）或脚本 `sudo` 完成 |
| `src/bin/nsh_service.rs` | 二进制入口：`run`（默认，systemd ExecStart）、`install --core <path> --sha256 <hex> [--gid <gid>]`、`uninstall`、`version` |
| `src/service/client.rs` | 应用侧客户端：Unix socket 的 HTTP 调用（可直接用 `kode-bridge` client 或 `reqwest`/hyper over UDS；**不**复用 `clash_verge_service_ipc::client` 的硬编码路径）；会话状态缓存、超时/重试 |
| `src/service/status.rs` | `serviceStatus()`：unit 状态、socket/version、协议兼容性、install.json 摘要比对 |
| `src/core/manager.rs` 等 | §3.3 的 `Mode::Service` 接入 |

注意许可证：`clash-verge-service-ipc` 是 GPL-3.0。若直接复制其校验/协议实现到本仓库，
文件头保留 GPL-3.0 并注明上游仓库与 rev（与项目规则 #5414 对 fork 的要求一致）；仅通过
依赖调用公共类型不涉及复制代码。

### 3.2 协议子集与安全边界（照上游语义裁剪）

**v1 实现的端点**（路径和 wire 形状与上游一致，客户端可复用类型，后续若要兼容上游服务容易）：

| 方法/路径 | 认证 | 作用 |
|---|---|---|
| `GET /magic` | `X-IPC-Magic` | 握手，返回 `Tunglies!` |
| `GET /version` | `X-IPC-Magic` | 返回 `ProtocolInfo { build_version: <我们的版本>, protocol: {epoch: 2, revision: 6}, min_client_revision: 5 }`（保持 2.6/5 与上游常量一致，`supports_client` 判定同口径） |
| `POST /installation` | magic + protocol 头 + `X-Service-Digest` | 入参 `Vec<CoreRequirement>`，返回 `InstallationStatus { service_sha256, protocol, cores:[CoreInspection], core_busy }`；供 UI 与服务状态检查 |
| `GET /status` | protocol + `AuthenticatedRequest<()>` | 返回 `ServiceStatusSnapshot`（当前 active/owner、core_pid、started_at、进程状态等） |
| `POST /clash/start` | protocol + `AuthenticatedRequest<StartClashRequest>` | 校验 runtime bundle、owner、approved core；停旧 core/旧 owner；取 `CoreExecutionGuard`；拷贝 runtime；启动 core；返回 `StartClashResult { session:{generation}, proxy_outcome: NotRequested }` |
| `DELETE /clash/stop` | protocol + `AuthenticatedSessionRequest<()>` | 校验 session proof；停 core 并等退出、释 guard、清 active owner；返回成功 |
| `PUT /clash/stage-runtime` | protocol + `AuthenticatedSessionRequest<RuntimeBundle>` | 校验并原子更新 root runtime 的 `config.yaml`/资产（必要时删旧 provider cache）；核心未运行或 core_path 变化时返回 `RestartRequired`，否则 `Staged { config_path }`；随后应用用 `PUT /configs?force=true` 热载 |
| `GET /clash/logs`、`GET /clash/log-snapshot` | protocol + owner | 返回内存 ring 最近日志（与上游同形状，最多 1000 行）或 owner 日志文件快照，应用 `coreLogs()` 在 service 模式消费 |
| `GET /clash/runtime-file`、`PUT /writer`、`PUT /system-proxy`、`PUT /clash/stage-runtime` 之外的 macOS 能力 | — | **P4 不实现**（Linux 无 macOS 代理；系统代理若做走本地 `sysproxy` 而非服务代理接口）；遇到不支持的路由返回明确错误 |

安全规则（不简化，逐条对应上游）：

1. **socket 权限与认证**：socket 0666 但所有受保护路由必须同时满足 magic/protocol 头、
   peer uid/gid 与请求体 `credentials.identity` 一致、`app_data_dir` canonical 且属主等于
   uid（否则 1001/1012）；拒绝含 `token` 的 Windows 逻辑不涉及。
2. **approved core 不可被用户写入**：`core_path` 只能解析到
   `/var/lib/clash-verge-nsh-service/cores/{verge-mihomo,verge-mihomo-alpha}`；从文件到 `/`
   逐级 root 所有且 `mode & 0o022 == 0`；拒绝 symlink、非普通文件、`.next`/`.old` 后缀；
   启动前核对 `install.json` 中记录的 sha256（或客户端 `CoreRequirement.sha256` 与安装清单
   一致），防止用户目录里的同名二进制被调包；安装器以 `--sha256` 校验源文件。
3. **runtime 资产不越界**：`RuntimeBundle.yaml` 由服务自己写到 root 0700 的
   `users/<uid>/runtime/config.yaml`；`assets` 的 `source` 必须 canonical、在
   `owner.app_data_dir` 之内、普通文件、不是 symlink（`assets.rs::validate_source` 同规则），
   `destination` 必须是相对、无 `..`、无 Windows 别名、不能覆盖服务保留的 `config.yaml`/
   manifest（同 `validate_destination`/`destination_key`）；拷贝到 root 目录后再启动核心，
   核心不直接读用户可写的源文件。
4. **会话与所有权**：一次只允许一个 active owner；新 owner `/clash/start` 时先停旧核心
   （按 handler deadline 设置 SIGTERM→SIGKILL 宽限）再启动新核心；session token 是 64 位小写
   hex，服务端只存 sha256；`/clash/stop`、`stage-runtime`、日志读取要求对应 generation 的
   session proof；服务启动时清理/隔离损坏的 active-owner 状态（照上游 `repair_active_owner_state`
   的最简版，避免损坏状态阻塞 IPC）。
5. **执行锁与进程清理**：`CoreExecutionGuard::acquire()` 在启动核心前获取，整个核心生命周期
   持有，停止后确认进程（`kill(pid,0)==ESRCH` 或 wait 返回）再释放；停止核心用进程组
   （`setsid`/kill `-pid`）并先 SIGTERM 后 SIGKILL，防止 TUN 设备/路由残留；服务退出
   （systemd stop）也走同一清理路径。
6. **服务自身状态目录**：`/var/lib/clash-verge-nsh-service` 与 `users/` 0700 root，
   socket 目录 0755 root；服务日志与核心日志按 owner 目录存放；`umask 0o077`。
7. **安装/卸载的权限校验**：`install`/`uninstall` 子命令只在 euid==0 时执行；安装时从调用者
   环境（如 `SUDO_GID`/`PKEXEC_UID` 或 `--gid`）解析 unit 的 `Group=`（照上游
   `resolve_service_group_name`；失败则报错而不是静默用 root 组）；写 unit 前确认目标不是
   symlink；绝不读写 `/etc/systemd/system/clash-verge-service.service` 或
   `/var/lib/clash-verge-service`、`/run/clash-verge-service`。
8. **错误信息**：状态/动作错误要能指导用户（服务未安装/版本不符/无提权 agent/核心启动失败
   原因），不要把底层 IO 错误直接丢给 UI；日志写服务日志文件与 journald。

### 3.3 应用侧：TUN 配置事务与服务模式生命周期

**目标状态机**：`Mode { NotRunning, Sidecar, Service }`；`CoreStatus.mode` 变为
`"notRunning" | "sidecar" | "service"`（TSX 所有运行态判断同步调整，见 §3.4）。

1. **启动决策**（`core/manager.rs::start_locked` 前置）：
   - 读 `store::verge().enable_tun_mode.unwrap_or(false)`，以及 `serviceStatus()`；
   - 若 TUN 开启：要求服务 `Installed` 且协议兼容；否则参考上游
     `reconcile_startup_tun_availability`：把 `enable_tun_mode` 写回 `false`（仅偏好，不发
     起启动）并返回明确错误/通知，或在用户显式点“启动”时要求先安装服务（见 §3.4 UI）；
     不在服务不可用时用 Sidecar 硬启 TUN（那会因无权限创建 TUN 而失败）；
   - 若 TUN 关闭：现有 Sidecar 路径不变；若当前已处于 Service 模式（例如关闭 TUN 后重启），
     可继续用服务或切回 Sidecar——按上游 `startup_decision`：`enable_tun_mode=false` 且
     服务 Ready 时上游仍倾向 `Sidecar`（`ServiceStatus::Ready` 时 `Service`？核对
     `lifecycle.rs:39-51`：`Ready => Service`，`NotInstalled if !service_required => Sidecar`；
     即服务已安装时上游也走服务。本规划遵循该语义：服务可用（Ready）时优先服务模式，
     服务不可用且 TUN 关时走 Sidecar；这样装完服务后所有内核都在 root 服务里，行为一致。
     需在实现时用测试固定此决策表）；
   - 如果要从 Sidecar 切到 Service：先 `stop_locked`（等子进程退出、guard 释放，确保不会
     与服务的 guard 冲突），再向服务 `/clash/start`；服务端持有 guard 期间 Sidecar 启动会
     得到 `another client or the service is already running the core` 句。
2. **服务模式启动细节**（`core::start()` 的 service 分支）：
   - 渲染当前配置保证 `clash-verge.yaml` 最新（或调用方已渲染）；组装 `RuntimeBundle`：
     - `yaml` = 最新 `clash-verge.yaml` 文本（需要重新序列化时与 `render::generate` 同源）；
     - `assets` = `collect_runtime_bundle` 同款资产清单（Country.mmdb/ASN/geoip/geosite 等，
       来源限定在 `<home>` 内；本仓库已有 `clash-verge-runtime-bundle` 依赖，可复用上游
       `collect_runtime_bundle`，本仓库 `render/write.rs` 已管理 provider 文件）；
     - `core_path` = `<home>/core/<clash_core>`（服务端会映射到 approved 副本，并在大小/时间
       不一致时 warning；安装器确保 approved 核心与当前核心摘要一致，不一致时 UI 提示重新
       安装服务）；
     - `proposed_session_token` = 32 字节随机数转 64 位 hex（可用已有 `uuid`/`getrandom` 或
       `uuid::Uuid::new_v4` 两个拼 64 hex？需严格 64 hex；建议 `rand`/`getrandom` 32 字节；
       `uuid` 依赖已有，可拼两个 simple uuid 去连字符成 32 字节 = 64 hex）；
   - 客户端从 `app_info` 取 canonical `app_data_dir` + 当前 Unix uid/gid 构造
     `OwnerCredentials`；`app_data_dir` 必须与 `Paths::production().home` 的 canonical 路径
     一致（服务端会校验属主）；
   - 发 `/clash/start`，成功保存 `ActiveServiceSession { generation, token }` 与状态
     `Service`、pid（来自服务 `/status` 或 `/installation` 的 core_pid）、since；版本通过
     服务侧核心 socket 的 `GET /version` 探测（或服务快照扩展字段，但尽量不改上游类型）；
   - 服务侧 `/clash/start` 不返回核心版本，客户端可通过 `core::version()` 向
     `/run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` 请求 `/version`；该探测也
     作为服务启动成功判据（超时/重试按服务端 start 已等就绪）。
3. **停止/重启/热载**：
   - `coreStop()`：`Mode::Service` 时用 session proof 调 `/clash/stop`（DELETE），成功后清
     session 与状态；失败保留状态供重试；`Mode::Sidecar` 保持现有逻辑；
   - `coreRestart()`：先 stop（按当前模式）再 start（按 TUN 决策重新选模式）；
   - `coreReload()`：`Mode::Sidecar` 保持现有 `PUT /configs?force=true` 失败则重启；
     `Mode::Service` 时：重新渲染 → 组装 RuntimeBundle → `PUT /clash/stage-runtime`
     （session auth）→ 若返回 `Staged { config_path }` 则向服务核心 socket
     `PUT /configs?force=true {"path": config_path}`；若返回 `RestartRequired` 或阶段调用
     失败则走 stop/start（记录原因与连接会中断的事实，与现有 sidecar 重载失败语义一致）。
     这样 P3 现有“改设置/切配置热载不换 pid”的行为在 TUN 模式下仍成立；
   - 现有 `store/apply.rs` 里 `status().mode == "sidecar"` 的条件改成“核心运行中
     （sidecar 或 service）”；服务模式下的配置写盘/渲染/回滚事务与当前一致，只是
     `reload()` 分派到 service 分支。
4. **TUN 开关事务**（`patchVerge({ enable_tun_mode })` 及现有 `store/apply`）：
   - 扩展 `store/mod.rs::patch_verge` 或新增 `apply::patch_verge`：
     1. 拿 `CONFIG_WRITE_LOCK`，捕获 `verge.yaml`（+ `runtime_config`）快照，在 draft 改
        `enable_tun_mode`，按现有事务写盘；
     2. 渲染 `clash-verge.yaml`（`render::generate` 会 reload 磁盘草稿，故先写盘；参考
        `store/apply.rs::commit_profiles` 的快照 + 恢复流程）；
     3. 根据新值和运行状态执行效果：
        - 新值 `true`：若核心正在运行（sidecar 或 service）→ 停掉旧核心并确保服务可用
          （未安装/版本不符→失败回滚，或按 UI 先安装服务；与上游 `Tun` 的 `RestartCore`
          等价，但明确从 sidecar 切到 service）；若未运行则仅渲染，下次启动走服务；
        - 新值 `false`：若核心运行中 → 重新渲染后走 `coreReload()`（service 下
          stage+reload；失败则 restart/切回 sidecar）；若核心未运行仅渲染。**需要在第 2 批
          用真内核验证禁用 TUN 后热载是否确实删除 tun 设备/路由；若 mihomo 热载不能拆除，
          则按“禁用也重启”实现并记录依据**（上游源码是 `ClashConfig` 效果，禁用不强制重启，
          但以真机行为为准）。
     4. 任何一步失败：恢复 `verge.yaml` / `clash-verge.yaml` 与内存层，若之前核心在跑
        则尽力恢复原模式核心（先回滚配置/渲染，再按原状态启动），并把失败句子返回 UI；
   - 启动时/运行中服务不可用调和：照上游 `tun.rs`，若 `enable_tun_mode=true` 而服务
     `NotInstalled`（或需要重装），自动把 `verge.yaml` 的 `enable_tun_mode` 改回 `false`
     （只写偏好）并以 Sidecar 启动，同时 UI 提示；避免“配置开着 TUN 但核心永远起不来”。
5. **模式相关性**：
   - 核心 API socket：新增 `core::ipc_path() -> PathBuf`（或 `store::dirs::core_ipc_for_mode`）：
     sidecar = `<home>/verge-mihomo.sock`；service =
     `/run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock`。以下位置统一改用它：
     `api/endpoints.rs:313`、`api/streams.rs` 的流连接、`mihomo/mod.rs:1259` 的
     WS/连接、`core/ready.rs` 探测、`render` 的 `external-controller-unix` 配置？
     **重要**：渲染出的 `clash-verge.yaml` 里 `external-controller-unix` 指向
     `<home>/verge-mihomo.sock`，但服务启动内核时用命令行 `-ext-ctl-unix
     /run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` 覆盖（上游 `core_args`
     与 render 同理）；需要验证两者不冲突（上游 render 的 `external-controller-unix` 在
     service 下如何处理？见上游 `dirs::ipc_path`/`clash.rs` 与 `core_config`；实现时需核对）。
     若命令行优先则 API 客户端按 mode 连服务 socket 即可；若不生效则需渲染阶段也写服务
     socket，不能留两个互相连不上的 socket；
   - 日志：`coreLogs()` 在 service 模式下从服务 `/clash/logs`（或 root 写入的
     `users/<uid>/logs/core_latest.log`）读取，复用现有 `core/logs.rs` 的解析/分类，保持
     `LogEntry` 形状与 1000 条 ring；服务停止/切换时不串日志；
   - 流量/连接/延迟/规则/代理视图全部通过 `core::ipc_path()` 连接，只有 core 的 socket
     变了；页面无需改 API 形状；
   - `coreStatus()` 的 `mode: "service"`、pid、since、version、lastError 来自服务
     `/status` 轮询（或启动后缓存 + 低频轮询），停止后回到 `notRunning`。

### 3.4 UI 与 i18n

设置页「系统」卡（`SettingsPage.tsx::SystemCard`，设计批次 3 的两列布局左列第一张）在
现有“通用”分组之上/之后再加一个“网络”分组（或按设计规范 §4.3；实现时对照
`docs/design-spec.md` 与上游 `proxy-control-switches.tsx`）：

1. **系统代理**（若纳入 D4）：`SettingItem` + `SettingSwitch`，读 `verge.enable_system_proxy`；
   内核未运行时不允许开启并提示；与 TUN 开关各自独立（可同时开；上游语义：系统代理指向
   本地 mixed 端口，TUN 接管全局流量）。
2. **TUN（虚拟网卡）**：`SettingSwitch`，checked 值 =
   `verge.enable_tun_mode === true && serviceStatus.state === "installed"`；
   - 未安装/版本不符时，开关不可直接打开：点击给出提示并把焦点/操作引到“安装服务”按钮
     （或显示禁用态 + 说明）；绝不显示“开启但后端不支持”的假开关；
   - 服务可用时切换走 `Native.patchVerge(JSON.stringify({ enable_tun_mode }))`，
     由 §3.3 事务触发渲染与重启；busy 时禁用并显示错误；
   - 服务安装/卸载后刷新 `serviceStatus`，并同步 `verge`（自动关闭 TUN 后的值要从后端重读）。
3. **服务状态行**：`SettingItem` 显示 `Chip`：
   - `未安装`（unit 不存在且 socket 不存在，或服务未运行且未安装）；
   - `已安装`（unit active、`/version` 协议兼容、approved core 与 install.json 摘要匹配）；
   - `版本不符`（unit 存在或 socket 存在，但协议 `supports_client` 失败 / build_version 或
     service/core sha256 与当前安装期望不一致 / unit ExecStart 指向错误路径）；
   右侧按钮：`安装服务` / `重新安装`（版本不符或已安装但需更新核心）/ `卸载服务`
   （`Native.installService()` / `Native.uninstallService()`，busy/错误/成功刷新状态）。
   卸载服务时若内核在服务模式运行，先停核心并切回 Sidecar（上游
   `uninstall_service_and_start_sidecar` 语义）；若 TUN 开着先关闭 TUN。
4. **模式显示**：所有 `status().mode === "sidecar"` 的运行判断改为
   `mode === "sidecar" || mode === "service"`（`SettingsPage.tsx` CoreCard、
   `CorePanel.tsx`、`ConnectionsPage.tsx`、`TestsPage.tsx`、`ClashInfoCard.tsx` 的
   `since > 0` 判断等）；核心卡片可在 Chip 上区分 `Sidecar`/`Service`（i18n）。
5. **Native module 函数**（`lib.rs` 委托 + web 替身）：
   ```ts
   Native.serviceStatus()        // -> ServiceStatus { state: "notInstalled"|"installed"|"versionMismatch", ... 详情/版本 }
   await Native.installService() // 提权安装/重装（内核路径与摘要由后端算），app 侧负责 pkexec→sudo
   await Native.uninstallService()
   ```
   web 替身：`serviceStatus()` 返回 `notInstalled`（空详情）；install/uninstall 返回明确
   `Err("installing the service needs a native target")`。`enable_tun_mode` 仍走已有
   `patchVerge`，不新增重复函数。
6. **i18n**：在 `locales/shell.yml` 新增系统卡“网络”分组键、TUN 标签与说明、三种服务状态、
   安装/重装/卸载、提权失败/核心未运行/服务版本不符等错误句；按项目规则 #5457 **15 种语言
   全部补齐**，不新增裸 key；若引入上游已有 key（settings/proxyControl 等）从生成流程接入，
   不自造重复语义。
7. **测试/截图**：
   - `nsh test`（`app/pages.test.tsx`）覆盖 SystemCard：未安装态（TUN 不可开、显示未安装/
     安装按钮）、已安装态（打开 TUN 调 `patchVerge({enable_tun_mode:true})`）、版本不符态
     （重装按钮）、安装/卸载 busy 与错误、服务模式核心显示运行中；web 替身下页面仍渲染。
   - 截图：`mise run screenshot`（web）与 `mise run screenshot:native` 输出设置页 light/dark；
     注意原生截图在 chroot 前缀里运行，读不到宿主 systemd/unit，真实状态大概率显示“未安装”，
     这本身是真实值；已安装/版本不符态的视觉证据用 TSX 测试或 web 替身截图补充，若要真实
     宿主已安装态截图需在实现时决定（见 §5 风险）。

---

## 4. 本机端到端验证方案（无桌面、有 sudo）

前置安全规则（每次执行前后都要核对）：

- 确认上游未被触碰：`systemctl show -p LoadState --value clash-verge-service.service`
  保持 `not-found`，`test ! -e /var/lib/clash-verge-service`、
  `test ! -e /etc/systemd/system/clash-verge-service.service`；
- 只使用唯一命名：`clash-verge-nsh-service.service`、`/var/lib/clash-verge-nsh-service`、
  `/run/clash-verge-nsh-service`；
- 脚本开头设 `trap cleanup EXIT`，无论成功失败都执行 `systemctl stop/disable`、删除 unit、
  `daemon-reload`、删除 state 目录与残留 tun 设备/路由、确认无 root `verge-mihomo` 进程；
- **共享机窗口**：TUN `auto-route` 会改全机路由与策略路由，可能影响同机其他用户流量；
  测试应在短维护窗口内进行，不启用系统代理，测试结束立即停核心并确认 `ip link/route/rule`
  恢复；不要在无人看管时运行。

### 4.1 第 1 批验收（服务与 IPC，先不启用 TUN）

1. 构建：
   `cargo build --manifest-path ext/clash-verge-native/Cargo.toml --features server --bin clash-verge-nsh-service`
   （当前 host 为 x86_64 Linux；依赖可用 `CARGO_NET_GIT_FETCH_WITH_CLI=true`，见项目记忆 #5442）。
2. 准备真实核心：`<home>/core/verge-mihomo`（本仓库既有的 `Native.coreDownload()` 或已有
   二进制）；`sha256sum` 得到摘要。确认 host 的 `/dev/net/tun` 与 `ip` 可用。
3. 安装（在终端用 `sudo` 执行，不在文档/脚本里写密码）：
   ```sh
   sudo /path/to/clash-verge-nsh-service install \
     --core "$HOME/.local/share/io.github.clash-verge-rev.clash-verge-nsh/core/verge-mihomo" \
     --sha256 "<hex>" --gid 1001
   ```
   断言：unit 文件内容与 ExecStart 正确；`systemctl is-enabled/is-active` 为 enabled/active；
   `/run/clash-verge-nsh-service/service.sock` 存在且 0666；state/cores 目录权限 0700/0550
   root；`install.json` 摘要正确；`journalctl -u clash-verge-nsh-service` 有启动日志。
4. IPC 协议探针（用我们的客户端测试或 `curl --unix-socket`）：
   - `GET /magic` 带 `X-IPC-Magic` → `Tunglies!`；不带/错 header → 401；
   - `GET /version` → `protocol {epoch:2,revision:6}`；错误协议头请求受保护路由 →
     `ProtocolMismatch(1007)`；伪造 peer uid（curl 以 uid 1001 发 uid 0）→
     `UnauthorizedOwner(1001)`；`app_data_dir` 非当前用户所有 → `AppDataRootNotOwned(1012)`；
   - 正确 credentials 调 `/status`、`/installation`（`X-Service-Digest: true`）通过；
   - `/clash/start` 先以一个非 TUN 的普通配置启动，断言 root 子进程 `verge-mihomo` 存在、
     `/run/clash-verge-nsh-service/users/1001/verge-mihomo.sock` 上 `GET /version` 可应答、
     `CoreExecutionGuard::is_held()==true`；客户端 sidecar 启动被拒绝（互斥有效）；
   - `/clash/stop` 后子进程消失、socket 清理、`is_held()==false`、sidecar 可启动；
   - 错误 session generation/token 被拒绝（1008），重复 `/clash/start` 抢占旧 owner 会先停旧
     核心。
5. 卸载：`sudo /path/to/clash-verge-nsh-service uninstall`，断言 unit/socket/state/cores/
   进程均清理，`systemctl show` 回 `not-found`；上游路径仍不存在。
6. 自动化：`cargo test` 覆盖路径/协议编码/peer 校验纯函数、资产路径校验（symlink/`..`/
   app root 外）、core 摘要不匹配拒绝、session 哈希/比较、runtime staging 原子性、进程停止
   等待；真实 sudo 安装测试作为 `#[ignore]` 集成测试或 `scripts/tun-e2e.sh` 的显式阶段。

### 4.2 第 2 批验收（TUN 配置与内核服务模式）

在 §4.1 服务已安装的前提下，用应用/测试驱动调用：
`patchVerge({"enable_tun_mode": true})` → `Native.coreStart()`（或同一内部管线的 ignored
live 测试）：

1. 渲染断言：`clash-verge.yaml` 中 `tun.enable: true`、`tun.stack: mips`、
   `tun.auto-route: true`、`tun.auto-detect-interface: true`、`tun.dns-hijack: ["any:53"]`，
   DNS 为 fake-ip 时出现 `dns.enable: true`、`dns.enhanced-mode: fake-ip`、
   `dns.fake-ip-range: 198.18.0.1/16`；关闭后 `tun.enable: false`（对照
   `clash-verge-config-render/src/tun.rs`）。
2. 服务拉起 root 核心：`ps -o pid,user,args -C verge-mihomo` 显示 root 进程；服务日志有
   TUN 启动行；应用 `coreStatus().mode === "service"` 且 pid 为服务侧核心 pid；服务核心
   socket `/run/clash-verge-nsh-service/users/1001/verge-mihomo.sock` 的 `/version` 应答。
3. **TUN 生效证据**（在本机 iproute2/netlink 读回，不使用模拟/静态检查）：
   - `ip -d link show type tun` / `ip tuntap show` 能看到新 tun 设备（mihomo 未配置
     `tun.device` 时默认设备名通常为 `Meta`，以实际输出为准）；
   - `ip addr show` 显示该 tun 设备与地址（auto-route 配置的地址）；`ip -4 rule show`、
     `ip route show table all` 出现 mihomo auto-route 添加的规则/路由（记录前/后差异，
     避免只看存在性）；
   - 无代理环境（`env -u http_proxy -u https_proxy -u ALL_PROXY`）执行真实外网请求，如
     `curl --noproxy '*' -4 -sS https://www.cloudflare.com/cdn-cgi/trace` 与
     `curl --noproxy '*' -4 -sS http://example.com`，同时对比未开 TUN 时结果；
   - 请求进行中/完成后通过服务核心 socket 调用
     `curl --unix-socket ... http://localhost/connections`（或应用连接页/`mihomoConnections`），
     断言出现对应 host 的连接记录且 `metadata`/入站信息显示来自 TUN（项目记忆 #5430：
     mihomo 只登记进入隧道的连接；TUN 场景应能看到 tun 入站连接，记录实际 JSON 作为证据）；
   - `ip -s link show <tun>` 的收发计数增长，作为设备确实承载流量的第二个独立证据。
4. 开关/模式切换语义：
   - 关闭 `enable_tun_mode`：断言配置 `tun.enable: false`；按实际内核行为确认 tun 设备/路由
     被清理（若热载不清理则切为重启并在计划中记录）；核心仍在服务模式或按决策表运行，
     API socket/流量统计/规则页仍工作；
   - 再次开启：走重启（sidecar→service 或 service 内 restart），断言 `ip link` 重新出现
     tun、旧连接被重置符合“模式切换重启”预期；
   - 服务不可用时开启：断言自动写回 `enable_tun_mode=false` 且核心以 Sidecar 可启动，
     错误/通知可见；
   - 服务模式下 `patchClashConfig({"log-level":"debug"})` 等热载操作：断言核心 pid 不变、
     `/configs` 生效（stage-runtime + `PUT /configs` 生效，而不是退化成重启）；
   - 失败回滚：服务被停掉/返回错误时切换 TUN 失败，`verge.yaml` 与 `clash-verge.yaml`
     恢复原值，原运行核心状态可恢复。
5. 日志与流：服务模式下 `coreLogs()` 返回结构化日志、流量/内存/连接流持续更新、代理页
   延迟测试与规则页正常（都在服务 socket 上）。
6. 清理：关闭 TUN、停核心、退出应用后确认无 tun 设备/路由残留、无 root 核心；执行 §4.1
   卸载并再次核对上游路径未变。

### 4.3 第 3 批验收（UI、测试与截图）

- `nsh test`：SystemCard 三种服务状态、TUN 开关（不可开/可开/失败）、安装/卸载 busy/错误、
  服务模式运行显示、所有页面对 `mode === "service"` 的判断；`mise run check` 通过。
- `cargo test`：原有全部 + 新增服务/协议/渲染/事务测试；web target（`mise run screenshot`）
  可编译出图；native GTK 真机截图（`mise run screenshot:native`）设置页 light/dark 含系统卡
  新控件与真实状态（chroot 中真实显示未安装态；安装态的视觉由组件测试/替身截图覆盖，或
  在实现时解决宿主截图见 §5 风险）。
- 最终按 §4.1–4.2 重跑完整端到端脚本并保存命令输出、`ip` 输出、`/connections` JSON、
  `systemctl status`/unit 文件内容、目录权限与清理后状态作为验收证据。

### 4.4 清理命令清单（脚本 trap 与人工兜底）

```sh
sudo systemctl stop clash-verge-nsh-service.service || true
sudo systemctl disable clash-verge-nsh-service.service || true
sudo rm -f /etc/systemd/system/clash-verge-nsh-service.service
sudo systemctl daemon-reload
sudo rm -rf /var/lib/clash-verge-nsh-service
sudo rm -rf /run/clash-verge-nsh-service
# 如核心被强杀可能残留 tun/route，先确认设备名，再清理（只删本次创建的 Meta，勿误删其他网卡）：
# ip link del Meta
# 检查：pgrep -a verge-mihomo；systemctl show -p LoadState --value clash-verge-service.service
```

---

## 5. 风险、人时与分批

### 5.1 风险清单（按严重度）

1. **最小 root 服务的安全边界（最高）**：服务以 root 运行并可读用户目录/执行核心；任何
   认证（peer uid 与请求声明、app_data_dir 属主）、asset 源校验（symlink/路径穿越/符号
   链接竞态）、approved core 校验（root 所有权链、sha256）或 socket 权限的疏漏都会变成
   root 权限提升面。缓解：逐条照搬上游 `auth.rs`/`trusted_core_location.rs`/
   `runtime_generation/assets.rs` 的规则与失败用例，写对应负向单测（uid 不符、目录属主不符、
   symlink 资产、路径穿越、非 approved core、摘要不符、错误 session），不自行发明简化校验。
2. **TUN 全机路由与残留（高）**：共享机器上 `auto-route` 会修改全局路由/策略路由；核心被
   SIGKILL 或服务异常退出可能留下 tun 设备/路由导致断网。缓解：进程组管理 + 先 TERM 后
   KILL + 确认退出再释 guard；service stop/start 清理；脚本 trap；实际测试选短窗口并
   对比前后路由表；不碰 `/etc/resolv.conf` 以外系统配置（mihomo 不自动改 resolv.conf，
   但需实测确认）。
3. **服务模式 socket/生命周期改造面大（高）**：API/流/WS/日志都固定 `<home>/verge-mihomo.sock`；
   现状 `core/manager.rs` 只管理子进程，服务模式下无 child handle，status/stop/restart/
   reload/失败回滚都要走 IPC；`store/apply.rs`、页面运行判断多处依赖 `"sidecar"`。缓解：
   第 2 批先落 `core::ipc_path()` 与 `Mode::Service` 状态机并写状态转换测试；用真内核 TUN
   验证每个消费者（流量图、连接页、规则页、代理页延迟、测试页、日志页）。
4. **TUN 开关事务与重启/回滚（高）**：`patch_verge` 现在不渲染不重启；启用 TUN 要从
   sidecar 切 service（guard 先释放/后获取的顺序死锁风险）；禁用热载是否拆除 tun 设备需
   真机验证；失败后既要恢复配置又要恢复原核心。缓解：按 `store/apply.rs` 现成快照/事务
   模式扩展；写失败路径测试；用真内核验证禁用行为后再固定“热载或重启”的实现。
5. **无桌面/无 polkit 的提权 UX（中高）**：本机有 `pkexec` 与 `sudo` 但无桌面会话，GUI
   点击安装无法弹出密码框；真实桌面有 polkit agent 时 pkexec 才可用。缓解：遵循上游
   `pkexec`→`sudo` 回退；无提权时 UI 显示清晰错误/提示需终端 sudo；自动化验收用脚本
   `sudo` 直接执行；规划明确不在应用里收集/保存密码。
6. **系统代理并存与验证限制（中高，若纳入）**：本机无桌面，`sysproxy` 只能验证
   gsettings/dconf 键值读写，不能证明应用流量经系统代理；且与 TUN/内核启停/退出清理耦合。
   缓解：按 P3 §7 评估只做 Linux 最小路径并如实报告证据边界；或 D4 决定推迟，UI 仍可先
   放 TUN 与预留位置。
7. **截图环境的宿主服务状态不可见（中）**：`mise run screenshot:native` 在 chroot 前缀中
   没有宿主 systemd/sudo，只能显示“未安装”；已安装/版本不符的界面视觉证据需组件测试或
   替身截图，若要求真实宿主已安装截图需另行解决（例如宿主侧可选驱动或明确接受测试覆盖）。
8. **服务崩溃/重启恢复裁剪（中）**：最小服务 v1 不实现上游 `desired-state` 自动恢复核心；
   systemd `Restart=always` 拉起服务后核心不会自动恢复，需要客户端发现并重新启动。缓解：
   文档化与 UI 状态提示；后续可加 desired-state（先不做，见 D5）。
9. **上游版本漂移（中低）**：我们复用 service-ipc 的 wire 类型（rev a9fc731 / 2.8.2），
   并自己实现服务端；上游协议升级时类型可能变化。缓解：固定 rev；协议常量（epoch 2,
   revision 6, min 5）写测试；升级时只改协议模块并对照上游 diff。

### 5.2 分批与每批验收标准

**第 1 批：服务安装与 IPC（12–20h）**
- 范围：`server` feature 与 `clash-verge-nsh-service` 二进制；唯一路径/unit/安装清单；
  `install`/`uninstall`/`run` CLI 与提权；协议子集（magic/version/installation/status/
  start/stop/stage-runtime/logs）；认证/资产/core 安全校验；`CoreExecutionGuard` 持有；
  `src/service/client.rs` 与 `serviceStatus()/installService()/uninstallService()`；
  web 替身；单测 + `#[ignore]` 服务集成测试 + 本机 sudo 安装/非 TUN 启动停止/卸载验证。
- 验收：§4.1 全部通过；上游路径全程未被触碰；`mise run check` 通过；无 TUN 的真实内核
  能由服务启动并被应用连接、停止、清理；卸载后无残留；服务日志与错误可用。
- 决策先行：D1（方案 B，含是否第二阶段加 stage-runtime）、D2（提权方式）、D5（恢复裁剪）。

**第 2 批：TUN 配置渲染与启动（12–20h，含总表 #3 #4）**
- 范围：`store/apply` 的 TUN 开关事务与渲染断言；`CoreManager::Mode::Service`；
  service 模式 start/stop/restart/stage-reload/logs；`core::ipc_path()` 贯穿 API/流/WS/
  日志；启动时服务不可用自动关闭 TUN；启用/禁用效果与回滚；真内核 TUN 验证（§4.2）。
- 验收：§4.2 全部通过；`clash-verge.yaml` 的 tun/dns 字段可证；服务 root 内核创建
  tun 设备、路由变化、真实 curl 请求进入 `/connections`；热载不重启、模式切换重启符合
  语义；禁用 TUN 清理设备/路由；失败回滚与自动关闭 TUN 行为有测试；应用各页面在 service
  模式下有真实数据。
- 前置风险验证：先验证 systemd 在本机 degraded 状态下能正常 start/enable 自定义 unit；
  若 systemd 不可用则第 1 批验收阻塞，需先解决（不能假设可用）。

**第 3 批：UI 与验收（8–14h，含总表 #5 #6；可选 #7 系统代理 +6–10h）**
- 范围：系统卡网络分组（TUN 开关、服务状态三态、安装/重装/卸载、错误/busy）、全部页面
  服务模式运行态、15 语言 i18n、web 替身、`nsh test` 组件测试、light/dark 截图、
  E2E 脚本与清理、完整证据归档（含可选系统代理开关若 D4 决定纳入）。
- 验收：§4.3 全部通过；`mise run check`、`cargo test`、`nsh test`、web/native 截图；
  §4.2 端到端重跑通过且卸载清理无残留、上游未被触碰；每个公开/内部接口都有对应测试
  与验收项。

---

## 6. 决策点与推荐

| # | 决策 | 选项 | 推荐 |
|---|---|---|---|
| D1 | 服务实现路线 | A 原样上游 / A′ fork 改名 / **B 最小自研 `server` feature** / C sudo 直提 | **B**：唯一 unit/socket/state 不碰上游，代码面小，可本机真实端到端；按照上游安全规则移植校验 |
| D2 | v1 协议是否包含 `stage-runtime` 与日志端点 | 只做 start/stop/status（配置更新服务模式下全部重启） / **包含 stage-runtime + logs + installation** | **包含**：否则 TUN 模式下所有配置变更退化为重启、丢光连接，且日志页/测试页无数据；多约 3–5h，但保持 P3 既有热载语义与可观测性 |
| D3 | 提权方式 | 仅 sudo / 仅 pkexec / **pkexec 优先回退 sudo（照上游）** | **pkexec→sudo**；无桌面测试脚本直接 sudo；UI 不收集密码，提权失败给出可操作错误 |
| D4 | 系统代理开关（P3 #7 推入） | **本轮与 TUN 一起做 Linux 最小路径** / 暂不做，只在 UI 预留学键与布局 | 若时间允许，**与第 3 批并行做 Linux 最小路径**并如实说明无桌面只能验证 gsettings 读写；若优先保证 TUN 交付，可先放 TUN 开关，系统代理另立（不提供假开关），但布局与生命周期语义按本文预留 |
| D5 | 服务重启/崩溃后是否自动恢复核心 | **v1 不做 desired-state 恢复** / 照上游实现 auto-restore | **v1 不做**：systemd 只保服务存活，应用发现 NotRunning 后自行重启；控制安全与工作量，后续按需补 |
| D6 | 是否开放 TUN 高级字段（stack/device/auto-route/dns-hijack 等） | **不开放，只用默认模板 + 总开关** / 放开 `tun` 进设置页 | **不开放**：P4 只交付 TUN 开关与服务；默认模板（stack mips、auto-route true、auto-detect-interface true、dns-hijack any:53、fake-ip）已与上游一致；后续需要时再扩 whitelist/对话框 |
| D7 | 共享机 TUN 测试方式 | 宿主直接 auto-route 短窗口测试 / 网络命名空间 | **宿主短窗口测试**（任务要求真实 `ip`/路由/tun 证据），trap 清理并提前告知同机用户/主会话；不引入命名空间掩盖真实路由行为 |

**最大风险**：最小 root 服务的安全边界（#5.1-1）——必须逐条复制上游认证与受信路径校验
并以负向测试证明，不能因为“本地先跑通”就简化。其次是 TUN auto-route 在共享机器上的全局
路由影响与清理（#5.1-2）。

> **P9 完成（macOS / Windows 服务扩展）**：服务二进制在 macOS 装为 LaunchDaemon
> （`/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-nsh-service.plist`，
> `/Library/Application Support/clash-verge-nsh-service` + `/var/run/...` Unix socket，
> `osascript` 提权），在 Windows 装为 SCM 服务 `clash_verge_nsh_service`
> （`C:\ProgramData\clash-verge-nsh-service` + 命名管道 + `runas` UAC 提权）；应用侧
> `serviceStatus`/`installService`/`uninstallService`/`coreStartViaService`/TUN 事务已按平台
> 分派，发布流水线把服务二进制随 `.app`/Windows zip/Inno 安装包分发，真实端到端验收由
> `.github/workflows/service-e2e.yml` 在 `macos-latest`/`windows-latest` 上运行，详见
> `docs/service.md` §8 与 `docs/tun.md` §9。

**状态更新（P9）**：macOS/Windows 服务实现、打包与 CI E2E 已完成；Linux 历史验收保留
`scripts/service-e2e.sh`/`scripts/tun-e2e.sh`。

**第一批范围（建议立即开工）**：实现 `server` feature 的最小服务二进制与
`install`/`uninstall` CLI（唯一命名路径与 systemd unit）、协议子集（魔数/版本/installation/
status/start/stop/stage-runtime/logs）、peer 凭据 + app_data_dir 属主 + runtime 资产/approved
core 校验、`CoreExecutionGuard` 互斥、应用侧 `service` 客户端与 `serviceStatus`/安装/卸载
module 函数、web 替身；用本机 sudo 完成“安装服务 → 服务启动普通（非 TUN）真实内核 → 应用能
连接/停止 → 卸载清理 → 上游 `clash-verge-service` 路径未被触碰”的端到端验收；先验证
`systemctl` 在 degraded 主机上的自定义 unit 启动可用性。
