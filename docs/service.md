# P4 第 1 批：最小特权服务 + IPC 客户端

本文记录 `ext/clash-verge-native` 中 `server` feature、`clash-verge-nsh-service` 守护进程、
应用侧 service 客户端与设置页「系统服务」行的实现、安全边界、验收脚本和清理命令。
第 1 批**不启用 TUN**，只覆盖最小特权的内核启停与运行时暂存（`docs/p4-plan.md` 方案 B）。
**P9 已完成（macOS / Windows）**：同一 `clash-verge-nsh-service` 在 macOS 编译为 launchd
LaunchDaemon（Unix socket + `osascript` 提权），在 Windows 编译为 SCM 服务（命名管道 +
`runas`/UAC 提权），应用侧 `serviceStatus`/`installService`/`uninstallService`/内核启停与
TUN 事务按平台分派，真实验收见 `.github/workflows/service-e2e.yml`（§8）。

## 1. 唯一命名与路径（绝不触碰上游）

上游 `clash-verge-service` 的任何路径都不读取、不写入、不删除、不探测为安装目标：

| 用途 | 我们的路径 | 上游路径（禁止触碰） |
|---|---|---|
| systemd unit | `/etc/systemd/system/clash-verge-nsh-service.service` | `/etc/systemd/system/clash-verge-service.service` |
| 持久状态根（root 0700） | `/var/lib/clash-verge-nsh-service` | `/var/lib/clash-verge-service` |
| 运行时目录（root 0755） | `/run/clash-verge-nsh-service` | `/run/clash-verge-service` |
| IPC socket（0666） | `/run/clash-verge-nsh-service/service.sock` | `/run/clash-verge-service/service.sock` |
| 已批准内核目录 | `/var/lib/clash-verge-nsh-service/cores` | `/var/lib/clash-verge-service/...` |
| 安装清单 | `/var/lib/clash-verge-nsh-service/install.json` | — |
| 服务二进制 | `/var/lib/clash-verge-nsh-service/bin/clash-verge-nsh-service` | — |
| 每用户运行时配置 | `/var/lib/clash-verge-nsh-service/users/<uid>/runtime/` | — |
| 每用户核心 socket | `/run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` | — |
| 全局内核执行锁 | `/run/clash-verge-nsh-service/clash-verge-nsh-service.owner.lock` | — |
| macOS 持久状态根 | `/Library/Application Support/clash-verge-nsh-service` | `/Library/Application Support/clash-verge-service` |
| macOS 运行时目录 | `/var/run/clash-verge-nsh-service`（socket `service.sock`） | `/var/run/clash-verge-service` |
| macOS LaunchDaemon | `/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-nsh-service.plist`（Label 同名） | `...clash-verge-service.plist` |
| macOS 每用户核心 socket | `/var/run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` | — |
| Windows 持久状态根 | `C:\ProgramData\clash-verge-nsh-service` | `clash-verge-service` 同名路径 |
| Windows SCM 服务名 | `clash_verge_nsh_service` | `clash-verge-service` |
| Windows IPC 传输 | 命名管道 `\\.\pipe\clash-verge-nsh-service` | 上游同名命名管道 |
| Windows 每用户核心 API | 命名管道 `\\.\pipe\clash-verge-nsh-service-mihomo-<owner_key>` | — |

`clash_verge_service_ipc` crate 的 `execution::CoreExecutionGuard` 使用共享的
`/tmp/clash-verge-service.core-execution.lock`，这是与上游/Sidecar 的互斥协议本身（只含 flock，
无凭据），不算触碰上游服务路径。`ServicePaths::is_upstream_path` 与测试断言我们的常量都不落在
上游路径上。

## 2. 组成与文件职责

