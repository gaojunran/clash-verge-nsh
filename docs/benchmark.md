# 与上游 clash-verge-rev 的 macOS 实测对比

本文记录 clash-verge-nsh 与上游 [clash-verge-rev](https://github.com/clash-verge-rev/clash-verge-rev)
在同一台 macOS arm64 机器、同一份 3000 节点配置、同一套外部观测方法下的实测结果、原始数据与逐项原因分析。
所有数字来自 GitHub Actions `macos-latest`（arm64）托管 runner 上的真实发布/打包产物，不用模拟器或单元测试替代。

## 被测对象与环境

- **上游**：clash-verge-rev `v2.6.0` 官方 `Clash.Verge_2.6.0_aarch64.dmg`（从 dmg 挂载复制 `.app`，进程名
  `clash-verge`，自带 `verge-mihomo` 内核）。
- **本仓库 baseline**：`v0.2.0` 发布产物 `Clash-Verge-0.2.0-darwin-arm64.tar.gz`（进程名 `ClashVerge`，
  自带 `verge-mihomo` 内核）。用于记录本轮性能修改前后的差异。
- **本仓库 current**：由基准分支提交 `4d13100` 在 runner 上用 `nsh package --target macos --arch arm64`
  现场打包，并附带同源构建的 `clash-verge-nsh-service`，与发布工作流产物形态一致。该提交包含
  `7957fe5`（启动内核成功后重新加载首页/代理页 + 基准等待核心代理视图就绪）、`1a426f4`（运行时层
  只保留代理组摘要，去掉渲染配置映射副本）和 `fab7ef1`（流、内核启动与卡片请求延后到首帧之后）。
  本轮全量 5 samples 全部在新提交上重新采集，首页快照在核心 `/proxies` 与 `Select.now` 就绪后测量，
  不再存在旧版首页低估问题。
- **配置**：用 `node scripts/big-profile.mjs --nodes 3000` 生成 3000 节点本地订阅，分别写入两个应用的
  数据目录（`profiles/Lbench00001.yaml`、`Merge.yaml`、`Script.js`、`profiles.yaml`），记录为当前订阅，
  并让应用先生成 `clash-verge.yaml`；随后保存 home 快照，每个 sample 恢复快照并清空 WebKit/Caches
  缓存，保证冷启动与相同初始状态。
- **内核**：两个应用都启动各自随包内核 `verge-mihomo`（mihomo v1.19.35），都连接同一份配置；
  `connections` 状态下由 `scripts/benchmark/traffic.mjs` 通过各自混合端口（7897）向本地 18080 服务
  发起连接，两边连接页都显示 3 条活跃连接与流量。
- **窗口**：两个应用窗口都归一到 940×677（上游默认尺寸；本应用默认 1100×720 在 1024×768 runner
  屏幕上被夹到全宽，会改变渲染像素量与滚动区域，故用 System Events 将两边设为同一位置和尺寸）。
- **采样**：每个应用交替先后顺序跑 5 个 sample（奇偶 sample 交换 upstream/ours 顺序），每项指标报告
  中位数与最小–最大值；原始 JSON 见 `docs/benchmark/baseline.json`、`docs/benchmark/current.json`。
  baseline 批是旧版 `3a3ecd0` 的历史数据，保留用于对比修改前后；current 批是 `4d13100` 的全量复测。

硬件与系统信息记录在结果 JSON 的 `meta.host`（macOS 版本、build、CPU、内存、Node 版本、提交 SHA、
本应用版本）。所有测量都在 `workflow_dispatch` 的 `.github/workflows/benchmark.yml` 中完成，脚本位于
`scripts/benchmark/`。

## 测量方法

- **首帧时间**：外部 60Hz `ScreenCaptureKit` 流（`benchctl stream`）在 `open <app>` 前后对窗口区域逐帧
  取像素哈希，取 launch 之后第一帧与基准画面不同的时间戳，与 `open` 调用时间差即首帧时间；
  不使用应用内部 `[perf] first frame` 日志。包含 `open`/LaunchServices 启动开销。
- **内存**：在 `home`（首页空闲）、`proxies`（3000 节点代理页）、`connections`（有活跃流量的连接页）
  三个状态分别对应用所有相关进程求和：
  - `ps -o rss=`（KB→MB）；
  - `/usr/bin/footprint -p <pid> -f bytes` 的 footprint（bytes→MB）。
  本应用进程集合 = 主进程 + `verge-mihomo` 内核子进程（探针确认 macOS 版不派生 WebKit/Electron
  辅助进程）；上游进程集合 = `clash-verge` 主进程 + `verge-mihomo` 内核 + 该 sample 启动后新出现的
  `com.apple.WebKit.{GPU,Networking,WebContent}` XPC 辅助进程。三者相加即该应用总占用。
- **空闲 CPU**：进入 `home` 状态并稳定 3.5 秒后，连续 60 秒对上述进程集合用 `ps` 累计 CPU 时间差
  除以墙钟时间，报告占单核百分比（可超过 100% 表示多核并行）；同时记录逐进程拆分。
- **点击代理页到列表稳定**：外部 60Hz 捕获同一内容区域（窗口内代理列表区域），点击侧栏 Proxies 后
  从捕获流取最后一个与基准帧不同的帧的时间，减去点击时间，单位为 ms。
- **滚动 CPU 与流畅度**：在已展开 3000 节点 `Select` 组的代理页，用 CGEvent 以稳定 60Hz 节奏发送
  8 秒滚动事件（`benchctl scroll`），同时：
  - 用 `ps` CPU 时间差测整个应用进程集合的滚动 CPU；
  - 用外部 `benchctl stream` 捕获滚动内容区域，统计捕获帧率、画面变化帧率（哈希变化帧/秒）、
    帧间隔中位数/p95/p99/最大值、超过 20ms/33ms 的长帧数。不把应用内 `NSH_FPS` 作为指标数值。
  - 原因定位另跑诊断批（不替换上表指标）：`CLASH_VERGE_PERF=1` 记录应用内启动阶段 epoch 时间，
    `NSH_FPS=1` / `NSH_FPS=hidden` 配 `RUST_LOG=js=info,nsh::fps=info` 采集应用内显示链路帧节拍；
    滚动 HUD 截图见 `docs/benchmark/shots/current-ours-scroll-hud.png`。
- **包大小与安装体积**：发布压缩包字节数，以及安装后 `.app` 的 `du -sk`（含内核；本应用内核为二进制
  内嵌、首次运行释放，安装包里已包含内核二进制）。

## 防偏置约束

- 同一台 runner、同一套脚本、同一份 3000 节点配置、同样的 5 sample 交替顺序；不关闭任何功能、
  不改用精简配置、不改用 mock 响应。
- 应用默认窗口尺寸不同（本应用 1100×720 被夹到 1024 宽，上游 940×677）会直接影响像素渲染量与
  滚动区域，因此统一到同一 940×677 窗口后再测内存/CPU/滚动/点击；首帧计时也使用同一窗口区域。
- 本应用 v0.2.0 启动时不会自动启动内核，而上游会；baseline 测量中通过应用自己的设置页 Start 按钮
  启动内核（与用户真实操作一致），同时把这一差异作为功能/版本差异记录在原因分析中；current 版本
  已对齐为启动时渲染并启动内核。
- 所有指标如实报告，包括没有明显优势（<2 倍）或更差的项，并在下文给出代码级原因。
- 最终全量数据不开启任何诊断开关、不关闭任何功能；定位用的实验开关（停轮询/停 15s 刷新/固定行高）
  只用于单次诊断批，已在最终提交 `4d13100` 前移除。

## 结果总表

### 发布/运行产物体积

| 指标 | upstream v2.6.0 | ours baseline v0.2.0 | upstream / ours | ours current | upstream / ours |
|---|---:|---:|---:|---:|---:|
| 发布包字节数 | 81,234,346 | 40,112,612 | 2.03× | 40,127,199 | 2.02× |
| 安装后 `.app` `du -sk`（KB） | 207,732 | 63,208 | 3.29× | 63,244 | 3.28× |

发布包格式不同（上游 dmg 压缩 vs 本应用 tar.gz），包字节数的差异受容器/压缩率影响；安装后的
`.app` 目录体积不受容器格式影响，3.28× 是本应用单二进制内嵌内核与资源、上游 Tauri 应用带独立
资源/助手的真实差距。

### 三态内存（中位数 [最小–最大]，5 samples）

| 状态 / 指标 | upstream（baseline 批） | ours baseline v0.2.0 | upstream / ours | upstream（current 批） | ours current `4d13100` | upstream / ours |
|---|---:|---:|---:|---:|---:|---:|
| home RSS (MB) | 480.2 [474.6–482.3] | 253.6 [247.1–255.0] | 1.89× | 481.9 [471.9–485.0] | 250.4 [246.7–253.2] | 1.92× |
| home footprint (MB) | 261.3 [237.5–291.0] | 135.1 [132.5–135.6] | 1.93× | 260.2 [258.0–271.2] | 121.0 [117.0–143.5] | 2.15× |
| proxies RSS (MB) | 500.8 [441.9–508.5] | 257.7 [251.8–260.2] | 1.94× | 502.1 [499.9–505.1] | 271.3 [265.6–278.5] | 1.85× |
| proxies footprint (MB) | 238.1 [225.7–272.5] | 133.9 [132.4–138.3] | 1.78× | 230.6 [226.4–239.3] | 129.8 [129.3–144.4] | 1.78× |
| connections RSS (MB) | 543.5 [486.6–559.6] | 262.5 [256.4–265.9] | 2.07× | 552.0 [546.9–554.3] | 277.3 [274.5–284.8] | 1.99× |
| connections footprint (MB) | 310.1 [300.8–350.2] | 135.3 [126.6–142.6] | 2.29× | 314.6 [301.0–321.9] | 136.1 [129.5–140.4] | 2.31× |

current 批的 home 快照均在核心 `/proxies` 就绪、应用重新加载首页 `proxyView()` 后采集（截图见
`shots/current-ours-home.png`，显示 `Node-0001`；测试脚本 `waitForCoreData()` + 稳定 3.5 秒）。
ours current 的 home footprint 范围 [117.0–143.5] 来自 5 个 sample 中主进程 66.8–91.7 MB 的分配器
波动（3 个约 67–71 MB、2 个约 91 MB），中位数为 121.0 MB，不是核心未就绪造成的采样偏低。

### 启动、交互与 CPU（中位数 [最小–最大]，5 samples）

| 指标 | upstream（baseline 批） | ours baseline v0.2.0 | upstream / ours | upstream（current 批） | ours current `4d13100` | upstream / ours |
|---|---:|---:|---:|---:|---:|---:|
| 冷启动到首帧 (ms) | 1003 [750–1802] | 868 [636–884] | 1.16× | 1089 [860–1841] | 1050 [779–1135] | 1.04× |
| 首页空闲 CPU（60s，占单核 %） | 7.04 [6.73–9.52] | 10.17 [9.26–10.94] | 0.69× | 7.04 [6.53–12.49] | 2.70 [2.08–2.86] | 2.61× |
| 点击代理页到列表稳定 (ms) | 1241 [1052–1688] | 458 [401–1262] | 2.71× | 1391 [1212–1422] | 1012 [653–1290] | 1.37× |
| 滚动 CPU（8s，% 单核） | 56.12 [51.78–64.06] | 22.49 [21.76–25.74] | 2.50× | 68.19 [53.85–71.10] | 18.19 [14.71–19.19] | 3.75× |
| 滚动捕获帧率 (fps) | 44.69 [43.62–45.86] | 45.34 [41.00–48.35] | 0.99× | 47.10 [44.75–47.74] | 45.94 [43.49–47.50] | 1.03× |
| 滚动画面变化帧率 (fps) | 40.88 [40.19–43.86] | 41.72 [37.25–46.48] | 0.98× | 43.09 [40.75–44.72] | 44.42 [38.38–44.89] | 0.97× |
| 滚动帧间隔 p95 (ms) | 50.05 [48.99–51.36] | 50.93 [49.51–53.89] | 0.98× | 48.61 [47.37–50.48] | 50.23 [47.72–53.23] | 0.97× |
| 滚动帧间隔 p99 (ms) | 75.65 [65.20–88.91] | 70.38 [62.98–82.21] | 1.07× | 62.77 [54.54–77.84] | 77.22 [64.62–78.08] | 0.81× |
| 滚动 >20ms 长帧数 | 66 [58–72] | 95 [79–100] | 0.69× | 66 [53–69] | 80 [65–99] | 0.82× |
| 滚动 >33ms 长帧数 | 55 [51–58] | 52 [30–70] | 1.06× | 47 [43–54] | 43 [40–60] | 1.09× |

逐进程 footprint 中位数（MB，5 samples）：

| 应用 / 状态 | 主进程 | `verge-mihomo` | WebKit 辅助进程 | 合计 |
|---|---:|---:|---:|---:|
| upstream baseline home | 58.4 | 55.1 | 144.7（WebContent 为主） | 261.3 |
| ours baseline home | 78.5 | 55.7 | 0 | 135.1 |
| upstream baseline proxies | 52.0 | 61.4 | 127.2 | 238.1 |
| ours baseline proxies | 76.5 | 57.0 | 0 | 133.9 |
| upstream baseline connections | 48.8 | 62.3 | 201.1（WebContent 增长） | 310.1 |
| ours baseline connections | 75.4 | 60.4 | 0 | 135.3 |
| upstream current home | 60.8 | 52.9 | 146.7（WebContent 为主） | 260.2 |
| ours current home | 70.8 | 50.2 | 0 | 121.0 |
| upstream current proxies | 47.5 | 58.5 | 126.8 | 230.6 |
| ours current proxies | 72.9 | 59.0 | 0 | 129.8 |
| upstream current connections | 43.5 | 62.2 | 204.4（WebContent 增长） | 314.6 |
| ours current connections | 77.4 | 59.3 | 0 | 136.1 |

空闲 CPU 逐进程（中位数）：ours baseline 主进程 ~2.2%、`verge-mihomo` ~7.8%；ours current 主进程
~1.2%、`verge-mihomo` ~1.5%；upstream 主进程 ~1.5%、`verge-mihomo` ~1.5%、WebKit helpers ~3.8%。

## 分项原因分析

### 1. 体积：包 2.02×、安装后 `.app` 3.28×（明显优势）

- 本应用单二进制 `ClashVerge` 55 MB（内嵌压缩后的 mihomo 与 TSX/QuickJS 字节码），安装后整个 `.app`
  63 MB；上游 Tauri 应用安装后 208 MB，需要单独分发 Tauri/前端资源/内核与多个辅助文件。
- 包字节数还受 dmg 与 tar.gz 压缩格式差异影响，不单独归因于代码；安装目录 `du` 不含压缩格式影响。

### 2. 内存：home footprint 2.15×、connections footprint 2.31×；proxies footprint 1.78×、RSS 1.85–1.99×

- **共同成本**：两个应用都运行同一份 `verge-mihomo` 内核，同样的 3000 节点配置下内核 footprint 为
  50–62 MB（current：home 50–53、proxies/connections 58–62 MB），占我们总 footprint 的约 40–47%，
  直接把总比值拉低到 2× 附近；connections RSS 1.99× 就是被内核相同的 RSS 拉低的。
- **上游 WebKit 成本**：upstream 的 WebKit 辅助进程（WebContent 为主，另有 GPU/Networking）footprint
  在 current 批为 home 146.7 MB、proxies 126.8 MB、connections 204.4 MB（连接页 WebContent 涨到
  ~200 MB）；本应用探针确认 macOS 版不启动任何 WebKit 辅助进程（0 个）。
- **本应用主进程与 current 的内存修复**：`1a426f4` 把运行时层（`IRuntime`）从完整渲染配置 `Mapping`
  改成只保留代理组顺序/提供者作用域的 `RuntimeGroups` 摘要，去掉 3000 节点配置在运行时层的重复副本；
  current proxies 主进程 footprint 从旧版 77.3 MB 降到 72.9 MB、总 footprint 140.4→129.8 MB（-10.6 MB）。
  当前主进程 footprint 为 home 70.8 / proxies 72.9 / connections 77.4 MB，上游 Tauri 主进程为
  60.8 / 47.5 / 43.5 MB；本应用把 QuickJS/NSH 视图树与内核都放在同一个进程里（滚动 HUD 实测
  QuickJS heap ~13.7 MB），没有拆出独立 helper，所以主进程仍比上游大 10–34 MB。
- 因此 current 的 footprint 占比为 home 2.15×、connections 2.31×（均过 2×），proxies 1.78× 未过 2×；
  home 范围的波动来自 5 个 sample 中主进程分配器保留页 66.8–91.7 MB（总 117.0–143.5 MB）。
- **home 快照已修正**：`7957fe5` 让核心启动完成后首页/代理页重新加载，基准 `waitForCoreData()` 等
  两边 `/proxies` 的 `Select.now` 就绪后再采样；current 的 home 三态截图/JSON 均为加载完成态，
  不再存在旧版「核心未就绪、首页低估」的偏差。

### 3. 首页空闲 CPU：baseline 0.69×（更差）→ current 2.61×

- **baseline 为什么更差**：`Home.tsx` 与 `Proxies.tsx` 都每 2 秒调用一次 `Native.proxyView()`；这个
  调用会经 Unix socket 向内核发 `GET /proxies` 和 `GET /providers/proxies`，Rust 端为 3000 个节点
  重建视图并序列化 JSON（实现见 `ext/clash-verge-native/src/api/endpoints.rs:59` 与 `src/api/view.rs`），
  然后 JS 端 `JSON.parse`。实测 60 秒空闲里 `verge-mihomo` 占 7.8% 单核、主进程占 2.2%，合计 10.17%；
  上游只在有代理视图消费者时每 15 秒 refetch（`src/providers/app-data-provider.tsx:71`），且由
  WebKit 负责渲染（其自身空闲占 ~3.8%），合计 7.04%。
- **current 的修复**：首页把小的版本/配置读取保留在 5 秒 tick，3000 节点代理视图改到 15 秒且 raw
  串未变时不重新 parse/渲染；代理页同样改为 15 秒（与上游 `proxy-groups.tsx` 一致）。结果闲置
  `verge-mihomo` 从 7.8% 降到 ~1.5%，主进程从 2.2% 降到 ~1.2%，总 CPU 2.70% vs 上游 7.04%
  （2.61×）。
- 残余：我们仍有 5 秒的版本/配置小请求和 15 秒的代理视图请求，以及 1 秒托盘/连接状态轮询；上游
  WebKit helper 的固定 CPU 更高，抵消不了它的优势。

### 4. 冷启动到首帧：首帧前只保留初始渲染，剩余耗时在 NSH 启动与首绘（比 upstream 1.04×）

- 两边都通过 macOS `open`（LaunchServices）启动，测量包含进程启动、窗口创建与首帧绘制；这个公共
  开销约 500–800 ms，压缩了应用层的差异，runner 上单次样本波动也很大（见上表最小–最大值）。
  最终全量中位数 upstream 1089 ms / ours 1050 ms（1.04×），已基本持平。
- **首帧前的应用层工作已搬走**：`fab7ef1` 把流启动、代理执行守卫、profile 自动更新、启动内核、
  首页网络/IP/更新卡片等全部移到 `afterFirstFrame()` 之后（隐藏启动用 `setTimeout 0` 兜底，可见窗口
  用 `requestAnimationFrame` + 2 秒超时兜底）。实测诊断批（`49588095151`，paired smoke，upstream 首帧
  1002 ms / ours 1032 ms）中 ours 的绝对时间线：
  - launch → `js-eval-start` **729 ms**（占 70%）；这一段是 `open`/LaunchServices、NSH 单二进制装载、
    QuickJS 运行时与字节码求值，发生在我们的 TSX 第一行执行之前；
  - `js-eval-start` → `mount-returned` **7 ms**：模块求值、语言/主题设置与虚拟树构建；tray 模型与
    hotkey 注册 effect 实测各 ~1 ms，不是瓶颈；
  - `mount-returned` → `first-raf` **213 ms**：首屏原生视图树的 layout、文字排版/首次字体加载、窗口
    首绘和首次 display link tick；应用内首帧在 +949 ms 呈现，外部捕获首帧在 +1032 ms（~83 ms 捕获管线
    延迟）；`launch-effect-start`、`home-load-start`、`core-launch-start` 都在 +949~953 ms 之后才执行。
- 因此 current 的残余冷启动耗时不是代理请求或内核启动阻塞首帧，而是 NSH 进程/引擎初始化 + 首屏原生
  布局绘制；这两段没有可由 TSX 层削减的固定开销（本批未改 NSH 宿主）。启动时渲染 profile 并启动内核
  仍在首帧之后异步执行，换来了「无需手动点 Start」和完整的空闲状态。
- 与上游相比：上游 Tauri 主进程 + WebKit helpers 并行拉起，首帧前不等待代理数据；本应用是单进程
  NSH 宿主 + QuickJS，首帧前同样不等待代理数据，所以本项与上游差距取决于两边宿主启动与首绘的固有
  开销，单次样本会波动到互有胜负；未到 2× 的原因如上。

### 5. 点击代理页到列表稳定：baseline 2.71×、current 1.37×（外部捕获含 SCK 队列交付延迟）

- 最终全量外部口径：upstream current 1391 [1212–1422] ms，ours current 1012 [653–1290] ms；baseline
  批 upstream 1241 vs ours 458 ms（2.71×，首个 sample 1262 ms 是首次导航噪声，其余 401–495 ms）。
- **应用内实际首帧更快**：诊断批 `49588095151` 的 `[perf]` 记录显示 `proxies-load-start` →
  `proxies first frame` 为挂载后 232 ms（其中 `Native.proxyView()` fetch 197 ms、JSON.parse 11 ms），
  从点击到列表首帧约 396 ms；列表是 NSH 原生 `List` 虚拟列表，只创建可见行，结构上是 10 行而不是
  上游 React/MUI + `@tanstack/react-virtual` 的 3000 个逻辑节点。
- **外部数值包含捕获管线延迟**：`benchctl stream` 的帧时间戳是 ScreenCaptureKit sample handler 收到
  完整帧时的 `Date()`（`scripts/benchmark/macos/benchctl.swift`），不是屏幕呈现时间；虚拟 M1 runner 上
  SCK 编码队列会把变化帧的交付延后数百毫秒且随批次波动（同一诊断批 ours 932 ms、其它 smoke 批
  512–1290 ms），所以最终 1012 ms 中约一半是捕获交付延迟，不是应用列表渲染耗时。upstream 同样受
  同一管线影响（1212–1422 ms），因此按同一外部口径如实报告 1.37×，不把它误判为应用回归。

### 6. 滚动 CPU：baseline 2.50×、current 3.75×（优势 >2×）

- 同样的 60Hz `-40px` 滚轮事件 8 秒、同样 940×677 窗口、同样 3000 节点展开组。
- 上游滚动期间 WebKit WebContent/GPU + 主进程共同承担 React/MUI 行组件重排与合成，current 合计
  53.9–71.1%（中位数 68.19%）；本应用原生列表复用行视图、无 WebKit 进程，只有主进程 + 内核合计
  14.7–19.2%（中位数 18.19%）。

### 7. 滚动流畅度：应用内 60Hz 无掉帧，外部捕获 >20ms 长帧是捕获管线口径

- **应用内帧节拍证据**：诊断批 `49588095151` 在 `NSH_FPS=hidden` 下用 `RUST_LOG=nsh::fps=info` 打印
  每秒读数，8 秒滚动窗口内 ours 连续为 `fps 59/60~60/60`、`gap 16.67/16.67/16.67/16.67`（p95 16.67ms，
  偶发 max 33.33ms）、`over 0%`（只有首帧过渡 1%）、`tick 0.2~0.4ms`、`frame` 主线程 0.2~0.6ms、
  `js 0.32~0.36ms`、`core 0.44ms`、`commits 33~42/s`。`NSH_FPS=1` 的滚动中截图（
  `docs/benchmark/shots/current-ours-scroll-hud.png`）同样显示 `58 FPS · max 60 · 60 Hz`、`TICK 16.81
  p95 16.67 gap 16.7`、`MAIN 0.48 p95 1.44 drop 0%`、`JS 0.38 p95 0.71 37/s`、`CORE 0.53`、
  `HEAP 14 MB`、`CPU 15%`。也就是说滚动时 NSH 自己的 display link 以 60Hz 稳定出帧，没有应用层掉帧。
- **外部捕获本身波动且封顶 ~44–48 fps**：同一诊断批外部捕获 ours `capture 44.0 fps / changed 40.2 /
  p95 51.3ms / long>20ms 101 / long>33ms 56`，upstream `48.4 / 44.6 / 47.7ms / 96 / 44`；在其它 smoke
  批里 upstream 的 `long>20ms` 从 60 波动到 107，ours 从 70 到 107，单次样本差值经常小于批次波动。
  ScreenCaptureKit 在虚拟 M1 runner 上对两个应用都只交付 ~44–48 fps，帧间隔 p95 都在 48–61ms；两个
  应用都做了虚拟列表（上游 `@tanstack/react-virtual` 只渲染可见行，本应用 NSH 原生 `List` 只渲染可见
  行），画面变化帧率接近。
- **最终 5 samples 外部口径**：捕获帧率 45.94 vs 47.10 fps、变化帧率 44.42 vs 43.09 fps、p95
  50.23 vs 48.61 ms、p99 77.22 vs 62.77 ms、>20ms 长帧 80 vs 66、>33ms 长帧 43 vs 47；>33ms
  略优、画面变化帧率和 >20ms 小幅波动，全部如实列入上表（current 列）。
  之前怀疑的轮询 tick、15 秒整表刷新与行高测量都用单次诊断批验证过：行本身已是固定 48px（`h-10 mb-2`），
  改 `estimatedItemSize` 无改善；关闭轮询或 15 秒刷新只落在 run-to-run 波动内，且没有与 tick 时刻对齐的
  长帧聚集。根因是外部捕获管线交付帧的抖动，不是应用滚动节流或重绘掉帧；因此最终没有为该项改动
  滚动代码（诊断开关也已在 `4d13100` 移除）。
- 结论：滚动 CPU（约 3.7× 优势）是本应用占优项；滚动流畅度按外部捕获口径未拉开差距，但应用内
  帧节拍证据表明用户感知的滚动本身是 60Hz 满帧，不把捕获管线口径算作应用缺点。

### 8. 已知偏差与后续修复

- baseline 批是旧版 `3a3ecd0` 在 2026-12-15 早段采集的历史数据（v0.2.0 发布包 vs 同提交打包产物）；
  current 批是 `4d13100` 在新的完整 5 samples 上重测（两端都由同一次 workflow run 现场打包/下载，
  交替顺序，包含 `7957fe5`、`1a426f4`、`fab7ef1` 修复；诊断用实验开关已移除）。
- 上一版文档的 current 滚动捕获列（捕获帧率/画面变化帧率/p95/p99/>20ms/>33ms）曾误把同批 upstream
  的数值填进 ours 列；本轮所有表格已直接从 `docs/benchmark/current.json` 的 raw samples 重算，
  不再手工抄写。
- current 的首页内存快照之前因核心尚未就绪而偏低（旧版截图显示 `No active proxy node`）；
  `7957fe5` 让核心启动完成后首页/代理页重新加载，基准脚本的 `waitForCoreData()` 等待两边
  `/proxies` 的 `Select.now` 就绪、再稳定 3.5 秒后才采集 home 内存，本轮 home 三态数字已与
  baseline 加载完成态可比。
- `1a426f4` 把运行时层从完整渲染配置 `Mapping` 改成只含组顺序/提供者作用域的 `RuntimeGroups` 摘要，
  去掉 3000 节点配置在 IRuntime 中的重复副本；这降低了主进程 footprint 和代理页解析成本，
  但两边共享的 `verge-mihomo` 内核仍占总量约 40–47%，因此 proxies 总比值仍低于 2×（见第 2 节）。
- 外部捕获的两个指标（点击稳定、滚动长帧/帧间隔）都用 `benchctl` handler `Date()` 记录交付时间，
  ScreenCaptureKit 在 runner 上的队列延迟与抖动会进入数值；应用内 `[perf]` 与 `nsh::fps` 证据见第 5、7 节。
- 上游 `clash-verge-rev` 在 macOS 上使用系统 WebKit 辅助进程，本应用不使用；这是两者内存/CPU 结构
  差异的根因，也是本应用在 proxy/connections 内存上未到 2× 的原因（共同内核 + 本应用主进程里装
  QuickJS/NSH 视图树）。
- 最终全量未关闭任何功能；没有为了让数字好看调整配置或剔除内核进程。

## 复现

```sh
# 需要 macOS arm64、Node 20+、Swift 工具链（runner 上由 workflow 处理）
gh workflow run benchmark.yml --ref <branch> -f target=baseline -f smoke=false
gh workflow run benchmark.yml --ref <branch> -f target=current  -f smoke=false
```

结果写入 `/tmp/clash-bench/result.json` 并随 artifact 上传；`node scripts/benchmark/summarize.mjs
--input result.json` 可重新生成中位数/极差/比值表。原始数据已提交到 `docs/benchmark/`。
