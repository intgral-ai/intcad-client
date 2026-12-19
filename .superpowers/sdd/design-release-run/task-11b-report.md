# Task 11b 报告 — `reuse_run_id` 受保护的 payload 复用

**状态：** DONE（本地实现、测试、提交完成；未推送、未建 PR、未运行云端任务、未访问 secret、未启用打包/发布、未委派）。
**分支：** `release/release-publish`
**基线：** `acf30b5340be87f79a6070bfa89fe0ace667cdeb`（T11a 已审查通过）
**本地提交：** `98cb8ba03684a91cf6b08b226ae3738bcbf352a0` — `Add guarded reuse_run_id payload reuse for release runs`

## 一、入口与跳过条件

- `.github/workflows/desktop-release.yml` 的 `workflow_dispatch` 只新增可选输入 `reuse_run_id`（`type: string`、`required: false`、`default: ''`），并在 `qualify` 调用 `desktop-build.yml` 时显式转发 `with: reuse_run_id: ${{ inputs.reuse_run_id }}`；没有新增 secret、environment、`secrets: inherit` 或写权限。
- `desktop-build.yml` 的 `workflow_call` 声明同名可选输入。`desktop_build_policy.admit_run` 仅允许该输入键（空串或严格十进制正整数 `[1-9][0-9]{0,19}`），其他输入键/非法值仍按拒绝处理。
- 设置 `reuse_run_id` 时：
  - `build`、`windows`、`macos` 通过共享 `&build_gate` 的 `inputs.reuse_run_id == ''` 跳过；
  - `linux_build_payload` 跳过（fresh-only 校验作业）；
  - 六个 `cache_restore_*` / `cache_save_*` 作业显式加 `inputs.reuse_run_id == ''` 跳过（原本也仅直接 dispatch 运行）。
- 新增控制专用作业 `reuse_payloads`（Jammy，`actions: read` + `contents: read`，无 environment/secrets/OIDC/cache，无 `uses` 动作；仅 `assemble` 步骤携带 `github.token`，`run:` 无表达式插值）：在 `inputs.reuse_run_id != ''` 且受保护 release caller、attempt 1、`admit`/`release_admission`/已启用 `linux_tar_policy` 成功后运行 `control/.github/release-drafts/payload_reuse.py`。它解析此前 run 并测量记录与三个 lane，输出带前缀的 `build_*`、`linux_*`、`windows_*`、`macos_*` 及 reuse record pin 输出。
- 下游 `inputs_*`、`payload_record`、`flatpak_runtime_check`、`inputs_flatpak`、`linux_tar_input/deb/rpm/appimage`、`windows_msi`、`macos_dmg` 增加 `reuse_payloads` 依赖，并在 fresh 作业与复用输出之间按 `needs.X.result == 'success' || needs.reuse_payloads.result == 'success'` 和输出回退选择；`linux_arch`/`linux_flatpak` 只消费 `linux_tar_input`/`inputs_*`，不增加额外依赖。无 reuse 时 fresh 路径保持原行为。

## 二、复用准入规则

新增 `.github/release-drafts/payload_reuse.py`，并在 `package_inputs.load_inputs(..., reuse=..., candidate=...)` 中接入：

