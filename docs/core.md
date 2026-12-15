# C0 + P2-C：内核二进制定位与进程管理

`docs/p2-runtime.md` §2 的 C0 与 P2-C 的实现说明。代码在 `ext/clash-verge-native/src/core/`。

内核 mihomo 是一个**子进程**，客户端和它的全部往来都走它自己开的 socket。
这一层只负责：拿到二进制定位、把进程起在正确的位置、确认它真的能应答、把它停下并**保证系统级互斥锁不泄漏**。

### 平台 socket 路径

| 平台 | sidecar API socket (`Paths::core_ipc()`) | 说明 |
|---|---|---|
| Linux | `<home>/verge-mihomo.sock` | 行为不变 |
| macOS | `<confstr(_CS_DARWIN_USER_TEMP_DIR)>/verge-mihomo.sock`（debug 为 `verge-mihomo-dev.sock`） | 典型为 `/var/folders/…/T/verge-mihomo.sock`，目录 0700、属于当前用户 |
| Windows | `\\.\pipe\clash-verge-nsh-mihomo-<key>` | `<key>` 为当前用户 SID 的 SHA-256（`owner_key`），取不到 SID 时回退 `pid-<pid>`；命名管道无文件系统 inode |
| service 模式 | `/run`（macOS `/var/run`）`/clash-verge-nsh-service/users/<uid>/verge-mihomo.sock` | 与之前相同 |

macOS 的 `sockaddr_un.sun_path` 只有 104 字节（含结尾 NUL），而真实数据目录
`/Users/<user>/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh/verge-mihomo.sock`
的长度是 `95 + len(<user>)`：六字符用户名 `runner` 是 101 字节，九字符用户名（如 `gaojunran`）正好
104 字节就会让 mihomo 绑定失败（`External controller unix listen error: listen unix …: bind: invalid
argument`，内核随后仍在运行但不提供 socket）。所以 macOS 不再把 socket 放进应用数据目录，而是平移到
每个用户的系统临时目录（`confstr(_CS_DARWIN_USER_TEMP_DIR)`，0700），与上游 `utils/dirs.rs`
的 `sidecar_ipc_path_for` 一致；这样无论用户名多长路径都远小于 104 字节。debug 构建用
`verge-mihomo-dev.sock` 以避开已安装 release 应用的 socket。

客户端（`mihomo/mod.rs` 的 `build_client`、`core/ready.rs` 的 `client`）在 `cfg(unix)` 下统一调用
`reqwest::ClientBuilder::unix_socket`，macOS 与 Linux 走同一条 Unix socket 路径；WebSocket 走
`tokio::net::UnixStream`，同样没有平台差异。`update_socket_path` 重建 client 时会跟随新路径。

### Windows 命名管道

- **两端同一个名字**：`Paths::core_ipc()` 在 Windows 返回 `\\.\pipe\clash-verge-nsh-mihomo-<key>`，
  `<key>` 来自 `clash_verge_service_ipc::owner_key(OwnerIdentity::Windows { sid })`（SID 的 SHA-256 十六
  进制；`current_sid()` 失败时回退 `pid-<pid>`）。内核 spawn 的 `-ext-ctl-pipe` 与 `config.yaml` 的
  `external-controller-pipe` 都写这个值，`ready::client` 与应用 client 也从同一个函数取，不存在两端
  各自拼路径的偏差。
- **内核参数**：mihomo 的 Windows 命名管道参数就是 `external-controller-pipe`（`hub/hub.go`
  的 `WithExternalControllerPipe`，YAML 键同名）；`spawn.rs` 的 `controller_flag()` 在 Windows 返回
  `-ext-ctl-pipe`，其余平台为 `-ext-ctl-unix`。mihomo 对 Unix socket 与命名管道都使用空 secret 的路由
  （`hub/route/server.go` 的 `startUnix`/`startPipe` 调 `router(..., "", ...)`），所以本地 client 不带
  secret 是正确的。
