# Task 8d 报告：移除 approval environment 与 waiting-run 路径

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`ec8549c80644528b288520347433e36b9506b48f`（8c.2）
- 本地提交：`78284a7ddcd79bec23a4c303af1aafc691dc367f`
  - `Remove approval environment and waiting-run path`
- 仅本地提交；未推送、未开 PR、未运行云端、未读取 secret、未启用打包、未发布、未改 GitHub 设置；`linux_tarball_policy.json` 仍为 `schemaVersion: 2, enabled: false`；未使用 `.gitattributes`。

## 删除内容

- `.github/workflows/desktop-build.yml`：删除 `release_readiness` 作业（含 `environment: intcad-linux-tarball-approval`、`ACCEPTANCE_PIN_NAME`、`INTCAD_RELEASE_ACCEPTANCE_PIN`、`secrets[env.ACCEPTANCE_PIN_NAME]` 与 `active_release_aggregate.py` 调用）。此后 `desktop-build.yml` 与 `desktop-release.yml` 均无任何作业声明 `environment:`；`desktop-build.yml` 无 `secrets[...]` 动态索引。
- 删除 `.github/release-drafts/active_release_aggregate.py`（`release_readiness` 唯一调用方；无其他 caller 需要保留）及其测试 `.github/release-drafts/test_active_release_aggregate.py`。`check_product_records`、acceptance pin 下载与所有 acceptance-pin 名称随文件删除。
- `.github/release-drafts/package_inputs.py`：
  - 删除 `load_release`、`_require_gate`、`_pending_environments`、`GATE_ENVIRONMENT`、`PENDING_ROUTE`、`MAX_PENDING_BYTES`，以及 `_validate_run`、`_validate_jobs`、`REQUIRED_JOBS`、`_recheck_release`、`_download`、`_linux_inputs`、`_native_inputs` 等仅 serving waiting-run 路径的代码。
  - `GitHubReader` 的 `_ROUTE` 去掉 `/pending_deployments`；`pending_deployments` 不再被任何 reader 路由允许。
  - 删除 `ReleaseInputs` 及 `export_candidate`/`read_candidate`/`_candidate_binding` 的 `ReleaseInputs` 分支；仅保留同 run 的 `SharedInputs`/`LinuxInputs`/`NativeInputs`。
  - 重写模块 docstring，移除 approval gate / waiting-run / `pending_deployments` 描述。`.github/release-drafts/agent_inputs.py` docstring 同步移除 `load_release` waiting-run 描述。
  - 说明：`.github/scripts/desktop_cache_release_launch.py` 内同名 `ReleaseInputs` 是缓存启动器的独立 dataclass，与本任务 release intake 无关，未改。
- `package_assemble.py` / `package_assemble_fanout.py` / `package_assemble_native.py`：
  - 删除 `stage`/`assemble`/`predict_tarball`/`assemble_fanout`/`assemble_native`/`_prepare_dmg` 的 `ReleaseInputs`/`package_tools.AgentBuild` waiting-run 入口分支；`_arguments` 仅接受 `LinuxInputs`/`NativeInputs` + `agent_inputs.AgentInputs`。
  - 删除 `ReleaseContext.same_run`、`ReleaseContext.legacy` 及所有 `context.legacy`、`if not context.same_run`、`if same_run` 死分支；`_payload` 只接受 `NativeInputs`；`_require_runtime_check` 只保留同 run 完整匹配规则；`_payload_path` 删除。`local_reference=True` 仍在同 run 入口被显式拒绝（不提供旧组装旁路）。
  - docstring 全部改为同 run 契约，不再描述 waiting-run pair。
