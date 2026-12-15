# Clash Verge Rev · NSH 原生客户端

用 [NSH (Native Shell)](https://nsh.dev) 重写的 [clash-verge-rev](https://github.com/clash-verge-rev/clash-verge-rev) 桌面客户端：
界面是一套 TSX（`app/`），运行时是 NSH 的 Rust 扩展 `clash-verge-native`（nshm，`ext/clash-verge-native/`），
不依赖 Tauri。

- **复用上游内核与渲染链**：`clash-verge-rev/crates/*` 通过 Cargo git 依赖 + 固定 rev 复用（profile 渲染、
  merge/script 链、订阅解析、配置存储、代理视图、日志、备份、服务 IPC 协议类型等），版本固定写在
  `ext/clash-verge-native/Cargo.toml` 的 `[workspace.dependencies]`。
- **自带内核**：打包时把稳定版 mihomo v1.19.35 内嵌进 Rust 扩展，首次使用时释放到应用数据目录，离线可用。
- **独立数据目录**：应用 id 为 `io.github.clash-verge-rev.clash-verge-nsh`，与 Tauri 版
  （`io.github.clash-verge-rev.clash-verge-rev`）互不影响。
- **界面与文案**：原生感重设计（中性暗色优先 token、平台自适应外壳/字体/圆角/密度、系统窗口按钮与材质降级、克制动效；见 `docs/native-design.md`），保留上游 clash-verge-rev 的信息架构与 15 种语言文案；支持浅色 / 深色 / 跟随系统。

## 能做什么

- **订阅**：URL 订阅导入、本地 YAML 导入、更新当前 / 全部订阅、切换、删除、排序；编辑当前订阅的
  增强链（`merge`、`script`、`rules`、`proxies`、`groups` 等）并渲染出 `clash-verge.yaml`；支持
  `clash://install-config?url=...&name=...` 与 `clash-verge://` 深链，弹窗确认后导入。
- **代理**：按组展示节点、搜索 / 按延迟或名称排序 / 显示隐藏组、组图标、单节点测速与整组「测速全部」；
  链式代理（把 `dialer-proxy` 链写入运行时配置并持久化到 `runtime.yaml`，重启后回放）；代理 provider
  集合列表与刷新。
- **规则**：查看当前规则、搜索、展示类型与目标；规则 provider 列表与刷新。
- **连接**：实时连接流（主机、流量、速率、链路、规则、连接时间），搜索、列头排序、列显示设置、暂停 /
  继续、行详情、关闭单条或全部连接。
- **日志**：内核日志（最近 1000 条），按级别 / 类别过滤、搜索、暂停、复制与清空。
- **测试**：节点延迟（单节点 / 按组 / 全部节点）与网站连通性测试（上游 `test_list`）。
- **内核**：自动释放内嵌稳定版 mihomo；解析顺序 `NSH_CLASH_CORE` 环境变量 → 数据目录下
  `core/verge-mihomo` → `PATH`；启动 / 停止 / 重启 / 热载（`PUT /configs?force=true`，失败才重启）；
  显示路径与版本；可手动下载最新内核覆盖当前内核（`verge.yaml` 的 `clash_core` 可指定
  `verge-mihomo-alpha`，需先配置并下载）。
- **系统集成**：系统代理开关（Linux 写 gsettings/dconf 并读回校验，混合端口变化自动同步；可开启
  代理守卫定时重写）、开机自启（Linux 写 `~/.config/autostart/<id>.desktop`）、静默启动、
  TUN 模式（虚拟网卡）、特权服务安装 / 卸载 / 状态检查、完整托盘菜单（显示窗口、规则/全局/直连模式、
  系统代理、TUN、复制混合端口、复制外部控制地址、重启内核、退出）、全局热键（8 个功能，Linux 走
  xdg-desktop-portal GlobalShortcuts）。
- **设置与数据**：主题、语言、启动页；Clash 配置（混合端口、日志级别、局域网连接、IPv6、统一延迟、
  DNS 覆写、外部控制器）；内存占用 / 流量图开关；本地 zip 备份导出 / 导入（结构与安全校验，失败回滚）；
  WebDAV 备份上传、列表、恢复（凭据 AES-256-GCM 加密存盘）；查看第三方许可。
- **自动更新**：首页更新卡片检查带签名的发布清单，下载并校验 SHA-256 后按安装形态安装（tar.gz 目录、
  AppImage、deb），失败或不支持自更新时打开 GitHub Release 页面。
- **界面**：首页、代理、订阅、连接、规则、日志、测试、设置 8 个路由；自绘标题栏、可折叠侧栏、实时
  流量面积图、当前节点、代理模式、IP 信息、Clash 信息、系统信息与可配置的首页卡片。

## 截图

> 以下截图为 B5 原生感重设计完成后，1100×720 的 GTK 原生宿主真实窗口（真实 Rust 扩展与内核数据，截图方法见
> `docs/linux-screenshots.md`），深色由应用内主题按钮实际切换。

| 首页（浅色） | 首页（深色） |
|---|---|
| ![首页浅色](docs/images/home-light.png) | ![首页深色](docs/images/home-dark.png) |

| 代理（浅色） | 代理（深色） |
|---|---|
| ![代理浅色](docs/images/proxies-light.png) | ![代理深色](docs/images/proxies-dark.png) |

| 设置（浅色） | 设置（深色） |
|---|---|
| ![设置浅色](docs/images/settings-light.png) | ![设置深色](docs/images/settings-dark.png) |

| 连接（浅色） | 规则（深色） |
|---|---|
| ![连接浅色](docs/images/connections-light.png) | ![规则深色](docs/images/rules-dark.png) |

## 性能实测（对比上游 clash-verge-rev v2.6.0）

同一台 GitHub Actions `macos-latest`（Apple M1 Virtual / arm64 / 8 GB，macOS 26.7.3）runner、同一份
3000 节点本地订阅、两边内核都运行、窗口统一 940×677；外部 ScreenCaptureKit 帧捕获、`ps`/`footprint`
观测，5 samples 交替顺序取中位数（最小值–最大值）。原始数据见 `docs/benchmark/`，
完整方法、逐进程拆分、baseline 对比、被修正的旧版文档偏差与原因分析见
[docs/benchmark.md](docs/benchmark.md)。

| 指标（current 批：`4d13100`） | 上游 v2.6.0 | 本应用 current | 上游 / ours |
|---|---:|---:|---:|
| 发布包体积 | 81.2 MB | 40.1 MB | 2.02× |
| 安装后 `.app` `du` | 207,732 KB | 63,244 KB | 3.28× |
| 常驻内存：首页 footprint（加载完成态） | 260.2 [258.0–271.2] MB | 121.0 [117.0–143.5] MB | 2.15× |
| 常驻内存：代理页 footprint | 230.6 [226.4–239.3] MB | 129.8 [129.3–144.4] MB | 1.78× |
| 常驻内存：连接页 footprint | 314.6 [301.0–321.9] MB | 136.1 [129.5–140.4] MB | 2.31× |
| 首页空闲 CPU（60s，% 单核） | 7.04 [6.53–12.49]% | 2.70 [2.08–2.86]% | 2.61× |
| 冷启动到首帧 | 1089 [860–1841] ms | 1050 [779–1135] ms | 1.04× |
| 点击代理页到列表稳定（外部捕获口径） | 1391 [1212–1422] ms | 1012 [653–1290] ms | 1.37× |
| 滚动 CPU（8s，% 单核） | 68.19 [53.85–71.10]% | 18.19 [14.71–19.19]% | 3.75× |
| 滚动画面变化帧率（外部捕获） | 43.09 fps | 44.42 fps | 0.97× |
| 滚动 >20ms / >33ms 长帧数（外部捕获） | 66 / 47 | 80 / 43 | 0.82× / 1.09× |

- **我们占优（>2×）**：安装体积、首页空闲 CPU、滚动 CPU，首页与连接页 footprint。
- **没到 2× 或更差的项与原因**：
  - 内存：两边都跑同一个 `verge-mihomo` 内核（footprint 50–62 MB，占我们总量约 40–47%）；上游的 WebKit
    辅助进程在 home/proxies/connections 为 146.7/126.8/204.4 MB。`1a426f4` 让运行时层只保留代理组摘要，
    去掉 3000 节点配置的重复副本，代理页主进程 77.3→72.9 MB、总 footprint 140.4→129.8 MB；本应用主进程
    仍含 QuickJS/NSH 视图树（70.8–77.4 MB），所以代理页总比值 1.78×（RSS 1.85–1.99×）仍未过 2×。首页
    快照已在核心 `/proxies` 就绪并重新加载后采集，不再有旧版低估。
  - 冷启动首帧 1.04×：流、内核启动、首页卡片请求都已延后到首帧之后；应用内诊断时间线为 launch→JS 求值
    729 ms（70%）、JS 挂载 7 ms、挂载→首帧 213 ms，剩余耗时是 NSH 宿主/QuickJS 初始化与首屏原生布局。
  - 点击代理页稳定 1.37×：应用内 `proxies first frame` 在挂载后 232 ms（fetch 197 ms + parse 11 ms），
    点击到首帧约 396 ms；外部 `benchctl stream` 用 ScreenCaptureKit handler 收到完整帧的 `Date()` 计时，
    虚拟 runner 上 SCK 队列交付延迟可达数百毫秒，upstream 同样受影响；按外部口径如实记录 1.37×。
  - 滚动流畅度：应用内 `nsh::fps` 与 HUD 证据显示滚动时 59–60/60 fps、display gap 16.67 ms、drop 0%、
    主线程 0.2–0.6 ms（截图见 `docs/benchmark/shots/current-ours-scroll-hud.png`）；外部捕获在 runner 上
    封顶约 44–48 fps 且交付抖动，>20ms 长帧 80 vs 66（多出的集中在 20–33ms），>33ms 长帧 43 vs 47，
    p95 50.23 vs 48.61 ms、p99 77.22 vs 62.77 ms。根因是外部捕获管线口径，不是应用滚动掉帧。
  - v0.2.0 baseline 空闲 CPU 反而比上游差（10.17% vs 7.04%）：首页/代理页每 2 秒完整拉取并解析一次
    3000 节点 `proxyView()`，内核 CPU 占 7.8%；current 对齐上游 15 秒 cadence 后降到 2.70%。

## 安装

### Linux（GitHub Releases）

发布工作流（`.github/workflows/release.yml`）在推送 `v*` 标签且标签与 `nsh.json` 的 `version`
一致时构建并发布三个 x86_64 产物（当前 `nsh.json` 版本为 `0.1.0`）：

| 产物 | 说明 |
|---|---|
| `Clash-Verge-<version>-x86_64.AppImage` | 单文件免安装；需要系统提供 GTK 4.14+/WebKitGTK 6.0 运行库，不内置 |
| `clash-verge_<version>_amd64.deb` | Debian/Ubuntu 包；声明依赖 `libgtk-4-1`、`libwebkitgtk-6.0-4` |
| `Clash-Verge-<version>-linux-x86_64.tar.gz` | 解压即用的目录安装；放在用户可写目录时可应用内自更新 |

```sh
VERSION=0.1.0

# AppImage
chmod +x "Clash-Verge-$VERSION-x86_64.AppImage"
./"Clash-Verge-$VERSION-x86_64.AppImage"

# deb（Debian/Ubuntu）
sudo apt install "./clash-verge_${VERSION}_amd64.deb"

# tar.gz（解压即用；目录内可执行文件为 ClashVerge）
tar -xzf "Clash-Verge-$VERSION-linux-x86_64.tar.gz"
./"Clash Verge/ClashVerge"
```

### macOS / Windows

当前仓库的发布工作流（`.github/workflows/release.yml`）在 tag 上为 Linux、macOS arm64 与 Windows
x86_64 打包产物；macOS/Windows 的安装包里会把特权服务二进制 `clash-verge-nsh-service` 作为应用的
同目录 sidecar 一并分发（NSH 0.9 没有 `externalBin`/`resources` 字段，所以由打包步骤独立构建后复制）：

- **macOS**：发布为 `Clash-Verge-<version>-darwin-arm64.tar.gz`（内含 `Clash Verge.app`，服务二进制位于
  `Contents/MacOS/clash-verge-nsh-service`）；默认 ad-hoc 签名，可用 `--sign` 指定签名，公证 / staple
  需在 NSH 之外完成。在 Mac 上运行 `nsh package --target macos` 可本地打包，NSH 0.9.0 不生成 dmg。
- **Windows**：发布为 `.zip` 与 `Clash Verge-setup.exe`（服务二进制为 `Clash Verge/clash-verge-nsh-service.exe`）；
  在 Windows 上运行 `nsh package --target windows`（需要 VS Build Tools、Windows SDK 与 LLVM/libclang），
  或在 Linux 上运行 `mise run windows:package` 交叉构建；`--format msix` 产出 `.msix`。
- **特权服务安装**：macOS 点「安装服务」会通过系统授权框（`osascript ... with administrator privileges`）
  安装 launchd LaunchDaemon（`io.github.clash-verge-rev.clash-verge-nsh-service`，二进制/内核在
  `/Library/Application Support/clash-verge-nsh-service`，IPC 在 `/var/run/clash-verge-nsh-service/service.sock`）；
  Windows 通过 UAC（`runas`）安装 SCM 自动启动服务 `clash_verge_nsh_service`（状态在
  `C:\ProgramData\clash-verge-nsh-service`，IPC 为命名管道 `\\.\pipe\clash-verge-nsh-service`）。
  UI 不收集密码；卸载对称删除对应服务、状态与运行时目录，不触碰上游 `clash-verge-service` 的任何路径。
  真实安装/启动内核/卸载验收由 `.github/workflows/service-e2e.yml` 在 GitHub 托管的 macOS/Windows runner 上运行。

### 首次运行

1. **自动释放内核**：首次解析内核时，应用会把内嵌的稳定版 mihomo v1.19.35 解压到
   `<数据目录>/core/verge-mihomo`，执行 `verge-mihomo -v` 校验版本后原子发布；已有该文件时不覆盖。
   若设置了 `NSH_CLASH_CORE`，优先使用该路径；`verge.yaml` 的 `clash_core` 可切到 alpha
   （`verge-mihomo-alpha`，需下载）。首次运行还会在数据目录生成默认的 `verge.yaml`、`config.yaml`、
   `profiles.yaml`。数据目录：Linux `$XDG_DATA_HOME/io.github.clash-verge-rev.clash-verge-nsh`
   （未设时 `~/.local/share/...`）、macOS `~/Library/Application Support/...`、Windows `%APPDATA%\...`。
2. **系统代理**：设置页「系统」卡打开「系统代理」，会写入 `127.0.0.1:<混合端口>` 并读回校验；
   可选「代理守卫」按间隔（默认 30 秒，范围 1–86400）重新应用。混合端口修改后如代理已开启会自动同步。
3. **开机自启**：设置页打开「开机自启」，在 Linux 写入
   `$XDG_CONFIG_HOME/autostart/io.github.clash-verge-rev.clash-verge-nsh.desktop`（未设时
   `~/.config/autostart/...`）；目前仅 Linux 实现，其他平台会明确报错。
4. **TUN 模式**：设置页「系统服务」先点「安装服务」（Linux 走 `pkexec` → `sudo -n` 回退，macOS 走系统授权框，
   Windows 走 UAC 弹窗，均不收集密码），安装成功后再打开「TUN 模式」。开启时使用默认模板
   （`stack: mips`、`auto-route: true`、`auto-detect-interface: true`、`dns-hijack: [any:53]`）并强制 DNS
   fake-ip；由特权服务以 root/管理员启动内核（Linux systemd、macOS launchd + utun、Windows SCM +
   命名管道）。关闭 TUN 会移除 `config.yaml` 的 `tun` 段并回退到 sidecar 内核。Windows 上 TUN 设备
   由 mihomo/sing-tun 创建，需 wintun 驱动可用（与上游 Windows 发行包相同前提）。
5. **托盘与热键**：关闭窗口只隐藏到托盘（`nsh.json` 的 `application.quitMode: explicit`，退出请用
   托盘「退出」）；设置页可配置静默启动与 8 个全局热键。

## 更新机制

- **清单与签名**：应用读取 `nsh.json` 的 `update.manifest`
  （`https://github.com/gaojunran/clash-verge-nsh/releases/latest/download/latest.json`，本地验证可用
  环境变量 `NSH_UPDATE_URL` 覆盖），同时拉取 `latest.json.sig`。签名算法是 Ed25519，签名为
  `nsh-updater-manifest\0` 前缀 + `latest.json` 精确字节，`latest.json.sig` 存 base64 签名。
  `checkUpdate()` 在解析版本号之前先验签，并核对应用 id、只接受 HTTPS（回环地址仅本机测试）与版本递增。
- **公钥位置**：唯一公钥配置是 `nsh.json` 的 `update.publicKey`（当前值
  `FtWEIB1EbSWdgUjKOapji5qOUMeZpdhN1LHZiVHwdoo=`）；密钥轮换过渡期可加 `update.publicKeys` 同时信任
  新旧公钥。签名私钥**不进仓库**：`scripts/update-manifest.mjs` 只从环境变量
  `NSH_UPDATE_SIGNING_KEY` 读取 base64 私有种子，GitHub Actions 通过同名 Secret 注入，脚本生成时还会
  核对派生公钥与 `nsh.json` 一致。
- **发布流程**：版本号唯一来源是 `nsh.json` 的 `version`。推送 `v<version>` 标签触发
  `.github/workflows/release.yml`：`scripts/release-notes.sh` 从上一个 `v*` 标签生成 `CHANGES.md` →
  `mise run package` 构建 `dist/` 三格式产物 → `scripts/update-manifest.mjs` 生成并自检
  `latest.json` / `latest.json.sig`（`--verify` 复核）→ `gh release` 上传产物、清单、签名和说明。
  本地验签：`node scripts/update-manifest.mjs --verify --out dist`。
- **应用内更新**：首页顶部更新卡片显示有更新 / 已是最新 / 错误三态。有更新时可下载（流式显示进度，
  结束校验清单中的 SHA-256）并按安装形态替换：
  - `tar.gz` 目录安装：解包到 staging、校验后两次 `rename` 原子换入（父目录需可写）；
  - AppImage：临时文件写入原 `.AppImage` 同目录、`chmod 755`、`fsync` 后 `rename` 覆盖；
  - deb：尝试 `pkexec dpkg -i <file>`，失败回退 `sudo -n dpkg -i <file>`。
  安装完成后提示「立即重启」，由 `restartUpdate()` 重启应用（AppImage 会等待旧进程退出后启动新文件）。
  若当前形态不在清单中或无法自更新，卡片提供「前往发布页」按钮打开
  `https://github.com/gaojunran/clash-verge-nsh/releases/tag/v<version>`。

## 常见问题（FAQ）

### 1. 启动或下载订阅时报 `No CA certificates were loaded from the system`

- **原因**：订阅下载和内核下载走真实 HTTPS，使用系统信任库（`rustls-native-certs` 读取
  `SSL_CERT_DIR` / `SSL_CERT_FILE` 或系统 CA）。最小容器、chroot 或精简系统没有 `/etc/ssl/certs` 时会构造
  HTTPS 客户端失败。内核 IPC 客户端与 mihomo API 客户端只走 unix socket 上的明文 HTTP，使用空信任库
  （不读系统 CA），不受影响；更新检查/下载、IP 查询、网站连通性测试、WebDAV 使用内置静态
  `webpki-roots` 根证书，也不依赖系统 CA。
- **解决**：安装系统 CA 包（如 `ca-certificates`），或把 `SSL_CERT_DIR` / `SSL_CERT_FILE` 指向有效的
  CA 目录 / 文件。注意 `rustls-native-certs` 在 `SSL_CERT_DIR` 存在时优先使用它，只设置
  `SSL_CERT_FILE` 而保留空目录可能无效。使用 `webpki-roots` 的功能不信任企业自签 CA。

### 2. 服务安装失败 / 提示找不到 `clash-verge-nsh-service`

- 设置页点「安装服务」时，应用先尝试 `pkexec`（需要桌面 polkit agent），无法完成时回退 `sudo -n`
  （需要已有 sudo 凭据缓存且非交互）。两者都失败时，错误信息会给出可在终端执行的完整
  `sudo <服务二进制路径> install ...` 命令；在终端执行（或先 `sudo -v` 缓存凭据）后回到设置页重新安装。
  应用不会收集或保存密码。
- 若提示 `the service binary .../clash-verge-nsh-service was not found beside the app`：说明当前运行环境
  没有找到服务二进制（例如开发构建或安装包未附带）。先在构建环境中编译
  `cargo build --manifest-path ext/clash-verge-native/Cargo.toml --features server --bin clash-verge-nsh-service`，
  或用环境变量 `CLASH_VERGE_NSH_SERVICE_BIN` 指向该二进制，再重新安装服务。
- 服务升级后若状态显示「需重新安装」（版本或已批准内核摘要不符），在设置页重新安装即可。卸载服务可
  在设置页点「卸载」，或手动执行（只删除我们的专属路径）：

  ```sh
  sudo systemctl stop clash-verge-nsh-service.service 2>/dev/null || true
  sudo systemctl disable clash-verge-nsh-service.service 2>/dev/null || true
  sudo rm -f /etc/systemd/system/clash-verge-nsh-service.service
  sudo systemctl daemon-reload
  sudo rm -rf /var/lib/clash-verge-nsh-service /run/clash-verge-nsh-service
  ```

### 3. TUN 模式与上游 clash-verge-service 共存

- 我们的服务使用唯一命名：systemd unit `clash-verge-nsh-service.service`、状态目录
  `/var/lib/clash-verge-nsh-service`、运行时目录 `/run/clash-verge-nsh-service`、socket
  `/run/clash-verge-nsh-service/service.sock`。安装、卸载、启动和状态检查都**不会读取、写入、删除或
  探测**上游的 `/etc/systemd/system/clash-verge-service.service`、`/var/lib/clash-verge-service`、
  `/run/clash-verge-service`，两者可以同时安装。
- 两个客户端 / 服务不能同时运行内核：内核启动前会获取共享的系统执行锁
  `/tmp/clash-verge-service.core-execution.lock`（Sidecar、我们的服务、上游服务共用）。若上游客户端或
  服务正持有内核，我们会明确报冲突而不会自动杀掉占用进程；请先停止占用方再启动。
- 打开 TUN 前必须已安装我们的特权服务；服务不可用或启动时发现未安装/版本不符，会自动关闭
  `enable_tun_mode` 并回退到 sidecar 启动（错误原因显示在界面上）。服务重启后不会自动恢复内核状态，
  需要从应用重新启动内核。

## 开发

工具链由 `mise` 管理在项目内，不依赖全局安装（见 `mise.toml`：Rust 1.100.1、Node 26.15.0、nsh 0.9.0 等）：

```sh
mise install               # 安装 rust / node / nsh 等工具
mise run check             # TSX 类型检查 + cargo check（含 wasm32/web 目标约束）
mise run test              # nsh test：Rust 扩展单测 + TSX（app/pages.test.tsx）测试
mise run locales:check     # 检查 locales/：15 语言、无裸键、占位符、已用键齐全
mise run screenshot        # 通过 web target 无头渲染 .tmp/shots/*.png
mise run package           # 构建 Linux tar.gz / AppImage / deb 到 dist/
```

其他常用任务：

| 任务 | 作用 |
|---|---|
| `mise run dev`（或 `run`） | 在桌面开发宿主运行（Linux 需要 GTK 4.14+ 开发库） |
| `mise run screenshot:native` | 在 GTK 原生宿主中截图（真实窗口，见 `docs/linux-screenshots.md`） |
| `mise run locales` | 从上游 `src/locales` 重新生成 `locales/*.yml`（手写的 `locales/shell.yml` 不受影响） |
| `mise run fmt` | `cargo fmt` Rust 扩展 |
| `mise run build` | `nsh build` 构建 bundle |
| `mise run big-profile` | 生成 3000 节点大订阅到 `.tmp/` 供性能测试 |
| `mise run windows:target` / `windows:package` | 添加 MSVC target / 交叉构建 Windows 产物 |
| `mise run upstream:bump` | 把上游 crate rev 推进到 `upstream/dev` HEAD 并重新解析 |

- **web target 必须持续可编译**：不涉及文件系统/内核/服务的 Rust 函数在 `#[cfg(target_arch = "wasm32")]`
  下有同签名替身，TSX 只保留一套调用形状。
- **测试**：Rust 测试通过 `mise run test`（或
  `cargo test --manifest-path ext/clash-verge-native/Cargo.toml`）；TSX 测试全部位于
  `app/pages.test.tsx`。真实内核 / 特权服务的端到端脚本见 `scripts/service-e2e.sh`、
  `scripts/tun-e2e.sh`（需要 sudo 与真实内核，密码只通过环境变量传入、不落盘）。
- **i18n**：新增文案写入 `locales/shell.yml`，15 种语言齐全，不写裸键；`mise run locales:check` 会校验。

## 目录结构

```text
nsh.json                     NSH 应用清单（id、入口、窗口、schemes、update 清单/公钥等）
theme.json                   颜色与外观 token（light/dark）
mise.toml                    工具链与任务定义
locales/                     rust-i18n 文案（shell.yml 手写，其余由上游生成）
app/                         TSX 界面
  App.tsx                    根组件：窗口、托盘、深链监听、热键、更新卡片入口
  src/
    Shell.tsx                标题栏 + 侧边栏 + 路由页面
    routes.ts                8 个路由定义
    i18n.ts / theme.ts       语言与主题
    deep-link.ts             深链解析与导入确认
    tray.ts                  托盘菜单模型
    hotkeys.ts               全局热键
    pages/                   首页、代理、订阅、连接、规则、日志、测试、设置等页面
    components/              共享组件与对话框
    sidebar/ titlebar/       侧栏与标题栏
  assets/                    图标、logo 等
ext/clash-verge-native/      Rust 扩展（nshm），wasm32 有同签名替身
  src/lib.rs                 #[module] impl Native 的全部委托函数
  src/store/                 路径、YAML 原子读写、verge/config/profiles 存储、订阅、备份、WebDAV、加密
  src/core/                  内核定位/内嵌释放/下载、进程管理与互斥、就绪探测、热载、日志
  src/render/                订阅渲染链与写盘
  src/api/                   mihomo REST/WebSocket 客户端、测速、IP 信息、代理/规则视图
  src/system/                系统代理、开机自启、系统信息
  src/service/               特权服务端（server feature）与客户端、安装/卸载、IPC 协议
  src/update/                签名清单检查、下载校验、按形态安装与重启
  src/bin/nsh_service.rs     服务守护进程入口
docs/                        各功能实现说明、规划与截图方法（见下方索引）
scripts/                     打包、发布说明、更新清单、截图、locale 检查、e2e 脚本等
.github/workflows/           发布流水线（tag v* 构建 Linux 产物并发布）
NOTICE                       第三方组件许可声明
LICENSE                      GPL-3.0
```

## 文档索引

| 文档 | 内容 |
|---|---|
| [docs/store.md](docs/store.md) | 数据目录与配置存储：`Paths` 注入、YAML 原子读写、`IVerge`/`IClashTemp`/`IProfiles`、Config 单例 |
| [docs/render.md](docs/render.md) | profile → `clash-verge.yaml` 的渲染链、链项与 mtime 缓存 |
| [docs/core.md](docs/core.md) | 内核定位与内嵌释放、下载器、sidecar 进程管理、互斥守卫、就绪探测、热载、日志 |
| [docs/mihomo.md](docs/mihomo.md) | mihomo REST / WebSocket 客户端、流量/连接/内存信号流、空信任库的原因 |
| [docs/system.md](docs/system.md) | 系统代理（sysproxy + gsettings 读回校验）与 Linux 开机自启 |
| [docs/p2-runtime.md](docs/p2-runtime.md) | P2 运行时设计与评估：数据目录、四层配置、渲染链、进程互斥、API client |
| [docs/p3-plan.md](docs/p3-plan.md) | P3 规划：订阅、规则、连接、设置、日志、测试与系统代理 |
| [docs/p4-plan.md](docs/p4-plan.md) | P4 规划：TUN 模式与私有特权服务方案 |
| [docs/p5-packaging.md](docs/p5-packaging.md) | 打包矩阵、内嵌内核、更新清单格式、签名发布流水线、许可说明与验收记录 |
| [docs/design-spec.md](docs/design-spec.md) | 对照上游 clash-verge-rev 的视觉规范、差距清单与验收记录 |
| [docs/home.md](docs/home.md) | 首页卡片显隐、页头按钮、轻量模式入口与卡片设置对话框 |
| [docs/proxies.md](docs/proxies.md) | 代理页搜索/排序/隐藏组、组图标、测速全部、链式代理与 provider 对话框 |
| [docs/rules.md](docs/rules.md) | 规则页展示、过滤与规则 provider 面板 |
| [docs/connections.md](docs/connections.md) | 连接页实时数据、排序、列设置、暂停、行详情与关闭连接 |
| [docs/tests.md](docs/tests.md) | 测试页：节点延迟测速与网站连通性测试 |
| [docs/settings.md](docs/settings.md) | 静默启动、代理守卫、DNS 覆写、热键、本地备份与 WebDAV 备份 |
| [docs/profiles-geo.md](docs/profiles-geo.md) | 订阅定时自动更新（间隔、每订阅开关、通知与状态）与 GeoData 下载校验更新 |
| [docs/tray.md](docs/tray.md) | 托盘菜单顺序、状态同步、画勾与动作、原生总线验收 |
| [docs/deep-link.md](docs/deep-link.md) | `clash://` / `clash-verge://` 深链解析、确认导入与原生验收 |
| [docs/service.md](docs/service.md) | 特权服务协议、路径隔离、安全边界、安装提权与清理命令 |
| [docs/tun.md](docs/tun.md) | TUN 配置事务、默认模板、服务模式内核生命周期、UI 与真机验收 |
| [docs/performance.md](docs/performance.md) | 3000 节点大订阅的性能测量与优化结果 |
| [docs/benchmark.md](docs/benchmark.md) | 与上游 clash-verge-rev v2.6.0 的 macOS 同机实测：体积、三态内存、CPU、首帧、交互、滚动，原始数据与原因分析 |
| [docs/upstream-deps.md](docs/upstream-deps.md) | 上游 crate rev 在 NSH 生成工程中的沿用方式与 CI 缓存注意点 |
| [docs/screenshots.md](docs/screenshots.md) | web target 无头截图方法（`mise run screenshot`） |
| [docs/linux-screenshots.md](docs/linux-screenshots.md) | 无桌面 Linux 上用 GTK 原生宿主截图的方法（chroot / Xvfb） |

## 许可

本项目以 **GNU General Public License v3.0 only** 发布，全文见 [`LICENSE`](LICENSE)。

本仓库复用了上游 clash-verge-rev 的 Rust crates、图标/logo/主题与生成的文案，内嵌了 MetaCubeX/mihomo
v1.19.35（GPL-3.0），并包含从 `tauri-plugin-mihomo` 0.7.1 分叉的文件与 MUI 图标（MIT）等；完整的
来源、版本、版权与许可列表见 [`NOTICE`](NOTICE)，应用内「设置 → 关于 → 第三方许可」也可查看同一份声明。
