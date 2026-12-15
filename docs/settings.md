# 设置页补齐：静默启动、代理守卫、DNS 覆写、热键与备份

本批补齐 `docs/p3-plan.md` 未覆盖的设置项，对应上游 `setting-verge-basic` /
`setting-verge-advanced` / `setting-clash`。所有开关都走现有配置生效管线
（`patchVerge` / `patchClashConfig`），不做点了没反应的假控件。

## 1. 静默启动（`IVerge.enable_silent_start`）

- `app/src/window.ts` 在模块加载时读取 `verge.yaml`：桌面目标且
  `enable_silent_start === true` 时 `mainWindowOpen` 初始为 `false`，`App.tsx` 的
  `<Window id="main" open={...}>` 因此不打开主窗口，进程只驻留在托盘。
- 托盘图标与菜单从 `Shell.tsx` 移到 `App.tsx` 根部：主窗口未打开时 `Shell` 尚未挂载，
  托盘必须一直在。点击托盘「显示」、系统 `reopen` 事件或热键都会把 `mainWindowOpen` 置为
  `true` 并聚焦窗口。
- 窗口 `closeOnPress={false}`：关闭按钮只触发 `Shell` 的 `closePress` → `win.hide()`，
  留在托盘而不是丢失窗口状态；`onOpenChange({ open: false })` 同步信号。
- web / 无桌面目标（`isAvailable === false`）始终显示唯一的界面。
- 设置页开关：`setting-silent-start`，只写 `verge.yaml`，无其它系统副作用。

## 2. 代理守卫（`IVerge.enable_proxy_guard` / `proxy_guard_duration`）

- 设置在设置页「网络」分组：`setting-proxy-guard` 与 `setting-proxy-guard-duration`
  （整数秒，1–86400，默认 30；非法值只提示不落盘）。
- Rust 侧 `ext/clash-verge-native/src/system/proxy.rs`：
  - `start_proxy_guard()` 由 `App.tsx` 根组件挂载时调用一次（`GUARD_STARTED`
    防重入），在独立线程 `proxy-guard` 上建立 current-thread tokio runtime 运行常驻
    循环，不依赖界面 reactive runtime。
  - 仅当 `enable_system_proxy` 和 `enable_proxy_guard` 同时为 `true` 时才重新应用；
    立即应用一次，之后每隔 `max(proxy_guard_duration, 1)` 秒重写一次系统代理，
    目标仍是 `127.0.0.1:<config.yaml mixed-port>` 与 `bypass_for(verge)`。
  - `store::patch_verge` 成功和 `mixed-port` 变化触发 `wake_proxy_guard()`，让新间隔、
    关闭守卫或新端口立即生效，不必等旧定时器跑完。
  - 仍复用 P3 的 Linux `sysproxy` 写入与读回校验；守护失败只记日志，不篡改开关状态。
- 单测覆盖间隔默认值与下限、双开关条件、暂停时间下的循环按间隔重写与关闭后停止。

## 3. DNS 覆写（`IClashTemp.dns`）

- `store/clash.rs` 的 `IClashTemp::default_dns_config()` 逐字段复刻上游
  `src-tauri/src/utils/init.rs:336-414`：`enable: true`、`ipv6: true`、`listen: ":53"`、
  `enhanced-mode: fake-ip`、`fake-ip-range: 198.18.0.1/16`、
  `fake-ip-range6: fdfe:dcba:9876::1/64`、默认 `fake-ip-filter`、`default-nameserver`
  （system / 223.6.6.6 / 8.8.8.8 / IPv6 两个）、`nameserver`（8.8.8.8 + doh.pub +
  alidns）、`fallback`、`nameserver-policy`、`proxy-server-nameserver`、
  `direct-nameserver`、`direct-nameserver-follow-policy: false`、`fallback-filter`。