| 文件 | 职责 |
|---|---|
| `ext/clash-verge-native/Cargo.toml` | `server` feature（启用 `kode-bridge/server`、`tokio/{fs,signal,rt-multi-thread}`）与 `[[bin]] clash-verge-nsh-service` |
| `src/service/paths.rs` | 唯一路径常量、`ServicePaths`（可注入测试根） |
| `src/service/protocol.rs` | `Response<T>` 信封、magic/header 常量、协议 `2.6`（最低客户端 rev 5）与 session token 格式 |
| `src/service/auth.rs` | Unix peer 凭据（`SO_PEERCRED` uid/gid）+ `app_data_dir` 规范路径/属主；Windows 分派到 `windows.rs` 的 SID + 受保护 token 文件校验 |
| `src/service/windows.rs` | Windows 当前用户 SID、`app_data_dir` 属主/token 文件 DACL 审计、命名管道/核心管道 SDDL、UAC 与控制管 SDDL |
| `src/service/runtime.rs` | 运行时 bundle 校验、符号链接/穿越拒绝、approved core 所有权链+SHA-256、原子落盘（Windows 逻辑核心名 `verge-mihomo` 对应文件 `verge-mihomo.exe`） |
| `src/service/core.rs` | 执行守卫、Unix 独立 session/进程组 + SIGTERM→SIGKILL；Windows `LISTEN_NAMEDPIPE_SDDL` 核心管道与 `TerminateProcess`；就绪探测、日志环+日志文件 |
| `src/service/server.rs` | `kode-bridge` Unix socket / Windows 命名管道 HTTP 路由（控制管 SDDL）、session/generation 状态、启动/停止/暂存/日志/安装检查 |
| `src/service/install.rs` | `install` / `uninstall` CLI（root/管理员）：公共参数/摘要校验/原子发布/manifest/就绪轮询；Linux systemd unit |
| `src/service/install/macos.rs` | macOS LaunchDaemon plist 渲染（纯函数）、`launchctl bootstrap/bootout`、`/Library/LaunchDaemons` 与 `/var/run` 管理 |
| `src/service/install/windows.rs` | Windows `CreateServiceW`/`ChangeServiceConfigW`（`SERVICE_AUTO_START`）/`StartServiceW`/`DeleteService`、ProgramData 布局与注册标记 |
| `src/service/native.rs` | 应用侧客户端（kode-bridge client，走我们的 socket 与 wire 类型）、`serviceStatus`/`installService`/`uninstallService`/`coreStartViaService`/`coreStopViaService` |
| `src/service/web.rs` | wasm32 同签名替身：`serviceStatus` 返回未安装，其余明确拒绝 |
| `src/bin/nsh_service.rs` | `clash-verge-nsh-service <install\|uninstall\|run>` 入口 |

### 为什么应用侧不直接使用 `clash_verge_service_ipc::client`

该 crate 的 `client` 模块把上游 socket 路径 `/run/clash-verge-service/service.sock` 写死在内部，
无法指向我们的 socket。因此客户端复用 crate 导出的 wire 类型、协议常量与
`CoreExecutionGuard`，用 `kode-bridge` 直接按同一协议发请求。`Response<T>` 在 crate 中是私有的，
所以在 `protocol.rs` 按同一 JSON 形状重建（`{code, message, data}`）。

## 3. 协议子集（第 1 批）

与上游协议语义一致：私有接口均带 `X-Clash-Service-Protocol: 2.6`（epoch 必须等于 2、
revision ≥ 5）；`/magic` 与 `/version` 要求 `X-IPC-Magic` 等于上游 `IPC_AUTH_EXPECT`
（`A thing of beauty is a joy for ever. Its loveliness increases; it will never pass into nothingness.`），
`/magic` 应答文本 `Tunglies!`；不支持的路由（`/clash/runtime-file`、`/system-proxy`、`/writer`）
返回 `501` + `{code:1,...}`，不做假实现。

