# 在无桌面的 Linux 上截原生界面

目标：在这台 **Ubuntu 22.04、没有桌面、没有 sudo** 的机器上，跑起 nsh 的 GTK 宿主，
截一张本应用真实原生渲染的 PNG。

```bash
bash scripts/native-shot.sh          # → .tmp/shots/clash-verge-native.png
```

首次执行约 15–25 分钟（下载 noble 的 457 个 deb、编译宿主和扩展），之后每次约 3–6 分钟。

## 为什么必须解包

- nsh 的 GTK 宿主和 `nsh-linux-host` 的依赖里写着 `libgtk-4.so.1`、`libwebkitgtk-6.0.so.4`、
  `libjavascriptcoregtk-6.0.so.1`、`libsoup-3.0.so.0`。GTK 4.14+ 和 WebKitGTK 6.0 **只有 noble（24.04）
  及以后才有**；jammy 只有 GTK 4.6，装不到 4.14。
- 没有 root，`apt install` 不可用，所以走"私有 apt 状态 + `dpkg-deb -x` 解包到本地前缀"：
  apt 只负责按依赖闭包**下载**，解包和安装都由我们自己做，不碰系统目录。
- 依赖闭包不是手写的：给 apt 一个空的 `Dir::State::status`，它就以为机器上什么都没装，
  于是解出来的是 noble 的闭包，而不是这台 jammy 的。

## 前缀怎么组

`$XDG_CACHE_HOME/nsh-native-linux/`（默认 `~/.cache/nsh-native-linux`）：

| 路径 | 内容 |
| --- | --- |
| `apt/lists`、`apt/cache` | 私有 apt 状态与 deb 缓存（指向 `mirrors.tencentyun.com/ubuntu` noble，签名用宿主自己的 ubuntu-archive-keyring） |
| `rootfs/` | 457 个 deb 解包出来的 noble userland，约 1.2 GB |
| `rootfs/.nsh-shot-ready` | 包清单指纹（`$SUITE` + `PACKAGES` 全文）；清单没变就不重新下载，所以往 `PACKAGES` 里加包就会触发重建 |

解出来的包分四类：

- **运行期**：`libgtk-4-1`、`libwebkitgtk-6.0-4`、`libsoup-3.0-0`、`libjavascriptcoregtk-6.0-1`
  （闭包自带 glibc 2.39、mesa、gstreamer 等）。
- **字体**：`fonts-dejavu-core` 供 Latin，`fonts-noto-cjk` 供中文（下载 61 MB、解包 91 MB，
  装成 `/usr/share/fonts/opentype/noto/NotoSansCJK-{Regular,Bold}.ttc` 等四个 TTC，并带
  `/etc/fonts/conf.d/70-fonts-noto-cjk.conf` 的 zh/ja/ko 别名）。没有它，中文全是豆腐块。
- **构建期**：`nsh run` 不是用预编译宿主，而是**在这个树里现场编译 GTK 开发宿主**
  （`glib-sys`/`gtk4-sys`/`webkitgtk-sys` 走 pkg-config），所以 `libglib2.0-dev`、`libgtk-4-dev`、
  `libwebkitgtk-6.0-dev`、`libsoup-3.0-dev`、`libjavascriptcoregtk-6.0-dev`、`pkg-config`、
  `gcc`、`libc6-dev`、`binutils` 都在里面（Rust 通过 `cc` 链接）；`git` 也在（连带 perl、
  libcurl-gnutls），因为 cargo 被设成用 git CLI 拉取 git 依赖，而 nsh 每次现场生成的工作区
  会重新解析它们。
- **shell**：`dash`、`coreutils`，构建脚本要用。

解包之后必须手工补的三步：

- **merged-usr**：noble 的 `/lib`、`/bin`、`/sbin` 是指向 `/usr` 的符号链接，而 `dpkg-deb -x`
  一遇到包里有 `/lib/...` 就把链接换成真目录，动态装载器 `/lib64/ld-linux-x86-64.so.2` 随之失踪
  （表现是 `chroot: ... No such file or directory`）。脚本在解包后统一折回 `/usr` 再建链接。
- **`/usr/bin/cc → gcc`**：Rust 默认调 `cc`，noble 只装了 `gcc`。
- **fontconfig 缓存**：`dpkg-deb -x` 只解包，不会触发 deb 包通常会触发的 fontconfig
  trigger，缓存因此是空的。脚本解包完在 chroot 里跑一次
  `fc-cache -f -s`，把缓存写进前缀自己的 `/var/cache/fontconfig`；`-s` 只扫系统目录，
  不会碰宿主的 `~/.cache/fontconfig`。不做这一步，首帧渲染时才现场扫描字体目录，
  有可能在 CJK 字面被认出来之前就把画面画出来了。

## 为什么是 chroot 而不是 LD_LIBRARY_PATH

- 宿主二进制只报一条 **弱版本** `weak version 'GLIBC_2.39' not found`，在 jammy 上确实能加载，
  但 GTK 4.14 / WebKitGTK 6.0 的 `.so` 需要 glibc 2.39 的**强符号**，光注入 `LD_LIBRARY_PATH`
  解决不了 libc 本身。