- **管道 ACL**：`spawn.rs` 在 Windows 上把 `LISTEN_NAMEDPIPE_SDDL` 设为
  `owner_pipe_sddl(&sid)` = `D:P(A;;GA;;;<sid>)(A;;GA;;;SY)(A;;GA;;;BA)`，只允许当前用户、SYSTEM 与
  Administrators 访问；这是 P9 加上的，不再是早期文档说的“未实现”。
- **客户端传输**：`reqwest` 0.13 的 `ClientBuilder::windows_named_pipe(path)` 走 hyper-util 的本地管道
  连接器（`tokio::net::windows::named_pipe::ClientOptions::open`），`no_proxy()` + 空信任库；WebSocket
  走 `tokio::net::windows::named_pipe` 的流。`ready::wait()` 在 Windows 同样发 `GET /version`，只是
  管道不存在时 `ready::client` 的连接错误会显示为 `error sending request for url (...)`。
- **没有可删的旧文件**：Windows 管道随最后一个句柄关闭而消失，`start_sidecar_locked` 里的
  `remove_file(core_ipc())` 在 Windows 上必然失败并被忽略，不会影响启动。
- **路径与后缀**：`Paths::core_binary()` 在 Windows 加 `.exe`；`bundled::unpack` 的 zip 分支释放到
  `<home>/core/verge-mihomo.exe` 后先跑 `-v` 校验版本；`tokio::process::Command` 通过 CreateProcessW
  传 `-d <home> -f <config>`，空格与中文路径按宽字符原样传递。
- **启动路径（v0.2.1 的真实根因）**：v0.2.1 的 `App.tsx` 只调 `Native.resumeTunCore()`（仅当 TUN 开启
  且 service 已安装时才恢复内核），**没有**在应用启动时调用 `coreStart`。因此全新安装后内核从未被
  spawn，代理页第一次调 `/proxies` 时管道不存在，`reqwest` 只展示
  `error sending request for url (http://localhost/proxies)`，看起来像管道/平台故障。`main` 上的
  `b63b690`（经 p10-benchmark 合入 `42a78d6`，晚于 v0.2.1 标签 `817b0db`）加入
  `Native.startCoreOnLaunch()`：先 `render::generate()` 渲染 `clash-verge.yaml`，再 `resume_tun()` 与
  `core::start()`；`App.tsx` 在启动时调用它，完成后 `bumpCoreStart()` 让代理页重新加载。
- **Windows 真实验证**：`.github/workflows/windows-live.yml` 在 `windows-latest` 上设置
  `NSH_BUNDLED_CORE=1` 与 `NSH_MIHOMO_CACHE`，下载 `mihomo-windows-amd64-v2-v1.19.35.zip` 给
  `build.rs` 内嵌，运行 `cargo test -- --ignored live --nocapture --test-threads=1`。除通用的
  `api::endpoints::live` 与 `store::apply::tests::patch_clash_live_changes_a_real_core` 外，两条
  Windows 专属 live 测试覆盖：
  - `live_windows_sidecar_core_serves_its_named_pipe_from_a_spaced_path`：内嵌内核解压到
    `C:\Program Files\Clash Verge\data\core\verge-mihomo.exe`（路径含空格），以
    `-ext-ctl-pipe <Paths::core_ipc()>` 启动，断言 `CoreManager` 就绪、`GET /version` 返回
    `v1.19.35`、`GET /proxies` 含 `DIRECT`，并通过 `api::proxy_view()` 走应用 client 再读一次。
  - `live_windows_start_core_on_launch_serves_the_app_clients`：在
    `%TEMP%\Clash Verge 测试\data`（空格 + 中文）建全新 home，`ensure_defaults` → `patch_clash`
    设随机 mixed-port → `render::generate()` → `core::start()`（`service_enabled = true`，走真实
    `service_status()` 的 notInstalled → sidecar 决策），断言 `coreStatus().mode == "sidecar"`、
    `api::version()` 与 `api::proxy_view()` 均成功。

## 文件职责