| 路由 | 认证 | 语义 |
|---|---|---|
| `GET /magic` | `X-IPC-Magic`（上游 magic 句） | 返回 `Tunglies!`（401 表示未认证） |
| `GET /version` | magic | `ProtocolInfo { build_version, protocol, min_client_revision }` |
| `POST /installation` | magic + 协议头；请求体 `[CoreRequirement]`（≤2） | 检查 approved core（`Ready`/`Missing`/`DigestMismatch`/`Rejected`）、`core_busy`；`X-Service-Digest: true` 时返回服务二进制 SHA-256 |
| `GET /status` | 协议头 + `OwnerCredentials` | 当前连接用户的 active/generation/pid/启动时间/退出原因/重启次数；未 active 时不泄漏其他用户状态 |
| `POST /clash/start` | 协议头 + `OwnerCredentials`，体 `StartClashRequest` | 校验 proposed token（64 位小写 hex）、bundle、已批准内核；停止旧内核→暂存 runtime→加执行守卫启动→等待 `/version` 就绪→生成 generation 并写入 active-owner 状态与内存；返回 `{session:{generation}, proxyOutcome}` |
| `DELETE /clash/stop` | 协议头 + `OwnerCredentials` + `OwnerSessionProof{generation, token}` | 校验 active session 的 owner/generation/token 哈希；SIGTERM 进程组→宽限 3s→SIGKILL;确认进程退出后释放 `CoreExecutionGuard` 并清理 socket/active 状态 |
| `PUT /clash/stage-runtime` | 协议头 + `OwnerCredentials` + session proof，体 `RuntimeBundle` | 运行中/内核路径未变时原地原子更新 runtime（config 最后提交）；否则返回 `RestartRequired`（`CoreNotRunning`/`CorePathChanged`/`RuntimeUnwritable`） |
| `GET /clash/logs` | 协议头 + `OwnerCredentials` | active owner 的内存日志环（最多 1000 行，单行上限 64 KiB） |
| `GET /clash/log-snapshot` | 协议头 + `OwnerCredentials` | `<owner>/logs/core_latest.log` 尾部最多 4 MiB 的十六进制内容 |

响应为 `{code, message, data}`，错误码沿用 `clash_verge_service_ipc::ServiceErrorCode`：

| 错误码 | 含义 | HTTP |
|---|---|---|
| `1001 UnauthorizedOwner` | peer 凭据与声明身份不一致、进程无凭据、app data root 不存在 | 401 |
| `1002 NotActive` | 请求者未 active（`/clash/logs` 等） | 409 |
| `1003 InvalidInstallLocation` | 非批准内核名、manifest 缺失/损坏、所有权链不满足、SHA-256 不符 | 422 |
| `1004 InvalidRuntimeAsset` | 路径穿越、保留名、symlink、越出 app data root、非普通文件、重复/冲突目的路径、落盘失败 | 422 |
| `1006 OwnerSwitchFailed` | 启动/停止失败（含内核提前退出或 15s 未就绪） | 422 |
| `1007 ProtocolMismatch` | 缺少或过旧的协议头 | 422 |
| `1008 StaleOwnerSession` | 无 active owner、generation 不符或 token 哈希不符 | 422 |
| `1010 InvalidProxyConfig` | 第 1 批不处理 macOS proxy（明确拒绝） | 422 |
| `1012 AppDataRootNotOwned` | `app_data_dir` 不是声明 uid 拥有的目录 | 401 |
| `400` | JSON 非法或 proposed token 格式错误 | 400 |
| `1` | 服务内部/系统错误（如停止失败、日志不可读） | 503 |

## 4. 安全边界

1. **socket 权限 ≠ 认证**：socket 为 `0666` 以便不同桌面用户都能连接，但每个私有路由都核对
   内核报告的 `SO_PEERCRED` uid/gid 与请求声明的 `OwnerIdentity::Unix`，二者必须完全相等；
   伪造 uid/gid 或缺失 peer 凭据返回 `1001`。
2. **app data root**：`OwnerCredentials.app_data_dir` 必须 canonicalize、是目录且属主等于声明的
   uid，否则 `1012`；未规范化的路径不用于后续资产校验。
3. **会话 token**：客户端生成 64 位小写 hex token（两个 UUID v4 拼接）；服务只保存 SHA-256，
   `stop`/`stage-runtime` 需同时匹配 active owner 的 generation 与 token 哈希（常量时间比较）。
   错误 token 返回 `1008`，不会停止内核。
