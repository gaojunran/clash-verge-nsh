# TUN 模式（P4 第 2+3 批）

TUN 模式通过特权服务以 root 启动 mihomo，创建虚拟网卡并接管默认路由。P4 完成配置事务、
服务模式内核生命周期（启动/停止/热载/日志/状态）、设置页开关与真机验收；P8 补齐
D5 的 desired-state 恢复与 D6 的 TUN 高级字段（见 §8）；**P9 将特权服务与 TUN 链路扩展到
macOS（LaunchDaemon，utun）与 Windows（SCM + 命名管道，见 §9）**。真机测试仍按 D7 在共享机上
保持短窗口。

## 1. 配置事务 `enableTunMode(enable)`

入口是 `store::apply::patch_verge` 中针对 `enable_tun_mode` 的事务（`ext/clash-verge-native/src/store/apply.rs`）：

- **开启**：
  1. 检查服务状态；只有 `serviceStatus() == installed` 才允许继续，否则返回
     `TUN mode requires the privileged service: install it first`（或兼容性提示）；
  2. 微调 `IClashTemp`：调用 `ensure_tun_defaults()` 补齐上游默认模板（保留已存在的手工字段），
     写回 `config.yaml`；
  3. 设置 `verge.yaml` 的 `enable_tun_mode: true`，经配置生效管线 `render::render_current`
     重新生成 `clash-verge.yaml`；
  4. 若原来有 sidecar 或服务内核在运行：先停掉，再以服务模式启动内核（root）；
     若原来未运行，则只写配置，下一次 `core::start()` 会按服务模式启动。
- **关闭**：
  1. 从 `IClashTemp` 移除整个 `tun` 段并写回 `config.yaml`，设置 `enable_tun_mode: false`；
  2. 重新渲染 `clash-verge.yaml`（`use_tun(enable=false)` 仍会生成 `tun.enable: false`）；
  3. 运行中的内核处理：服务模式内核停掉后回退到 **sidecar**（`coreStartSidecar` 语义，
     失败则整个事务回滚）；sidecar 内核则重启以应用新配置；未运行则保持未运行。
- **回滚与一致性**：
  - 写文件/渲染任一步失败：`DraftTransaction::rollback()`，按快照恢复 `verge.yaml`、
    `config.yaml`、`clash-verge.yaml` 及内存三层，不触碰内核；
  - 内核切换失败（例如服务拒绝启动、sidecar 无法停止）：恢复三份文件与内存层，并调用
    `restore_core_mode(previous_mode)` 把内核放回切换前的运行方式（sidecar / 服务 / 未运行），
    返回错误；恢复失败会在错误信息里附带原因。

失败回滚后磁盘与运行状态保持一致：配置、渲染结果、内核模式都回到调用前。

## 2. 渲染层与默认 TUN 模板

`IClashTemp::template` 与 `ensure_tun_defaults()` 使用上游同款默认模板（P8 起高级字段可在
设置页对话框中编辑，未编辑时仍是该模板）：

```yaml
tun:
  enable: true
  stack: mips
  auto-route: true
  strict-route: false
  auto-detect-interface: true
  dns-hijack:
    - any:53
```

`clash-verge-config-render` 的 `CONTROL_PLANE_KEYS` 不包含 `tun`；渲染时 `use_tun()` 写入
`tun.enable`，并在 fake-ip 模式下补齐 `dns.enable: true`、`enhanced-mode: fake-ip`、
`fake-ip-range: 198.18.0.1/16`、`fake-ip-range6` 等字段。`AuthoritativeFields` 会保护
GUI 的 TUN 字段不被 merge/script 覆盖，并在最终配置里补 `mtu: 1500`。

## 3. 内核生命周期：sidecar / 服务模式

`ext/clash-verge-native/src/core/manager.rs` 新增 `Mode::Service`，`coreStatus().mode` 取值为
`sidecar`、`service`、`notRunning`：

- 首次启动按上游 `startup_decision` 表选择：
  - 服务 `installed` → 服务模式（即使未开 TUN，也优先用服务）；
  - 服务 `notInstalled` 且未开 TUN → sidecar；
  - 服务不可用但 `enable_tun_mode` 为真 → 通过 `reconcile_tun_unavailable()` 清掉
    `enable_tun_mode` 并重渲染，再以 sidecar 启动，`last_error` 说明原因；
  - 服务 `versionMismatch` 等且未开 TUN → 等待修复（返回错误，不擅自启动 sidecar）。