| 文件 | 职责 |
|---|---|
| `core/mod.rs` | 门面：`CoreStatus`（TSX 看到的形状）、`cfg` 分支与同名导出 |
| `core/binary.rs` | C0：二进制定位顺序 + `<core> -v` 版本解析 |
| `core/bundled.rs` | C0：构建期内嵌的稳定版 mihomo，首次解析时释放到 `<home>/core/verge-mihomo` |
| `core/mihomo_asset.rs` | C0：按 `(os, arch, alpha)` 映射 mihomo release 资产名的纯函数（`build.rs` 与下载器共用，带单测） |
| `core/download.rs` | C0：从 MetaCubeX/mihomo releases 下载、解包、校验、发布 |
| `core/guard.rs` | 系统级互斥：`reserve_sidecar()`、`release_after_exit()` |
| `core/manager.rs` | `CoreManager` 单例：状态机、生命周期锁、退出监视、`start/stop/restart/reload` |
| `core/spawn.rs` | 起进程：参数、`umask`、**立刻排空 stdout/stderr** |
| `core/ready.rs` | 就绪探测：Unix socket / Windows 命名管道上的 `GET /version`（30×100ms，单次 400ms） |
| `core/apply.rs` | 热载：`PUT /configs?force=true` |
| `core/logs.rs` | 日志：`clash_verge_logging::LogRing` + `logs/sidecar/sidecar_latest.log` |
| `core/web.rs` | wasm32 替身：同签名的 9 个函数，明确拒绝 |

## C0：内核从哪来

`binary::resolve()` 的顺序（`docs/p2-runtime.md` R2，P5 加入内嵌内核）：

1. **`NSH_CLASH_CORE`** 环境变量。指向一个不存在/不可执行的文件时**直接报错**，不再往下找：
   用户点名了这个文件，静默换成别的内核只会更难查。
2. **包内 `resources/core/verge-mihomo`**（P5 内嵌的稳定版 mihomo v1.19.35）：NSH 0.9.0 没有
   `nsh.json` `resources` 字段，所以构建脚本把对应目标的 gzip 资产嵌入 Rust 扩展
   （`include_bytes!`，`NSH_BUNDLED_CORE=0` 可关闭，`NSH_MIHOMO_GZ` / 缓存目录提供离线构建）；
   首次解析稳定内核时解压到 `<home>/core/verge-mihomo`（同目录临时文件、`0755`、`sync_all`、
   跑 `-v` 校验版本为 `v1.19.35` 后原子 `rename`）。<br>**已有 `<home>/core/verge-mihomo` 时不覆盖**，
   所以用户通过 `coreDownload()` 更新到的版本或自备内核保持优先，内嵌版本只做缺失时的兜底。
3. **`<home>/core/<clash_core>`**：`clash_core` 来自 `verge.yaml`（`verge-mihomo` 或
   `verge-mihomo-alpha`），与上游 `IVerge::get_valid_clash_core()` 同一个取值。
4. **`PATH`**：同名的可执行文件（Windows 带 `.exe`）。

内嵌只提供稳定版 `verge-mihomo`；`verge-mihomo-alpha` 仍走下载器。`coreDownload()` 按钮保留，
用于升级内核 / 切换 alpha，作为内嵌版本之外的回退。非桌面目标（wasm32）不嵌入，保持现有 web
构建和同签名替身。

### 内嵌内核的构建与许可

