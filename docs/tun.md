# TUN 模式（P4 第 2+3 批）

TUN 模式通过特权服务以 root 启动 mihomo，创建虚拟网卡并接管默认路由。本批完成配置事务、
服务模式内核生命周期（启动/停止/热载/日志/状态）、设置页开关与真机验收；按 D5 不做
desired-state 恢复，按 D6 不开放 TUN 高级字段，按 D7 在共享机上做短窗口真机测试。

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

`IClashTemp::template` 与 `ensure_tun_defaults()` 使用上游同款默认值（D6 不暴露高级字段）：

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
- 服务状态行、安装/卸载按钮移到独立的「系统服务」分组，沿用原 testID。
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
- `store::apply::tests::disabling_tun_removes_the_section_and_renders_tun_disabled`
- `store::apply::tests::a_failed_tun_switch_restores_files_and_layers_and_restores_the_core`
- `store::apply::tests::a_render_failure_during_a_tun_switch_rolls_back_without_touching_the_core`
- `store::apply::tests::a_non_tun_verge_patch_only_writes_verge_without_rendering`
- `core::manager::tests::startup_decision_follows_the_service_table_and_reconciles_tun`

TSX 测试（`app/pages.test.tsx`）：

- 未安装服务时点 TUN 弹提示并可直接安装，安装后再次点击切换并调用 `patchVerge`
- TUN 切换失败显示错误且开关保持关闭
- 服务模式内核在首页卡与设置页显示「服务模式」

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

- D5：不做 desired-state 恢复；服务重启后需应用重新启动内核；
- D6：不暴露 `stack`/`mtu` 等 TUN 高级字段，只用默认模板；
- 共享 LAN 网段是 on-link 路由，经系统默认路由访问本机 LAN HTTP 服务不会进 TUN
  （mihomo auto-route 的 `suppress_prefixlength 0` 规则），因此真机用例用公网 HTTP 目标验证
  TUN 入站连接；
- 卸载服务时若 TUN 仍为开启，下次启动会按上述 reconcile 分支关闭 TUN 并回落 sidecar。