- 服务模式启动：`service::native::core_start_in()` 使用现有 `start_clash` 会话，记录
  `ActiveSession`（生成号 + token），用 `/status` 的 pid/started_at 填状态，并为日志与状态
  启动两个轮询任务（分别对应 `/clash/logs` 与 `/status` 的 active 变化）。
- 服务模式停止：调用 `stop_clash`，清理 session 与 socket。
- 服务模式热载：`core::reload()` 把新渲染的 runtime bundle 通过 `/clash/stage-runtime`
  交给服务落盘，再让内核 `PUT /configs?force=true` 加载 staged 配置；失败时与服务模式启动
  一样走 `stop + start` 重启路径。`api::configs()` 等 API 客户端按当前 `core::ipc_path()`
  在 sidecar socket 与服务 per-user socket 之间切换并按 socket 路径缓存客户端。
- `patch_clash` 已支持服务模式（`mode != notRunning` 即尝试热载）。

## 4. UI 与 i18n

设置页「系统」卡（`app/src/pages/SettingsPage.tsx`）：

- 「网络」分组新增 **TUN 模式** Switch，附说明文字；点击时若服务未安装/版本不匹配，
  弹出 `tun-install-dialog` 对话框，提供「取消」与「安装服务」动作（复用第 1 批的
  `installService`）；安装完成后可直接再次切换开关。
- 同一分组显示「内核运行方式」：Sidecar / 服务模式 / 未运行。
- 同一分组有「TUN 高级设置」行，按钮打开 `tun-advanced-dialog` 对话框（见 §8.2）。
- 服务状态行、自动恢复行（desired-state 是否已启用）、安装/卸载按钮在独立的「系统服务」分组，
  沿用原 testID，并新增 `setting-recovery`。
- 内核首页卡（`CorePanel.tsx`）与设置页内核状态徽章在 `mode == service` 时显示「服务模式」，
  `sidecar` 显示「运行中」，未运行显示「未运行」。

新增 i18n 键位于 `locales/shell.yml`，覆盖全部 15 种语言：
`shell.settings.network`、`shell.settings.service.group`、
`shell.settings.tun.{label,hint,coreMode,modeSidecar,modeService,modeNotRunning,needsServiceTitle,needsServiceMessage}`、
`shell.core.serviceMode`。

## 5. 测试

Rust 单测（`ext/clash-verge-native`）：

- `store::clash::tests::tun_defaults_are_added_on_enable_and_preserve_hand_edited_fields`
- `store::apply::tests::enabling_tun_writes_the_template_and_renders_tun_and_fake_ip_dns`
- `store::clash::tests::tun_advanced_patch_validates_bounds_and_merges_into_the_section`
- `store::apply::tests::tun_advanced_patch_renders_into_tun_and_a_failed_render_rolls_back`
- `store::apply::tests::disabling_tun_removes_the_section_and_renders_tun_disabled`
- `store::apply::tests::a_failed_tun_switch_restores_files_and_layers_and_restores_the_core`
- `store::apply::tests::a_render_failure_during_a_tun_switch_rolls_back_without_touching_the_core`
- `store::apply::tests::a_non_tun_verge_patch_only_writes_verge_without_rendering`
- `core::manager::tests::startup_decision_follows_the_service_table_and_reconciles_tun`
- `core::manager::tests::startup_recovers_tun_only_when_the_core_is_down_and_the_service_is_installed`
- `service::desired::tests::{tun_flag_is_read_from_the_rendered_config,persist_and_load_round_trip,corrupt_state_is_quarantined_and_loads_as_stopped}`

TSX 测试（`app/pages.test.tsx`）：

- 未安装服务时点 TUN 弹提示并可直接安装，安装后再次点击切换并调用 `patchVerge`
- TUN 切换失败显示错误且开关保持关闭
- 服务模式内核在首页卡与设置页显示「服务模式」
- 启动时调用 `resumeTunCore` 请求服务恢复 TUN 内核
- TUN 高级设置对话框加载/默认值、设备名/DNS 劫持/MTU 校验、保存只发送白名单 `tun` 键、失败时保留对话框并显示核心错误
- 自动恢复行展示服务返回的 desired-state 状态