4. **运行时资产（`stage-runtime`/`start` bundle）**：
   - 源路径必须绝对路径、是普通文件（拒绝 symlink 本身）、canonical 后等于原路径，并且位于
     已认证 `app_data_dir` 之内；
   - 落盘时从 `/` 逐级 `openat(..., O_NOFOLLOW | O_DIRECTORY)` 打开，最后一级 `O_NOFOLLOW | O_NONBLOCK`，
     防校验后替换 symlink；非 owner 的路径组件要求 0555 风格公开可穿越且无 POSIX ACL；
   - 目的路径必须是相对路径，词法与组件都不允许 `..`/`.`/空段/反斜杠；拒绝 `.runtime-manifest.json`、
     `config.yaml`（保留给 generation）、staging 临时名（`.*.staging-<pid>-<seq>`）和 Windows 别名
     （`CON`、`NUL`、尾随点/空格、冒号等）；
   - 资产与远程 provider 目的路径不得重复或冲突；不声明在本次 bundle 里的旧文件被清理；
   - `config.yaml` 先写 ".staging" 临时文件 + fsync + rename，最后提交，失败不破坏已提交配置。
5. **approved core 信任链**：
   - 只接受 `verge-mihomo` 与 `verge-mihomo-alpha` 两个名字，且必须来自
     `<state>/cores/<name>`（客户端提供的 `core_path` 只用于取文件名和校验，不直接执行）；
   - 该路径及其所有父目录（到 `/`）必须属主为 root 且 group/other 无写位（生产 `trusted_owner_uid=Some(0)`）；
   - 内核文件 SHA-256 必须与 root-only `install.json` 中记录的批准摘要一致；
   - 所有权链或摘要不符返回 `1003`，不会启动内核。
6. **执行守卫与进程生命周期**：启动前 `CoreExecutionGuard::acquire`；内核在独立 session/进程组中运行，
   启动时 `umask 077`；`stop` 先 SIGTERM 进程组、宽限 3s 后 SIGKILL 进程组，子进程确认退出后才释放守卫；
   服务启动失败（内核提前退出/未就绪）同样释放守卫且不留下 active owner。Sidecar 在服务运行时
   `reserve` 会失败，反之亦然。
7. **desired-state 恢复**（P8 补齐 D5）：服务启动时在监听 IPC 前由 `AppState::restore_desired_state()`
   读取 `active-owner.json` 与每用户 `desired-state.json`，`core_should_be_running == true` 时校验
   已批准内核摘要与 owner runtime config 路径后以 root 重启内核，并保留 active owner 的
   generation/token 哈希（`/status` 返回 `desired_core_should_be_running`、`desired_generation`、
   `desired_updated_at`、`desired_persistence_error` 与 `last_recovery_at`）；路径/内核校验失败会清掉
   期望状态，内核启动失败保留期望状态与 active-owner 供下次重启重试但不阻塞 IPC；损坏的
   desired-state 文件被隔离并按未运行处理。`/clash/stop` 会把 `core_should_be_running` 置 false，
   `/clash/start` 与 `/clash/stage-runtime` 更新 TUN 开关与运行配置路径；详见 `docs/tun.md` §8.1。
   TUN 高级字段已在 P8 开放（七个白名单键，见 `docs/tun.md` §8.2）。
