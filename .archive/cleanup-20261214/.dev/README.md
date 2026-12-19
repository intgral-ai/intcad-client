# Intgral 本机开发

在 `intgral/` 执行一次 `direnv allow`。启用 direnv 的 shell 进入 `intcad/` 或
`intcad-server/` 时会自动加载同一套工具。非交互命令可用 `direnv exec intcad ...`
或 `direnv exec intcad-server ...`（从 `intgral/` 执行）。

日常 shell 的 Nix 源仅为 `intgral/.dev/nix/`。本机可选覆盖文件为上层
`.envrc.local` 和 `.env.local`，不要将其加入 Flake 源或 Git。不要在子仓库
新建 `.envrc`，否则 direnv 会优先加载子目录配置。客户端已跟踪的发布用 Flake
独立维护。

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