跨平台 live 测试 `service::native::platform_live_tests::app_service_round_trip_cross_platform`
（macOS/Windows，由 `.github/workflows/service-e2e.yml` 驱动）：普通 runtime 验证经服务启动真实内核、
内核 `/version`、状态/日志与停止；macOS 再以带 TUN 的 runtime 尝试启动，打印 `ifconfig` 的 `utun`/
接口证据与 `TUN_RESULT`（不成功时保留原因日志）。Windows 上 TUN 的设备创建仍由 mihomo/sing-tun 完成，
需要 wintun 驱动在同目录或系统路径可用（与上游 Windows 发行包同一前提），本仓库 CI 实测范围到
服务启动内核与 `/version` 为止。

真实内核的 ignored 测试 `service::native::tests::live_tests::live_tun_transaction_service_root_traffic_and_cleanup`
由 `scripts/tun-e2e.sh` 驱动，覆盖：sidecar 启动 → 开 TUN（停 sidecar、服务以 root 启动）→
设备/路由表/ip rule 断言 → 经 TUN 请求并在 `/connections` 捕获 TUN 入站连接 →
服务模式热载与日志 → 关 TUN 回退 sidecar → 设备/路由/规则逐项恢复 → 清理。

## 6. 真机验收 `scripts/tun-e2e.sh`

前置同 `scripts/service-e2e.sh`：`sudo` 可用（`NSH_SUDO_PASSWORD` 或 `sudo -v`，密码不落盘）、
有真实 `verge-mihomo`。共享机 TUN 开启窗口强制 `< 60s`（实测约 7–9s）。

```bash
NSH_SUDO_PASSWORD=... scripts/tun-e2e.sh
```

脚本流程：

1. 记录上游三条路径指纹、系统 `ip -o -d link show type tun` / `ip route show table all` /
   `ip rule show` 基线到 `.tmp/tun-e2e/evidence/`；
2. 用短路径 `/tmp/clash-verge-nsh-tun-xdg/io.github.clash-verge-rev.clash-verge-nsh` 作为
   `XDG_DATA_HOME` 下的临时 app home（避免 unix socket 路径超长、不碰真实用户数据），构建
   `clash-verge-nsh-service` 与测试二进制；
3. 安装我们的唯一服务（`clash-verge-nsh-service.service`）；
4. 运行 ignored 测试：先在测试 home 写最小订阅（`MATCH,DIRECT`）并设置 `mixed-port`；
   sidecar 启动并断言运行用户非 root；开启 TUN 后断言：
   - 内核 pid 以 `root` 运行（`ps -o user=`），旧 sidecar 进程消失；
   - `ip -d link show type tun` 出现新设备（如 `Meta`）；
   - `ip route show table all` 新增 auto-route 条目（`default via 198.18.0.2 dev Meta table 2022`、
     `198.18.0.0/30 dev Meta` 等）且 `ip rule show` 新增 9000/9001/9002/9010 规则；
   - 通过默认路由请求公网 HTTP 目标（`example.com` 解析出的 IP，`Host: example.com`），
     `curl` 返回 200，同时服务内核 socket `/connections` 捕获到 `metadata.type == "Tun"`、
     `inboundName == "DEFAULT-TUN"`、目标 IP/端口的连接；
   - TUN 设备计数变化、服务模式热载（改 `log-level` 后 pid 不变且 `GET /configs` 读到 debug）、
     服务内核日志非空；
   关闭 TUN 后断言：`config.yaml` 去掉 `tun` 段、`clash-verge.yaml` 为 `enable: false`、
   内核回到 sidecar（非 root）、TUN 设备消失、路由表与 ip rule 排序后逐行等于测试前、
   服务核心 socket 被清理；
5. 脚本再用系统级 before/after 基线做 `diff -u`，断言路由表/规则/设备完全恢复；
6. 卸载服务并断言 unit/状态目录/运行时目录不存在、无服务或内核进程残留（含 `pgrep -x verge-mihomo`
   前后对比）；
7. 重新比对上游路径指纹，打印 PASS。证据（`ip-link-tun.txt`、`ip-route-before/tun/after.txt`、
   `ip-rule-before/tun/after.txt`、`connections.json`、`curl.txt`、`summary.txt`）保留在
   `.tmp/tun-e2e/evidence/`。

## 7. 限制