1. **先前 run 身份**：`reuse_run_id` 必须是严格正整数且不同于当前 run；先前 run 必须通过 `_validate_run_identity`（`desktop-release.yml`、`desktop-release.yml@refs/heads/main` 调用、workflow_dispatch、`head_branch == main`、attempt 1、固定仓库/actor 61653609、引用 `desktop-build.yml@main` 同 SHA）。先前 jobs 列表中 `payload_record` 显示名必须唯一、completed/success、同 run/attempt 1/head_sha。
2. **记录定位与下载**：`reuse_payloads` 仅在受保护控制作业内按先前 run artifact listing 中唯一精确名称 `intcad-payload-record` 定位记录；随后所有消费端只接受精确记录 ID / 外层上传摘要 / 成员 `recordSha256` pin，按 ID 下载并校验，不按 payload/receipt 名称选择。记录必须是单成员 `payload-record.json` 的常规 ZIP、成员摘要匹配、规范 compact JSON + 换行、完整 T7.4d schema。
3. **身份匹配**：记录可复用身份必须等于新 admission 与当前控制的 `release_env()`：version、source revision/tree/`Cargo.lock` 摘要、Engine 仓库/revision、精确 `sourceDateEpoch`、`environmentSha256`/`accountConfigSha256`、完整 `buildToolchain`（Rust 版本、三平台 target 与 rustflags，含 Windows 静态 CRT）。打包工具锁允许变化：记录与新 run record 分别记录原/新 `toolLockSha256`；新 record 的 `reusable.packagingTools.toolLockSha256` 为当前工具锁。
4. **新 run 新 binding**：当前 run 仍必须 in-progress、attempt 1、admission/approval/control 一致；新 binding 摘要必须不同于先前记录 `provenance.bindingSha256`，新 admission artifact ID 必须与记录原始 pins 独立；不把旧 provenance 当作新准入。
5. **最小有效期与未过期**：记录外层 artifact、所有三条 lane 的 payload/receipt 元数据均要求 `expired == false` 且剩余有效期不少于 `MIN_LIFETIME`（72h），并逐一验证 by-ID 元数据的 ID/名称/摘要/大小/run/branch/head_sha。
6. **独立重测**：`load_inputs` 复用路径按记录中的精确 payload/receipt ID+摘要从先前 run 重新下载并测量：
   - Linux 重新验证生产者 receipt、inventory、archive、ELF64 x86_64 entry/architecture、GUI ELF build-info（按新 admission 的预期重查），并将实测 facts/build-info 与记录 lane row 逐项比较；返回的 facts 使用新 run/attempt/workflow 身份、保留原 artifactId/digest。
   - MSI/DMG 重新验证 native receipt、payload staging、PE32+ AMD64 静态 CRT / Mach-O ARM64 格式、GUI build-info（按新 admission 重查），比较记录 facts/build-info 与 receipt 二进制 pins。
   - 每个 lane 的 `reuse` 记录完整来源 run ID、workflow SHA、原打包工具锁、记录 pin 与全部 originalPins（原 admission、三 lane payload/receipt、原 inputs 上传）。
7. **新 run 记录/pins**：`package_inputs_workflow` 的 handoff/pins 与 `payload_record_workflow` 生成的新 record 新增可选 `reuse` 字段（无 reuse 时不出现，既有字节/结构路径不变），记录 sourceRunId、workflowSha、原打包工具锁、record pin、所有原始 pins；Flatpak handoff/pins 也携带并核验同一 reuse provenance。新 record 校验 reuse pins 与新 admission/新 inputs 上传 artifact ID/摘要独立。
8. **跨 run Actions 读路由限定**：`package_inputs.GitHubReader` 与 `native_package_workflow.Reader` 的 run metadata/jobs/artifact-listing 路由默认关闭，只允许精确配置的 current run 与精确 `reuse_run_id`；`linux_build_payload_github.make_reader` 在启用 run listing 时必须显式给出 current/reuse run ID，且只接受精确 allowlist。按 ID 的 artifact metadata/ZIP 路由保持不变。仅精确复用 run 可通过 `same_run`/`reuse` 上下文下载先前 payload，其他跨 run 元数据仍被拒绝。
9. **凭据边界**：新增入口模块 CLI 固定错误类别 `Payload reuse refused: invalid or mismatched release inputs.` / `Payload reuse failed: unexpected control error.`，不打印参数/路径/token；token 仅从环境读取并在任何 Git 子进程前移除；未新增 secret/environment。

## 三、数据流

```
desktop-release.yml (inputs.reuse_run_id)
  -> desktop-build.yml: reuse_payloads (current admission + prior run/record verification)
       -> payload_reuse.py: resolve prior run -> unique record -> verify identity/expiry
       -> load_inputs(reuse=record pin) for linux/msi/dmg -> measured facts/build-info
       -> outputs: reuse_run_id/workflow_sha/record pin + build_*/linux_*/windows_*/macos_*
  -> build/windows/macos skipped; agents run fresh
  -> inputs_linux/windows/macos: load_inputs reuse -> new input approvals -> new pins (with reuse + originalPins)
  -> payload_record: load_inputs reuse -> new record (new provenance/binding/toolLock + reuse)
  -> packaging lanes rebuilt from new inputs/pins; payload bytes downloaded by original ID/digest
  -> release_stage unchanged (new-run package artifacts)
```

## 四、TDD 红/绿证据

