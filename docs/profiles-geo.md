# P9：订阅定时自动更新与 GeoData 更新

本文记录这两项能力的实现、上游依据、验证方式与本机验证到的层次。

## 1. 订阅定时自动更新

### 1.1 配置与数据

- `verge.yaml` 新增 `profile_auto_update_interval: Option<u64>`（分钟，模板默认 `0`）。
  `0` 关闭定时器；设置页输入校验为 `0–10080` 的整数分钟，保存走
  `Native.patchVerge({"profile_auto_update_interval": N})`，并立即唤醒定时任务重算等待时间。
- 每个远程订阅的开关是上游 `profiles.yaml` 的 `option.allow_auto_update: Option<bool>`
  （缺省 `true`；本地订阅与 chain 条目没有这个开关，也不会被定时更新）。Rust 侧
  `set_profile_auto_update(uid, enabled)` 通过 `apply::commit_profiles` 单入口写回
  `profiles.yaml`，不额外写文件，非 remote 条目会被拒绝。
- `Native.profileSummary()` 的每个条目带 `autoUpdate: bool`，供订阅卡开关显示。

### 1.2 Rust 定时任务

实现见 `ext/clash-verge-native/src/store/auto_update.rs`：

- 独立线程 `profile-auto-update` 上建 current-thread tokio runtime，`loop_with` 等待
  `tokio::time::sleep(interval)`；`patchVerge` 修改该字段时调用 `auto_update::wake()`
  （`tokio::sync::Notify`），定时器醒来重新读取间隔：改成 0 后停在 `notified()`，不再 tick。
- 到点后 `run_tick_with` 读取 `profiles.yaml` 快照，筛出 `type == remote` 且
  `option.allow_auto_update != Some(false)` 的条目，逐个调用
  `profiles::update_uid`（复用既有单订阅更新链路：下载、校验、替换 body、当前订阅渲染与
  运行中内核热载）。
- 每次运行结果写入进程内状态（`lastRunAt` + `{uid, name, success, message, at}[]`），
  由 `Native.profileAutoUpdateStatus()` 以 JSON 暴露。与代理守卫一样，定时器只在 app
  进程存活时工作；没有常驻后台服务时退出应用即停止。
- 公开给 TSX 的入口：`Native.startProfileAutoUpdate()`、`Native.profileAutoUpdateStatus()`、
  `Native.setProfileAutoUpdate(uid, enabled)`；web target 提供同签名替身（启动为空操作，
  状态返回空运行，设置返回无文件错误）。

### 1.3 页面与通知

- 应用根组件启动时调用 `Native.startProfileAutoUpdate()`，并每秒轮询
  `Native.profileAutoUpdateStatus()`（`app/src/profile-auto-update.ts`）。发现新的
  `lastRunAt` 时用 `Notifications.show` 发一条通知（标题「订阅自动更新」，正文包含成功数/
  总数及逐项结果），并 `bumpProfileSummary()` 让订阅页重读列表。首次读到运行只建立基线，
  不重复弹旧结果。
- 订阅页远程卡片增加自动更新 `ToggleSwitch`（`id: profile-auto-update-<uid>`），切换调用
  `Native.setProfileAutoUpdate`；卡片同时轮询状态，显示该订阅最近一次自动更新的
  「已更新 / 更新失败: <原因>」。
- 设置页「系统」卡「常规」组增加分钟输入框（`id: setting-profile-auto-update-interval`），
  非法输入显示在既有 `setting-system-error`，合法修改走 `patchVerge`。
- 上游参考：`IVerge` 对应字段/设置页、`PrfOption.allow_auto_update`、
  `profiles.components.profileItem.status.*` 的状态展示；本任务按全局间隔 + 每订阅开关实现
  （上游另有每订阅 `update_interval`，本轮不引入）。

## 2. GeoData 更新

实现见 `ext/clash-verge-native/src/geo.rs`：