- 共享 LAN 网段是 on-link 路由，经系统默认路由访问本机 LAN HTTP 服务不会进 TUN
  （mihomo auto-route 的 `suppress_prefixlength 0` 规则），因此真机用例用公网 HTTP 目标验证
  TUN 入站连接；
- 卸载服务时若 TUN 仍为开启，下次启动会按上述 reconcile 分支关闭 TUN 并回落 sidecar。

## 8. P8：desired-state 恢复与 TUN 高级字段

### 8.1 desired-state 恢复

按 `docs/p4-plan.md` §3.3 与上游 `desired-state.json` 语义裁剪到最小（`service/desired.rs`）：

- 每个 owner 在 `/var/lib/clash-verge-nsh-service/users/<uid>/desired-state.json` 持久化 `DesiredState`：
  `core_should_be_running`、`enable_tun_mode`、`core_path`（已批准内核）、`runtime_dir`、
  `config_path`、`generation`、`updated_at`、`persistence_error`；文件由服务的私有 JSON 落盘
  （root 目录 0700，原子替换）。损坏文件会被隔离为 `desired-state.json.corrupt-<时间>-<pid>` 并
  按未运行处理，不阻塞服务启动。
- 写入时机：`POST /clash/start` 成功启动内核后写入 `core_should_be_running: true`、当前 TUN
  开关（解析渲染后配置的 `tun.enable`）、内核路径、runtime 目录与 config 路径；
  `PUT /clash/stage-runtime` 成功后更新 `enable_tun_mode` 与 `config_path`（失败只记日志，不回滚
  已暂存的配置）；`DELETE /clash/stop` 显式把 `core_should_be_running` 置 false；切换到新 owner
  时清掉旧 owner 的期望状态。
- 服务启动时在开始监听 IPC 前调用 `AppState::restore_desired_state()`：读取 `active-owner.json`（保留
  generation 与 session token 哈希），查该 owner 的 desired state；`core_should_be_running == false`
  直接清理 stale active owner；为 true 时校验 `core_path` 仍在已批准内核列表且摘要匹配、
  `config_path` 确为该 owner 的 `<state>/users/<uid>/runtime/config.yaml` 且存在，然后调用
  同一 `CoreManager::start` 以 root 拉起内核（因此 TUN 设备/路由/规则按同一份渲染配置恢复）。
  active owner 的 generation/token 哈希不变，应用重启前缓存的日志/会话继续有效；
  `last_recovery_at` 写入 `/status`。
- 恢复失败分两类：路径/内核校验失败清掉 desired 状态并移除 stale active owner；内核启动失败保留
  active-owner 与期望状态供下次服务重启重试，并记录 `last_core_exit_reason`，IPC 仍会启动。
  systemd `Restart=always`（`RestartSec=5`）或应用重新连上服务时都会走这条路径。
- 应用启动（`app/App.tsx`）调用新增的 `Native.resumeTunCore()`：`core::manager::resume_tun()`
  只在 TUN 开启、当前已知 `notRunning` 且服务 `installed` 时经服务启动内核；若服务里已有恢复出的
  core，则 `/clash/start` 会走正常会话交接。设置页 `setting-recovery` 行通过
  `Native.serviceRecovery()` 展示 `/status` 的失败字段。
- wasm32 替身：`core/web.rs::resume_tun()` 返回 `Ok(())`，`service/web.rs::service_recovery()`
  返回 `available: false` 的空状态。

### 8.2 TUN 高级字段

- 设置页「网络」分组新增「TUN 高级设置」行与 `tun-advanced-dialog` 对话框（`app/src/components/TunAdvancedDialog.tsx`，
  纯解析/校验/白名单 payload 在 `app/src/tunAdvanced.ts`）：
  - 字段：`stack`（`system` / `gvisor` / `mixed`，默认 `system`）、`device`（默认 `Mihomo`，1–15 字符且无空白）、
    `auto-route`（默认 true）、`auto-detect-interface`（默认 true）、`dns-hijack`（逗号分隔，默认 `any:53`，条目不能含空白）、
    `strict-route`（默认 false）、`mtu`（默认 `1500`，576–65535 的整数）。
  - 打开时读取 `Native.clashConfig()` 的 `tun` 段并回填（已有 `stack: mips` 或缺省时回落到 `system`）；
    保存通过 `Native.patchClashConfig(JSON.stringify({ tun: { ... } }))`，只发上述七个白名单键；
    校验失败在对话框内显示对应 i18n 错误且不发请求；保存失败保留对话框并显示错误，服务端回滚由现有
    `apply::commit_clash` 管线负责。