- 版本固定为 `v1.19.35`（`core/mihomo_asset.rs` 的 `MIHOMO_VERSION`，`build.rs` 引用同一个常量），
  与 C0 下载器解析到的版本一致；资产映射在纯函数
  `mihomo_asset::release_asset_name(os, arch, alpha, version)`：
  - Linux x86_64：`mihomo-linux-amd64-v2-v1.19.35.gz`；
  - macOS arm64：`mihomo-darwin-arm64-go122-v1.19.35.gz`；
  - macOS x86_64：`mihomo-darwin-amd64-v2-go122-v1.19.35.gz`；
  - Windows x86_64：`mihomo-windows-amd64-v2-v1.19.35.zip`（解包走 `zip` 分支）。
  `build.rs` 按 `CARGO_CFG_TARGET_OS`/`CARGO_CFG_TARGET_ARCH` 选取（与上游 `core_upgrade.rs`
  及实际 MetaCubeX/mihomo v1.19.35 release 资产名一致，单测见 `core::mihomo_asset::tests`）；
  缓存到 `$XDG_CACHE_HOME/clash-verge-nsh/mihomo`（或 `NSH_MIHOMO_CACHE`；Windows 无 HOME 时回退
  `LOCALAPPDATA`），不进仓库。
- 打包时 `scripts/package.sh` 在宿主机预取 Linux 资产并校验 `-v` 等于 `v1.19.35`，设置
  `NSH_MIHOMO_GZ` 与 `NSH_BUNDLED_CORE=1` 交给 `nsh package`；macOS/Windows 由 CI 设置
  `NSH_BUNDLED_CORE=1` 与 `NSH_MIHOMO_CACHE`，由 `build.rs` 下载对应资产并内嵌（失败即构建失败，
  不会静默产出无内核包）；`NSH_CLASH_CORE` 仍可在运行时覆盖。
- 运行时日志在首次释放时写 `core: extracted bundled mihomo v1.19.35 to <path>`，`corePath()` /
  设置页「内核路径」显示 `<home>/core/verge-mihomo`。
- 许可：本项目 GPL-3.0 与 mihomo GPL-3.0 兼容；内置版本 `v1.19.35` 对应
  `https://github.com/MetaCubeX/mihomo/tree/v1.19.35`，源码获取地址与 GPL 文本见仓库 `LICENSE`。

`binary::version()` 跑 `<core> -v` 取第 3 个空白分隔词（`Mihomo Meta v1.19.35 linux amd64 …`），
与上游 `read_core_version()` 一致；Windows 上带 `CREATE_NO_WINDOW`，不闪控制台。

### 下载器

`coreDownload()` → `download::fetch(<home>/core, <clash_core>)`，照抄上游
`src-tauri/src/feat/core_upgrade.rs` 的形状：

1. `…/releases/latest/download/version.txt`（alpha 用 `Prerelease-Alpha/version.txt`）拿版本；
   版本串要过 `is_usable_version()`（字母数字开头、≤64 字符、只含 `. - _`），防止错误页变成 URL 的一部分；
2. `asset_base_name()` 按 `os`/`arch` 映射资产名（`mihomo-linux-amd64-v2` 等，与
   `scripts/prebuild.mjs` 同一张表）；
3. 下载 `.gz`（unix）或 `.zip`（Windows），上限 64 MB；
4. 解包到同目录的 `.<name>.<pid>.tmp`，`0755`，`sync_all`；
5. **跑一次 `<staged> -v`，版本必须等于 release 报的版本**，否则删掉临时文件、不碰正式文件；
6. `rename` 到 `<home>/core/<clash_core>`（同目录 rename，原子替换）。

失败路径不留下半成品：临时文件在 `stage()` 出错时删除。

## P2-C：进程与互斥

### 状态机

`Mode { NotRunning, Sidecar }`。**没有 `Starting`**（上游也没有）：`start()` 返回之前就是没就绪，
它自己不会以"启动中"的形态出现在 `coreStatus()` 里 —— `coreStatus()` 是同步调用，读的是内存里的
`Status`，不会等任何锁或 I/O。

`CoreStatus`（TSX）：`{ mode: "sidecar"|"notRunning", pid, since, version, lastError }`。
`pid`/`since` 在未运行时是 0；`version` 是内核在 `/version` 上自己报的版本（探测成功时写入）；
`lastError` 保留到下一次 start 开始。

### 锁与顺序