- `native_package_workflow.py`（两项 8c.2 P3）：
  - **令牌前移**：新增 `TOKEN_ENV = "NATIVE_ARTIFACT_TOKEN"` 与 `_take_token`；`main(argv=None, environ=None)` 在解析/策略/控制检查和任何子进程前从进程环境与 env 副本移除令牌；`prepare`/`_prepare_msi`/`_prepare_dmg`/`readback` 只把令牌交给 `Reader`，子进程（工具锁 `control_git` 校验、`export_candidate` 的 Git 对象读取）不再继承令牌。
  - **删除 DMG 旧布局回退**：`stage()` 对 `dmg` 无条件进入 `_stage_prepared_dmg`；只接受 `work/lane-inputs/admission.zip`、`work/lane-inputs/native-payload-dmg.zip`、`work/dmg/approval.json`、`work/dmg/stage`、`work/dmg/kit`，缺失任何一项即 `Refused`；不再回退 `work/admission.zip`、`work/payload.zip`、旧扁平 `approval.zip`/`stage`/`kit`，删除 stage 中旧 DMG `_finish_dmg_stage` 分支。MSI 的现有 `approval.zip`/`payload.zip` stage 路径保留（见“保留项”）。

## 保留项与理由

- `package_assemble.py` 的 `stage`/`assemble`、`package_assemble_fanout.py` 的 `predict_tarball`/`assemble_fanout`、`package_assemble_native.py` 的 `assemble_native`/`stage_dmg`/`assemble_dmg` 作为同 run 组装入口保留（仓库内 `package_inputs_workflow.py` / `native_package_workflow.py` 仍调用）；旧的等待运行入口参数类型与分支已全部删除。
- `native_package_workflow.extract_materials`（定义在 `native_package_workflow.py:133`）、`native_package_readback` 及 `workflow.stage` 的 MSI 扁平 `work/approval.zip` 分支保留：`windows_msi` 当前同 run prepare 仍在 `work/` 写 `approval.zip`、`admission.zip`、`payload.zip`，stage 通过 `extract_materials` 读取；它不下载任何 `intcad-msi-approval` 远端 artifact，也不是 waiting-run 路径。DMG 已不再使用旧扁平布局。
- `local_reference` 参数保留为同 run API 的显式拒绝项（`_prepare_agent` 拒绝 `True`），用于保持同 run 调用方与拒绝测试的接口，不保留可用的旧组装旁路。
- `package_tools.AgentBuild` 类型保留：`agent_inputs.AgentInputs.agent` 与 `agent_tree`/`package_tools` 仍使用它；等待运行 pair 的自动接受已删除。
- 仓库内没有其他 `load_release`/waiting-run caller 需要保留 `ReleaseInputs`。
- **关于“No secret is read by any job in desktop-build.yml”**：按设计 §3 与既有测试，`release_admission` 仍通过 workflow_call 传入的 `PLATFORM_EVIDENCE_TOKEN` 读取只读 Platform evidence 凭据；这是 `desktop-build.yml` 中唯一保留的 secret 读取（现有 `test_release_candidate_qualification.py` / `test_desktop_release_caller.py` 均要求）。因此守卫测试实现为：两个 workflow 无 `environment:`；`desktop-build.yml` 无 `secrets[...]`；除 `release_admission` 外没有任何作业读取 `secrets.`，且 `release_admission` 只读取这一项 `secrets.PLATFORM_EVIDENCE_TOKEN`。若“任何 secret”按字面包含该既有 Platform 凭据，则需要另行设计移出 `release_admission` 的凭据传递（本任务未改 `release_admission.py`，避免破坏 Platform 证据准入）。

## 守护测试扩展

- `.github/scripts/release_workflow_rules.py` 扩展现有规则模块（未建平行规则文件）：
  - `environment_jobs(docs)`：按严格 YAML 子集解析每个作业的 literal `environment`。
  - `retired_approval_mentions(texts)`：对所有 workflow 原文（含注释）检查 `intcad-linux-tarball-approval`、`INTCAD_RELEASE_ACCEPTANCE_PIN`、`*_ENVIRONMENT_PIN`。
  - `secret_reads(docs)`：提取每个 `(workflow, job)` 的 `secrets.NAME`/`secrets[...]` 表达式。
