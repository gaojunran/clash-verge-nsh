# 托盘菜单

P5 把 P1 的托盘雏形补成与上游 `src-tauri/src/tray.rs` 对齐的完整菜单。实现全部在 TSX 侧
（`app/src/tray.ts` + `app/src/Shell.tsx`），没有新增 Rust 入口。

## NSH 托盘能力结论

以 `app/.nsh/types/desktop.d.ts`、`~/Work/OSS/nsh` 与
`crates/nsh-platform-linux/src/tray.rs` 为准：

- `Tray.set({ icon, tooltip, onClick, menu })` 支持菜单项 `label`、`checked`、`disabled`、
  `type: "separator"`，以及 `role: "quit"`；每次 `Tray.set` 传入新的菜单对象即重建菜单，
  Linux 侧会递增 dbusmenu revision 并发 `LayoutUpdated`，因此不需要单独的“更新勾选”API。
- Linux 导出 `org.kde.StatusNotifierItem` 与 `com.canonical.dbusmenu`：`checked` 映射为
  `toggle-type: checkmark` + `toggle-state: 0/1`，`disabled` 映射为 `enabled: false`；
  `tooltip` 映射到 `ToolTip` 属性；菜单项点击通过 dbusmenu `Event(clicked)` 回到 `onSelect`。
- 剪贴板用 `Clipboard.writeText(text)`；结果提示用 `Notifications.show({ id, title, body })`。
- 退出沿用现有 `nsh.json` 的 `"application": { "quitMode": "explicit" }` 与 `role: "quit"`，
  不改显式退出语义。

## 实现

- `app/src/tray.ts`
  - `TrayEnvironment` 隔离所有原生调用，`createTrayModel` 持有状态、1 秒轮询页面改动并在动作后
    立即 `refresh()`，状态变化通过订阅通知 `Shell` 重新 `Tray.set`，从而刷新勾选态。
  - `buildTrayMenu` 按上游顺序生成：显示窗口 / 规则模式、全局模式、直连模式 / 系统代理、TUN 模式 /
    复制混合端口、复制外部控制地址 / 重启内核 / 退出。
  - 状态来源：模式读 `Native.mihomoConfigs()`（无内核时三项禁用且不勾选）；系统代理、TUN 读
    `Native.verge()` 的 `enable_system_proxy`、`enable_tun_mode`；TUN 还要求
    `Native.serviceStatus().state === "installed"`，否则禁用且不勾选；复制值读 `Native.appInfo()`
    的 `mixedPort` 与 `externalController`。
  - 动作：模式调 `Native.mihomoPatchConfig`，系统代理调 `Native.enableSystemProxy`，TUN 调
    `Native.patchVerge({ enable_tun_mode })`，重启调 `Native.coreRestart()`，复制用
    `Clipboard.writeText`，失败或复制结果通过通知反馈。
  - **P9 实时速率 tooltip**：`formatTrayTooltip(up, down)` 输出两行 `Clash Verge` 与
    `↑ <upload>/s · ↓ <download>/s`（复用 `byteRate` 格式）；`startTrayTooltip` 每 1 秒读取一次
    `Native.traffic()`，只有文本变化才调用 `publish`，避免每秒无谓重建 `Tray.set`。
- `app/src/notify.ts`：`notifyEvent(id, body)` 统一走 `Notifications.show({ id, title, body })`；
  `startCoreExitWatcher` 每秒读取同步的 `Native.coreStatus()`，只在 `running → notRunning` 且
  `last_error` 非空时上报（显式 stop 会清空 `last_error`，启动失败从 notRunning 开始也不误报）。
  接入点：托盘动作结果（原有）、`ProfilesPage` 的单个/全部订阅更新成功与失败、设置页与首页
  `NetworkCard` 的服务安装成功、`App.tsx` 的核心异常退出监听。
