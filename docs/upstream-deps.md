# 上游 crate 与 NSH 生成的宿主工程

P1 遗留问题：**NSH CLI 构建时会不会沿用应用自己的 `Cargo.lock` 和 git rev？**
结论（依据 NSH 0.9.0 源码 `crates/nsh-cli/src/`，并在本仓库实测）：

## 生成的工程在哪

`nsh run/check/test/package` 为一个带 Rust 扩展的应用写 `<app>/.nsh/rust/`（或 `--check` 用
`.nsh/rust-describe/`）里的 Cargo workspace，成员是宿主（`linux-host`、`windows-app`、`tui-host`…）
和一个描述程序。`ext/` 里的 nshm 是**按路径**加进来的依赖：

```toml
# .nsh/rust/tui/tui-host/Cargo.toml（生成，实测）
app_clash_verge_native = { package = "clash-verge-native", path = "/…/ext/clash-verge-native" }
```

只有当 nshm 要求的 `nsh-core` 版本与当前 nsh 不符时（`RustApp::retargeted`），才会在
`.nsh/rust/app-crates/<包名>/` 写一份改写过依赖的清单（`write_retargeted`）。我们的 nshm 要求 `0.9.0`，
与 CLI 相同，所以不重写，直接用原目录。

## Cargo.lock：不沿用

- 生成工程有自己的 `Cargo.lock`（实测 `.nsh/rust-describe/Cargo.lock`，与
  `ext/clash-verge-native/Cargo.lock` 是两个文件）。
- `ext/clash-verge-native/Cargo.lock` 不会被复制、也不会被读。cargo 在生成工程里重新解析依赖。
- 因此**传递依赖中按分支/版本范围声明的会浮动**：上游 `clash-verge-logging` 依赖的
  `tracing-estuary = { git = "…", branch = "main" }` 在生成工程的 lock 里记为
  `?branch=main#<当前 HEAD>`，两边同一个 commit 只是巧合，`cargo update` 后会分叉。

## git rev：会沿用（因为写在清单里）

- 我们的 rev 写在 `ext/clash-verge-native/Cargo.toml` 的 `[workspace.dependencies]`，是**清单**而不是 lock，
  所以任何一次重新解析都锁到同一个 commit；实测生成 lock 里 14 个 crate 的 source 都是
  `git+https://github.com/clash-verge-rev/clash-verge-rev?rev=56cae8e9…#56cae8e9…`。
- 另一种情况（`nsh.json` 用 `"rust": "."` 把应用自己的 crate 当作根）时，nsh 读应用清单的
  `cargo metadata`（含 lock），把解析到的 commit 写进生成清单的 `git = …, rev = …`
  （`resolve_git_dependencies` → `git_keys`）：沿用的是**commit，不是 lock 文件**。
- 想让生成工程的解析也可复现，就把 `tracing-estuary` 这类浮动依赖在我们自己的清单里用固定 rev
  覆盖掉（P2 再说；它只影响日志 crate 的传递依赖）。

## 对 CI 的影响

- 生成工程首次构建要联网解析并拉取上游仓库（`~/.cargo/git` 缓存约 90MB db + 125MB checkout），
  CI 要缓存 `~/.cargo/git`。
- `mise run check` 里的 `cargo check --manifest-path ext/…` 用的是我们自己的 lock，
  **不能**证明生成工程的解析结果；只有 `nsh check` / `nsh run` 才覆盖那一步。