- `PATCH_KEYS` 加入 `dns`；`patch_config` 对 `{"dns": null}` 删除该段，对 mapping 做类型
  校验（布尔 / 字符串 / 字符串列表 / mapping 白名单），非法类型拒绝且不改任何字段。
- 统一走 `apply::commit_clash`：保存 `config.yaml` → 渲染 `clash-verge.yaml` →
  运行中的内核热重载（`dns` 属于 `Reload`）。
- TUN 一致性：`enable_tun_mode` 为真时，
  - `commit_clash` 把本次 `dns` patch 强制为 `enable: true`、`enhanced-mode: fake-ip`、
    补默认 `fake-ip-range`；`{"dns": null}` 直接拒绝（错误信息以
    `TUN mode requires fake-ip DNS` 开头）；
  - 开启 TUN 的 `commit_verge_tun` 对已存在的 `dns` 段调用 `ensure_dns_fake_ip()`，
    把 `redir-host` 改为 `fake-ip` 并补范围，同时保留手改的 `nameserver`。
- 设置页 Clash 卡片开关 `clash-dns-overwrite`：打开时读取 `Native.dnsTemplate()`（即
  `IClashTemp::default_dns_json()`）发给 `patchClashConfig`，关闭发 `{"dns": null}`；
  失败显示在卡片错误行且开关保持原值。

## 4. 热键（`hotkeys` / `enable_global_hotkey`）

- 先核实 NSH 能力：NSH 0.9 的 `nsh/desktop` 提供 `GlobalShortcut.register(shortcut, onPress)`
  / `unregister` / `unregisterAll`，Linux 走 xdg-desktop-portal GlobalShortcuts（Wayland
  唯一路径，需要应用有 `.desktop`；Hyprland 按应用 id 绑定）。本批直接使用该官方 API，
  不引入额外依赖，也没有回退成只看窗口聚焦的假快捷键。
- `app/src/hotkeys.ts` 使用上游 `HOTKEY_FUNC` 表与 `verge.yaml` 存储格式
  `{function},{keystroke}`：
  `open_or_close_dashboard`、`clash_mode_rule`、`clash_mode_global`、`clash_mode_direct`、
  `toggle_system_proxy`、`toggle_tun_mode`、`entry_lightweight_mode`、`reactivate_profiles`。
- `App.tsx` 根部的 effect 读取 `hotkeysVersion` 后重新 `unregisterAll` 并按表注册；
  `enable_global_hotkey === false` 时不注册。
  - open/close dashboard → `toggleMainWindow()`（隐藏/显示主窗口，静默启动后也能唤出）；
  - 三种模式 → `Native.patchClashConfig({"mode": ...})`；
  - toggle_system_proxy → 读最新 `verge.yaml` 后调用 `Native.enableSystemProxy(!current)`；
  - toggle_tun_mode → `Native.patchVerge({enable_tun_mode: !current})`；
  - entry_lightweight_mode → 关闭主窗口（`mainWindowOpen = false`，卸载窗口 UI 树），
    进程继续驻留托盘，从托盘/热键重新打开即恢复界面；
  - reactivate_profiles → `Native.generateConfig()`，内核运行中时再 `Native.coreReload()`。
- 设置页「外观与启动」卡新增「热键」分组与对话框 `hotkey-dialog`：
  `hotkey-enable-global` 开关 + 8 行函数与输入框（`hotkey-<function>`），保存调用
  `patchVerge({ hotkeys, enable_global_hotkey })`，成功后 `hotkeysVersion` 自增立即重注册。
  输入的按键格式与 NSH 一致（如 `Ctrl+Shift+K`、macOS `CmdOrCtrl+Shift+K`）。
- 平台限制：浏览器/无桌面目标 `isAvailable === false` 时不注册，设置仍可读写（web 截图
  路径）；Linux 若桌面没有 GlobalShortcuts portal，`register` 返回 `false` 时只在控制台
  记录，不谎报成功。

