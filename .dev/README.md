# Intgral 本机开发

在 `intgral/` 执行一次 `direnv allow`。启用 direnv 的 shell 进入 `intcad/` 或
`intcad-server/` 时会自动加载同一套工具。非交互命令可用 `direnv exec intcad ...`
或 `direnv exec intcad-server ...`（从 `intgral/` 执行）。

日常 shell 的 Nix 源仅为 `intgral/.dev/nix/`。本机可选覆盖文件为上层
`.envrc.local` 和 `.env.local`，不要将其加入 Flake 源或 Git。不要在子仓库
新建 `.envrc`，否则 direnv 会优先加载子目录配置。客户端已跟踪的发布用 Flake
独立维护。

## 缓存与历史资料

从 `intgral/` 用 `direnv exec .` 运行命令。新环境使用 `.cache/xdg` 和
`.cache/npm`。旧会话可继续使用 `.direnv/cache` 下的 `opencode` 和 `libvirt`，
不要在进程运行时搬迁。`.direnv/cache/pnpm` 是已有 Mastra 依赖需要的兼容链接；
重建相关 `node_modules` 并确认没有旧引用前，保留链接和 `.cache/xdg/pnpm`。

旧迁移记录、E2E 副本和文档 PR #69 的本机构建记录见
`../.archive/local-layout-20261215/history/`。现有 Work Items 验收和发布预演资料仍在原路径。
旧任务记录中的两处共享 target 已退役，复跑时按下节分配。历史 `run-develop-merge*.sh`
引用的是已退役的 checkout 和 target，仅作记录，不直接执行。

## Rust 本机缓存

在工作区重新加载 direnv（非交互用 `direnv exec .`）。默认 shell 提供
`sccache`，本机服务使用 `.cache/sccache.sock`，磁盘缓存 `.cache/sccache`
上限 40 GiB，不是 target 总量上限。已有 `RUSTC_WRAPPER`、Cargo wrapper 环境变量
或 `SCCACHE_*` 设置时不接管。`sccache --show-stats` 可查看实际位置及命中数。

- 在 Cargo 工作区执行 `build-env cargo check -p 包名`、`build-env cargo test -p 包名`。
  按工作区清单绝对路径隔离 `.cache/targets/`。`build-env printenv CARGO_TARGET_DIR`
  显示默认分配位置。直接调用 Cargo 保持原输出位置；依赖 `target/debug` 的工具用原命令。
- 优先直接传 `cargo`，不要套 `bash -c`。后者和显式 `CARGO_TARGET_DIR` 会把路径
  传给 rustc，可能降低跨工作区命中率。CLI `--target-dir`、用户指定 target 优先。
  `build-env` 需要 Cargo 1.98.1 和 Python 3.11+；为避免跨目录写入，拒绝独立的
  `build-dir`。额外 `--config` 由 Cargo 自行处理，不再自动分配集中 target。
  不设置全局 `CARGO_INCREMENTAL=0`。命中仍会在各自 target 生成独立文件。
- 不用编译缓存：`INTCAD_NO_CACHE=1 build-env cargo check`，或 `RUSTC_WRAPPER= cargo check`。
  需要全新验证时还须指定全新空 target。不要在已经共享的显式 target 上做正式验证。
- 确认无其他使用者且没有显式 target 后，在移除工作区前用 `build-env cargo clean`
  回收本任务产物。禁止删除共享 sccache 来清理单个任务。停用时移除 `.envrc` 的缓存段、
  `.dev/nix/flake.nix` 的 sccache 包并重载；无需改产品仓库。
- 从 `intgral/` 运行 `direnv exec . bash .dev/test-cache`、`direnv exec . python3 .dev/bench-cache.py`。
  后者需要本地已有 regex 1.13.1 及依赖，用临时服务测试冷、热及单次编辑，不清共享计数。

## 本机 Git 拉取源

`.dev/git/solidcore.git` 是供旧 Platform 验证仓库读取的裸仓库，保留
`master` 与 `stage/platform-union-a445`，不是构建缓存。不要清理或用作临时 checkout。
原 Platform 临时仓库的分支和工作区已归入 `intcad-platform`。路径对应和恢复说明见
`.archive/retire-20261214/RESTORE.md`。

## PostgreSQL

```sh
direnv exec . bash .dev/postgres start
direnv exec . bash -ec 'psql "$(bash .dev/postgres url)" -c "SELECT current_database(), version();"'
direnv exec . bash .dev/postgres stop
```

进入目录不会启动数据库、设置或覆盖 `DATABASE_URL`。PostgreSQL 16 只监听本机私有
Unix socket。原有数据、socket 和日志保留在 `intcad-server/.direnv/postgres/`。
`intcad_dev` 是此私有测试库的管理员，不用于部署。

Docker CLI 需要本机 daemon。开发环境不会登录 Railway、创建资源或部署。

## 桌面 E2E

从客户端 worktree 调用 `~/Code/intgral/.dev/e2e/bin/intcad-e2e`；从其他目录
调用时加 `--source <客户端 worktree 的绝对路径>`。驱动按需加载同一 Flake
的 `#e2e`，不把 QEMU/libvirt 加载到普通开发 shell。见 [E2E 手册](e2e/README.md)。

## OpenCode

客户端和服务端均继承 `intgral/.opencode/opencode.jsonc`。配置同时保留 Linear
和服务端专用子代理，默认 `build`，禁用官方 DeepSeek API。已有会话仍保留其
显式选择。配置刷新可用 `opencode reload`，不需重启服务。外部客户端 worktree 的
E2E 规则加载指针见上面的 E2E 手册。