- `app/src/Shell.tsx`：把模型绑定到 `Tray.set`，窗口关闭仍隐藏到托盘；连接真实原生函数
  （`Native`、`Clipboard`、`Notifications`、`Tray`）。
- `locales/shell.yml`：新增 11 个 `shell.tray.*` 键，15 种语言齐全；删除被替代的
  `shell.tray.show` / `shell.tray.hide`。

## 验收

- TSX 单测（`app/pages.test.tsx`）：
  - `the tray menu follows upstream's order and shows the checked state of the pages`
  - `the tray menu disables mode switches without a core and TUN without the service`
  - `the tray actions call the native switches, copy the connection values and refresh checks`
  - `a failed tray action notifies and leaves the checked state unchanged`
- 原生 GTK 验收（1100×720）：`.tmp/shots/p4/tray-light.png`、`.tmp/shots/p4/tray-dark.png`
  （dark 由 XTest 点击侧栏主题按钮真实切换）；菜单证据在
  `.tmp/shots/p4/tray-dbusmenu.txt`，通知内容在 `.tmp/shots/p4/tray-notifications.log`。
  本机 GTK 宿主没有桌面面板（无 `StatusNotifierWatcher` 与 dbusmenu 宿主），无法截出展开的
  托盘菜单面板；等价证据是直接通过会话总线读取并驱动应用发布的 StatusNotifierItem / dbusmenu：
  - 菜单项顺序、文案、`enabled`、`toggle-type: checkmark` 与初始 `toggle-state`（seeded
    `enable_system_proxy: true` 显示勾选，service 未安装时 TUN 禁用且不勾选）。
  - 点击 Restart Core（id 13）后 `verge-mihomo` 真实启动，`/version` 返回 `v1.19.35`，模式项
    变为可用且 Rule Mode 勾选。
  - 点击 Global Mode（id 4）后内核 `/configs.mode == "global"`，菜单 revision 更新为 Global 勾选；
    点击 Rule Mode（id 3）后回到 Rule 勾选。
  - 点击 System Proxy（id 7）后 `toggle-state` 由 1 变 0，`verge.yaml` 的
    `enable_system_proxy` 变为 `false`。当前 chroot rootfs 没有 `gschemas.compiled`，在此
    headless 环境重新启用系统代理会按既有读回校验报错（通知可见），OS 写入本身由
    `ext/clash-verge-native/src/system/proxy.rs` 的隔离 gsettings 测试覆盖。
  - 点击 Copy Mixed Port（id 10）/ Copy External Controller Address（id 11）后从 X11 剪贴板
    读回 `18797` / `127.0.0.1:9097`，通知分别为 `Copy Mixed Port: 18797` 与
    `Copy External Controller Address: 127.0.0.1:9097`。
  - 点击 Quit（id 15）后宿主进程自行退出，验证显式退出语义。

## P9：tooltip 与事件通知

- `Tray.set` 每次更新仍重建菜单并发送新的 `tooltip`（Linux 映射 StatusNotifierItem 的 `ToolTip`
  属性），tooltip 的 1 秒节流在 TSX 侧完成；核心异常退出、订阅更新结果、服务安装成功通过
  `Notifications.show` 进入系统通知。
- 验收证据：`.tmp/shots/p9/tray-tooltip.png` 与实际会话总线读回
  `.tmp/shots/p9/tray-tooltip.txt`：原生 GTK 宿主在隔离 session bus 上发布的
  `org.kde.StatusNotifierItem.StatusNotifierItem.ToolTip` 为
  `('', @a(iiay) [], 'Clash Verge\n↑ 0 B/s · ↓ 0 B/s', '')`；本机 headless Xvfb 没有
  StatusNotifierWatcher 面板，因此截图是实际宿主画面上叠加的真实 D-Bus 读回值，并非面板原生
  气泡。TSX 单测覆盖 tooltip 文本格式化、1 秒调度、仅变化时发布与核心异常退出的去重/忽略显式 stop。