- 固定来源 `https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest`
  （上游 prebuild 的同一来源），四个文件写入 `<home>`：

  | 本地文件名 | 下载路径 |
  | --- | --- |
  | `geoip.metadb` | `geoip.metadb` |
  | `geosite.dat` | `geosite.dat` |
  | `Country.mmdb` | `country.mmdb` |
  | `ASN.mmdb` | `GeoLite2-ASN.mmdb` |

- HTTP 客户端使用预配置 rustls + `webpki-roots` 静态根证书（不读系统 CA），连接超时 10 秒、
  总超时 120 秒，跟随最多 10 次重定向，单文件上限 256 MiB。不经过 mihomo 内核接口。
- 校验：三个 `.mmdb` 必须含 MaxMind 元数据标记 `\xAB\xCD\xEFMaxMind.com`；`geosite.dat` 必须
  非空且以 protobuf 首字段标签 `0x0A` 开头并达到最小长度；空文件直接拒绝。
- 事务写入：四份内容全部下载并校验通过后，先写到 `.<name>.<pid>.<seq>.tmp`，再逐个把旧文件
  改名为 `.bak`、临时文件改名为目标名；任一 rename 失败或后续校验失败都会回滚旧文件并清理
  临时/备份文件。全部校验在任何 rename 之前完成，所以 404 或损坏响应不会动现有文件。
- 四个文件落盘后，若内核在运行（`core::status().mode != "notRunning"`）则调用
  `core::reload()`（`PUT /configs?force=true`，失败按既有 `CoreManager::reload` 逻辑处理），
  内核未运行则只落盘；结果返回 `{files:[{name,bytes}], reloaded}`。
- 设置页「Clash 配置」卡增加「更新 GeoData」按钮（`id: clash-update-geo`），进行中显示
  「更新中…」并禁用，成功显示上游通知文案「已更新 GeoData」，失败显示错误原因；页面状态
  即真实调用状态，后台没有本地缓存或伪造进度。

## 3. 验证

- Rust 单元测试（本地 `TcpListener` HTTP 服务，不访问外网）：
  - `auto_update::tests`：`option.allow_auto_update` 开关持久化/重读后仍生效、定时器在
    `start_paused` 下按间隔 tick、修改间隔立刻重启等待、改 0 停止、tick 结果记录与失败项。
  - `geo::native::tests`：成功下载四文件并清理临时文件、404 保留旧文件且无残留、MMDB 损坏
    回滚、geosite 损坏回滚、校验函数拒绝空/HTML 响应、空系统证书目录下客户端仍能构建
    （静态根证书）。
- TSX 测试：间隔输入范围校验与 `patchVerge` 持久化、订阅卡开关调用
  `setProfileAutoUpdate` 并更新勾选态、定时运行的新结果触发通知与卡片失败状态、GeoData
  按钮进行中/成功/失败三态。
- 截图：`.tmp/shots/p9/` 下 `profile-auto-update-light.png` / `profile-auto-update-dark.png`
  与 `geodata-light.png` / `geodata-dark.png`（1100×720；dark 为原生窗口内点击侧栏暗色主题
  按钮后的真实切换，light 为初始浅色）；另有 `geodata-updating-state.png` 与
  `geodata-success.png` 记录真实点击过程。
- 原生 GTK 宿主实测（私有 `XDG_DATA_HOME`，两个远程订阅一开一关）：点击 Backup Subscription
  的开关后 `profiles.yaml` 的 `option.allow_auto_update` 从 `false` 变为 `true`，再次点击
  恢复 `false`；点击设置页「Update GeoData」后先显示「Updating…」，随后从真实公网下载到
  `geoip.metadb`（8,518,834 B）、`geosite.dat`（4,375,652 B）、`Country.mmdb`（7,653,832 B）、
  `ASN.mmdb`（9,076,527 B），按钮恢复并显示「GeoData Updated」。
- 本机验证层次：Rust 测试覆盖真实本地 HTTP 与落盘/回滚，TSX 测试覆盖页面调用；
  GeoData 按钮与订阅开关在原生 GTK 窗口里通过真实点击验证；定时器跨分钟触发未在原生窗口
  等待实测（由 `start_paused` 定时测试与 TSX 状态/通知测试覆盖）。
