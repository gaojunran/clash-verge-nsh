# 系统集成：系统代理开关与开机自启

P3 在设置页「系统」卡里加入两个真实可用的 Switch（对应上游 `SettingSystem` 的
`systemProxy` / `autoLaunch`）。系统代理当前实现与验收针对 Linux；开机自启已补齐 macOS
与 Windows（见下文，仅在 CI 构建中编译验证）。不碰 TUN 与 service。

## 系统代理（`ext/clash-verge-native/src/system/proxy.rs`）

- **目标**：`sysproxy::Sysproxy { host: "127.0.0.1", port: config.yaml 的 mixed-port,
  bypass: 上游 Linux bypass 列表, enable }`。端口取自 `IClashTemp::get_client_info().mixed_port`
  （本应用渲染器与设置页的权威端口）；`verge.yaml` 的 `use_default_bypass` / `system_proxy_bypass`
  按上游 `sysopt::format_bypass` 拼出绕过列表（默认
  `localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1`）。
- **开关**：`Native.enableSystemProxy(bool)`（Rust 模块函数 `enable_system_proxy`）。
  打开：先在 `spawn_blocking` 里调 `sysproxy::set_system_proxy()`，成功后写
  `verge.yaml` 的 `enable_system_proxy: true`；保存失败则把 OS 代理恢复成原状态。
  关闭：同样先清除 OS 代理（`mode=none`），再把 `enable_system_proxy` 写成 `false`；
  OS 失败时 `verge.yaml` 不变。
- **读回校验**：`sysproxy` 的 Linux 实现只 `status()`（检查命令能否启动），`gsettings`
  在无会话总线或写失败时仍返回 `Ok(())`。所以每次写入后都用 `Sysproxy::get_system_proxy()`
  读回同一份 gsettings/dconf 存储，核对 `enable`（打开时还核对 host 与 port），不匹配就报错，
  避免开关显示“已打开”而系统实际没变。
- **端口同步**：`Native.patchClashConfig` 改 `mixed-port` 且 `enable_system_proxy: true` 时，
  在配置保存、内核重启/热载成功后调用 `system::sync_system_proxy`，把系统代理改指新端口；
  开关关闭时不同步。
- **范围限制**：不驱动 PAC（`proxy_auto_config`）、不做内核停止/退出时清理、不涉及
  service/TUN 与 macOS/Windows 专用恢复逻辑；这些仍归 P4。代理守卫（`enable_proxy_guard` /
  `proxy_guard_duration` 的定时重写）与静默启动已在设置页补齐批次实现，见
  `docs/settings.md`。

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
- **macOS / Windows**：引入上游 `tauri-plugin-autostart` 2.7.0 内部的 `auto-launch` crate
  0.6.1（`ext/clash-verge-native/Cargo.toml`，wasm32 不依赖）。`enableAutoLaunch` 走同一个
  `Native.enable_auto_launch` → `autostart::enable`：
  - macOS：`MacOSLaunchMode::LaunchAgent`，应用名用 `APP_ID`，写入
    `~/Library/LaunchAgents/<APP_ID>.plist`（`Label` 与 `AssociatedBundleIdentifiers` 为
    `APP_ID`，`ProgramArguments` 是当前可执行文件绝对路径，`RunAtLoad=true`）；关闭时删除 plist。
  - Windows：`WindowsEnableMode::CurrentUser`，在
    `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` 写同名值 `APP_ID`，数据是带双引号的
    可执行文件绝对路径（无参数）；关闭时删除该值。与 NSH Windows 卸载脚本清理的 Run 值名一致。
  - 写 `verge.yaml` 的 `enable_auto_launch` 失败时回滚系统项到操作前状态（先 `is_enabled()`）。
  - **纯函数与单测**：`macos_launch_agent_path(home)`、`macos_launch_agent_plist(executable)`
    （XML 转义）、`WINDOWS_RUN_KEY`、`windows_run_value_name()`、`windows_run_command(executable)`
    （校验并加引号）在 Linux 上也有单测；平台调用本身（`auto_launch::AutoLaunchBuilder`）只在
    macOS/Windows 编译，本机无 Mac/Windows 环境，**只经 CI 编译验证**，未在真机验证登录启动。

## UI

`app/src/pages/SettingsPage.tsx` 的 `SystemCard` 新增两行 Switch，文案复用上游已有 key：
`settings.sections.system.toggles.systemProxy` 与 `settings.sections.system.fields.autoLaunch`。
两个开关共用 `busy` 与 `error` 状态：请求成功后才更新 Switch 的 checked，失败保持原值并在卡内
显示错误文本（`setting-system-error`）。测试 ID：`setting-system-proxy`、`setting-auto-launch`。

## web target

`system/web.rs` 为两个 module 函数提供同签名替身，返回一句明确拒绝；web 截图仍可渲染开关的
初始状态，点击会显示错误而不是假装保存成功。

## 验收与证据

- `cargo test`：
  - `the_bypass_list_follows_the_verge_settings_like_upstream`：默认/自定义绕过列表参数组装；
  - `toggling_applies_the_configured_port_bypass_and_writes_verge`：开关传给 OS 的参数与
    `verge.yaml` 字段一致；
  - `a_failed_os_write_leaves_verge_unchanged`：OS 失败不写 `verge.yaml`；
  - `a_port_change_repoints_an_enabled_proxy_and_skips_a_disabled_one`：端口变化同步、关闭时跳过；
  - `the_real_sysproxy_set_and_get_round_trip_in_an_isolated_gsettings_store`：隔离的
    `GSETTINGS_BACKEND=keyfile` + 临时 `XDG_CONFIG_HOME` 里用真实 `sysproxy` crate
    设置并 `Sysproxy::get_system_proxy()` 读回 `enable/host/port/bypass`，再关闭读回；
  - `the_desktop_path_follows_xdg_config_home_then_home`、`the_desktop_entry_quotes_a_path_with_spaces`、
    `enabling_writes_the_entry_and_verge_and_disabling_removes_it`：`.desktop` 路径、内容与
    `enable_auto_launch` 写回/删除；
  - `macos_launch_agent_path_and_plist_match_launch_agent_semantics`：LaunchAgent 路径、plist 标签/
    ProgramArguments/RunAtLoad 与 XML 转义；
  - `windows_run_command_quotes_the_executable`：Run 键/值名、带空格路径加引号与非法路径拒绝。
- macOS/Windows 开机自启的真机验收未做（本机为 Linux），只通过 GitHub Actions 的 macOS/Windows
  打包 job 编译验证。
- live 验证（2026-12-15）：`dbus-run-session -- env HOME=$tmp XDG_CONFIG_HOME=$tmp/config
  PATH=/usr/bin:... cargo test ... --lib system::proxy::tests::the_live_dconf_session_round_trip_reads_back_through_sysproxy
  -- --ignored --nocapture`，由会话内的 `dconf-service` 写入临时 `$tmp/config/dconf/user`，
  开启后 `Sysproxy::get_system_proxy()` 读回 `host="127.0.0.1" port=7897 enable=true`，
  关闭后读回同一 host/port、`enable=false`（bypass 为默认列表）。
- `nsh test`：`app/pages.test.tsx` 覆盖两个 Switch 调用 native 开关、成功更新状态、失败显示错误
  并保持原值。
- 截图：`.tmp/shots/design/p3-sys-light.png` 与 `p3-sys-dark.png`（1100×720，原生 GTK，
  dark 由侧栏主题按钮真实点击切换；已逐张检查「系统设置」卡的两行 Switch）。
