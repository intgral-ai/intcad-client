# Task 12a 报告 — 受保护的单平台预演工作流

**状态：** DONE（本地实现、测试先行、具名提交完成；未运行任何工作流，未委派、未推送、未创建 PR、未访问云端、未读取任何真实 secret，未启用正式打包或发布；12b 未做）。
**分支：** `release/rehearsal`
**基线：** `19822c3965652c857c616198a18566eb7f12b82b`（T9–T11 整分支终审通过）
**本地具名提交：** `a3cf6f55333857350dc8729f42d89bc10a45d932` — `Add protected single-platform rehearsal workflow and evidence`

## 一、入口与凭据

- 新增 `.github/workflows/desktop-rehearsal.yml`：
  - 仅 `workflow_dispatch`（受保护 `main`），`lane` 为必填 `choice`：`linux|msi|dmg`。
  - `qualify` 调用方守护与 `desktop-release.yml` 的 `qualify` 完全相同（事件、`desktop-rehearsal.yml@refs/heads/main`、仓库/仓库 ID、受保护 `main`、actor `61653609`、attempt 1）。
  - 以 `with: lane: ${{ inputs.lane }}` 调用 `desktop-build.yml`。
  - 权限与发布调用方相同：`actions: read`、`contents: read`、`id-token: write`（后者仅为满足被调用工作流中缓存作业的权限声明；预演中所有缓存作业跳过、全部冷构建）。
  - 无 `environment`，唯一 secret 为 `PLATFORM_EVIDENCE_TOKEN`；没有 `secrets: inherit`、没有其他 secret、没有 `vars.`、没有写权限。
- `.github/scripts/release_workflow_rules.py`：`SECRET_WORKFLOWS` 与 `SECRET_READ_ALLOWED` 精确新增 `(workflows/desktop-rehearsal.yml, qualify, secrets.PLATFORM_EVIDENCE_TOKEN)` 这一调用方对；其余秘密/环境规则不放宽。
- `.github/scripts/check-protected-caller-lint.py` 同步检查 `desktop-rehearsal.yml`（行动式 ShellCheck + actionlint），并补充对应负例测试。

## 二、预演绑定与拒绝发布

- `.github/scripts/desktop_build_policy.py`：
  - 新增 `REHEARSAL_CALLER_WORKFLOW_REF` 与 `REHEARSAL_LANES = ("linux", "msi", "dmg")`。
  - `admit_run()` 对调用方与输入做严格互斥校验：发布调用方只接受空输入或 `reuse_run_id`；预演调用方输入必须恰好为 `{"lane": "linux"|"msi"|"dmg"}`；直接构建不允许传入 lane/reuse 值；返回 `purpose`/`lane`。
  - 保留仓库/仓库 ID/受保护 `main`/actor/attempt 等全部既有根守护。
- `.github/release-drafts/release_admission.py`：
  - `require_release_caller()` 只接受 `desktop-release.yml` 或 `desktop-rehearsal.yml` 两者之一，并要求调用方与 `purpose` 一致。
  - `build_release_binding(..., purpose="release"|"rehearsal")`：预演绑定写入 `"purpose": "rehearsal"` 并计入规范绑定摘要；正式发布绑定字节与既有字段完全不变。
  - `admission_record()` 校验原始绑定字节与绑定一致，并在预演绑定下记录 `"purpose": "rehearsal"`；`admission_outputs()` 新增 `purpose`、`artifact_prefix`（`""` 或 `"rehearsal-"`）、`retention_90`（90/3）、`retention_7`（7/3），并校验 `INTCAD_REHEARSAL_LANE` 环境值与事件输入一致。
- 绑定形状校验扩展：`verify_linux_fanout.check_binding`、`make_linux_tarball._validate_binding`、`linux_tarball_workflow._validate_admission` 接受且仅接受可选的 `purpose: "rehearsal"`，并与实际绑定摘要、上下文核对。
- `.github/release-drafts/release_publish.py`：
  - 新增公开接口 `require_publication_binding(binding, *, operation="publication")`，接受发布绑定、拒绝预演绑定；T13 重打包复用同一接口（`operation="repackaging"` 等），已测试。
  - `_trusted_context` 接受发布/预演调用方但记录 `purpose`；`preflight`、`prepare`、`sign`、`publish`、`cleanup` 五个入口均在读取/签名/上传/发布前调用 `_require_release_context` 拒绝预演上下文；`_load_trusted_release` 以当前 `purpose` 重建绑定并调用 `require_publication_binding`；`sign_from_environment` 在读取 minisign key/密码之前先拒绝预演上下文。真实发布 `release-publish.yml` 调用方守护仍只允许 `desktop-release.yml`。

## 三、每条 lane 的作业选择、跳过语义与打包开关

- 测试求值器 `test_desktop_release_caller.evaluate` 补齐 `inputs.lane` 默认空串，并保持对隐式 `success()` 的模拟。
- `desktop-build.yml` 新增 `workflow_call.inputs.lane`（空串为正式发布/直接构建，严格 lane 值由 Python 准入再次校验）：
  - **linux**：`build`、`linux_build_payload`、`agent_linux`、`inputs_linux`、`flatpak_runtime_check`、`inputs_flatpak`、`linux_tar_input`、`linux_tar`、`linux_deb`、`linux_rpm`、`linux_appimage`、`linux_arch`、`linux_flatpak`、`release_stage`，以及控制汇总作业 `rehearsal_evidence`。
  - **msi**：`windows`、`agent_windows`、`agent_windows_smoke`、`inputs_windows`、`windows_msi`、`rehearsal_evidence`。
  - **dmg**：`macos`、`agent_macos`、`agent_macos_smoke`、`inputs_macos`、`macos_dmg`、`rehearsal_evidence`。
  - 三条 lane 都只运行控制作业 `admit`、`release_admission`、`linux_tar_policy`；其余作业显式按 lane 条件跳过（缓存、`reuse_payloads`、`payload_record`、其他平台构建/打包/发布作业均跳过）。