8. **安装提权**（D3 / P9）：Linux 应用侧先尝试 `pkexec`，失败回退 `sudo -n`；macOS 用
   `osascript -e 'do shell script ... with administrator privileges'` 弹系统授权框；Windows 用
   `ShellExecuteExW` 的 `runas` 动词弹 UAC（子进程执行服务二进制 `--install`/`uninstall`）；UI 均不收集密码。
   `install` 只接受 `--core <path> --sha256 <hex> [--gid <gid>]`，源内核先校验普通文件+平台文件名+摘要，
   再经 `.next-<pid>` 临时文件 fsync/校验/rename 发布；manifest 0600、unit 0644（macOS plist 0644）；
   Linux unit 含 `User=root`、`Group=<解析出的组>`、`RuntimeDirectory`、`Restart=always`；
   macOS plist 含唯一 Label `io.github.clash-verge-rev.clash-verge-nsh-service`、`ProgramArguments=[<二进制>, run]`、
   `RunAtLoad=true`、`KeepAlive=true`；Windows 服务名 `clash_verge_nsh_service`、`SERVICE_AUTO_START`、
   二进制放在 `ProgramData\clash-verge-nsh-service\bin\`。安装后轮询 `/magic` 直到服务就绪。
9. **卸载**：`uninstall` 仅 root/管理员；Linux `systemctl stop/disable`→删除 unit→`daemon-reload`；
   macOS `launchctl bootout system/<label>` + `disable`→删除 plist；Windows 停止并 `DeleteService`；
   随后删除对应状态根与运行时目录。任何时候都不触碰上游 `clash-verge-service` 的任何路径/服务/管道。

## 5. 应用侧模块函数与设置页

`ext/clash-verge-native/src/lib.rs` 的 `Native` 模块新增（wasm32 同签名替身见 `service/web.rs`）：

- `serviceStatus()`：`ServiceStatus { state: "notInstalled"|"installed"|"versionMismatch", version, protocol, detail }`；
  未安装（unit 与 socket 都不存在）→ `notInstalled`；有 unit 无 socket、服务无响应、协议不兼容、
  版本与 app 不一致、approved core 缺失/摘要不符/被拒→ `versionMismatch` 并带 `detail`；
  否则 `installed`；
- `installService()`：把当前应用的内核（`core::path()` 解析到的文件）哈希后调用提权后的
  `clash-verge-nsh-service install --core ... --sha256 ... --gid ...`；
- `uninstallService()`：先忽略失败地停止本进程缓存的会话，再提权调用 `uninstall`；
- `coreStartViaService()`：从 `<home>/clash-verge.yaml` 用上游 `clash_verge_runtime_bundle::collect_runtime_bundle`
  收集 bundle，序列化后带 owner 凭据与随机 session token 调用 `/clash/start`，随后在服务给当前用户
  创建的 `/run/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` 上等待内核 `/version` 就绪，
  并缓存 session proof；
- `coreStopViaService()`：用缓存会话调用 `/clash/stop`，清理本地缓存。

设置页 `SettingsPage.tsx` 的「系统」卡新增两行（无 TUN 开关）：服务状态行（未安装 / 已安装 · v版本 /
需重新安装 · v版本，mismatch 时显示 `detail` 作为 hint；加载中显示「检测中…」）和「安装服务」「卸载」
按钮。卸载按钮仅在已安装或需重装时可用；安装按钮始终可点（用于重装），操作中禁用并显示错误文本。
i18n 新键 `shell.settings.service.*` 已补齐 `locales/shell.yml` 的 15 种语言。

## 6. 测试与验收

### 单元/集成测试（无需 root）

```bash
# server feature 的完整 Rust 测试（含负向安全测试和临时 socket 上的真实 HTTP 路由测试）
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo test \
  --manifest-path ext/clash-verge-native/Cargo.toml --features server

