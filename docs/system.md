# 系统集成：系统代理、PAC、绕过列表与开机自启

P3 在设置页「系统」卡里加入系统代理和开机自启开关；P9 按上游 `sysopt.rs` / `sysproxy-viewer.tsx`
补齐 PAC 模式、绕过列表对话框与代理守卫。系统代理当前实现与验收针对 Linux；macOS / Windows 的
PAC、绕过与恢复逻辑复用 `sysproxy` crate 的平台实现，本机只做了 Linux 的真实读回验证（见验收）。

## 系统代理（`ext/clash-verge-native/src/system/proxy.rs`）

- **目标**：`sysproxy::Sysproxy { host: "127.0.0.1", port: config.yaml 的 mixed-port,
  bypass: 上游平台 bypass 列表, enable }`。端口取自 `IClashTemp::get_client_info().mixed_port`
  （本应用渲染器与设置页的权威端口）；`verge.yaml` 的 `use_default_bypass` / `system_proxy_bypass`
  按上游 `sysopt::format_bypass` 拼出绕过列表。默认列表按平台对齐上游：Linux
  `localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1`，macOS 与 Windows 使用上游
  `sysproxy-viewer.tsx` 的同款默认列表和分隔符（`,` / `;`）。
- **开关**：`Native.enableSystemProxy(bool)`。打开：在 `spawn_blocking` 里按模式写入全局代理或
  PAC，成功后写 `verge.yaml` 的 `enable_system_proxy: true`；保存失败则把 OS 代理恢复成原状态。
  关闭：清除全局代理与 PAC 两侧（与上游一样两侧都尝试，不让先失败的一侧挡住另一侧），再把
  `enable_system_proxy` 写成 `false`；OS 失败时 `verge.yaml` 不变。
- **模式**：`Native.setSystemProxyMode("global" | "pac")` 写 `verge.yaml.proxy_auto_config`。
  全局 → PAC：先清全局代理（`Sysproxy { enable: false }`），再写 `Autoproxy { url, enable: true }`；
  PAC → 全局：先清 PAC（`Autoproxy { enable: false }`），再启用全局代理。每次切换都会在
  `enable_system_proxy` 为真时立即重写 OS 代理，写入失败不保存模式；关闭时只持久化模式。
- **PAC 模式**：上游 `sysopt.rs` 使用 `sysproxy` crate 的 `Autoproxy`，PAC URL 指向本地 HTTP 入口
  `http://127.0.0.1:<port>/commands/pac`（不是 file://，因此 GNOME / networksetup / WinINET 用
  同一套 HTTP PAC URL）。模板来自仓库 `assets/pac.js`（与上游 `DEFAULT_PAC` 一致），每次生成时把
  `%mixed-port%` 换成当前 mixed-port、`%proxy_host%` 换成 `verge.yaml.proxy_host`（空时
  `127.0.0.1`），写入 `<home>/pac.js`；`IVerge.pac_file_content` 非空时优先使用自定义脚本。
  进程内复用同一个 loopback 监听器，响应 `GET /commands/pac`（`Content-Type:
  application/x-ns-proxy-autoconfig`），其它路径返回 404。入口地址按操作系统地址固定为
  `127.0.0.1`，与上游默认的 loopback 行为一致。
- **绕过列表**：设置页「代理绕过」对话框提供 `use_default_bypass` 开关与多行文本域，接受逗号、
  换行或分号分隔的条目，按上游判断规则校验（域名/通配符、IPv4/IPv6 及可选的 CIDR 前缀、
  `localhost` / `localdomain` / `<local>`），归一化成平台分隔符。保存通过
  `Native.setSystemProxyBypass(use_default, bypass)`，在系统代理开启时立即重写 OS 代理；失败时
  OS 回滚、`verge.yaml` 保持原值，错误显示在对话框内。「恢复默认」把草稿重置为
  `use_default_bypass: true` 且自定义条目为空（上游默认列表）。