- Rust 侧 `IClashTemp::validate_tun` 对七个键逐项校验（同样拒绝 `stack: mips`、超长/含空白设备名、
  非法布尔/字符串列表、非整数或越界 MTU、未知键与 `enable`）；`patch_config` 把 `tun` 子映射合并进现有
  `tun` 段（保留 `enable` 与其它手工字段）。`CoreEffect` 归类为 Reload；渲染器
  `clash-verge-config-render` 已把上述字段列入 TUN `GUI_KEYS`，由 `merge_default_config` 合并并被
  `AuthoritativeFields` 保护后写入 `clash-verge.yaml` 的 `tun` 段，并保留 `ensure_tun_default_mtu`。
- i18n 新键 `shell.settings.tunAdvanced.*` 与 `shell.settings.recovery.*` 已补齐 15 种语言。

### 8.3 验收与证据

- 单测：`cargo test`、`mise run check`、`mise run locales:check`、`nsh test` 全绿。
- 真机脚本 `scripts/desired-state-e2e.sh`（`trap` 清理、短窗口 <60s）：安装唯一服务 → 启动 sidecar →
  经应用事务开 TUN（root 服务内核 + TUN 设备/路由/规则）→ `systemctl restart clash-verge-nsh-service`
  → 由 `desired-state.json` 自动恢复新的 root 内核 pid、TUN 设备与路由/规则仍在、`/status` 报
  `desired_core_should_be_running=true` 与 `last_recovery_at` → 用重启前缓存的 session 经应用关闭 TUN
  回到 sidecar → 设备/路由/规则恢复到测试前基线 → 卸载服务并确认无残留。
- 证据目录 `.tmp/desired-state-e2e/evidence/` 包含 `systemd-after-restart.txt`、`ip-link-tun.txt`、
  `ip-link-after-restart.txt`、`ip-route-*.txt`、`ip-rule-*.txt`、`summary.txt`。
- 界面截图：`.tmp/shots/design/desired-state-light.png`、`desired-state-dark.png`、
  `tun-advanced-light.png`、`tun-advanced-dark.png`（`scripts/screenshot.sh --click ...`）。

## 9. P9：macOS 与 Windows 的 TUN（已完成）

- **统一事务**：`store::apply::patch_verge` → `apply_tun_effect` 的平台判断只依赖
  `serviceStatus()`；macOS（Unix socket + launchd）与 Windows（命名管道 + SCM）均返回
  `installed`/`notInstalled`/`versionMismatch`，开启 TUN 时停 sidecar 并经服务启动带 TUN
  渲染配置的内核，关闭时停服务内核并回退 sidecar，失败回滚路径与 Linux 完全一致。
- **macOS**：服务以 root 内核启动 mihomo，使用系统 `utun` 设备与 auto-route；CI
  `.github/workflows/service-e2e.yml` 在 `macos-latest` 上以带 TUN 的 runtime 尝试启动并打印
  `ifconfig` 接口证据与 `TUN_RESULT`（若 runner 上失败会保留原始错误/日志，不影响普通内核用例）。
- **Windows**：应用侧 `Paths::core_ipc()`、`Paths::core_binary()`、`IClashTemp` 的
  `external-controller-pipe` 均使用命名管道与 `.exe` 名称；服务以 LocalSystem 启动内核并通过
  `LISTEN_NAMEDPIPE_SDDL` 把核心 API 管道限定给 owner SID/SYSTEM/Administrators。Windows TUN
  虚拟网卡由 mihomo/sing-tun 创建，需 wintun 驱动在同目录或系统路径可用（与上游发行前提相同）；
  CI 在 `windows-latest` 实测服务启动内核与 `/version`，TUN 驱动层面的设备断言未纳入本仓库 CI。
- **跨平台单测**：`install::tests::launchd_plist_has_unique_label_run_at_load_and_keep_alive`、
  `install::tests::windows_paths_and_core_filename_use_exe_suffix`、
  `paths::tests_{production_paths_are_unique_and_never_alias_upstream,macos_paths_*}` /
  `core_ipc_path_*`；Windows 目标经 `cargo xwin check --features server --all-targets` 编译检查。