## 5. 备份（本地 zip 导出 / 导入）

- `ext/clash-verge-native/src/store/backup.rs`：
  - **导出** `export_to`：用上游 `clash-verge-backup-archive::BackupWriter` 写
    `profiles/`（递归包含所有普通文件，拒绝 symlink）、`verge.yaml`、`config.yaml`、
    `profiles.yaml`；先写同目录临时文件，`sync_all` 后 rename 覆盖目标。
  - **导入** `import_to`：在 `nsh_core::element::blocking` 中解到 `<home>/.backup-stage-*`
    并做结构校验：
    - 所有条目必须是 `profiles/...` 或三个必需配置文件；拒绝绝对路径、`..`、反斜杠、空段、
      重复条目、符号链接、未知条目、总大小超过 64 MiB、条目数超过 4096；
    - 必须存在 `profiles/`（目录或文件）与 `verge.yaml`、`config.yaml`、`profiles.yaml`；
    - 三个 YAML 必须可解析（`verge.yaml`/`config.yaml` 为 mapping，`profiles.yaml` 为
      `IProfiles`）。
  - 校验通过后在跨层写锁下替换：先把旧 `profiles/` 改名暂存、把 staging `profiles/`
    移入、原子写三个配置文件；失败逐项回滚。随后 `store.reload()` + `render_current`
    重新生成 `clash-verge.yaml`，内核运行中时再热重载；render 失败也回滚文件与内存层。
  - 模块函数：`pickBackupSavePath`、`pickBackupFile`（NSH `SaveDialog` / `OpenDialog`，
    过滤 zip）、`exportBackup(path)`、`importBackup(path)`；web target 同签名替身返回
    明确错误。
- 设置页「高级」卡新增「备份」分组：`backup-export` / `backup-import` 按钮；导出显示
  成功路径 `backup-message`；导入先弹 `backup-restore-dialog` 确认后调用 `importBackup`，
  失败显示 `backup-error`。
- 导出会把 `verge.yaml` 里的 `webdav_url` / `webdav_username` / `webdav_password` 去掉
  （它们属于本机的加密密钥），导入时把当前运行的 WebDAV 凭据重新加密写回，并删掉备份里
  残留的旧凭据；上游 `core/backup.rs` 与 `feat/backup.rs` 同样剥离并保留现场凭据。

## 6. WebDAV 备份（P6）

- **凭据加密** `ext/clash-verge-native/src/store/encrypt.rs` 移植自上游
  `src-tauri/src/config/encrypt.rs`：AES-256-GCM（`aes-gcm` 0.11）、12 字节随机 nonce、
  密文与 tag 拼接后 base64；`IVerge` 的三个 WebDAV 字段用 `serialize_encrypted` /
  `deserialize_encrypted`，只在 `store/io.rs` 读写 YAML 的加密作用域内加密/解密，内存快照和
  `Native.verge()` 返回给 TSX 的 JSON 仍是明文。密钥来源与上游一致，是
  `<home>/.encryption_key` 本地文件（32 字节，首次使用生成），上游没有用 Tauri keyring。
- **同步** `ext/clash-verge-native/src/store/webdav.rs`：reqwest 自定义方法实现
  PROPFIND（depth 0 测试连接 / depth 1 列出 `clash-verge-rev-backup/` 下的 `.zip`）、
  MKCOL（已存在按 405 处理）、PUT、GET；TLS 用 `webpki-roots` 静态根证书（与 update/IP
  检查同一配方）。上传复用 `store/backup.rs::export_to`，文件名为
  `<os>-backup-%Y-%m-%d_%H-%M-%S.zip`；恢复复用 `import_to` 并在导入后保留当前 WebDAV
  凭据。模块函数：`webdavTest(url, username, password)`、`webdavBackup()`、
  `webdavList()`、`webdavRestore(filename)`；web target 同签名替身返回明确错误。
