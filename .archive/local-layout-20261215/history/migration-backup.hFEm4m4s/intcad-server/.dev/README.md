# INT-1497 本机开发环境

```sh
direnv allow
direnv exec . cargo --version
direnv exec . bash .dev/postgres start
direnv exec . bash -ec 'export DATABASE_URL="$(bash .dev/postgres url)"; psql "$DATABASE_URL" -c "SELECT current_database(), version();"'
direnv exec . bash .dev/postgres stop
```

`.envrc` 不会启动数据库，也不会自动设置或覆盖 `DATABASE_URL`。PostgreSQL 16
仅使用本 checkout 私有的 Unix socket，测试数据和日志留在 `.direnv/postgres/`。
本地 `intcad_dev` 是该独立测试库的管理员，用于 SQLx 创建测试库；不要用作部署配置。
OpenCode 复用本机安装，项目配置在 `.opencode/opencode.jsonc`。
Docker CLI 需已有本机 daemon；Railway CLI 只验证版本，不登录、建资源或部署。
本阶段不需要 WorkOS 密钥，也不复制机器契约。开工后以 Linear 冻结 rev3 为
准；客户端仓中的草稿不是 pin。