| 锁 | 类型 | 保护什么 |
|---|---|---|
| `lifecycle` | `tokio::sync::Mutex<()>` | `start`/`stop`/`restart`/`reload` 互斥（同一时刻只有一个生命周期操作） |
| `status` | `std::sync::Mutex<Status>` | 状态与两个句柄（`stop` 标志、`exited` 通知）；只在极短的临界区里持有，从不跨 `await` |
| 系统级 core-execution | `flock`（service-ipc crate） | 全机唯一的内核执行权，与 Tauri 版、service 共用 |

固定锁序：`lifecycle` → `status`。`supervise` 任务只拿 `status`，不碰 `lifecycle`，所以不会被生命周期
操作长期挡住。

### guard 的生命周期（最容易写错的地方）

```
不涉及进程的检查（配置文件、二进制、client）──► reserve_sidecar() ──► spawn
                                                      │                │
                               spawn 失败：局部变量 drop 即 unlock ◄────┘
                                                                       │
             release_after_exit(guard, pid, rx) ──► 进程真退出 ──► unlock
```

- 先做**不需要进程的失败判定**：配置文件在不在、二进制能不能解析、HTTP client 能不能建。这些失败
  发生在拿锁之前，锁根本没被拿过（上游是先 reserve 再构建命令；把只读检查提前不改变语义，还少一次
  全机锁的往返）。
- 成功路径：guard 在 spawn 成功后**立刻**交给 `release_after_exit`；那个任务每 50ms 问一次
  `kill(pid, 0)`，只有 OS 说进程没了才 drop guard。stop 时我们在设置 `stop` 标志之后**等这个任务结束**
  再返回，所以 `stop()` 返回时 `is_held() == false` 已经成立（测试断言的就是这一条）。
- spawn 失败：这时 guard 还是 `start_locked()` 的**局部变量**，函数返回即 drop，锁立刻释放——不需要
  任何手工清理。
- 就绪失败：进程已经起来了，所以先 `stop.store(true)` 让它被杀，等 `exited` 通知，再等 release 任务
  （进程真死了）才返回错误。

### 起进程（参数与上游一致）

```
<core> -d <home> -f <config> -ext-ctl-unix <Paths::core_ipc()>   # Windows: -ext-ctl-pipe
```

- spawn 前后临时 `umask(0o077)`（上游 `state.rs:224`）：内核自己写出来的 `cache.db` 等文件只属于当前用户；
- `stdin` 关、`stdout`/`stderr` 都 piped，并且**spawn 之后马上各起一个 reader 逐行读**（上游
  `state.rs:286` 注释里的坑：管道满时内核会卡在建 socket 之前）；
- 重启前先删掉旧 socket 文件：被 SIGKILL 的内核不会清理它，留下来的文件会让"探测"连到一个没人监听的 inode；
- Windows 分支用 `-ext-ctl-pipe`、zip 解包并通过 `LISTEN_NAMEDPIPE_SDDL` 收紧管道 ACL；仍**没有**
  Job Object（见"偏离"）。

### 就绪

`ready::wait()`：UDS 上 `GET http://localhost/version`，30 次、间隔 100ms、单次 400ms 超时，
与上游 `state.rs:320` 同参数。成功时把 `{"meta":true,"version":"v1.19.35"}` 里的 `version` 写进状态，
所以 `coreStatus().version` 与 `curl --unix-socket … /version` 是同一个答案。失败则连同最后一条内核
日志一起作为错误返回。

client 是 `reqwest` + `unix_socket(path)`（Windows `windows_named_pipe`）+ `no_proxy()`：
不走 TCP 端口、不走系统代理、不带 secret（`docs/p2-runtime.md` §1.5 的 LocalSocket 语义）。