- **界面**：设置页「Verge 高级」卡新增「WebDAV 备份」分组：URL（`webdav-url`）、
  用户名（`webdav-username`）、密码（`webdav-password`，masked）输入框，以及保存
  （`webdav-save`）、测试连接（`webdav-test`）、备份到 WebDAV（`webdav-backup`）、
  从 WebDAV 恢复（`webdav-restore`）按钮；测试连接显式使用输入框当前值，保存/备份/列远端
  前先 `patchVerge` 持久化三个字段；恢复先列出远端 `.zip` 备份到 `webdav-restore-dialog`，
  选中后确认才下载导入。失败在 `webdav-error`（对话框内 `webdav-dialog-error`）显示，
  成功消息在 `webdav-message`。

## 7. 测试与验收

- Rust（`cargo test --manifest-path ext/clash-verge-native/Cargo.toml --lib`）：
  - `store::clash::tests::the_default_dns_patch_matches_upstream_and_null_removes_the_section`
  - `store::clash::tests::ensure_dns_fake_ip_overrides_redir_host_and_keeps_nameservers`
  - `store::apply::tests::dns_overwrite_patch_renders_fake_ip_dns_and_removes_it_when_disabled`
  - `store::apply::tests::tun_forces_fake_ip_dns_and_refuses_disabling_it`
  - `store::apply::tests::enabling_tun_turns_an_existing_redir_host_dns_section_into_fake_ip`
  - `system::proxy::tests::guard_interval_uses_upstream_default_and_clamps_to_one_second`
  - `system::proxy::tests::guard_reapplies_only_when_both_switches_are_on`
  - `system::proxy::tests::guard_loop_reapplies_each_interval_and_stops_when_switched_off`
  - `store::backup::tests::export_writes_the_four_required_parts_and_import_replaces_and_renders`
    （临时目录端到端：导出 zip 校验四部分，导入另一临时目录并验证文件替换、reload 与 render）
  - `store::backup::tests::import_rejects_invalid_archives_without_touching_the_live_config`
    （缺文件、缺 profiles、路径穿越、额外条目、坏 YAML，现有配置逐字节不变）
  - `store::verge::tests::silent_start_proxy_guard_and_hotkeys_patch_and_round_trip`
  - `store::encrypt::tests::encryption_round_trips_and_uses_a_fresh_nonce_and_key_file`
  - `store::encrypt::tests::verge_webdav_fields_are_encrypted_on_disk_and_plain_to_the_shell`
  - `store::webdav::tests::the_static_tls_client_builds_without_a_system_certificate_store`
  - `store::webdav::tests::list_xml_parsing_handles_namespaces_and_encodings`
  - `store::webdav::tests::invalid_remote_filenames_are_rejected`
  - `store::webdav::tests::webdav_backup_list_test_and_restore_round_trip_against_a_local_server`
    （本地 tokio HTTP 服务实现 Basic 认证、MKCOL、PROPFIND/PUT/GET：测试连接、上传、列表、
    下载恢复与凭据保留、404 错误全链路）
- TSX（`nsh test`，`app/pages.test.tsx`）：静默启动/守卫开关与间隔校验、静默启动无主窗口且
  reopen 显示、DNS 模板开关与失败回显、热键对话框保存上游函数表、备份导出/导入确认流程与
  失败回显、WebDAV 保存/测试连接/上传/远端列表选择恢复与失败回显。
- 截图：`.tmp/shots/p4/settings-light.png`、`.tmp/shots/p4/settings-dark.png`，另有
  向下滚动的 `.tmp/shots/p4/settings-light-lower.png`、`settings-dark-lower.png`、
  `settings-light-bottom.png` 展示热键与备份区域（1100×720，dark 由点击侧栏主题按钮真实切换）；
  P6 WebDAV 原生 GTK 截图：`.tmp/shots/p6/webdav-light.png`、`webdav-dark.png`。
