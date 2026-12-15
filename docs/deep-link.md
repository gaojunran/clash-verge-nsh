# 深链导入（`clash://install-config?url=...`）

## NSH 能力核实

NSH 0.9.0 完整支持 URL scheme 注册和单实例唤醒，无需在 Rust 扩展里手写桌面入口或
shell 注册表：

- 清单字段（`~/Work/OSS/nsh/website/zh-CN/docs/project-structure.md`）：
  `schemes: string[]` 由 `nsh package` / `nsh run` 声明给系统（Linux 写
  `~/.local/share/applications/<app id>.desktop` 的 `MimeType=x-scheme-handler/...`；
  macOS `CFBundleURLTypes`；Windows `HKCU\Software\Classes`）；
  `singleInstance: true` 让 Windows/Linux 第二次启动把命令行和工作目录交给正在运行的实例后退出。
- TSX API（`~/Work/OSS/nsh/website/modules/nsh.md#urlscheme`）：`UrlScheme.on("open", ({ url }) => ...)`
  在启动时和运行中接收应用认领的 scheme 的每个链接；应用启动时还没监听器的链接会挂起等待，
  最多保留 16 个。返回值是停止监听的函数。
- Linux 平台实现（`crates/nsh-platform-linux/src/app.rs`、
  `crates/nsh-platform-linux/src/links.rs`）：`GtkApplication` 以 `HANDLES_COMMAND_LINE`
  运行；第二次启动把 `clash://...` 参数识别为链接后通过 `view.open_url` 送入引擎并触发 `reopen`，
  不会另开进程或新窗口。

因此 `nsh.json` 把 scheme 补成上游同样的 `["clash", "clash-verge"]`（原来只有 `clash`），
`singleInstance: true` 已有；没有新增任何 Rust 模块函数或平台代码。

## 上游参考

- `src-tauri/src/lib.rs:85` `setup_deep_links`：Linux 上 `register_all()`，通过
  `on_open_url` 把首个 URL 交给 `resolve::resolve_scheme`。
- `crates/clash-verge-subscription/src/deep_link.rs:9` `decode_subscription_link`：
  scheme 只认 `clash` / `clash-verge`，取 `url=`（允许 `name=` 在前、URL 自带未转义的 `&`
  查询参数），最多做两轮 percent-decode（兼容二次编码链接），并从 query 里取 `name`。
- `src-tauri/src/utils/init.rs:597` 的 `DEEP_LINK_SCHEMES` 也是
  `["clash", "clash-verge"]`。
- 上游 `resolve_scheme` 会直接拉取并导入订阅；本任务要求先弹出确认，再调用 `importProfile`。

## 实现

- `app/src/deep-link.ts`：逐条复刻上游 `decode_subscription_link` 的解析规则
  （`decodeSubscriptionLink`），返回 `{ url, name }` 或 `null`；`receiveDeepLink` 解析成功后写入
  `deepLinkImport` 信号并调用 `showMainWindow()`（静默启动、轻量模式关闭窗口或窗口被隐藏时都能唤醒）。
- `app/App.tsx`：根部注册 `UrlScheme.on("open", ...)` 并 `cleanup` 停止监听。
- `app/src/components/ImportDialog.tsx`：从 `ProfilesPage` 抽出的订阅导入对话框，订阅页和深链共用；
  深链使用 `idPrefix="deep-link-import"`。
- `app/src/components/DeepLinkImportDialog.tsx`（挂在 `Shell` 中）：链接到达时打开对话框并预填
  URL；用户点「导入」才调用 `Native.importProfile(url, name ?? undefined)`；取消/关闭不发起任何导入；
  失败把错误显示在对话框里并保持打开；成功后关闭并递增 `profileSummaryVersion`，让已挂载的订阅页
  立即刷新列表。
- `name` 参数按上游规则解析并随链接传入 `Native.importProfile(url, name?)`（Rust 侧
  `import_url_with_name`）：非空 `name` 作为新订阅的 `profiles.yaml` 显示名，优先于响应头/URL 推导；
  名称为 `None` 或纯空白时回退到 `subscription::Downloaded::name()`（Content-Disposition 或 URL 路径
  推导，仍为空则 `Remote File`），与上游 `build_remote_profile(url, name, …)` 的优先级一致。

## 验证

- TSX（`nsh test`，`app/pages.test.tsx`）：
  - `deep link parsing matches upstream subscription link decoding`：核对上游 `deep_link.rs`
    的几条用例（含 `name` 在前、URL 内嵌未转义 `&`、只编码一次的地址、二次编码、非订阅 scheme、缺失
    `url=`）。
  - `a deep link prefills the import dialog and imports after confirmation`：启动 URL 打开
    `deep-link-import-dialog`，输入框预填解码后的地址；点「导入」才调用 `Native.importProfile`，
    成功后对话框关闭。
  - `a deep link wakes a silent window and cancellation imports nothing`：`enable_silent_start`
    无窗口时运行中链接（`clash-verge://`）唤醒主窗口并显示确认框；点「取消」不调用导入。
  - `a deep link import error stays in the dialog`：导入失败时错误留在对话框里，对话框不关闭。
- 原生 GTK（真应用 + 真 Rust 扩展 + 本地 HTTP 订阅服务器，运行于隔离 D-Bus 会话与 Xvfb）：
  - `nsh run --target linux` 启动应用后，用 `nsh` 传给开发宿主的实际参数启动第二个宿主：
    `nsh-app-clash-verge-native-linux-host --app-id io.github.clash-verge-rev.clash-verge-nsh --schemes clash,clash-verge 'clash://install-config?url=http%3A%2F%2F127.0.0.1%3A18099%2Fsub.yaml&name=Work%20VPN'`。
    第二个进程 `EXIT:0`，运行日志出现 `deep link received: asking to import a subscription`，主窗口弹出
    预填 `http://127.0.0.1:18099/sub.yaml` 的「新建订阅」对话框（`.tmp/shots/p6/deep-link-dialog.png`）；
    此时本地 HTTP 服务器尚无请求。
  - 用 XTest 真实点击「导入」后，HTTP 日志出现 `GET /sub.yaml 200`，`profiles.yaml` 新增
    `current: Rd2585c6fe9`、`name: sub`、`url: http://127.0.0.1:18099/sub.yaml`，正文保存到
    `profiles/<uid>.yaml`，首页订阅卡即时显示 `sub`（`.tmp/shots/p6/deep-link-imported.png`）；
    日志与文件摘录在 `.tmp/shots/p6/deep-link-evidence.txt`。
  - 无桌面容器内的两条环境提示，不影响上述流程：`nsh run` 写出的开发用 `.desktop` 条目
    `Exec` 不带 `--app-id/--schemes`（NSH 对发布 runner 才从包内读取 app id；因此原生验证直接用
    `nsh run` 传入宿主的那组参数启动第二个宿主），且 chroot 没有 `xdg-mime`，日志出现
    `cannot make the app open x-scheme-handler/clash` 警告（scheme 的桌面条目仍已写入
    `<XDG_DATA_HOME>/applications/<id>.desktop`，其中 `MimeType` 含两个 scheme）。
- `cargo test --manifest-path ext/clash-verge-native/Cargo.toml`：其中
  `a_deep_link_name_wins_over_the_response_and_empty_names_fall_back` 用本地 HTTP 订阅服务器验证：
  深链带来的 `Work VPN` 覆盖响应头的 `Demo Subscription.yaml`，纯空白名称回退到响应头推导名。