- **读回校验**：`sysproxy` 的 Linux 实现只检查命令是否启动，`gsettings` 在无会话总线或写失败时
  仍返回 `Ok(())`。所以每次写入后都用 `Sysproxy::get_system_proxy()` 和
  `Autoproxy::get_auto_proxy()` 读回同一份 gsettings/dconf 存储：全局模式核对 `enable`、host、
  port 与 bypass 集合（顺序、重复不敏感）；PAC 模式核对 `Autoproxy.enable` 与 URL，且全局代理
  未启用；关闭时核对两侧均关闭。
- **端口同步与守卫**：`Native.patchClashConfig` 改 `mixed-port` 且 `enable_system_proxy: true`
  时，在配置保存、内核重启/热载成功后调用 `system::sync_system_proxy`，按当前模式（全局或 PAC）
  重新应用；开关关闭时不同步。代理守卫（`enable_proxy_guard` / `proxy_guard_duration`，最短
  1 秒）由 `start_proxy_guard` 在应用挂载时起一次；同样按当前模式重写 OS 代理，设置变化会唤醒
  重新计算间隔。这与上游把 guard 指向当前模式（`sysproxy` 或 `autoproxy`）一致。
- **web target**：`system/web.rs` 为新增的三个 module 函数和默认 bypass 查询提供同签名替身；
  `set_system_proxy_mode` / `set_system_proxy_bypass` 在 web 上返回明确拒绝，不做假保存。

## 开机自启（`ext/clash-verge-native/src/system/autostart.rs`）

- **Linux**：写 `$XDG_CONFIG_HOME/autostart/<app>.desktop`；未设或为空时回退
  `~/.config/autostart/<app>.desktop`，`<app>` 是 `nsh.json` 的 id
  `io.github.clash-verge-rev.clash-verge-nsh`。文件是 freedesktop Desktop Entry：
  `Type=Application`、`Name=Clash Verge`、`Exec=<当前可执行文件>`（含空格/特殊字符时按
  规范加双引号转义，`%` 写成 `%%`）、`Hidden=false`、`NoDisplay=false`、`Terminal=false`、
  `X-GNOME-Autostart-enabled=true`。
- **开关**：`Native.enableAutoLaunch(bool)`（`enable_auto_launch`）。打开写入口文件并写
  `verge.yaml` 的 `enable_auto_launch: true`；关闭删除入口文件并写 `false`；写盘失败时恢复
  入口文件原内容。
- **macOS / Windows**：复用 `auto-launch` crate 的 LaunchAgent / HKCU Run 实现；写
  `verge.yaml` 失败时回滚系统项。平台调用只在 macOS/Windows 编译，本机未做真机登录启动验收。

## UI（`app/src/pages/SettingsPage.tsx`）

系统卡「网络」分组按顺序提供：

- 系统代理开关（`setting-system-proxy`），调用 `Native.enableSystemProxy`；
- 代理模式下拉 `setting-proxy-mode`（Global / PAC），切换调用 `Native.setSystemProxyMode`，
  失败时在卡内显示错误且保持原值；
- 代理绕过「编辑」按钮（`setting-bypass-open`）打开 `BypassDialog`
  （`bypass-dialog` / `bypass-input` / `bypass-use-default` / `bypass-restore-default` /
  `bypass-save` / `bypass-error`），保存调用 `Native.setSystemProxyBypass`；
- 开机自启开关（`setting-auto-launch`）；
- 原有的 TUN 开关、核心模式和 TUN 高级设置，以及服务安装/卸载行。

i18n 新键都在 `locales/shell.yml`（15 种语言）：`shell.settings.proxy.*`、
`shell.settings.bypass.*`、`shell.notify.*`。

## 验收与证据