- `.github/scripts/test_release_control_workflows.py`：新增仓库级守卫（两个 workflow 无 environment；无 retired approval 名称；`SIGNING_JOBS` 精确为 `verify-release-secrets:verify` 与保留在 allowlist 的 `release-publish:publish`；`desktop-build.yml` 仅 `release_admission` 读 `secrets.PLATFORM_EVIDENCE_TOKEN` 且无 `secrets[`），以及新规则的合成用例（environment/retired mentions/secret reads）。
- `.github/scripts/test_desktop_release_caller.py`：删除 `release_readiness` 等待八包测试；新增无 environment / 无 secret index / 仅 release_admission 读取 Platform 凭据 / 无 retired 名称断言。
- `.github/scripts/test_desktop_build_native.py`、`test_payload_record_workflow_jobs.py`：作业集合断言移除 `release_readiness`（后者 forbidden 集合保留无影响）。

## 测试先行（红）

环境：宿主，清理 `RUSTC_WRAPPER` / `RUSTC_WORKSPACE_WRAPPER` / 全部 `SCCACHE_*`。

- 守护规则：`python3 -B -m unittest discover -s .github/scripts -p 'test_release_control_workflows.py' -k no_workflow_mentions_the_retired_approval_gate`
  FAIL — `Ran 1 test`, `AttributeError: module 'release_workflow_rules' has no attribute 'retired_approval_mentions'`；日志 `/tmp/opencode/t8d-red-guard.log`
- caller environment/secrets：`python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_release_caller.py' -k no_job_declares_environment_or_uses_a_secret_index`
  FAIL — `Ran 1 test`, `AssertionError: ['release_readiness'] != []`；日志 `/tmp/opencode/t8d-red-caller.log`
- 8c.2 P3（令牌 + DMG 旧布局）：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py' -k DmgNativePrepareTests`
  FAIL — `Ran 12 tests`, `failures=2, errors=3`（旧扁平 admission/payload 回退仍运行到 Apple seal；缺失新布局文件抛 `FileNotFoundError` 而非 `Refused`；`main()` 后 `NATIVE_ARTIFACT_TOKEN` 仍在 `os.environ`）；日志 `/tmp/opencode/t8d-red-p3.log`
- waiting-run API 删除：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py' -k RetiredWaitingRunApiTests`
  FAIL — `Ran 1 test`, `failures=4`（`ReleaseInputs`/`load_release`/`GATE_ENVIRONMENT`/`PENDING_ROUTE` 仍存在）；日志 `/tmp/opencode/t8d-red-waiting.log`

## 绿（聚焦）

- `test_release_control_workflows.py`：PASS — `Ran 33 tests`, `OK`；日志 `/tmp/opencode/t8d-green-guard.log`
- `test_package_inputs.py`：PASS — `Ran 56 tests`, `OK`；日志 `/tmp/opencode/t8d-green-pi.log`
- `DmgNativePrepareTests`：PASS — `Ran 12 tests`, `OK`；日志 `/tmp/opencode/t8d-green-p3c.log`
- `test_package_assemble_same_run.py`：PASS — `Ran 13 tests`, `OK`；日志 `/tmp/opencode/t8d-green-same-run.log`
- `test_package_assemble.py`：PASS — `Ran 26 tests`, `OK (skipped=1)`；日志 `/tmp/opencode/t8d-pa3.log`
- `test_package_assemble_fanout.py`：PASS — `Ran 20 tests`, `OK (skipped=2)`；日志 `/tmp/opencode/t8d-pf4.log`
- `test_package_assemble_native.py`：PASS — `Ran 20 tests`, `OK`；日志 `/tmp/opencode/t8d-pn1.log`
- 宿主全套：release-drafts `Ran 893 tests, OK (skipped=35)`（`/tmp/opencode/t8d-host-release1.log`）；scripts `Ran 589 tests, OK (skipped=11)`（`/tmp/opencode/t8d-host-scripts1.log`）

## 绿（最终完整套件，提交树）