**它也不信任任何证书（`tls_certs_only(空)`），这不是省事而是必需的。** `reqwest` 在 `build()` 时就同步构
建 TLS 配置，而默认分支会让 `rustls-platform-verifier` 去读系统信任库：读不到任何根证书时 `build()` 直接
失败（`builder error: No CA certificates were loaded from the system`），于是连内核都起不来。没有
`/etc/ssl` 的机器是真实存在的——最小容器、chroot、`scripts/native-shot.sh` 的截图前缀——而内核的 IPC 是
unix socket 上的明文 HTTP，本来就不需要任何证书。所以这个 client 用空信任库：它到不了任何 TLS 端点，
与它实际要走的路径一致。回归测试 `the_core_client_builds_without_a_system_trust_store` 用一个空的
`SSL_CERT_DIR` + `SSL_CERT_FILE` 重现那台机器（只清 file 不够：`rustls-native-certs` 在 `SSL_CERT_DIR`
存在时优先用它，清 file 还会回落到真实 bundle）。

下载器（`download::client`）走的是真的 HTTPS，因此**必须**有系统信任库；它的失败消息写明了这一点
（"cannot reach GitHub: no HTTPS client from this system's certificate store"），而不是露出 bare 的
`builder error`。

### 退出监视

`tokio::process::Child` 只能有一个 `wait()` 的等待者，而管理器必须**保留** `Child` 才能 kill
（`start_kill()` 是 `&mut self`）。所以 `supervise` 任务每 100ms `try_wait()` 一次：

- `Ok(Some(status))` → 通知 readiness 等待者、`exited.notify_one()`、若 `status.pid == pid` 就把状态
  归零；不是我们主动 stop 的，就把 `last_error` 写成 `the core exited (exit status: …)`；
- `Err(_)` → 这个进程已经无法观察，`start_kill()` 后按退出处理（guard 也会随之释放）。

### 热载

`coreReload()` → `PUT /configs?force=true {"path": "<config>"}`。失败（内核拒绝这份配置）才
`stop + start`，代价是用户所有连接（上游 `config.rs:444 reload_or_restart` 的语义）。测试里对真内核
改一次 `log-level`，断言 **pid 不变**，即真的热载而不是重启。

### 日志

- `core/logs.rs` 把内核 stdout/stderr 的每行解析成结构化 `LogEntry { time, level, msg, kind }`，
  存入容量 **1000** 的 ring；`coreLogs()` 返回它（oldest first）。logrus 行解析
  `time`/`level`/`msg`（支持引号、`\"`、`\\`、`\n` 等转义及裸值），`level` 归一化
  （`warn`→`warning`、`err`→`error`、`panic`→`fatal`）；非 logrus 的 stderr 行整行保留为 `msg`，
  `level` 为 `unknown`、`time` 为空。
- `kind` 由 `classify(msg)` 按真实 mihomo 日志形状分类：`connection`（`[TCP]`/`[UDP]` 或
  ` --> ` 隧道行）、`rule`（`[Rule]`）、`dns`（`[DNS]`）、`proxy`（provider/proxy/dial/tunnel）、
  `core`（启动/配置/监听/geodata/关闭）、`other`。
- 同时逐行写 `logs/sidecar/sidecar_latest.log`（原始行），**每次 start 清空**（这个文件是"这一次运行"的日志，
  历史靠 app 自己的日志轮转，P2-D 之后再接）。
- 空行不写。
- 日志页（`app/src/pages/CoreLogs.tsx`）每 500ms 重读 `coreLogs()`，按精确级别（全部/debug/info/
  warning/error/silent）与类别筛选（连接/代理/规则/DNS/内核/其他），带搜索、暂停、复制与本地清空。
  级别过滤不做源头过滤（订阅 ws `/logs` 留待以后），因此 `silent` 等不存在的级别会得到空列表。

## module 函数（TSX 侧）

```ts
Native.coreStatus()             // 同步：{ mode, pid, since, version, lastError }
await Native.coreStart()        // 起内核并等到 /version 应答；失败 reject（一句话）
await Native.coreStop()         // 停内核，等到进程真的没了
await Native.coreRestart()
await Native.coreReload()       // 热载配置，内核拒绝才重启
Native.coreLogs()               // 同步：LogEntry[]（time/level/msg/kind，最近 1000 条）
Native.corePath()               // 同步：解析出的内二进制路径（找不到时是"将要放的位置"）
await Native.coreVersion()      // <core> -v；内核没跑时也能回答
await Native.coreDownload()     // 下载最新 mihomo 到 <home>/core，resolve 版本
```