# UI 测试（nsh test）
mise exec -- nsh test
```

`service` 模块覆盖的负向/边界用例：

- `auth::tests`：伪造/缺失 peer 凭据、gid 不符、非 Unix 身份、目录属主不符、token 非 hex/大写/长度不符、
  常量时间比较；
- `runtime::tests`：目的路径穿越/`.`/保留名/Windows 别名/staging 临时名、源 symlink/越出 app root/目录、
  重复与冲突目的路径、内核摘要不符与未批准内核名、所有权链外属主/group-writable/上方目录可写、
  `config.yaml` 最后提交与失败不覆盖旧配置；
- `install::tests`：unit 模板内容与唯一命名、CLI 参数校验、组解析、非 root 拒绝、内核源普通文件+摘要校验、
  摘要不符不覆盖目标、上游路径常量互斥；
- `core::tests`：TERM 忽略进程的 SIGTERM→SIGKILL 升级、协作进程宽限内退出、进程组清理、日志快照；
- `server::tests`：真实 `kode-bridge` Unix socket 上启动测试服务，验证 `/magic`/`/version` 缺头 401、
  协议不匹配 `1007`、伪造 uid `1001`、非属主 app root `1012`、路径穿越/symlink/越界资产 `1004`、
  非法 token `400`、摘要不符 `1003`、失败启动释放执行守卫且不留下 active owner、无 session 的
  stage-runtime 返回 `1008`、`/installation` 摘要开关与内核检查；
- `native::tests`：`serviceStatus` 未安装/有 unit 无 socket/协议不匹配分支、token 生成、owner 凭据规范化；
- `app/pages.test.tsx`：服务状态行、安装/卸载按钮调用与状态刷新、卸载按钮禁用态、错误展示。

### 真机端到端脚本 `scripts/service-e2e.sh`

前置：本机 `systemd` 可启动自定义 unit（当前为 degraded 也可）、`sudo` 可用（脚本支持
`NSH_SUDO_PASSWORD` 环境变量或先 `sudo -v` 保留 timestamp，密码不会被写入文件/日志）、
有真实 `verge-mihomo`（优先 `$NSH_CLASH_CORE`、`.tmp/core/verge-mihomo`、
`$HOME/.local/share/io.github.clash-verge-rev.clash-verge-nsh/core/verge-mihomo`，都没有则从
MetaCubeX/mihomo release 下载到 `.tmp/core/`）。

```bash
# 方式一：先在终端 sudo -v，再运行
scripts/service-e2e.sh

