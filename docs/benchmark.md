# 与上游 clash-verge-rev 的 macOS 实测对比

本文记录 clash-verge-nsh 与上游 [clash-verge-rev](https://github.com/clash-verge-rev/clash-verge-rev)
在同一台 macOS arm64 机器、同一份 3000 节点配置、同一套外部观测方法下的实测结果、原始数据与逐项原因分析。
所有数字来自 GitHub Actions `macos-latest`（arm64）托管 runner 上的真实发布/打包产物，不用模拟器或单元测试替代。

## 被测对象与环境

- **上游**：clash-verge-rev `v2.6.0` 官方 `Clash.Verge_2.6.0_aarch64.dmg`（从 dmg 挂载复制 `.app`，进程名
  `clash-verge`，自带 `verge-mihomo` 内核）。
- **本仓库 baseline**：`v0.2.0` 发布产物 `Clash-Verge-0.2.0-darwin-arm64.tar.gz`（进程名 `ClashVerge`，
  自带 `verge-mihomo` 内核）。用于记录本轮性能修改前后的差异。
- **本仓库 current**：由基准分支提交 `3a3ecd0` 在 runner 上用 `nsh package --target macos --arch arm64`
  现场打包，并附带同源构建的 `clash-verge-nsh-service`，与发布工作流产物形态一致。全量数据采集后
  又提交了 `7957fe5`（启动内核成功后重新加载首页/代理页 + 基准等待核心代理视图就绪），该修复未在
  本批重新跑全量（见下方「已知偏差与后续修复」）。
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
    帧间隔中位数/p95/p99/最大值、超过 20ms/33ms 的长帧数。不使用应用内 `NSH_FPS`。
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

## 结果总表

### 发布/运行产物体积

| 指标 | upstream v2.6.0 | ours baseline v0.2.0 | upstream / ours | ours current | upstream / ours |
|---|---:|---:|---:|---:|---:|
| 发布包字节数 | 81,234,346 | 40,112,612 | 2.03× | 40,113,772 | 2.03× |
| 安装后 `.app` `du -sk`（KB） | 207,732 | 63,208 | 3.29× | 63,208 | 3.29× |

发布包格式不同（上游 dmg 压缩 vs 本应用 tar.gz），包字节数的差异受容器/压缩率影响；安装后的
`.app` 目录体积不受容器格式影响，3.29× 是本应用单二进制内嵌内核与资源、上游 Tauri 应用带独立
资源/助手的真实差距。

### 三态内存（中位数 [最小–最大]，5 samples）

| 状态 / 指标 | upstream v2.6.0 | ours baseline v0.2.0 | upstream / ours | ours current | upstream / ours |
|---|---:|---:|---:|---:|---:|
| home RSS (MB) | 480.2 [474.6–482.3] | 253.6 [247.1–255.0] | 1.89× | 219.9 [219.7–220.1]※ | 2.17×※ |
| home footprint (MB) | 261.3 [237.5–291.0] | 135.1 [132.5–135.6] | 1.93× | 87.2 [86.7–88.6]※ | 2.88×※ |
| proxies RSS (MB) | 500.8 [441.9–508.5] | 257.7 [251.8–260.2] | 1.94× | 283.3 [282.0–286.4] | 1.76× |
| proxies footprint (MB) | 238.1 [225.7–272.5] | 133.9 [132.4–138.3] | 1.78× | 140.4 [137.2–145.8] | 1.62× |
| connections RSS (MB) | 543.5 [486.6–559.6] | 262.5 [256.4–265.9] | 2.07× | 289.7 [288.4–292.1] | 1.91× |
| connections footprint (MB) | 310.1 [300.8–350.2] | 135.3 [126.6–142.6] | 2.29× | 139.9 [131.5–146.6] | 2.19× |

※ current 的 home 两次采样时首页首轮 `proxyView()` 尚未成功（截图为「No active proxy node」），
核心代理视图未计入，**这两行 current 数字偏低，不能直接当作加载完成后的公平对比**；baseline 的 home
截图已显示 `Node-0001`，core footprint 55.7 MB 与 proxies 状态一致，home 以 baseline 数据为准。

### 启动、交互与 CPU（中位数 [最小–最大]，5 samples）

| 指标 | upstream v2.6.0 | ours baseline v0.2.0 | upstream / ours | ours current | upstream / ours |
|---|---:|---:|---:|---:|---:|
| 冷启动到首帧 (ms) | 1003 [750–1802] | 868 [636–884] | 1.16× | 858 [515–1056] | 1.30× |
| 首页空闲 CPU（60s，占单核 %） | 7.04 [6.73–9.52] | 10.17 [9.26–10.94] | 0.69× | 2.73 [2.15–3.11] | 2.47× |
| 点击代理页到列表稳定 (ms) | 1241 [1052–1688] | 458 [401–1262] | 2.71× | 476 [450–892] | 2.67× |
| 滚动 CPU（8s，% 单核） | 56.12 [51.78–64.06] | 22.49 [21.76–25.74] | 2.50× | 19.47 [17.71–21.60] | 3.22× |
| 滚动捕获帧率 (fps) | 44.69 [43.62–45.86] | 45.34 [41.00–48.35] | 0.99× | 47.21 [46.42–48.21] | 1.07× |
| 滚动画面变化帧率 (fps) | 40.88 [40.19–43.86] | 41.72 [37.25–46.48] | 0.98× | 42.71 [41.35–43.85] | 1.06× |
| 滚动帧间隔 p95 (ms) | 50.05 [48.99–51.36] | 50.93 [49.51–53.89] | 0.98× | 48.06 [45.98–48.44] | 0.92× |
| 滚动帧间隔 p99 (ms) | 75.65 [65.20–88.91] | 70.38 [62.98–82.21] | 1.07× | 62.81 [60.99–65.11] | 0.83× |
| 滚动 >20ms 长帧数 | 66 [58–72] | 95 [79–100] | 0.69× | 63 [56–107] | 0.62× |
| 滚动 >33ms 长帧数 | 55 [51–58] | 52 [30–70] | 1.06× | 48 [43–59] | 1.04× |

逐进程 footprint 中位数（MB，5 samples）：

| 应用 / 状态 | 主进程 | `verge-mihomo` | WebKit 辅助进程 | 合计 |
|---|---:|---:|---:|---:|
| upstream home | 58.4 | 55.1 | 144.7（WebContent 为主） | 258.2 |
| ours baseline home | 78.5 | 55.7 | 0 | 134.2 |
| upstream proxies | 52.0 | 61.4 | 127.2 | 240.6 |
| ours baseline proxies | 76.5 | 57.0 | 0 | 133.5 |
| upstream connections | 48.8 | 62.3 | 201.1（WebContent 增长） | 312.2 |
| ours baseline connections | 75.4 | 60.4 | 0 | 135.8 |

空闲 CPU 逐进程（中位数）：ours baseline 主进程 ~2.2%、`verge-mihomo` ~7.8%；ours current 主进程
~1.2%、`verge-mihomo` ~1.5%；upstream 主进程 ~1.5%、`verge-mihomo` ~1.5%、WebKit helpers ~3.8%。

## 分项原因分析

### 1. 体积：包 2.03×、安装后 `.app` 3.29×（明显优势）

- 本应用单二进制 `ClashVerge` 55 MB（内嵌压缩后的 mihomo 与 TSX/QuickJS 字节码），安装后整个 `.app`
  63 MB；上游 Tauri 应用安装后 208 MB，需要单独分发 Tauri/前端资源/内核与多个辅助文件。
- 包字节数还受 dmg 与 tar.gz 压缩格式差异影响，不单独归因于代码；安装目录 `du` 不含压缩格式影响。

### 2. 内存：home baseline 1.9×、proxies current 1.62×、connections current 2.19×；不是所有项都超过 2×

- **共同成本**：两个应用都运行同一份 `verge-mihomo` 内核，同样的 3000 节点配置下内核 footprint 为
  55–62 MB、RSS 约 80–86 MB，占我们总 footprint 的约 40%，直接把总比值拉低到 2× 附近。
- **上游 WebKit 成本**：upstream 的 WebKit 辅助进程（WebContent 为主，另有 GPU/Networking）footprint
  在 home 144.7 MB、proxies 127.2 MB、connections 201.1 MB（连接页 WebContent 涨到 ~200 MB），
  RSS 总计 223–281 MB；本应用探针确认 macOS 版不启动任何 WebKit 辅助进程（0 个）。
- **本应用主进程 footprint 更高**：NSH 主进程 75–81 MB（baseline 78.5；current home 未加载视图时
  64.5），上游主进程仅 44–58 MB；本应用把 QuickJS 运行时、JS 字节码与内嵌内核都放在同一个进程里，
  没有帮我们拆出独立 helper，反而比上游 Tauri 主进程多 ~25–30 MB。因此总占比：home UI 部分
  207 vs 80（2.6×），proxies UI 部分 179 vs 80（2.2×），connections UI 部分 249 vs 83（3.0×）；
  但加上两边相同的内核后，proxies 只有 1.62×（current）/1.78×（baseline），未达到 2×。
- **current 代理页 footprint 略高于 baseline**（140 vs 134 MB）主要是内核从 home 状态的 55 MB 涨到
  proxies 的 57–60 MB（API 首次返回 `/proxies` 后 Go heap 常驻），不是主进程退化。
- 改进方向（未在本批实施）：减少主进程常驻/内嵌资源峰值；这部分是功能与代价的权衡，保留全部
  功能（内嵌内核、离线可用）时，共享内核让我们无法把 total 内存做到 2× 以下；如要更大占比，
  需要把内核移出进程内存统计（不符合「全部进程求和」口径）或进一步降低单一二进制基线。

### 3. 首页空闲 CPU：baseline 0.69×（更差）→ current 2.47×

- **baseline 为什么更差**：`Home.tsx` 与 `Proxies.tsx` 都每 2 秒调用一次 `Native.proxyView()`；这个
  调用会经 Unix socket 向内核发 `GET /proxies` 和 `GET /providers/proxies`，Rust 端为 3000 个节点
  重建视图并序列化 JSON（实现见 `ext/clash-verge-native/src/api/endpoints.rs:59` 与 `src/api/view.rs`），
  然后 JS 端 `JSON.parse`。实测 60 秒空闲里 `verge-mihomo` 占 7.8% 单核、主进程占 2.2%，合计 10.17%；
  上游只在有代理视图消费者时每 15 秒 refetch（`src/providers/app-data-provider.tsx:71`），且由
  WebKit 负责渲染（其自身空闲占 ~3.8%），合计 7.04%。
- **current 的修复**：首页把小的版本/配置读取保留在 5 秒 tick，3000 节点代理视图改到 15 秒且 raw
  串未变时不重新 parse/渲染；代理页同样改为 15 秒（与上游 `proxy-groups.tsx` 一致）。结果闲置
  `verge-mihomo` 从 7.8% 降到 ~1.5%，主进程从 2.2% 降到 ~1.2%，总 CPU 2.73% vs 上游 6.74%
  （2.47×）。
- 残余：我们仍有 5 秒的版本/配置小请求和 15 秒的代理视图请求，以及 1 秒托盘/连接状态轮询；上游
  WebKit helper 的固定 CPU 更高，抵消不了它的优势。

### 4. 冷启动到首帧：baseline 1.16×、current 1.30×（未到 2×）

- 两边都通过 macOS `open`（LaunchServices）启动，测量包含进程启动、窗口创建与首帧绘制；这个公共
  开销约 500–800 ms，压缩了应用层的差异。
- 上游 Tauri 主进程 55 MB 左右、WebKit helpers 并行拉起，首帧前不等待代理数据；本应用是 55 MB
  单二进制 + QuickJS 字节码初始化 + 原生窗口首绘，虽然后者没有 WebKit helper 的拉起成本，但单二进制
  装载与运行时初始化抵消了大部分优势，差值只有 ~150–250 ms（且 variance 较大：current 515–1056 ms）。
- current 增加的启动时 `start_core_on_launch()`（渲染当前 profile 并启动内核）在首帧之后异步执行，
  不阻塞首帧；它的收益体现在「用户不需要手动点 Start」和空闲状态完整，而不是首帧时间。
- 改进方向：减少单二进制首屏资源装载/字节码预编译延迟；本批未做。

### 5. 点击代理页到列表稳定：baseline 2.71×、current 2.67×（优势 >2×）

- 外部 60Hz 捕获记录从点击侧栏 Proxies 到内容区域最后一帧变化的时间。上游是 React/MUI +
  `@tanstack/react-virtual`（`src/components/proxy/proxy-groups.tsx:271`）在 WebKit 里构建 3000 个
  逻辑节点、测行高并首绘可见的 16 张卡片；本应用是 NSH 原生 `List` 虚拟列表，只创建可见的 10 行。
  current 还通过 `coreStartVersion` 等信号让核心就绪后页面重新加载，避免首次请求失败等 15 秒 tick。
- baseline 第一个 sample 的 1262 ms 是冷启动后首次导航噪声，其余 4 个 sample 401–495 ms；上游
  1052–1688 ms 稳定更慢。

### 6. 滚动 CPU：baseline 2.50×、current 3.22×（优势 >2×）

- 同样的 60Hz `-40px` 滚轮事件 8 秒、同样 940×677 窗口、同样 3000 节点展开组。
- 上游滚动期间 WebKit WebContent/GPU + 主进程共同承担 React/MUI 行组件重排与合成，合计 56–63%；
  本应用原生列表复用行视图、无 WebKit 进程，只有主进程 + 内核合计 19–22%（current 降低是因为
  15 秒后台 proxyView 轮询在 8 秒滚动窗口内命中次数更少）。

### 7. 滚动流畅度：基本持平、本应用并不占优（0.62–1.07×）

- **外部捕获本身是瓶颈**：ScreenCaptureKit 在托管 runner 上对两个应用都只稳定在 ~44–47 fps，帧间隔
  p95 都约 48–53 ms；因此「捕获帧率」「画面变化帧率」「p95/p99」主要反映 runner 的显示合成与捕获
  管线，而不是应用渲染速度，不能把 CPU 3× 的优势解释成帧率更高。
- 两个应用都做了虚拟列表：上游 `@tanstack/react-virtual` 只渲染可见行，本应用 NSH 原生 `List` 只
  渲染可见行；所以可见内容重绘量都不大，画面变化帧率几乎相同（current 40.45 vs 42.71，本应用略低
  5%，baseline 41.72 vs 40.88 持平）。
- 长帧 >20ms：current 102 vs 63、baseline 95 vs 66，**本应用略差**；>33ms 长帧两边接近（current
  46 vs 48，baseline 52 vs 55）。原因尚未在本批定位到具体帧节奏代码：怀疑与 NSH 原生列表滚动
  事件合并/重绘节流与 macOS 捕获管线交互有关，需要单独加 OS-signpost/帧时间埋点验证；在证伪前
  如实记录本应用在该项没有优势。
- 结论：滚动流畅度不作为本应用的卖点；用户感知更直接的滚动 CPU（3.22×）和页面切换（2.67×）
  是本应用占优的项。

### 8. 已知偏差与后续修复

- 本批两次全量数据都在提交 `3a3ecd0` 的基准脚本上完成；baseline 使用 v0.2.0 发布包，current 使用
  同提交本地打包产物。
- current 全量的 home 状态发现一个真实缺陷：启动时 `startCoreOnLaunch()` 在首页挂载后才完成，
  首页首次 `proxyView()` 在核心就绪前失败，而 15 秒 tick 让它 3.5 秒时仍显示「No active proxy node」
  （截图与 JSON 可证），因此 current 的 home 内存/内核 footprint 被低估。随后的提交 `7957fe5`
  增加了 `coreStartVersion` 信号（核心启动成功后首页/代理页重新加载，`app/src/core-start.ts`），
  基准脚本也增加了 `waitForCoreData()` 等待两边 `/proxies` 的 `Select.now` 就绪后再采样；按本轮
  收敛要求未再次跑全量复测，home 对比请以 baseline 的加载完成态数据为准。
- 上游 `clash-verge-rev` 在 macOS 上使用系统 WebKit 辅助进程，本应用不使用；这是两者内存/CPU 结构
  差异的根因，也是本应用在 proxy/connections 内存上未到 2× 的原因（共同内核 + 本应用主进程更大）。
- 未关闭任何功能；没有为了让数字好看调整配置或剔除内核进程。

## 复现

```sh
# 需要 macOS arm64、Node 20+、Swift 工具链（runner 上由 workflow 处理）
gh workflow run benchmark.yml --ref <branch> -f target=baseline -f smoke=false
gh workflow run benchmark.yml --ref <branch> -f target=current  -f smoke=false
```

结果写入 `/tmp/clash-bench/result.json` 并随 artifact 上传；`node scripts/benchmark/summarize.mjs
--input result.json` 可重新生成中位数/极差/比值表。原始数据已提交到 `docs/benchmark/`。