- 沿用 T11b 的 `!cancelled()` 与二选一选择路径：仅在对应 lane 条件、调用方条件、依赖成功条件和 fresh/reuse 二选一同时成立时运行；`test_rehearsal_jobs.py` 用模拟隐式 `success()` 的求值器逐作业验证三条 lane 的运行集合，以及正式发布路径、`reuse_run_id` 复用路径均保持不变，取消时全部依赖作业跳过。
- `payload_record` 与 `reuse_payloads` 额外要求 `inputs.lane == ''` 且仅接受发布调用方，因此预演不会生成或读取复用记录；预演调用方不调用 `release-publish.yml`，不会发布。
- 冷构建：所有缓存恢复/保存作业在预演中跳过；构建控制器仍调用 `release_env()`；`release_admission`/`linux_tar_policy` 使用受保护准入，不读取候选或缓存。
- 打包开关保持 `.github/release-drafts/linux_tarball_policy.json` 的 `"enabled": false` 不变（静态测试断言）；`linux_tarball_workflow.policy_from_environment()` 仅当受保护调用方是 `desktop-rehearsal.yml` 且事件 `lane` 严格有效时，为该次预演返回有效 `enabled=true`；正式发布仍严格读取并服从开关。`_load_policy(require_enabled=True)` 同样只对预演目的放行，不修改策略文件；新增测试证明预演返回 true、发布返回 false、`_load_policy` 对发布仍 `Held`，且磁盘开关仍为 false。

## 四、预演产物命名与保留期

- 产物名与保留期集中在两处辅助实现，不逐个硬编码：
  - Python `.github/release-drafts/release_rehearsal.py`：`artifact_name(name, purpose)`、`artifact_prefix(purpose)`、`retention_days(release_days, purpose)`、`binding_purpose(binding)`、`min_lifetime(purpose)` 等纯函数，并有独立测试。
  - 工作流通过 `release_admission` 作业输出 `artifact_prefix`（`""`/`"rehearsal-"`）、`retention_90`（90/3）、`retention_7`（7/3）和各上传步骤的单一 `format('{0}{1}', needs.release_admission.outputs.artifact_prefix, '<逻辑名>')` 表达式实现；`release_admission` 自己的上传使用 `steps.admission.outputs.artifact_prefix`/`retention_90`。
- 预演绑定下所有上传产物统一命名为 `rehearsal-*`（包括动态平台名的 agent/native 产物、MSI/DMG 预演读回记录、release manifest 等），保留 3 天；汇总产物命名为 `rehearsal-evidence` 并保留 3 天；直接构建原有缓存快照仍保留 1 天，正式发布保持 90/7 天与原有命名。`test_rehearsal_jobs.py` 扫描全部 `upload-artifact` 步骤并断言集中表达式与保留期输出关系。
- 下游 Python 读取侧按绑定/上下文 `purpose` 统一翻译预期产物名：`package_inputs`/`package_inputs_workflow`/`agent_inputs`/`flatpak_inputs_workflow`/`native_package_workflow`/`linux_*`/`release_stage` 均通过 `release_rehearsal.artifact_name` 与实际清单/元数据校验；预演中预演运行记录路径、`summary` 与作业显示名前缀保持与正式发布调用方相同（调用方 `qualify` 的 `name` 与发布调用方一致）。

## 五、预演证据产物 `rehearsal-evidence`

- 新增控制作业 `rehearsal_evidence`（仅 `desktop-rehearsal.yml@main` 第一轮次、`linux_tar_policy` 及该 lane 全部必需作业成功时运行；`ubuntu-22.04`，仅 `actions: read`/`contents: read`，无 environment/secrets/缓存，唯一 `github.token` 只出现在采集步骤 env，脚本在任何工作前从传入环境与进程环境移除该令牌且不派生子进程）。
- 新增 `.github/release-drafts/rehearsal_evidence.py`，CLI 固定错误类别 `Rehearsal evidence refused.` / `Rehearsal evidence failed: unexpected control error.`，严格解析显式 env 整数/仓库/actor/受保护 main/调用方与 lane，不输出 argv/token/路径。
- 汇总字段：
  - `timings`：由控制作业直接读取 GitHub jobs API（`runs/{id}/attempts/1/jobs?per_page=100`），按 API 的 `started_at`/`completed_at` 计算 `durationSeconds`，逐项标记 `source: "jobs_api"`；顶层 `timingSource` 明确说明非自报。测试修改 jobs API 时间验证耗时随之变化。
  - `binding`：下载并校验 `rehearsal-intcad-release-admission`，绑定必须是 `purpose: rehearsal`，记录绑定摘要与产物身份。
  - `linux`：`buildInfo`（来自 package inputs 证据，控制产物，`selfAttested: false`）、`jammyTools`（来自 tar toolchain 证据的 Jammy 工具列表/映像，control）、`tarSmoke`（自述冒烟记录，`selfAttested: true`）、`zsync`（上传 `.zsync` 成员摘要/大小，control）、`flatpakGit`（Flatpak 运行时记录中的 `gitRunsInRuntime`、Git 版本/归档摘要、runtime 身份，control）。
  - `msi`：`buildInfo`、`wix`（`fileCount`/`fileIdCount`/`decompileBytes`/16 MiB `decompileCapBytes`，来自 windows_msi 控制记录）、`dll.imports`（静态 CRT 导入检查 `PASS`，control）、`dll.loaded`（来自 Windows agent smoke 的运行时加载库列表/状态/摘要，`selfAttested: true`，`source: "self-attested smoke record"`）、`readback`。
  - `dmg`：`buildInfo`、`hdiutil`/`codesign`（工具摘要身份）、`sealing`（签名路径/标识与新增 `_CodeSignature` 条目）、`readback`（sealedInventory/包摘要与持久化读回 `PASS`），均标记 control 记录非自述。
  - `releaseListing`：匿名测量公共 `intcad-releases` releases 第 1 页（`per_page=100`，4 MiB 上限）的响应字节数并记录 `pageSize`/`responseLimitBytes`/`measuredResponseBytes`/`truncated:false`；超出上限时固定拒绝而非截断。默认在真实运行使用匿名 `ApiClient`（不带任何 token），测试注入 fake API。
  - 所有产物清单必须全部以 `rehearsal-` 开头，证据写入私有 0600 文件并上传 `rehearsal-evidence`（3 天）。