- Jammy release-drafts 全套（只读离线容器 `intcad-t1-jammy-venv:local`，`--network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work`）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 893 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8d-jammy-release.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：
  容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 589 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8d-jammy-scripts.log`
- 受保护 caller lint（宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER` 与全部 `SCCACHE_*`）：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 37 tests`, `OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8d-lint.log`
- `git diff --check`：PASS — exit 0（提交前）。

## 测试数量变化（因删除测试）

基线 ec8549c8（8c.2 Jammy）：release-drafts `944`（skipped 14），scripts `583`（skipped 4），合计 `1527`。

### 删除（56 个）
- `LoadReleaseTests`（`test_package_inputs.py` waiting-run 加载测试）：**50** 个
- `test_active_release_aggregate.py`（随 `active_release_aggregate.py` 删除）：**3** 个
- `test_agent_inputs.py::CandidateContextTests::test_waiting_release_old_path_remains_unchanged`：**1** 个
- `test_package_assemble.py::SharedStageTests::test_a_local_reference_stage_serves_only_local_reference_lanes`：**1** 个
- `test_desktop_release_caller.py::ProtectedBuildGateTests::test_only_release_readiness_waits_for_all_eight_packages`：**1** 个

### 新增/替换（11 个）
- `test_release_control_workflows.py`：**+7**（4 个仓库级守卫 + 3 个新规则合成用例）
- `test_package_inputs_workflow.py` DmgNativePrepareTests：**+3**（旧扁平回退拒绝、缺失新布局文件拒绝、令牌在子进程前移除）
- `test_package_inputs.py` RetiredWaitingRunApiTests：**+1**

### 净变化（第 0 轮后，最终见第 1 轮节）
- release-drafts：`944 -> 893`（**-51**；删除 55、增加 4）
- scripts：`583 -> 589`（**+6**；删除 1、增加 7）
- 合计：`1527 -> 1482`（**-45**）；两套 skipped 数保持 14 / 4。
- 迁移并保留覆盖的测试：`test_package_assemble.py` 26、`test_package_assemble_native.py` 20、`test_package_assemble_fanout.py` 20 由 waiting-run fixture 迁移为同 run `LinuxInputs`/`NativeInputs`/`AgentInputs` fixture；`test_package_assemble_same_run.py` 的 DMG stage 迁移到新布局；`test_package_inputs.py` 的 `ExportCandidateTests`/`ReadCandidateTests` 使用同 run `SharedInputs` 上下文。

## 局限

- 仅在 Linux / Jammy 离线环境运行；真实 macOS-15 runner、真实 `hdiutil`/`codesign` 二进制标识、`com.apple.hdiutil` 推断、Apple 平台签名验证及真实 DMG 回读仍为 NOT_RUN（留待 T12）；测试中的 Apple 工具均为显式模拟 fixture。
- 未运行真实 hosted GitHub Actions / upload-artifact / API；未改 GitHub 环境、secrets 或设置（owner 合并在 §10 owner action 5 删除 approval environment 与其 secrets）。
- `PLATFORM_EVIDENCE_TOKEN` 保留项：第 1 轮已裁定为设计规定的唯一例外；按设计与既有测试保留该唯一 workflow_call 凭据。
- 未改 `release_admission`、`linux_tarball_policy.json`、打包开关或发布路径；仓库内 `docs/superpowers` 等历史文档未改。


## 第 1 轮修复（P2-1 / P2-2）

- 基线：`78284a7ddcd79bec23a4c303af1aafc691dc367f`
- 本地提交：`82fc5259297a7b0b19e8ce0b9db9050dd9ea7db1`
  - `Harden release secret rule and restore waiting-run coverage`
- 仅本地提交；未推送、未开 PR、未运行云端、未读 secret、未启用打包或发布。

### P2-1 凭据守护（`release_workflow_rules.py` + 反例测试）

- 新增表达式级 secrets 上下文识别，覆盖 `desktop-build.yml` 与 `desktop-release.yml` 的所有层级和键位（workflow 顶层 `env`、job/step `env`、`if`、`with`、`run`、caller 的 `secrets:` 映射；`if` 条件也支持省略 `${{ }}` 的隐式表达式）。
- `_secret_context_refs` 在 `${{ ... }}` 内按大小写不敏感匹配 `secrets` 上下文（跳过引号字符串），容忍 `.`/`[ ]` 两侧任意空白，支持字符串字面量索引；规范化结果为 `secrets.<PROPERTY>`（属性名大写）或整体引用 `secrets`（`toJSON(secrets)`、`secrets` 作为函数参数、裸 `secrets`、动态索引等）。
- `secret_reads(docs)` 按 `(workflow, job-or-None)` 返回所有规范引用；新增 `unclassified_secret_reads(docs)` 与 `check_secret_reads(docs)`：对两份 release workflow 中任何未能归类为以下两条的引用一律 `Refused`：
  - `workflows/desktop-build.yml` 的 `release_admission` 读取 `secrets.PLATFORM_EVIDENCE_TOKEN`；
  - `workflows/desktop-release.yml` 的 `qualify` 传递同名 secret。
  读取允许大小写与空白变体，但属性名必须严格为 `PLATFORM_EVIDENCE_TOKEN`；同一表达式混入其他引用同样拒绝。
- `RETIRED_APPROVAL` 改为 `re.IGNORECASE`，`retired_approval_mentions` 大小写不敏感匹配退役环境/pin 名称。
- 测试 `.github/scripts/test_release_control_workflows.py`：
  - 真实工作流通过：`check_secret_reads(self.docs)` 无异常；`desktop-build:release_admission` 与 `desktop-release:qualify` 各只出现 `secrets.PLATFORM_EVIDENCE_TOKEN`；`unclassified_secret_reads` 为空；两份工作流原文无 `secrets[`。
  - 合成反例（先在旧规则上红）：大写/混合大小写/空白 dot/空白方括号/双引号方括号/整体 `toJSON(secrets)`/函数参数/裸 `secrets`/动态索引；两份 workflow 的顶层 env、job/step env、job/step if（含隐式 if）、step with、step run 均被拒绝；caller 错 secret、整体引用、错 job 均被拒绝。
  - 允许形式通过：大小写/空白变体的 `secrets.PLATFORM_EVIDENCE_TOKEN`（dot 与 bracket）在允许的 job 中通过。
  - 退役名称大小写变体（`INTCAD-LINUX-TARBALL-APPROVAL`、`Intcad-Linux-Tarball-Approval`、`intcad_msi_environment_pin`、`intcad_release_acceptance_pin` 等）均被 `retired_approval_mentions` 检出。

红：`python3 -B -m unittest discover -s .github/scripts -p 'test_release_control_workflows.py'`
FAIL — `Ran 37 tests`, `failures=18, errors=12`（旧 `secret_reads` 未识别大写/空白/整体/顶层/with 等，退役名称大小写未匹配）；日志 `/tmp/opencode/t8d-r1-red-guard.log`

绿：同命令 PASS — `Ran 37 tests`, `OK`；日志 `/tmp/opencode/t8d-r1-green-guard2.log`

### P2-2 恢复仍适用的等待运行测试覆盖（迁移到 `LoadInputsTests` / `SameRunFixture`）

在不恢复等待状态/审批门测试的前提下，从基线 `LoadReleaseTests` 迁移以下 **14** 个检查到 `LoadInputsTests`，全部复用现有 `SameRunFixture` 并走 `load_inputs("linux")`：

- 受保护 actor：`test_release_run_must_be_dispatched_by_the_protected_actor`
- 受保护 main 分支：`test_release_run_must_be_on_protected_main`
- 被调用 `desktop-build` workflow 的 SHA/ref 一致性：`test_release_must_call_the_desktop_build_at_its_own_sha`
- 无 referenced workflow 拒绝：`test_no_referenced_workflow_is_refused`
- 控制文件来自提交而非工作树：`test_control_files_come_from_the_commit_not_the_working_tree`
- 策略常量唯一字面赋值：`test_policy_constant_must_be_a_literal_assignment`、`test_policy_constant_must_be_assigned_once`、`test_policy_must_declare_every_needed_constant`
- 策略不执行（无 import-time 副作用）：`test_control_policy_is_never_executed`
- 控制文件缺失拒绝：`test_control_file_missing_from_the_commit_is_refused`
- approval 来源与控制策略/contract 一致性：`test_approvals_must_name_the_control_source`、`test_control_policy_must_equal_the_approval`、`test_contract_bytes_must_equal_the_approved_digest`
- `GitHubReader` 固定路由负例：`test_reader_refuses_routes_outside_the_fixed_release_endpoints`（新增对 `runs/<id>/pending_deployments` 和 `pending_deployments?x=1` 的 `reader.fetch` 拒绝，断言 `_ROUTE` 不匹配该已删除路由，并断言现有合法 run/jobs/listing/by-ID/zip 路由仍匹配）。

迁移检查在当前业务代码上直接通过（作为覆盖恢复）：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` — PASS `Ran 70 tests`, `OK`；日志 `/tmp/opencode/t8d-r1-migrated-pass.log`

### 报告更正

- 原报告“保留项与理由”中误把 `extract_materials` 归属到 `package_assemble_native`；实际定义在 `.github/release-drafts/native_package_workflow.py:133`，已在上文更正。

### 第 1 轮完整验证

- Jammy release-drafts 全套（只读离线容器）：PASS — `Ran 907 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8d-r1-jammy-release.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：PASS — `Ran 593 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8d-r1-jammy-scripts.log`
- protected caller lint（清理 `RUSTC_WRAPPER` / `RUSTC_WORKSPACE_WRAPPER` / 全部 `SCCACHE_*`，`SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck`）：PASS — exit 0，`Ran 37 tests`, `OK`，仅已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8d-r1-lint.log`
- `git diff --check`：PASS — exit 0

### 测试数变化（更新总计）

- 基线 ec8549c8：release-drafts `944`（skipped 14）+ scripts `583`（skipped 4）= `1527`
- 第 0 轮 78284a7d：release-drafts `893` + scripts `589` = `1482`（删除 56、新增 11，净 -45）
- 第 1 轮 82fc5259：release-drafts `907`（+14 迁移检查）+ scripts `593`（+4 新 secret 规则测试）= `1500`（skipped 14 / 4）
- 相对基线总变化：**`1527 -> 1500`（-27）**；累计删除 56 个旧测试，累计新增 29 个测试方法（第 0 轮 11 + 第 1 轮迁移覆盖 14 + 第 1 轮 secret 规则反例 4）。
- release-drafts 从基线 `944 -> 907`（-37；删除 55、新增 18；其中第 1 轮迁移的 14 个方法恢复的是被删 `LoadReleaseTests` 中仍适用的检查，不恢复等待状态/审批门测试）。
- scripts 从基线 `583 -> 593`（+10；删除 1、新增 11）。

## 第 2 轮修复（P2 表达式扫描 / P3 ×3）

- 基线：`82fc5259297a7b0b19e8ce0b9db9050dd9ea7db1`
- 本地提交：`b0cd3684e2a47ce7255be5d6a02f35b22c081d66`
  - `Make expression scanning quote-aware and fail closed`
- 仅本地提交；未推送、未开 PR、未运行云端、未读 secret、未启用打包或发布。

### P2 引号感知的失败关闭表达式扫描器（`release_workflow_rules.py`）

- 删除非贪婪 `_EXPRESSION` 正则，新增逐字符 `_scan_expressions(text, *, name, line)`：
  - 逐字符扫描 `${{ ... }}`；单引号字符串按 GitHub 规则以 `''` 转义并完整跳过，双引号字符串按反斜杠转义跳过；字符串内的 `}}` 与 `${{` 不结束/不嵌套表达式。
  - 未闭合的表达式、未闭合的字符串、表达式内嵌套 `${{`、表达式外孤立 `}}` 均抛 `Refused`（携带 workflow/行号），不再静默跳过。
  - `_expressions(name, node)` 仍覆盖所有节点位置及缺失 `${{ }}` 的隐式 `if` 条件。
- 测试补充（`test_release_control_workflows.py`）：
  - 字符串内含 `}}` 后跟 `secrets` 引用（`${{ '}}' && secrets.OTHER }}`、`${{ format('}}', secrets.OTHER) }}`、`${{ format('${{ }}', secrets.OTHER) }}`、`''` 转义字符串）均被检测并拒绝；
  - 未闭合表达式、未闭合单引号/双引号字符串、孤立 `}}`、嵌套 `${{` 均被 `Refused`；
  - 真实 `desktop-build.yml` 与 `desktop-release.yml` 继续通过仓库级 `check_secret_reads` / 规则。

### P3 空白属性访问不误报（`release_workflow_rules.py`）

- `_secret_context_refs` 判断前一个非空白记号：`before = expression[:start].rstrip()`，仅当末尾为 `.` 时视为属性访问而非 `secrets` 上下文。
- 测试：`${{ github . secrets }}`、`${{ github . SECRETS }}`、`${{ steps.x.outputs . secrets }}`、`${{ github.secrets }}`、`${{ toJSON(github . secrets) }}` 均不产生 `secret_reads`、不拒绝；同 job 内真实 `${{ secrets.OTHER }}` 仍被拒绝。

### P3 顶层与作业违规确定性排序（`release_workflow_rules.py`）

- `check_secret_reads` 使用稳定排序键 `(workflow, "" if job is None else job, ref)`，顶层违规在信息中显示为 `<workflow>`，不再比较 `None` 与字符串导致 `TypeError`。
- 测试：同一 workflow 同时有顶层 env 与作业 env 违规时，连续两次均抛 `Refused`，信息一致且同时包含两个引用与 `<workflow>`。

### P3 SHA/ref 用例隔离（`test_package_inputs.py`）

- `test_release_must_call_the_desktop_build_at_its_own_sha` 改为每个子用例先 `self.setUp()` 重建 fixture，再生成 `path`/`sha`/`ref`；新增断言确保 path 错误用例与 head SHA 不同、SHA 错误用例的路径等于当前 head SHA 且 SHA 不同、ref 错误用例的 SHA 等于当前 head SHA 且 ref 非 `refs/heads/main`，避免 ref 错误混入 SHA 错误。

### 第 2 轮验证

- 反例红：`python3 -B -m unittest discover -s .github/scripts -p 'test_release_control_workflows.py'`
  FAIL — `Ran 41 tests`, `failures=13, errors=1`（旧正则漏掉字符串内 `}}` 后的 secrets、静默跳过未闭合表达式/字符串、空白属性访问误报、排序 TypeError）；日志 `/tmp/opencode/t8d-r2-red-guard.log`
- 规则聚焦绿：同命令 PASS — `Ran 41 tests`, `OK`；日志 `/tmp/opencode/t8d-r2-green-guard2.log`
- package_inputs 聚焦：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` — PASS `Ran 70 tests`, `OK`；日志 `/tmp/opencode/t8d-r2-package-inputs.log`
- Jammy release-drafts 全套（只读离线容器）：PASS — `Ran 907 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8d-r2-jammy-release.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：PASS — `Ran 597 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8d-r2-jammy-scripts.log`
- protected caller lint（清理 `RUSTC_WRAPPER` / `RUSTC_WORKSPACE_WRAPPER` / 全部 `SCCACHE_*`）：PASS — exit 0，`Ran 37 tests`, `OK`，仅已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8d-r2-lint.log`
- `git diff --check`：PASS — exit 0
- 确认真实 `desktop-build.yml` 与 `desktop-release.yml` 通过规则（`RepositoryTests` 41 测试含 `check_secret_reads(self.docs)`、`unclassified_secret_reads == set()` 与 retired 名称检查）。

### 测试数变化（第 2 轮更新总计）

- 第 1 轮 82fc5259：release-drafts `907` + scripts `593` = `1500`
- 第 2 轮 b0cd3684：release-drafts `907`（不变；`test_package_inputs.py` 仍 70）+ scripts `597`（+4：表达式字符串/畸形片段、空白属性访问、确定性排序 4 个新方法）= **`1504`**（skipped 14 / 4）
- 相对基线 ec8549c8：`1527 -> 1504`（**-23**）；累计删除 56、新增 33（第 0 轮 11 + 第 1 轮迁移 14 + 第 1 轮 secret 规则 4 + 第 2 轮 4）。