UI 在 `app/src/pages/CorePanel.tsx`：首页与设置页各一块（状态徽标、内核路径、版本、pid、错误、
启动/重启/停止/下载）。状态每秒重新读一次，因为内核也可能自己退出。日志页（`CoreLogs.tsx`）显示
`coreLogs()` 的最近 1000 条结构化日志。

错误文案：**"被占用"用上游 i18n 的 `core.alreadyRunning`**（跟随系统语言，与 Tauri 版同一句话），
其余是英文短句（找不到二进制时给出三个位置、配置缺失时给出路径、就绪失败带最后一条内核日志）。
不把 Rust 的 `anyhow` 链直接抛给 TSX。

## 与 `docs/p2-runtime.md` 的偏离

1. **`CoreManager` 在 `core/manager.rs`，不在 `core/mod.rs`。** `mod.rs` 只做门面与类型；`Manager`
   与 `supervise`、测试放在一起才读得下去。
2. **`coreLogs()` 原为 `LogRing` 的 100 行；P3 起改为容量 1000 的结构化 ring**（对齐上游
   `MAX_LOG_NUM = 1000`），因为按级别/类别过滤需要保留 `time/level/msg/kind` 字段；
   原始行仍逐行写入 `sidecar_latest.log`。
3. **配置文件会回退到 `config.yaml`。** P2-B 才生成 `clash-verge.yaml`；在那之前文档要求的
   `-f <home>/clash-verge.yaml` 会让内核起不来（文件不存在）。所以 `CoreManager::config()` 的规则是：
   `clash-verge.yaml` 存在就用它，否则用 `config.yaml`（它本身是一份完整的 mihomo 配置）。
   P2-B 落地后这条回退只在文件被删时才生效，不影响上游语义。
4. **多两个 module 函数**：`coreReload()`（热载，§2 P2-C 第 5 点的入口）与 `coreDownload()`（C0 的
   下载器）。文档给的 7 个都在。
5. **`Paths` 由 store 提供**（`store::paths()`），内核不自己解析数据目录：一个进程只应该有一个
   app home，否则 store 写 `verge.yaml` 的地方和内核读配置的地方可能不是同一个。
6. **Windows 的 Job Object 没做**：上游用 Job Object 保证内核随宿主一起死（`state.rs:634`），
   本实现还没有加；管道 ACL（`LISTEN_NAMEDPIPE_SDDL`）已在 P9 补上并在 Windows live CI 跑通。
7. **上游的 module 块只有一个。** nsh 的 `#[module]` 在 `impl` 上生成 `impl Module for Native`，同一
   类型只能有一个，所以 9 个 `coreXxx` 函数是 `lib.rs` 里的一行行委派（每个一行，逻辑在 `core/`）；
   `lib.rs` 多出来的只有 `mod core;` 这一行和这些委派。
8. **`explain_core_occupancy()` 的判定更宽**：除了上游那句 `process …; refusing a second core`，
   service-ipc 的 `another Service or Sidecar owns core execution` 也翻成同一句话——对用户是同一件事。
9. **`release_after_exit` 之外还等一次 release 任务**：上游 stop 后不等 guard（它用共享 future 记账），
   我们等，因为 `stop()` 的契约是"回来时锁已释放"，测试直接断言 `is_held()`。

## 验收

```sh
mise run check                                                    # tsc + cargo check --all-targets
cargo test --manifest-path ext/clash-verge-native/Cargo.toml       # 18 条（不含真内核）
cargo test --manifest-path ext/clash-verge-native/Cargo.toml -- --ignored --nocapture   # 真内核
mise run screenshot:native                                        # 首页看到内核路径与状态
mise run screenshot                                               # web 快速预览仍可出图
```

### 不需要内核的四条（`cargo test`）