- 另实现 brief 第三节携带项：`release_publish.py` 新增显式常量 `RELEASES_PAGE_SIZE = 100`、`RELEASES_RESPONSE_LIMIT = 4 * 1024 * 1024`；releases 路由/分页使用常量；`ApiClient.get_json_measured` 返回实测响应字节数；`_list_releases` 记录每页实测大小，超过响应字节上限或达到页数/条数上限时抛出明确类别并声明拒绝截断；preflight 结果与输出记录 `release_listing_pages`/`release_listing_response_bytes` 等实测值。

## 六、剩余寿命阈值（72h / 48h）

- `package_inputs.lifetime_for_purpose(purpose)` / `_sampled_time_for_purpose`：正式发布保持 `72 小时` 不变；仅预演绑定使用 `48 小时`。
- 数值理由：预演产物保留 3 天（72h）。最长预演单 lane 的串行作业超时链远小于 24h，48h 阈值在 3 天保留期内留出 24h 余量，既能保证预演下游消费者开始时产物仍远未过期，又能拒绝已在运行中即将过期的旧产物；正式发布的 72h 阈值不变。
- 预演下相关路径均按 purpose 选择阈值：`release_stage`、`package_inputs_workflow`、`native_package_workflow`、`flatpak_inputs_workflow`、`linux_tarball_workflow`、`linux_tar_formats`；`release_publish` 继续固定 72h（且拒绝预演绑定）。测试覆盖 60h 余量在预演接受、在正式发布拒绝，以及 47/48/71/72h 边界和提交约束。

## 七、`release_stage` 的预演行为

- `release_stage._trusted_context` 接受受保护预演调用方但要求 `lane == "linux"` 并返回 `purpose`；预演下：
  - 仅收集 6 个 Linux 格式（tar.gz、deb、rpm、appimage、arch、flatpak）、4 个 Linux 别名（`intcad-linux-x86_64.{AppImage,deb,rpm,flatpak}`）、`.zsync` 和 Git 源码归档，共 12 个文件；不要求、不暂存 Windows MSI/DMG。
  - 逐包核对 Linux 契约行与摘要，跳过八格式完整 `check_inventory`；两份校验清单按 12 个文件生成并回验。
  - 写出的 `manifest.json` 使用独立 `kind: "intcad-client-release-rehearsal-manifest"`（不是可发布清单），`release_stage._validate_manifest` 按 purpose 校验 12 文件/专用 kind；`release_publish` 既在绑定层拒绝预演绑定，其清单校验也只接受正式 manifest kind/15 文件。
  - 测试证明预演只产出上述 12 文件 + 清单/校验和/说明、不含 `intcad-windows-x64.msi`、清单 kind 为预演专用且被正式校验拒绝、lane 非 linux 被拒绝、60h 产物在预演通过而在正式发布拒绝。

## 八、TDD 红/绿证据与验证命令

所有命令均清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、`SCCACHE_*`，使用 `python3 -B`。

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 辅助/绑定/发布拒绝/证据/工作流测试先写 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_release_rehearsal.py' -v`；`-s .github/scripts -p 'test_rehearsal_policy.py' -v`；`-s .github/release-drafts -p 'test_rehearsal_publication.py' -v`；`-p 'test_rehearsal_evidence.py' -v`；`-s .github/scripts -p 'test_rehearsal_jobs.py'` | FAIL — 分别因 `release_rehearsal`/`rehearsal_evidence` 模块缺失、`build_release_binding` 无 `purpose`、`require_publication_binding`/`_sampled_time_for_purpose` 缺失、`desktop-rehearsal.yml` 缺失、旧工作流无 lane/证据作业等红；日志 `/tmp/opencode/t12a-red-helper.log`、`t12a-red-policy.log`、`t12a-red-pub.log`、`t12a-red-evidence.log`、`t12a-red-jobs.log` |
| 绿 — Jammy 只读离线容器 release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — exit 0，`Ran 1086 tests`，`OK (skipped=18)`；日志 `/tmp/opencode/t12a-jammy-release.log` |
| 绿 — Jammy 哈希锁定 SDK scripts 全套（`INTCAD_REQUIRE_PINNED_SDK=1`） | 同容器 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && INTCAD_REQUIRE_PINNED_SDK=1 exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — exit 0，`Ran 656 tests`，`OK (skipped=4)`；日志 `/tmp/opencode/t12a-jammy-scripts.log` |
| 绿 — 受保护 caller lint | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，`Ran 37 tests OK`，仅接受已知 actionlint 1.7.12 `queue` 诊断，三个工作流均通过；日志 `/tmp/opencode/t12a-lint-final.log` |
| 绿 — 差异检查 | `git diff --check 19822c39..HEAD` | PASS — exit 0，无输出；日志 `/tmp/opencode/t12a-diffcheck.log` |

