# 交接：服务端 production 缺少 12 月 1 日的安全修复

来自：v0.1.4 准备，2026-12-13 只读核查
交给：发布负责人 / 服务端负责人。是否部署、何时部署由你们决定，我们没有改动 production。

## 现状

- **production（Railway `intcad` 项目 → `production` 环境 → `api` 服务）**：最后一次部署是 2026-11-24 16:45 UTC，是一次 redeploy。部署走 `.github/workflows/deploy-production.yml`：手动触发，必须给一个指向 `main` 提交的已有 tag，还要输入 `DEPLOY_PRODUCTION` 确认，`production` 环境配置了必需审批人。远端现有 tag 是 `v0.1.0` 和 `v0.1.1`。
- **`main` 的 `e495dee`**（2026-12-01 合入）已经包含 `d14bc9b` **Upgrade jsonwebtoken to 12 (RUSTSEC-2026-0620)**，改动了 `src/auth/workos.rs` 的令牌验证。这个提交之后没有再打 tag，所以 **production 现在运行的版本缺这个安全修复**。
- **`develop` 的 `861d3e6`** 比 `main` 多一个服务端代码提交：`7f69c52` **Publish stop bounds for the five paid desktop entries**（改了 `src/domain/stop_bound.rs` 和 `stop-bounds/v1/stop_bounds.json`）。
- **数据库迁移**：最后一次迁移改动是 2026-11-20（`0016_policy_activation_binding.sql`），早于两个环境 11 月 24 日的部署。所以部署上面任何一个版本都不需要新的迁移。部署前命令 `/app/migrate` 是幂等的。
- **安全切换**：`railway.toml` 用 `/readyz` 做健康检查，它会检查数据库连通和迁移是否已应用。新版本检查不通过就不会接管流量，旧版本继续服务。

## 建议步骤（每一步都需要单独批准）

1. 决定 production 的版本：
   - 只上安全修复：从 `main` 的 `e495dee` 打 `v0.1.2`；
   - 安全修复和停止上限一起上：先把 `develop` 合入 `main`，再打 tag。
2. 先在 staging 验证同一份代码。staging 已在 2026-12-13 部署了 `develop` 的 `861d3e6`，结果见下方记录。
3. 用 `deploy-production.yml` 部署这个 tag，由 `production` 环境的审批人批准。
4. 部署后检查：`/readyz` 返回 200；未认证访问 `/v1/status` 返回 401 和 `AUTH_REQUIRED`；用一个测试账号在桌面端登录，额度显示正常。

## staging 部署记录（2026-12-13）

由 v0.1.4 准备流程部署，来源是干净工作区里的 `origin/develop` `861d3e6`，方式是 `railway up`，和 11 月 24 日那次相同。

- Railway 部署 `23d19fb9`，09:35 UTC 创建，状态 SUCCESS。11 月 24 日的旧部署已下线。
- 部署前的 `/app/migrate` 通过，因为 `/readyz` 检查迁移，新版本才得以接管流量。
- 部署后：`/readyz` 返回 200 `ready`，`/healthz` 返回 200；未认证访问 `/v1/status` 返回 401 `AUTH_REQUIRED`；启动日志显示 `app_env=staging`，没有错误。
- **真实令牌验证（通过）**：Windows 测试 VM 里已登录的桌面 staging 版本（联合快照 `512081f`）在不重装的情况下重新启动，09:40:14 UTC 通过 `api.workos.com` 刷新令牌并访问新 staging 服务端，约 13 秒内恢复登录，额度正常显示（767）。没有出现"正在恢复"或"无法确认"，没有计费调用。这说明 JWT 库升级后，服务端仍能正常验证真实的 WorkOS 令牌。