- 所以让整个进程跑在 noble 的 loader + libc 上：`unshare -r --mount --fork` 拿到用户命名空间里的
  root，`chroot` 进前缀（`rosetta` 式的用法，不需要 sudo，内核也不需要额外 sysctl）。
- `/home`、`/data`、`/tmp`、`/proc`、`/sys`、`/dev`、`/run` 从宿主 bind 进去，于是 `$HOME`、
  mise 的工具链、项目路径在里外**完全一致**，cargo 的 `~/.cargo` 缓存和 `target/` 直接复用。
  另外两个单文件/单目录 bind 不能漏：宿主的 `/etc/resolv.conf` 和 `/etc/ssl/certs`。
  前缀的 `/etc` 是 noble 自己的，既没有解析器配置也没有 CA bundle（`ca-certificates` 只装源文件，
  生成 bundle 的 postinst 从来没跑过）：没 DNS，前缀里的 mise shim 会报
  `nsh is not a valid shim`；没 CA，cargo 用 git 拉 GitHub 会卡在证书校验。

## 跑法与截图法

1. 宿主侧先 `CARGO_NET_GIT_FETCH_WITH_CLI=true cargo fetch`，把 `ext/` 的依赖先拉到
   `~/.cargo`：既省掉前缀里的网络，也让 `Cargo.lock` 里的 git 依赖有命中。cargo 的 libgit2 后端
   在本机拉 GitHub 会报 `unexpected authentication failure; class=Auth (-16)`，git CLI 正常，
   所以 `net.git-fetch-with-cli` 一直是开的——前缀里必须有 git 才配得上这个设置。
2. 起 Xvfb（`1100x720x24`，自动挑 `:91-:99` 里没被占用的号，脚本退出时杀掉自己起的那个）。
3. `nsh run --target linux` 在前缀里跑，日志写 `.tmp/shots/nsh-run.log`。
4. **等窗口而不是等时间**：轮询 `xwininfo -root -tree` 找标题 `Clash Verge` 的窗口
   （宿主流里的 `the main window starts hidden` 只是说首帧之前不映射）。
5. **等画面稳定**：每秒 `scrot` 一帧，连续两帧 md5 相同且 >20 KB 才算画完，取最后一帧。

两个会话同时截图时，用 `NSH_SHOT_CACHE` 给各自的前缀（例如
`NSH_SHOT_CACHE=$HOME/.cache/nsh-native-linux-cjk`），否则一边重建会拆掉另一边的 rootfs。

## 已知差异与坑

- 屏幕里**没有窗口管理器**，窗口直接落在 `+0+0` 且是 `1100x720`，所以截图就是整屏，没有边框装饰。
- 字体：Latin 来自 `fonts-dejavu-core`，中文来自前缀里的 `fonts-noto-cjk`。**不要指望宿主
  字体**：`fonts.conf` 里的 `<dir prefix="xdg">fonts</dir>` 跟着 `XDG_DATA_HOME` 走，而截图
  命令把 `XDG_DATA_HOME` 指到项目的 `.tmp/home`，于是宿主的 `~/.local/share/fonts` 根本不参与
  扫描。之前截图里中文全是方块就是这么来的：那种环境下 `fc-list :lang=zh` 返回 0 个字体，
  而直接进前缀（不设 `XDG_DATA_HOME`）时它只会看到宿主用户的 CJK 字体——同一份配置换台
  机器就不成立，所以字体必须来自前缀自己的包清单。
- `GSK_RENDERER=cairo` + `LIBGL_ALWAYS_SOFTWARE=1`：无 GPU、无 DRI；
  `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1` 是因为 WebKit 的 bwrap 沙箱在没有账号服务的
  容器里起不来。
- 启动日志里三条噪声，都不影响出图：
  - `Gtk-WARNING: Locale not supported by C library`（前缀里没跑 locale-gen；已用 `LANG=C.UTF-8` 压到最小）
  - `Unable to connect to the accessibility bus`（没有 at-spi 会话）
  - `nsh: cannot make the app open x-scheme-handler/clash (xdg-mime)`（没有 xdg-mime，注册 URL scheme 失败）
- 端口 8790/8791 是 nsh 的开发服务器；上次没退干净时新进程会"replacing the NSH development session"。

## 如果只差一点点就能稳定

- 现在唯一"猜"的环节是"两帧相同"判稳。要更稳可以给窗口加一次内容哈希（抓窗口局部而不是整屏），
  或者让应用在首帧后打一条日志（`window.defaultVisible: true` 渲染完即视）。
- 前缀里的 deb 集合是"跑一次 → 缺谁补谁"收敛出来的近似最小集；如果只想出图而不编译宿主，
  用 `nsh package` 的预编译 runtime 可以砍掉全部 `-dev` 包（前缀能缩到 ~600 MB），
  但那样就不能热重载、也不能在 macOS/Windows 之外的宿主上联调。
- 前提条件都成立时这条路可以长期用：内核 ≥ 4.18（用户命名空间）、能 `unshare -r`、
  能访问 noble 的镜像。缺任何一条，就得退回到用容器（需要 docker/podman）或真桌面机。