## 九、owner 在 1 月份运行每条预演的步骤与预计耗时

前置（按设计 §10 顺序，均未由本任务执行）：
1. 等待 1 月配额重置；确认平台资格刷新、候选 pin、`enabled` 合并等 owner actions 已完成（本任务的预演不依赖、也不修改 `linux_tarball_policy.json` 的 `enabled: false`；预演中打包仅对预演自身生效）。
2. 将本分支经审查合并到受保护 `main`；确认仓库已存在 `PLATFORM_EVIDENCE_TOKEN` secret（唯一允许传入预演的 secret），不需要也不应创建预演环境。
3. 在客户端仓库 Actions 页面或用 `gh`（已登录 owner 账号）手动运行一次单 lane；每条 lane 先单独运行一次：

```sh
# linux（先跑，成本最低）
gh workflow run desktop-rehearsal.yml --ref main -f lane=linux
# msi
gh workflow run desktop-rehearsal.yml --ref main -f lane=msi
# dmg（成本最高，最后跑）
gh workflow run desktop-rehearsal.yml --ref main -f lane=dmg
```

如不用 CLI：GitHub → Actions → `Protected Client single-platform rehearsal` → `Run workflow` → Branch 选 `main` → `lane` 选择 `linux` / `msi` / `dmg`。

运行后确认：
- run 从受保护 `main` 的第一轮次启动，且只执行对应 lane 表中的作业，其他作业为 skipped；没有 `publish`、`release-publish.yml` 调用，也没有 `payload_record`/`reuse_payloads`。
- 所有产物名均以 `rehearsal-` 开头并保留 3 天；下载 `rehearsal-evidence`：

```sh
gh run list --workflow desktop-rehearsal.yml --limit 1
gh run watch <run-id>
gh run download <run-id> -n rehearsal-evidence -D /tmp/rehearsal-<lane>
python3 -m json.tool /tmp/rehearsal-<lane>/rehearsal-evidence.json
```

- 在证据 JSON 中核对：`binding.purpose == "rehearsal"`；`timings` 全部 `source == "jobs_api"`；`releaseListing.measuredResponseBytes <= responseLimitBytes` 且 `truncated == false`；
  - `linux`：`buildInfo.status == "PASS"`、`jammyTools.tools` 含 Jammy 工具、`tarSmoke.selfAttested == true`、`zsync`、`flatpakGit.gitRunsInRuntime == "PASS"`；
  - `msi`：`buildInfo/wix.readback`、`wix.decompileBytes <= 16 MiB`、`dll.imports.status == "PASS"`、`dll.loaded.selfAttested == true`；
  - `dmg`：`hdiutil`/`codesign` 摘要、`sealing.signed`、`readback.mountedReadback == "PASS"`。
- 预演完成后不需要清理（产物 3 天自动过期）；不要用这些产物发布或签名。

预计耗时（设计 §8 推断成本，按 Linux-equivalent 分钟计数；Windows 2×、macOS 10×）：
- `linux`：约 **200** Linux-equivalent 分钟；冷构建约 60 分钟级，加 Linux 打包/冒烟/证据，墙钟通常约 1–3 小时（受 runner 排队与冷构建影响；作业超时链上界远大于典型值）。
- `msi`：约 **320** Linux-equivalent 分钟；墙钟主要受 Windows 冷构建（设计估计约 100 分钟）+ MSI 打包/证据影响，通常约 2–3 小时。
- `dmg`：约 **1,220** Linux-equivalent 分钟（macOS 分钟按 10× 计费，是本任务最贵 lane）；墙钟主要受 macOS 冷构建（设计估计约 70 分钟）+ DMG 封装/读回影响，通常约 1–2 小时。

## 十、范围与限制

1. 全部测试为离线静态/内存 fake API/合成 fixture；未运行任何 GitHub Actions、未访问真实 GitHub API、未读取 secret、未实际执行 Windows WiX / macOS hdiutil / codesign / Flatpak runtime，也未在真实托管 runner 上验证 jobs API 时间字段、artifact ZIP 布局或 3 天保留期行为；这些由 1 月份 owner 预演实测确认。
2. 未实现 T12b（`verify-release-secrets.yml` 草稿预演）；未实现 T13（仅留下 `require_publication_binding` 接口与测试）。
3. 预演证据默认在真实作业中以匿名公共 `intcad-releases` API 测量 release listing 第 1 页响应大小；本地离线测试通过注入 fake API 覆盖成功和超限拒绝分支。
4. 打包策略文件 `linux_tarball_policy.json` 保持 `enabled: false`；正式发布开关未启用、未修改；所有本地修改仅在 `release/rehearsal` 分支本地提交。

## 第 1 轮修复（基线 `a3cf6f55333857350dc8729f42d89bc10a45d932`）