# 方式二：只通过环境变量传密码（不落盘）
NSH_SUDO_PASSWORD=... scripts/service-e2e.sh
```

脚本流程（带 `trap cleanup EXIT INT TERM`，任何一步失败都会尝试卸载、停止 unit、清理
`/etc/systemd/system/clash-verge-nsh-service.service`、`/var/lib/clash-verge-nsh-service`、
`/run/clash-verge-nsh-service` 与临时目录 `.tmp/service-e2e`）：

1. 记录上游三个路径的存在性/stat 指纹；
2. 准备临时 app home：`home/core/verge-mihomo` 与非 TUN `clash-verge.yaml`（`mode: rule`、
   `mixed-port: 17890`、无 TUN）；
3. 构建 `--features server --bin clash-verge-nsh-service`；
4. 先运行 ignored 测试 `service::native::tests::live_tests::app_installer_round_trip`：脚本在
   伪终端（`script -qec`）里用 `NSH_SUDO_PASSWORD` 执行 `sudo -S -v` 缓存该终端的时间戳，随后测试
   调用应用侧 `installService()`（`pkexec` 在当前环境无可用认证，回退 `sudo -n`）安装，
   经我们的 socket 验证 `/version`，再调用 `uninstallService()` 卸载并断言 unit 与 socket 都被移除；
   交互终端里直接沿用用户已执行的 `sudo -v` 时间戳；
5. 以 root 运行 `clash-verge-nsh-service install --core ... --sha256 ... --gid ...`，
   断言 unit active、unit 文件存在、socket 模式 `666`、`install.json` 存在，并用 curl 通过 Unix socket
   请求 `/version` 验证协议版本（`build_version` 与 `revision:6`）；
6. 运行 ignored 测试 `service::native::tests::live_tests::app_client_starts_and_stops_core_through_service`：
   用应用侧客户端检查 `serviceStatus() == installed`、通过服务启动真实内核、在服务 socket 上读取内核
   `/version`、断言执行守卫被服务持有且 Sidecar `reserve` 被拒、读取 `/status`（active/pid/generation）
   与 `/clash/logs`、`/clash/log-snapshot`、调用 `/clash/stage-runtime` 验证新配置原子落盘、验证错误
   token 被 `1008` 拒绝、正常 stop 后守卫释放且核心 socket 被清理；
7. 以 root 运行已安装的 `clash-verge-nsh-service uninstall`；
8. 断言 `systemctl cat clash-verge-nsh-service.service` 无此 unit、unit 不 active、unit 文件/状态目录/
   运行时目录均不存在、无残留进程；
9. 重新取上游路径指纹并与步骤 1 完全相等（脚本输出每个上游路径 `absent`），打印 PASS。

### 手工清理命令（脚本失败时也可直接执行）

```bash
sudo systemctl stop clash-verge-nsh-service.service 2>/dev/null || true
sudo systemctl disable clash-verge-nsh-service.service 2>/dev/null || true
sudo rm -f /etc/systemd/system/clash-verge-nsh-service.service
sudo systemctl daemon-reload
sudo rm -rf /var/lib/clash-verge-nsh-service /run/clash-verge-nsh-service
# 确认（应无输出/均为 absent）
systemctl status clash-verge-nsh-service.service 2>&1 | head
ls -ld /etc/systemd/system/clash-verge-nsh-service.service /var/lib/clash-verge-nsh-service /run/clash-verge-nsh-service 2>&1
```

注意清理命令只删除 `clash-verge-nsh-service` 专属路径；**不要**在清理中碰
`/etc/systemd/system/clash-verge-service.service`、`/var/lib/clash-verge-service`、
`/run/clash-verge-service`。

## 7. 限制与后续

第 1 批（服务自身）的范围限制仍适用于服务协议本身：不提供 `/system-proxy`、`/writer`、
`/clash/runtime-file`（返回 501）。desired-state 恢复已在 P8 补齐（`docs/tun.md` §8.1），
服务重启后自动恢复内核与 TUN，应用启动时还会通过 `resumeTunCore()` 兜底经服务启动内核。

第 2+3 批已接入 TUN 配置事务、服务模式内核生命周期（启动/停止/热载/日志/状态）、设置页 TUN 开关
与安装引导，见 `docs/tun.md`；服务模式热载通过 `/clash/stage-runtime` + `PUT /configs?force=true`
在应用侧接线完成。

## 8. P9：macOS LaunchDaemon 与 Windows SCM（已完成）

### 8.1 平台传输与认证

- **macOS**：复用 Unix socket（`/var/run/clash-verge-nsh-service/service.sock`，模式 `0666`）与
  `SO_PEERCRED`/uid 认证；`clash-verge-nsh-service` 由 LaunchDaemon 以 root 启动
  （`/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-nsh-service.plist`，Label 唯一）。
  `install` 把服务二进制与已批准内核复制到 `/Library/Application Support/clash-verge-nsh-service/{bin,cores}`，
  写 plist 并 `launchctl enable system/<label>` + `launchctl bootstrap system <plist>`；卸载对称
  （`bootout` + 删除 plist、状态与运行时目录）。不触碰上游 `clash-verge-service` bundle/plist。
- **Windows**：传输改为命名管道 `\\.\pipe\clash-verge-nsh-service`（服务端 SDDL 允许已认证用户连接，
  每个操作仍需 SID + owner token 认证；管道与上游命名管道隔离）；核心 API 也为每用户命名管道
  `\\.\pipe\clash-verge-nsh-service-mihomo-<owner_key>`，启动核心时通过 `LISTEN_NAMEDPIPE_SDDL`
  与 `SetSecurityInfo` 限制为 owner SID/SYSTEM/Administrators。
- **Windows 认证**（`service/windows.rs`）：`OwnerIdentity::Windows { sid }` 必须等于当前进程 token
  的 `TokenUser` SID；`app_data_dir` canonical 后其目录属主必须是该 SID；应用在 app data 根创建
  32 字节随机 token 文件 `.clash-verge-service-owner-token`（`O:{sid}D:P(...)` 受保护 DACL：当前 SID、
  SYSTEM、Administrators 全权），服务校验文件无重解析点、大小、属主、受保护 DACL 的 ACE 集合及
  常量时间 token 比较；Elevated 管理员创建的目录由应用侧 `ensure_app_root_owned` 接管属主。
- **跨平台路径/核心名**：macOS 状态根 `/Library/Application Support/clash-verge-nsh-service`、运行时
  `/var/run/clash-verge-nsh-service`；Windows 状态根 `C:\ProgramData\clash-verge-nsh-service`；逻辑核心名
  仍为 `verge-mihomo`/`verge-mihomo-alpha`，Windows 文件名为 `verge-mihomo.exe`/`verge-mihomo-alpha.exe`
  （`service/runtime.rs::core_file_name`，manifest/`/installation` 用逻辑名）；应用侧 `Paths::core_binary`
  与 `Paths::core_ipc` 同步使用 `.exe` 与命名管道。
- **应用侧状态探测**：macOS 仍检查 `/Library/LaunchDaemons/...plist` 存在且通过 Unix socket `/version`；
  Windows 普通用户无法遍历 root/SYSTEM 所有的 ProgramData 状态目录，因此 `serviceStatus()` 改查 SCM
  （`OpenSCManagerW`/`OpenServiceW` 的 `SERVICE_QUERY_STATUS`）判断是否注册，再经控制命名管道探测版本。
- **服务二进制分发**：NSH 0.9 的 `nsh.json` 没有 `externalBin`/`resources` 字段，无法在 `nsh package`
  里声明额外二进制，因此发布流水线在打包前独立构建 `--features server --bin clash-verge-nsh-service`，
  再放进平台产物：macOS 复制到 `Clash Verge.app/Contents/MacOS/clash-verge-nsh-service`（并在之后
  ad-hoc `codesign --deep`），Windows 复制到 `Clash Verge\clash-verge-nsh-service.exe` 并同步写入
  portable zip 与重编译 Inno Setup 安装器；应用 `local_service_binary()` 优先查找当前可执行文件同目录，
  其次 `Contents/Resources`（macOS）与开发 target 目录，仍可用 `CLASH_VERGE_NSH_SERVICE_BIN` 覆盖。
  不把服务二进制嵌入 Rust 扩展（会增大每个应用二进制且每次更新需重编译嵌入），同目录 sidecar
  是 NSH 打包产物下最小可行方案。

### 8.2 CI 真实验收 `.github/workflows/service-e2e.yml`

`workflow_dispatch` 触发，`macos-latest` 与 `windows-latest` 两个有管理员权限的 runner：

- 构建服务二进制与库测试，下载真实 mihomo v1.19.35（与内嵌版本一致）；
- macOS（`scripts/service-e2e-macos.sh`）：`sudo` 安装 LaunchDaemon → 断言 plist/二进制/内核/`install.json`/
  socket 与 `launchctl print` `state = running` → 通过 Unix socket `/version` → ignored 测试
  `service::native::platform_live_tests::app_service_round_trip_cross_platform`（`serviceStatus`、
  `/clash/start` 启动真实内核、服务 socket 上内核 `/version`、`/status`/日志、`/clash/stop`）→
  以带 TUN 的 runtime 再次启动尝试，打印 `ifconfig` 的 utun/接口证据与 `TUN_RESULT`（失败记录原因，不阻断
  安装/内核主链路结果）→ `uninstall` → 断言 launchd job/plist/状态目录/运行时目录/服务与内核进程均无残留
  → 比对上游路径指纹不变；
- Windows（`scripts/service-e2e-windows.ps1`）：安装 SCM 服务 → 断言 `Get-Service` Running、`sc qc`
  `AUTO_START`、`ProgramData` 下二进制/内核/manifest → 同一 ignored 测试经命名管道检查 `serviceStatus`、
  服务启动真实内核与内核 `/version`、状态/日志/停止 → `uninstall` → 断言服务、ProgramData 状态目录、
  服务进程与内核进程全部清除 → 比对上游服务状态不变；
- 本机（Linux）只能做平台无关单测（plist 内容、路径、参数、SDDL/核心名纯函数）与 `cargo check` +
  `cargo xwin check` 交叉编译检查；macOS/Windows 运行时行为以上述 GitHub Actions 真实日志为准。

### 8.3 清理命令（macOS / Windows）

```bash
# macOS
sudo launchctl bootout system/io.github.clash-verge-rev.clash-verge-nsh-service 2>/dev/null || true
sudo rm -f /Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-nsh-service.plist
sudo rm -rf "/Library/Application Support/clash-verge-nsh-service" /var/run/clash-verge-nsh-service
```

```powershell
# Windows（管理员 PowerShell）
sc.exe stop clash_verge_nsh_service
sc.exe delete clash_verge_nsh_service
Remove-Item -Recurse -Force "$env:ProgramData\clash-verge-nsh-service"
```