- `cargo test`（`ext/clash-verge-native`）：
  - `the_bypass_list_follows_the_verge_settings_like_upstream`：默认/自定义绕过列表与归一化；
  - `toggling_applies_the_configured_port_bypass_and_writes_verge`：开关写入 OS 参数与 verge 字段；
  - `a_failed_os_write_leaves_verge_unchanged`：OS 失败不写 verge；
  - `a_port_change_repoints_an_enabled_proxy_and_skips_a_disabled_one`：端口变化同步；
  - `guard_interval_uses_upstream_default_and_clamps_to_one_second`、
    `guard_reapplies_only_when_both_switches_are_on`、
    `guard_loop_reapplies_each_interval_and_stops_when_switched_off`：守卫间隔与循环；
  - `pac_mode_writes_the_script_and_serves_it_at_the_local_entry`：PAC 脚本写入 `<home>/pac.js`
    与本地 HTTP 入口返回自定义内容；
  - `switching_pac_mode_reapplies_the_enabled_proxy_and_keeps_verge_on_failure`：模式切换重写与回滚；
  - `saving_bypass_reapplies_the_enabled_proxy_with_the_new_entries`：绕过保存重写；
  - `the_real_sysproxy_set_and_get_round_trip_in_an_isolated_gsettings_store`：隔离
    `GSETTINGS_BACKEND=keyfile` 真实 `sysproxy` 读回；
  - `the_real_pac_and_bypass_round_trip_in_an_isolated_gsettings_store`：隔离 store 的 PAC、全局、
    自定义绕过、关闭读回；
  - `the_live_dconf_session_round_trip_reads_back_through_sysproxy`（`#[ignore]`）：真实
    `dbus-run-session` 起的 `dconf-service` + 系统 `/usr/bin/gsettings`，隔离 `HOME` /
    `XDG_CONFIG_HOME` 写入 `$tmp/config/dconf/user`，依次读回开启全局、PAC URL、自定义 bypass、
    关闭全部。证据输出保存在 `.tmp/shots/p9/dconf-evidence.txt`（含 `strings` 的 dconf 键值）。
- `nsh test`（`app/pages.test.tsx`）：87 个测试覆盖代理模式切换成功/失败、绕过对话框校验与失败
  保持旧值/恢复默认、订阅更新与失败通知、服务安装通知、托盘 tooltip 的 1 秒节流格式与核心异常
  退出通知；`nsh check` 与 `mise run locales:check` 通过。
- 截图（`.tmp/shots/p9/`，1100×720 原生 GTK 宿主，Xvfb :92）：
  - `pac-mode-light.png`：seeded `verge.yaml` 打开设置页，系统代理开启、代理模式为 PAC；
  - `pac-mode-dark.png`：真实点击侧栏深色主题按钮后的同一页面；
  - `bypass-light.png` / `bypass-dark.png`：真实点击「Edit」打开绕过列表对话框，dark 由真实点击
    主题按钮后再打开对话框；
  - `tray-tooltip.png`（1100×720）与 `tray-tooltip.txt`：原生宿主在隔离 session bus 启动后，通过
    D-Bus 读取 `org.kde.StatusNotifierItem.StatusNotifierItem.ToolTip` 的真实属性
    `('', @a(iiay) [], 'Clash Verge\n↑ 0 B/s · ↓ 0 B/s', '')`。本机无 StatusNotifierWatcher 面板，
    因此截图是实际宿主窗口上叠加的 D-Bus 读回值示意，原始属性在 `tray-tooltip.txt`。
- **平台验证范围**：Linux 上已完成真实 gsettings/dconf 隔离读写、原生 GTK 渲染与 D-Bus 读回；
  macOS/Windows 的 `sysproxy` 平台调用（`networksetup -setautoproxyurl/-setautoproxystate`、
  WinINET `set_auto_proxy`）本机未运行，也未能从当前未推送的 worktree 触发并查看 GitHub Actions
  macOS runner 的 `networksetup -getautoproxyurl` / `-getwebproxy` 结果；`cargo check` 交叉目标因
  本机缺少 osxcross/MSVC C 工具链停在 `zstd-sys`/`aws-lc-sys` 的 C 编译步骤，未验证到链接层。macOS
  真机/CI 验证留待合并后由发布 workflow 的 macOS job 完成。
- 历史 P3 截图仍在 `.tmp/shots/design/p3-sys-light.png`、`p3-sys-dark.png`。
