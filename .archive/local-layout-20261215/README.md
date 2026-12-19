# 本机隐藏目录整理

用户批准保留单文件 AGENTS.md，回收两处旧 target。仅本机生效。此目录保留修改前的配置与脚本，按需对照恢复；还原 `.envrc` 后重新核准 direnv。旧 target 不备份，可重编。不要把这些文件推到远端。

- [x] 新环境使用 `.cache/xdg` 和 `.cache/npm`；旧 OpenCode/libvirt 仍在用，未搬。保留 `.direnv/cache/pnpm` 兼容链接，1616 条 Mastra 依赖路径可解析。
- [x] 两个 controller-suite 使用 build-env；保留旧脚本副本，历史手稿、预演包及产品源码未修改。通过脚本语法与两个 desktop manifest 的离线 metadata 路径检查，未跑重型产品测试。
- [x] 再查占用并锁定 Cargo 目录后回收两处旧 target 及对应 `/tmp/opencode/work-items-client-target` 软链。`targets.tsv` 记录目录 du 字节和文件系统可用空间快照。
- [x] `moved.tsv` 记录同一文件系统迁移前后路径和 inode。`history` 保留旧迁移、E2E 和文档 #69 记录，里面的路径描述当时环境。
- [x] `direnv exec . bash .dev/test-cache`、`bash .dev/test-migration` 的 dev、direnv、overrides、helper、e2e 各项均通过；`agent.sha256` 核验单文件规则未变。

恢复单项历史资料时先确认旧位置没有同名新文件、任务或进程，按清单反向移动。切勿覆盖新生成的缓存或把历史 `.envrc` 直接当现用配置。回滚 pnpm 前须先确认旧入口仍为本次兼容链接。