1. `a_binary_that_is_not_there_fails_the_start_and_frees_the_lock`：`with_core(<不存在>)` →
   `Err` 里带这个路径、`mode == notRunning`、`lastError` 就是这句话、**`guard::is_held() == false`**。
2. `a_core_that_never_answers_its_socket_is_stopped_and_frees_the_lock`：一个 `exit 1` 的假内核 →
   3 秒后就绪失败、状态归零、锁已释放（这条覆盖"进程起来了但没就绪"的清理路径）。
3. `core::logs`：行同时进环与文件、空行丢弃、下一次 start 清空。
4. `the_core_client_builds_without_a_system_trust_store`：把 `SSL_CERT_FILE`/`SSL_CERT_DIR` 指向空文件与
   空目录，断言普通 client **构不出来**、而内核的 client **构得出来**。这条来自一次真实事故：
   GTK 宿主的 chroot 里没有 `/etc/ssl`，于是点"启动"只会得到 `builder error`（见上文"就绪"）。

### 真内核（`-- --ignored`，需要一次网络）

`a_real_core_holds_the_system_against_a_second_client_until_it_stops` 按文档 §2 P2-C「验收」的四条
顺序跑，并把每一步打印出来：

```
<core> -v → v1.19.35
start → mode=sidecar pid=302459 version="v1.19.35" last_error=""
second reserve_sidecar → refused: process verge-mihomo remains after IPC failure; refusing a second core
curl --unix-socket <Paths::core_ipc()> http://localhost/version → {"meta":true,"version":"v1.19.35"}
reload → pid=302459 (was 302459), mode=sidecar
stop → mode=notRunning pid=0 is_held=false process_alive=false
start again → mode=sidecar
```

内核从哪来：`NSH_CLASH_CORE` 指向的文件；没有的话用 `<repo>/.tmp/core/verge-mihomo`；再没有就现下
一份（`.tmp/` 已在 `.gitignore`，二进制**不进仓库**）。测试的 app home 是 `tempfile::tempdir()`。

测试串行：这些用例共用 `/tmp/clash-verge-service.core-execution.lock`，所以 `manager` 的测试用一个
进程内 `static Mutex` 排队（等于 `serial_test` 的 `#[serial]`，不额外引依赖）。

## 留给 P2-D 的坑

- **孤儿内核**：guard 的 `flock` 随持有进程死亡而释放，但 mihomo 可能还活着（宿主被 SIGKILL）。
  下一次 `start()` 会被 `check_sidecar_available()` 的 `ps` 扫描挡住，报"被占用"——这是**正确行为**
  （否则两个内核抢 7897）。P2-D 应该在设置页给一个"残留进程"提示与入口，复查方式：
  `ps -axo comm= | grep verge-mihomo`、`curl --unix-socket <Paths::core_ipc()> http://localhost/version`、
  `lsof /tmp/clash-verge-service.core-execution.lock`。**不要**默认 `pkill verge-mihomo`（会误杀
  Tauri 版或 service 的内核，`docs/p2-runtime.md` R3）。
- **guard 泄漏复查**：`CoreExecutionGuard::is_held()`（测试用）；命令行 `lsof /tmp/clash-verge-service.core-execution.lock`。
  本实现的失败路径都把 guard 作为局部变量 drop 掉，只有"进程真的还在"时锁才会仍然被持有。
- **socket 路径同步**：`start()` 会删旧 socket。P2-D 的 mihomo client 必须在内核重启后重新读
  `paths.core_ipc()`（上游 `MihomoContext::update_socket_path`），不能缓存连接。
- **日志量**：现在每行一次 `write` 到文件。P2-D 把日志页接上、内核开 `debug` 时如果发现写盘成为
  热点，再照上游加缓冲（flexi_logger 的 500ms flusher）。
- **端口**：`config.yaml` 的默认 7897/7898/7899/9097 与 Tauri 版共用。guard 兜住了"两个内核"，
  但没兜住"别的程序占了 7897"，那时内核会以 `bind: address already in use` 退出，`lastError` 里能看到。