**状态：** DONE（7 项审查问题与附加项全部修复；测试先红后绿；每项一个本地具名提交；未委派、未推送、未建 PR、未访问云端、未读取 secret、未启用正式打包或发布；12b 未做）。
**分支：** `release/rehearsal`，工作区 `/home/hyjing/Code/intgral/.worktrees/client-204-t12-rehearsal`，提交后工作区干净。
**最终 HEAD：** `5735ad751df3454f7554c59937fd193d50691cc1`

| 顺序 | 项 | 提交 |
|---|---|---|
| 1 | P1-3 Windows 不兼容写入 | `b789d4e9` Write native rehearsal records only for rehearsals, portably |
| 2 | P1-1 agent 产物名 | `cf5c1e0f` Check agent artifact names by the validated binding purpose |
| 3 | P1-2 DMG lane 上下文 | `7d61e917` Carry the rehearsal lane in the caller context and check it symmetrically |
| 4 | P2-4 Flatpak 自述标签 | `fc744899` Label the Flatpak Git runtime result self-attested; add the control archive digest |
| 5 | P2-5 MSI DLL 来源与实测 | `69f273f8` Record the MSI runtime from the tool lock and its measured placement |
| 6 | P2-6 冷耗时完整性 | `85b341da` Require complete cold timings for every job of the rehearsal lane |
| 7 | P2-7 4 MiB 超限类别 | `385f3306` Give an over-cap releases listing its own fixed category |
| 8 | 附加：局部启用处核对 admission purpose | `5735ad75` Require the admitted rehearsal purpose where a rehearsal enables packaging |