所有 Python 命令均使用 `python3 -B` 并清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、`SCCACHE_*`。

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 新增复用测试先写、实现前 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_payload_reuse.py'` | FAIL — `ModuleNotFoundError: No module named 'payload_reuse'`，1 error；日志 `/tmp/opencode/t11b-red-reuse.log` |
| 红 — 过程中各类拒绝先于实现 | 后续逐项新增/调整用例在实现前后运行 | red 阶段覆盖 prior run 身份、payload_record 失败/缺失、记录/产物摘要、过期、损坏记录、名称替换、新 run attempt 2、同 binding 等 |
| 绿 — 复用聚焦测试 | 同上 `-p 'test_payload_reuse.py'` | PASS — `Ran 38 tests OK`；日志 `/tmp/opencode/t11b-focused-green.log` |
| 绿 — 复用工作流静态测试 | `python3 -B -m unittest discover -s .github/scripts -p 'test_payload_reuse_jobs.py'` | PASS — `Ran 10 tests OK`；日志 `/tmp/opencode/t11b-focused-jobs-green.log` |
| 绿 — Jammy 只读离线容器 release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 1045 tests`, `OK (skipped=18)`；日志 `/tmp/opencode/t11b-jammy-release2.log` |
| 绿 — Jammy 哈希锁定 SDK scripts 全套 | 同容器 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 633 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t11b-jammy-scripts2.log` |
| 绿 — 受保护 caller lint（ShellCheck） | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，37 tests OK，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t11b-lint2.log` |
| 绿 — 差异检查 | `git diff --check acf30b53..HEAD` | PASS — exit 0，无输出；日志 `/tmp/opencode/t11b-diffcheck.log` |

### 新增/覆盖的拒绝测试要点

`test_payload_reuse.py`（38 项）覆盖：正常 Linux/MSI/DMG 复用；`reuse_payloads` 输出生成；resolve/verify 一致；package_inputs_workflow handoff/pins 记录 reuse 与 originalPins；payload_record 记录复用来源与原 pins；打包工具锁变化允许并被记录；先前 workflow path 错误、非 main、attempt 2、不同 actor、`payload_record` 失败/缺失、workflow SHA 错；source/lock/toolchain/release_env 摘要不匹配；同 binding；当前 run attempt 2；当前 run 即 reuse run；记录成员/外层摘要篡改、记录成员字节篡改、记录缺失、payload/receipt 摘要篡改、记录/产物摘要 pin 篡改；记录/payload/receipt 过期或有效期不足；payload 与 record artifact 名称替换；reuse originalPins 篡改；严格 `reuse_run_id` 解析；环境 locator 全有或全无及类型；GitHubReader/native Reader 路由默认关闭与精确 run scope；CLI 固定错误类别。

`test_payload_reuse_jobs.py`（10 项）覆盖：caller 输入转发；workflow_call 输入契约；build/windows/macos/linux_build_payload/cache 作业在 reuse 时跳过；`reuse_payloads` 隔离/权限/执行入口/输出完整性与引用闭环；inputs/payload_record/flatpak 作业固定 reuse 环境变量与依赖；复用与无复用两条 gate 路径；package lane gate 复用/fresh 路径；无新增 secret/environment/cache；策略只接受可选严格 reuse 输入；运行期 schema/route 合同。

## 五、范围与限制

1. 所有测试使用内存 fake reader 与离线合成 fixture，未访问真实 GitHub API、未调用真实 Actions/runner、未上传/下载真实 artifact；GitHub 托管路由与 artifact 过期字段行为仅由静态与 fake API 验证。
2. 未运行云端三个平台构建/打包或真实签名；打包策略仍 `enabled: false`；未启用 release/publish。
3. Linux payload/approval/receipt 与 native payload/receipt 的复用都在控制侧重新测量与校验，但真实 GitHub 上旧 artifact 的保留期/下载上限仍需 T12 演练确认。
4. MSI/DMG 打包消费者通过新 run pins 携带 reuse provenance 并使用精确旧 artifact ID/digest；跨 run 可读路由仅对精确 reuse run 开放，未增加任何宽泛 run 路由。
5. 修改了若干既有静态测试的预期（依赖图、gate 表达式回退、Reader 构造参数及新增输入声明），并补充了 `PATH` 可移植性使既有 release_stage token 测试在 Nix 环境可执行；未改动 T11a 的发布/凭据规则、策略开关或任何秘密配置。

## 第 1 轮修复（基线 `98cb8ba03684a91cf6b08b226ae3738bcbf352a0`）

**状态：** DONE（本地修复、测试先红后绿、具名提交完成；未委派、未推送、未运行云端任务、未读取 secret、未启用打包或发布）。
**本地提交：** `19822c3965652c857c616198a18566eb7f12b82b` — `Harden reuse gates, flatpak reader scope and admission rules`

### P1-1 隐式 `success()` 与显式路径选择

- `inputs_linux`、`inputs_windows`、`inputs_macos`、`payload_record`、`flatpak_runtime_check`、`inputs_flatpak`、`linux_tar_input`、`linux_deb`、`linux_rpm`、`linux_appimage`、`windows_msi`、`macos_dmg` 的 `if` 均显式 `!cancelled()`，并把原先的 `(needs.X.result == 'success' || needs.reuse_payloads.result == 'success')` 改为严格的二选一路径：
  - fresh：选定 producer `result == 'success'` 且 `needs.reuse_payloads.result == 'skipped'`；
  - reuse：`needs.reuse_payloads.result == 'success'` 且选定 producer `result == 'skipped'`。
  多 producer 作业（`inputs_linux`、`payload_record`、`flatpak_runtime_check`、`inputs_flatpak`）对每个 producer 各自要求同一路径，组合后只允许全 fresh 或全 reuse，拒绝混合、双成功、双跳过和任一上游失败。
- 六个新增 `!cancelled()` 作业为 `linux_tar_input`、`linux_deb`、`linux_rpm`、`linux_appimage`、`windows_msi`、`macos_dmg`；`macos_dmg` 补显式 `needs.admit.result == 'success'`，其余所有既有必需依赖的成功检查保留。
- 全仓审计：`linux_build_payload` 仍显式 `inputs.reuse_run_id == ''` 且依赖 build 成功；`linux_tar`、`linux_arch`、`linux_flatpak` 只依赖始终运行且显式检查成功的 `linux_tar_input`/`inputs_*`；`release_stage` 已显式 `!cancelled()` 并检查全部打包 lane 结果；缓存作业仍显式仅直接 dispatch 且 `inputs.reuse_run_id == ''`。新增求值测试对上述审计作业覆盖 fresh/reuse、上游失败、取消与意外 skipped。
- 测试求值器 `test_desktop_release_caller.evaluate` 现在模拟 GitHub 语义：无状态函数时隐式要求所有 `needs` 的 `result == 'success'`；支持 `success()`、`failure()`、`always()`、`cancelled()`，并在取消时使 `success()` 为假。新增 `test_payload_reuse_jobs.py` 测试覆盖 fresh/reuse 两路径、上游失败、取消、意外 skipped、双成功（producer 未 skipped 或 reuse 未 skipped）以及 12 个路径选择作业的静态门禁文本。

### P1-2 Flatpak 共享 Reader 与环境/pins reuse 一致性

- `flatpak_inputs_workflow.py` 新增 `_reuse_locator_for_pins` 与 `_flatpak_reader`：两个入口（`prepare_from_environment` 与 `assemble_from_environment`）共用 `_reconstruct_linux` 在解析 Linux pins 后构造同一个 scoped `GitHubReader(token, run_id=current, reuse_run_id=reuse.sourceRunId)`；不再在入口处提前用仅 current run 的 Reader。
- 两个入口均严格校验环境中的完整 reuse locator 与 pins 中的 reuse 来源一致：env locator 必须格式合法；pins 有 reuse 时 env locator 必须存在且 `sourceRunId/workflowSha/record pin` 全部精确匹配；pins 无 reuse 时 env locator 必须为空。`emit_pins_from_environment` 也对 handoff reuse 与环境 locator 做同样的一致性拒绝。
- 全仓排查 Reader 构造入口：`package_inputs_workflow`、`payload_record_workflow`、`payload_reuse` 均按环境/请求传递精确 `reuse_run_id`；`native_package_workflow` 的 MSI/DMG prepare 从 pins 的 reuse provenance 传精确 `reuse_run_id`；`native_package_workflow.readback`、`release_stage` 仅读当前 run 自身产物（按 ID route，不需要 run listing）；`linux_tarball_workflow` 的 `acquire` 按当前 run 限制 outer listing，旧 payload 仅经已验证 selection 的 reuse provenance 按精确 artifact ID 下载，`linux_tar_formats` 同样传递当前/精确 reuse 范围。
- 新增不注入 Reader、只将 `package_inputs.build_opener` 替换为离线 transport 的 `ReuseFlatpakWorkflowTests`：实际运行 `prepare_from_environment` 与 `assemble_from_environment`，旧 run (`RUN_ID`) 的 metadata/jobs/record/payload 路由可读并完成复用 assembly，第三个 run 路由不会被 Reader 放行（离线 transport 断言未收到第三 run 请求）；并测试共享 Reader 对旧 run listing 可读、第三 run 路由被 `Refused` 拒绝。

### P2 准入裁定

- `payload_reuse._validate_prior_run` 现在严格解析 GitHub `created_at`（正则 + `datetime.fromisoformat`，拒绝非法日历日期、时区偏移等非严格形式），要求先前 run 的创建时间严格早于当前 run（比较 `shared.created_at`），且先前 run `status == "completed"`；`conclusion` 不限（测试覆盖 success/failure/cancelled/timed_out）。
- 拒绝带 reuse provenance 的源 payload record（不支持 A→B→C 复用链）：`_read_record_archive` 在任何源记录 schema 成功后/解析后检查顶层 `reuse` 字段并抛出固定类别 `REUSE_CHAIN_REFUSED = "chained reuse payload record is not allowed"`；测试构造合法链式记录并验证该固定拒绝。
- `desktop_build_policy.admit_run` 的输入白名单仅在受保护 release caller `desktop-release.yml@refs/heads/main` 下接受非空 `reuse_run_id`；直接 dispatch `desktop-build.yml@main` 拒绝非空值（空值仍兼容）；admission 阶段即拒绝等于当前 `GITHUB_RUN_ID` 的 `reuse_run_id`（不依赖打包开关）。
- 严格整数化：`payload_reuse._prior_metadata` / `_download_prior` / `resolve_reuse` 的 artifact/run/workflow_run ID，`package_inputs._validate_run_identity` 的 repository/head_repository/actor ID、`_require_job` 的 run_id、`_single_artifact` 的 workflow_run ID、`_validate_native_receipt` 的 repository/actor/run ID、`_release_documents` 的 binding runId 与 `_validate_admission_locators` 的 admission runId/attempt 均显式 `type(value) is int`；补齐同值 float 与 bool 反例测试。

### 第 1 轮红/绿命令与结果

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 复用/准入/P2 测试先写 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_payload_reuse.py'` | FAIL — `Ran 45 tests`, `failures=16, errors=3`（created_at/status、链式记录、float/bool ID 等）；日志 `/tmp/opencode/t11b-r1-red-reuse.log` |
| 红 — 工作流门禁与隐式 success 测试先写 | `python3 -B -m unittest discover -s .github/scripts -p 'test_payload_reuse_jobs.py'` | FAIL — `Ran 13 tests`, `failures=68`（六个作业旧 gate 无 !cancelled/选中路径、双成功/意外 skipped 等）；日志 `/tmp/opencode/t11b-r1-red-workflow.log` |
| 红 — Flatpak Read/assemble 测试先写（基线 98cb8ba0 下 Jammy 容器） | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_flatpak_inputs_workflow.py' -k 'ReuseFlatpakWorkflowTests'` | FAIL — EXIT=1，2 errors（assemble 读旧 run `prior release run record is unavailable`；无共享 `_flatpak_reader`）；日志 `/tmp/opencode/t11b-r1-red-flatpak-jammy.log` |
| 绿 — 复用/准入聚焦 | 同上 `-p 'test_payload_reuse.py'` | PASS — `Ran 45 tests OK`；日志 `/tmp/opencode/t11b-r1-focused-reuse-green.log` |
| 绿 — 复用工作流静态聚焦 | 同上 `-s .github/scripts -p 'test_payload_reuse_jobs.py'` | PASS — `Ran 13 tests OK`；日志 `/tmp/opencode/t11b-r1-focused-workflow-green.log` |
| 绿 — 本地 release-drafts 全套 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 1054 tests`, `OK (skipped=40)`；日志 `/tmp/opencode/t11b-r1-local-release-final.log` |
| 绿 — Jammy 只读离线容器 release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — exit 0，`Ran 1054 tests`, `OK (skipped=18)`；日志 `/tmp/opencode/t11b-r1-jammy-release.log` |
| 绿 — Jammy 哈希锁定 SDK scripts 全套 | 同容器 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — exit 0，`Ran 636 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t11b-r1-jammy-scripts.log` |
| 绿 — 受保护 caller lint（ShellCheck） | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，`Ran 37 tests OK`，仅已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t11b-r1-lint.log` |
| 绿 — 差异检查 | `git diff --check acf30b53..HEAD` | PASS — exit 0，无输出；日志 `/tmp/opencode/t11b-r1-diffcheck.log` |

### 第 1 轮仍有限制

- 未运行真实 GitHub API/Actions runner、真实签名、MSI/DMG 打包、云端发布或真实 Flatpak runtime；上述测试全部离线/fake transport/合成 fixture。
- Flatpak 完整复用 prepare/assemble 测试依赖测量过的 Jammy tar/gzip，因此本地非 Jammy 环境会按既有 fixture 规则 skip，在 Jammy 容器全套中实际运行并通过；离线 transport 只替代 `package_inputs.build_opener`，未注入 Reader。
