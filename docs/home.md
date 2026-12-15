# 首页卡片显隐、页头与轻量模式入口

## 上游依据

- `src/pages/home.tsx` 的页头（`BasePage` 的 `header`）从左到右是三个小图标按钮：
  `HistoryEduOutlined`（tooltip `home.page.tooltips.lightweightMode`，调用
  `entry_lightweight_mode`）、`HelpOutlineRounded`（tooltip `home.page.tooltips.manual`，打开
  `https://clash-verge-rev.github.io/index.html`）、`SettingsOutlined`（tooltip
  `home.page.tooltips.settings`，打开 `HomeSettingsDialog`）。
- `HomeCardsSettings`（`src/pages/home.tsx:75`）与 `DEFAULT_HOME_CARDS`（`:89`）：
  `info: false`，`profile/proxy/network/mode/traffic/test/ip/clashinfo/systeminfo` 默认 `true`；
  卡片显示读 `verge.home_cards`，缺省时用默认表；`HomeSettingsDialog` 为每张卡列一个复选框，
  保存写 `patchVerge({ home_cards: cards })`。
- 轻量模式（`src-tauri/src/core/lightweight.rs`）：`entry_lightweight_mode` 把状态切到 `In` 并
  `WindowManager::destroy_main_window()`，只保留托盘；`exit_lightweight_mode` 再
  `show_main_window()` 重建窗口。没有“只是隐藏窗口”之外的其它界面语义（自动计时是
  `enable_auto_light_weight_mode` 的独立设置）。

## 实现

- 首页改为自带 `PageHeader`（`app/src/pages/Home.tsx`，`RoutePage` 把 `home` 归入自带页头页面）：
  - `home-lightweight`：HistoryEdu 图标，调用现有 `enterLightweightMode()`——把
    `mainWindowOpen` 置 `false` 关闭主窗口 UI 树，托盘仍由 `App.tsx` 根部持有；托盘、热键或
    `reopen` 走 `showMainWindow()` 重建窗口。这与上游销毁主窗口只留托盘一致，没有新增 Rust 入口。
  - `home-manual`：HelpOutlineRounded 图标，调用 NSH `openUrl` 打开上游文档站。
  - `home-cards-settings`：齿轮图标，打开卡片设置对话框。
- `app/src/home-cards.ts`：`HOME_CARD_ORDER`、`DEFAULT_HOME_CARDS` 与 `parseHomeCards`。
  存储的 `home_cards` 是对象时按原样使用（缺的键视为隐藏，与上游一致），否则回退默认值；
  未知的旧键（如 `info`、自定义键）在保存时原样保留。
- `app/src/components/HomeCardsDialog.tsx`：九行 `nsh/base` `Checkbox`（标签用上游
  `home.page.settings.cards.*` 译文）。每次勾选立即更新首页卡片并调用
  `Native.patchVerge({ home_cards: next })` 写回 `verge.yaml`；失败回滚勾选状态并在对话框里显示
  错误。底部为「关闭」按钮（`shared.actions.close`），没有「保存」按钮，因为切换即已落盘。
- 顶部的更新卡片（P5 新增）不在上游 `home_cards` 的九张卡片里，保持常显，不受 `home_cards`
  控制；上游的 `info` 键仍参与默认表和保存时的保留，但当前没有对应卡片。

## 验证

- TSX（`nsh test`，`app/pages.test.tsx`）：
  - `the home settings dialog toggles cards and writes home_cards to verge.yaml`：存储里
    `traffic: false` 时首页不渲染流量卡；打开卡片设置对话框，勾选流量卡即写
    `patchVerge({ home_cards: {...} })`（保留未知键 `legacy`），首页流量卡立即出现；取消勾选订阅卡
    立即隐藏；点「关闭」关闭对话框。
  - `the home header's lightweight button closes the window and reopen brings it back`：点页头
    `home-lightweight` 后主窗口状态为关闭（`null`），`reopen` 后主窗口重新可见并回到首页。
  - `the home header's manual button opens the upstream documentation`：点 `home-manual` 后
    `openedUrls()` 含 `https://clash-verge-rev.github.io/index.html`。
- 原生 GTK（真应用 + 真 Rust 扩展，Xvfb 1100×720，隔离 D-Bus 会话）：
  - 打开「卡片设置」：`.tmp/shots/p6/home-cards-dialog-light.png`（默认浅色）与
    `.tmp/shots/p6/home-cards-dialog-dark.png`（用 XTest 点击侧栏底部深色主题按钮，
    `verge.yaml` 的 `theme_mode` 变为 `dark`，再点页头齿轮打开）。
  - 真实点击「流量统计卡」复选框：首页流量卡立即消失，`verge.yaml` 写入
    `home_cards.traffic: false` 且其余九个键（含 `info: false`）原样保留（未知键的保留由 TSX 测试覆盖）；
    再次点击恢复为 `traffic: true`。打开对话框过程中 9 个复选框按上游顺序全部显示且初始勾选。
  - 页头三个图标按钮（轻量模式 / 手册 / 卡片设置）按上游顺序渲染在右侧，均为带 tooltip 与
    accessibilityLabel 的真实按钮。
- `cargo test --manifest-path ext/clash-verge-native/Cargo.toml`：171 passed，0 failed，5 ignored。