日志目录（本机、已被 `.superpowers/sdd/.gitignore` 忽略）：`.superpowers/sdd/design-release-run/logs-t12a-r1/`；容器全套日志另存 `jammy-5735ad75.log`。所有本机命令先清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER` 与全部 `SCCACHE_*`，使用 `python3 -B`。

### P1-3 Windows 不兼容写入（`b789d4e9`）

- `linux_tarball_workflow._write_private`：`os.open(O_WRONLY|O_CREAT|O_EXCL|O_BINARY?)` 独占创建；仅当 `os.name == "posix"` 且 `os.fchmod` 存在时再设 0600；创建后异常时关闭描述符。Windows 上不依赖 `fchmod`，`O_BINARY` 避免 CRT 文本模式改写字节。所有调用方（含 MSI/DMG 记录）自动受益。
- `native_package_workflow`：MSI `stage` 与 DMG `_finish_dmg_stage` 只在**已验证 binding 为预演**时写 `msi-readback.json`/`dmg-readback.json` 并输出 `readback_record`；正式发布不生成任何额外文件或输出（工作流上传步骤本就 `if: inputs.lane != ''`）。
- `release_rehearsal.rehearsal_lane_from_environ`：读取事件文件加 `O_BINARY`（预演 MSI 在 Windows 上读它）。
- 全仓排查（Windows 作业路径：`windows`、`agent_windows_smoke`、`windows_msi`）：
  - `windows_msi` 路径上唯一的 POSIX-only 调用就是上面的 `_write_private → os.fchmod`，已修复；`_regular`/`_file_digest` 等读取已用 `getattr(os, "O_NOFOLLOW"/"O_BINARY", 0)`。
  - `agent_tree.py fetch/smoke`（Windows smoke）无 `fchmod/fchown/getuid`。
  - `desktop_build_native.py` 无此类调用；`desktop_build_cache.py:600` 已有 `if os.name == "posix"` 保护。
  - 其余 `fchmod/getuid/fcntl/pwd/killpg/select` 用法（`rehearsal_evidence`、`release_publish`、`release_admission`、`package_inputs_workflow._copy_checked`、`linux_tar_smoke_*`、缓存/沙箱脚本）只在 ubuntu 作业运行。
  - 观察（未改，超出本轮范围）：`desktop_build_cache.py:597` 在 Windows 直接 dispatch 的缓存恢复中以 `os.open` 写 `sccache.exe` 时没有 `O_BINARY`，Windows CRT 可能做换行转换；该路径只在直接 dispatch 且 fail-soft，预演/正式发布均跳过。建议另开问题核实。
- 测试：`test_package_assemble_native.NativeRecordPortabilityTests`（删除 `os.fchmod` 模拟 Windows：独占创建、拒绝已存在文件与符号链接、POSIX 仍调用 fchmod；正式 MSI/DMG stage 不生成记录且无 fchmod 可完成）；预演 MSI/DMG stage 在无 fchmod 下写出记录的端到端用例放在 P1-1 提交（需正确的预演装配链），见下。
- 红：`python3 -B -m unittest discover -s .github/release-drafts -p test_package_assemble_native.py -k NativeRecordPortabilityTests` → `Ran 3, FAILED (errors=4)`（`module 'os' has no attribute 'fchmod'`，含正式 MSI 与 DMG）；日志 `r1-p13-red.log`。
- 绿：同文件全套 `Ran 23, OK`（`r1-p13-green.log`）。

### P1-1 三个 lane 的 agent 装配（`cf5c1e0f`）

- `package_assemble._prepare_agent`：按已验证 binding 的 purpose（`_purpose(context)`，要求等于 lane 记录的 `shared.purpose`）调用集中命名函数 `release_rehearsal.artifact_name` 计算 `intcad-agent-tree-*`/`intcad-agent-smoke-*` 的实际上传名；`_linux_facts` 改用同一 helper。`_context` 新增 lane purpose 与 binding purpose 一致性拒绝。
- 测试夹具：`test_package_inputs.ReleaseFixture` 新增 `PURPOSE` 开关（预演：binding/admission 带 purpose、run path 为 `desktop-rehearsal.yml`、所有上传记录名加 `rehearsal-`；`load_inputs` 传 purpose）。由此预演 run 从自身 artifact listing 经真实 `load_inputs` + `load_agent_inputs` 到装配。
- 新增 `test_package_assemble_same_run.RehearsalSameRunAssemblyTests`：三条 lane 正例（tar/MSI/DMG 装配，releasePlatform 证据全部 pin 名以 `rehearsal-` 开头）；预演 binding 下的正式名被拒；lane purpose 与 binding 不符被拒；预演 MSI/DMG stage 在删除 `os.fchmod` 时写出记录（P1-3 补充）。`SameRunRefusalTests` 新增正式 binding 下的预演名被拒。
- 全仓排查固定前缀校验：逐个核对 `desktop-build.yml` 全部 28 个带前缀上传名的消费端。其余读取均经 `linux_tarball_workflow._artifact_record(same_run=context)`、`package_inputs._single_artifact/_located_artifact(purpose)`、`release_stage._located_artifact(purpose)` 或 `rehearsal_evidence._locate` 按 purpose 翻译（含 `agent_tree.fetch_handoff`、MSI/DMG readback 的 `intcad-private-*`、Linux 格式 readback、Flatpak runtime/inputs、payload/receipt）；pins 内 `artifactName` 为逻辑名、ArtifactPin 为实际名，两者一致使用。只有 `package_assemble` 在装载后用固定前缀比较实际 pin 名，已修复。
- 红：`-p test_package_assemble_same_run.py -k Rehearsal -k rehearsal_agent_names` → `Ran 5, FAILED (failures=2, errors=4)`（`agent tree artifact pin names another lane`）；`r1-p11-red.log`。
- 绿：同命令 `Ran 5, OK`（`r1-p11-green-focused.log`）；受影响全套 same_run 18、assemble 26、native 23、package_inputs 70、agent_inputs 21、payload_reuse 45、package_inputs_workflow 49、flatpak 19、fanout 20 全部 OK（`r1-p11-*.log`）。

### P1-2 DMG 预演 prepare 的 lane（`7d61e917`）

- `linux_tarball_workflow._current_context` 将严格校验过的 `lane`（正式发布为 `None`）放入 context。
- `native_package_workflow._require_lane(kind, context)`：预演要求 `lane == kind`，正式发布要求无 lane；MSI 与 DMG 在 `prepare`、`stage`、`readback` 三个阶段对称地在任何读写之前检查（DMG 不再先 `mkdir` 再检查）。DMG `stage` 新增与 MSI 相同的 binding purpose 对 caller purpose 检查（`_require_binding_purpose`）。
- 测试：`test_package_inputs_workflow.RehearsalNativePrepareTests`（夹具 `PURPOSE="rehearsal"`、真实预演 caller ref 与事件文件、磁盘开关 `enabled:false`）经 `native_package_workflow.main()` → 真实 `_current_context()` → prepare，MSI 与 DMG 均成功并输出 approval；事件 lane 为其他 lane（含 `linux`）时 prepare/stage/readback 全部拒绝，直接调用三阶段在创建 reader/工作目录前以 lane 原因拒绝。`NativeRecordPortabilityTests` 新增 caller purpose 与 binding 不符时 MSI、DMG stage 均拒绝。
- 红：`-p test_package_inputs_workflow.py -k RehearsalNativePrepareTests` → `Ran 2, FAILED (errors=6)`（`KeyError: 'lane'`）；`-p test_package_assemble_native.py -k caller_purpose` → `FAILED (failures=1)`（DMG 未检查 purpose）；`r1-p12-red-*.log`。
- 绿：分别 `Ran 2, OK`、`Ran 24, OK`；linux_tarball_workflow 50、fanout_consumers 29、deb_producer 6、agent_tree 51、flatpak 19、release_stage 25、release_stage_rehearsal 3、same_run 18、native_readback 48、zsync 15 全部 OK（`r1-p12-*.log`）。

### P2-4 Flatpak 自述记录（`fc744899`）

- `rehearsal_evidence`：`linux.flatpakGit`（Git 在运行时运行、版本、自述归档摘要/大小、runtime）改为 `selfAttested: true`、`source: "self-attested Flatpak runtime record"`。
- 新增 `linux.flatpakGitArchive`（控制证据）：证据作业自己读取上传的 `extra.tar` 并计算 SHA-256/字节数，要求等于自述记录；再读取控制作业 `inputs_flatpak` 上传 `rehearsal-intcad-package-inputs-flatpak` 中的 `evidence-flatpak-runtimeAbi.json`，要求其 `bindingSha256` 为本 binding、`checks.gitRunsInRuntime == PASS`、`measured.gitVersion` 一致且 `measured.gitArchiveSha256` 等于实测摘要（该作业已用 `flatpak_git.read_git_archive` 复测过同一归档）。成员上限改取 `flatpak_inputs_workflow` 的常量。
- 测试：正例断言两项标签与数值；记录摘要/大小不符、控制证据摘要/binding/检查不符、缺少 Flatpak inputs 上传均拒绝。夹具 artifact ID 改为单调分配（原按数量分配在替换后会撞 ID）。
- 红：`-p test_rehearsal_evidence.py` → `Ran 11, FAILED (failures=7)`；`r1-p24-red.log`。绿：`Ran 11, OK`；`r1-p24-green.log`。

### P2-5 MSI DLL 来源与独立测量（`69f273f8`）

- 按设计 §5 现行方案（不恢复 `vc_runtime` 作业）：MSI `stage` 仅在预演 binding 下调用 `_msi_runtime_evidence(root, approval, tool_lock)`。工具锁从受信 control 检出按 `workflow_sha` 校验后读取（`_trusted_tool_lock`，与 prepare 相同）。读取暂存树中已获批准的 `mastra-agent/vc-runtime-receipt.json`（摘要/大小须与 approval 一致），对每个运行时文件从工具锁取版本、长度、SHA-256、来源 VSIX（包名、URL、包摘要、包长度、成员路径），无任何写死数值；对每个部署位置要求是 approval 成员且有 WiX File ID，实测暂存字节等于锁中 pin，并列出同目录的 `.node` 原生模块（libsql、ast-grep），没有则拒绝。
- 记录字段：`staticCrt` 更名为 `desktopStaticCrt: {status, executables: [intcad-cli.exe, intcad.exe]}`（它是桌面可执行文件不导入 VC 运行时的检查，不是 DLL 导出）；新增 `vcRuntime: {receiptSha256, files[{name, version, productVersion, sha256, bytes, source{package,url,packageSha256,packageBytes,member}, deployments[{path, fileId, besideNativeModules, measured, result: MATCH}]}]}`。
- `rehearsal_evidence`：严格校验上述结构；输出 `msi.dll.desktopStaticCrt`、`msi.dll.runtime`（控制证据）与 `msi.dll.loaded`（保持 `selfAttested: true`），并要求自述加载路径与摘要都落在控制侧实测的部署中（`matchesControlDeployments: MATCH`），否则拒绝。旧 `staticCrt` 字段被拒。
- 夹具：共享的 Windows agent 树夹具补上 ast-grep 原生模块（真实包也带 `.node`，原夹具只有 DLL）。
- 红：`-p test_package_assemble_native.py -k MsiRuntimeEvidenceTests` → `FAILED (errors=2)`；`-p test_package_assemble_same_run.py -k record_without_fchmod` → `FAILED (failures=1)`（仍有 `staticCrt`）；`-p test_rehearsal_evidence.py` → `FAILED (failures=1, errors=1)`；`r1-p25-red-*.log`。
- 绿：native `Ran 26, OK`；same_run `Ran 18, OK`（`r1-p25-test_package_assemble_same_run.py.log`；中间一次 `r1-p25-green-same-run.log` 失败即暴露夹具缺 ast-grep 模块）；evidence `Ran 12, OK`；agent_tree 51、agent_inputs 21、package_inputs_workflow 51、payload_reuse 45、flatpak 19、package_tools 61、payload_record 18 全部 OK。

### P2-6 冷耗时（`85b341da`）

- `rehearsal_evidence.CONTROL_JOBS/LANE_JOBS/SUMMARY_JOB/required_jobs(lane)`：每条 lane 的必要作业显示名（`admit`、admission、packaging switch 加 §8 lane 作业）。`_timings(..., lane)` 要求每个必要作业在本 run 第 1 次尝试中唯一出现（`run_id`/`run_attempt` 严格整数）、`completed`+`success`、`started_at`/`completed_at` 完整且不倒序；显示名不得重复；只有 skipped 作业与当前汇总作业可无耗时；其他实际运行的作业一律拒绝（防止别的 lane 冒充）。输出新增 `requiredJobs` 与每行 `required`。
- `scripts/test_rehearsal_jobs.RehearsalEvidenceJobNameTests`：用工作流读取器把这些显示名与 `desktop-build.yml` 中三条 lane 的作业 `name`（及缺省时的 job id）逐一核对，并核对调用方 `qualify` 显示名等于 `CALLER_PREFIX`；人为改一个名称时该测试失败（已在本机验证）。
- 测试夹具按 lane 生成 jobs（补齐 macOS 构建等全部必要作业、其他 lane 为 skipped、汇总作业 in_progress）。反例 ×3 lane：空列表、缺构建/lane/控制作业、重复显示名、failure、cancelled、skipped、仍在运行、缺开始/结束时间、结束早于开始、其他 run、第 2 次尝试、float/bool/字符串 ID、其他 lane 运行、计数不符。
- 红：`-p test_rehearsal_evidence.py` → `Ran 13, FAILED (failures=51, errors=1)`；`r1-p26-red.log`。绿：`Ran 13, OK`；scripts `test_rehearsal_jobs.py` `Ran 13, OK`。

### P2-7 releases 列表超限类别（`385f3306`）

- `release_publish`：传输层与 `ApiClient` 超出字节上限时抛类型化 `ResponseTooLarge(Refused)`（消息不变）；`_list_releases` 将响应超 4 MiB、页数上限、条目上限统一转为 `ReleaseListingOverCap`，其消息为固定常量 `RELEASE_LISTING_REFUSED`（"Release listing refused: the intcad-releases release listing exceeds its fixed response, page or entry cap; refusing to truncate."，不含路由、令牌或响应内容）。不再按错误字符串 `"byte limit"` 匹配。
- CLI：`release_publish` 各阶段与 `rehearsal_evidence collect` 遇到该类别时打印同一常量并返回 1；其他拒绝仍打印各自的固定消息。
- 测试：客户端超限得到类型化错误；列表超限/满页为固定类别，其他拒绝不是该类别；`release_publish main` 的 preflight/publish 输出精确等于常量且不含令牌、`per_page`、URL、`byte limit`；其他拒绝仍为 `PREFLIGHT_REFUSED`；`rehearsal_evidence main` 输出常量。
- 红：`test_rehearsal_publication.py` `FAILED (errors=4)`、`test_rehearsal_evidence.py` `FAILED (errors=2)`；绿：分别 `Ran 9, OK`、`Ran 14, OK`，`test_release_publish.py` `Ran 50, OK (skipped=1)`。

### 附加：局部启用打包处核对 admission purpose（`5735ad75`）

- `linux_tarball_workflow._caller_and_admitted_purpose`：`RELEASE_PURPOSE`（= `needs.release_admission.outputs.purpose`，由已准入 binding 派生）若存在必须等于 caller purpose。`policy_from_environment` 只有在 caller 为预演且 `RELEASE_PURPOSE == "rehearsal"` 时才对本次预演输出 `enabled=true`；`_load_policy(require_enabled=True)` 对预演 caller 同样要求 `RELEASE_PURPOSE == "rehearsal"`，正式发布仍严格服从磁盘开关。正式发布在值缺失或为 `release` 时行为不变。
- 工作流：`linux_tar_policy` 的 policy 步骤、`linux_tar_input`/`linux_deb`/`linux_rpm`/`linux_appimage` 作业级 env、fan-out 共享 env 锚点（`linux_tar`/`linux_arch`/`linux_flatpak`）、`windows_msi`/`macos_dmg` 作业 env 新增 `RELEASE_PURPOSE`。仅增 env 行，无 `if:`、secret、environment、令牌改动。
- 测试：缺失/`release`/空串/大小写/前导空格/换行值在预演下 policy 与 lane 步骤均拒绝且不写输出；正式 caller 携带 `rehearsal` 在开关开/关下均拒绝，`release` 时输出与开关一致；`native_package_workflow.main` 缺失或 `release` 时三阶段均拒绝；工作流测试核对 policy 步骤与 8 个打包作业的 env 及调用局部启用代码的步骤只出现在这些作业中。磁盘开关仍为 `enabled: false`。
- 红：`test_release_rehearsal.py` `FAILED (failures=14)`、`test_rehearsal_jobs.py -k AdmittedPurposeTests` `FAILED (failures=1)`、`test_package_inputs_workflow.py -k RehearsalNativePrepareTests` `FAILED (failures=4)`；绿：`Ran 13, OK`、`Ran 14, OK`、`Ran 52, OK (skipped=4)`。

### 保持项核对

- 正式发布、`reuse_run_id` 复用与直接 dispatch 的门禁：所有 `if:` 未改；模拟隐式 `success()` 的求值器测试（`test_desktop_release_caller`、`test_rehearsal_jobs`、`test_payload_reuse_jobs` 等）在两套全量中通过。
- `linux_tarball_policy.json` 仍为 `"enabled": false`；无新 secret/environment；令牌仍只在下载步骤并在子进程前移除（未改动令牌路径）；新错误均为固定类别；新增 ID 校验均严格 `type(...) is int`；新增环境输入均显式（`RELEASE_PURPOSE`）。

### 验证（提交树 `5735ad75`，本机 Linux 主机）

| 检查 | 命令 | 结果 |
|---|---|---|
| Jammy 只读离线容器两套全量 | `docker run --rm --network none --read-only --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work --entrypoint /bin/sh intcad-t1-jammy-venv:local -ec '…（任务给定命令原文）…'` | PASS — exit 0；release-drafts `Ran 1107 tests`, `OK (skipped=18)`；scripts（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）`Ran 658 tests`, `OK (skipped=4)`；`jammy-5735ad75.log` |
| 本机两套全量（参考） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`；`-s .github/scripts` | PASS — `Ran 1107, OK (skipped=40)`；`Ran 658, OK (skipped=11)` |
| 受保护 caller lint | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，`Ran 37 tests OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；`r1-lint-5735ad75.log` |
| 差异检查 | `git diff --check 19822c39..HEAD` | PASS — exit 0，无输出 |

测试数：release-drafts 1086 → 1107（+21），scripts 656 → 658（+2）。

### 仍有限制

1. 全部为离线 fake/合成夹具；未在真实 Windows/macOS runner 上运行 MSI/DMG stage，Windows 无 `fchmod` 由删除属性模拟；Authenticode 签名仍只能在 Windows 上核验（沿用 `package_tools` 既有说明，证据只证明字节等于锁中已审查记录）。
2. Linux 各打包步骤未新增"预演 lane 必须为 linux"的显式检查（工作流按 lane 门禁、inputs/flatpak 已检查 lane）；本轮按要求只对 MSI/DMG 做对称检查。
3. `desktop_build_cache.py` Windows 缓存恢复写入缺 `O_BINARY` 的观察见 P1-3，未改。
4. owner 1 月核对清单相应更新：`linux.flatpakGit.selfAttested == true` 且 `linux.flatpakGitArchive.selfAttested == false`；`msi.dll.desktopStaticCrt.status == "PASS"`、`msi.dll.runtime.files[*].deployments[*].result == "MATCH"`、`msi.dll.loaded.selfAttested == true`；`requiredJobs` 每项在 `timings` 中有 `durationSeconds`；遇到 `Release listing refused: …` 表示 releases 列表超限，需先处理再重跑。
