# Task 8c.2 报告：DMG 消费者迁移

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`f20c57ae57ba552795ffdcb69489734fb2d00215`
- 本地提交：`ec8549c80644528b288520347433e36b9506b48f`
  - `Migrate DMG consumer to same-run stage manifest`
- 仅一个本地提交；未推送、未开 PR、未运行云端、未读取 secret、未启用打包、未发布；未改 `release_readiness`、`active_release_aggregate.py`、`GATE_ENVIRONMENT`、`load_release`，打包开关仍为 false；未使用 `.gitattributes`。

## API 变化与实现

- `.github/release-drafts/native_package_workflow.py`
  - `INPUT_PINS_ENV = "NATIVE_INPUT_PINS"` 复用；`prepare(kind, env, work, context, *, now=None, image=None)` 增加可选 `image`；`msi` 走既有 `_prepare_msi`，`dmg` 走新的 `_prepare_dmg`。旧扁平 `NATIVE_APPROVAL_PIN` prepare 分支与 `select_approval` 已删除（无扁平 approval 产物下载/解析）。
  - `_prepare_dmg(env, work, context, *, now=None, image=None)`：
    - 从 `INTCAD_NATIVE_CONTROL`（或 `INTCAD_PACKAGE_INPUTS_CONTROL` / policy 路径推导）定位控制检出，经 `package_tools.load_tool_lock(..., control=..., workflow_sha=context["workflow_sha"], relative=".github/release-drafts/package_tools.lock.json")` 用 `control_git` 校验工具锁工作树字节等于受信 workflow SHA 的 Git blob。
    - 从 `NATIVE_INPUT_PINS` 读 pins，调用共享 `package_inputs_workflow.parse_input_pins(..., "dmg", context, tools_lock)`（run/attempt/workflow SHA/binding/工具锁/精确字段与单成员 `stage-manifest.json` 校验）。
    - 从显式 env 读取精确 locator 集合（`package_inputs_workflow.ADMISSION_ENV` 的 14 个 release_admission 输出、6 个 macos 输出、4 个 agent_macos 输出、4 个 agent_macos_smoke 输出；`cache_handoff` 只允许缺失/空）；逐项比较 pins 的 admission/payload/receipt/agentTree/agentSmoke 名称、整数 ID、摘要与上游输出（payload 不一致即拒绝），加载后再与 `load_inputs`/`load_agent_inputs` 实测的 `ArtifactPin`（含 size）比较。
    - 创建 `Reader(token, listing_run_id=context["run_id"])`（同 run listing/run/jobs 路由仅对该 run ID 授权），用共享 `verify_input_upload` 按 ID 实测外层 `intcad-package-inputs-dmg` 一次（listing/by-ID/大小/摘要/有效期/共享 `member_limits("dmg")`/`upload_limit("dmg")`），以 `intake._extract_outer_member` 提取原始 `stage-manifest.json`（16 MiB 成员上限），再校验 `formats.dmg.manifestSha256` 与 `manifestBytes`。
    - 以显式 locator 调用 `package_inputs.load_inputs(context["run_id"], reader, work/"lane-inputs", control=..., trusted_control_sha=..., lane="dmg", locators=..., now=..., min_lifetime=...)` 与 `agent_inputs.load_agent_inputs(...)`；调用 `package_inputs.export_candidate(repository, lane_input, work/"candidate")` 从 Git 对象导出候选（不运行候选代码）；调用 `package_assemble_native.assemble_dmg(manifest, lane_input, agent, tools_lock, work, source=candidate, image=image)`，由既有实现重建 stage、逐字节比对清单、仅在一致后按 `apple-platform` 信任规则从受信控制工具锁计划并取得 `hdiutil`/`codesign`；输出 `approval_sha256`。
  - `stage(kind, env, work, context)`：当 `work/dmg/approval.json` 存在（新 prepare 产出）时走 `_stage_prepared_dmg`，直接使用 `work/dmg/approval.json`、`work/dmg/stage`、`work/dmg/kit`；重新校验 admission/binding/approval 摘要与结构、`verify_installer_tree` stage/kit、`PAYLOAD_SHA256` 与 `PAYLOAD_BINARY_PINS`、build-info（macOS 下经 `control_git` 校验账号配置 blob），随后调用既有 `native.seal_app_bundle` 与 `native.produce_dmg` 并保持 `package/name/bytes/sha256/sealed_inventory/sealed_inventory_sha256` 输出契约不变。保留旧 `work/approval.zip` 分支仅服务既有测试/旧布局；工作流新路径不再产生或读取扁平 approval artifact。
  - `Reader`：默认禁用 listing/run/jobs 路由；显式 `listing_run_id` 才允许该 run 的 `runs/<id>`（1 MiB）、`runs/<id>/attempts/1/jobs?per_page=100`（4 MiB）与 `runs/<id>/artifacts?per_page=100&page=[1-5]`（4 MiB），其他 run ID/上限/路由拒绝。
- `.github/scripts/desktop_build_policy.py`
  - `_windows()` 扩展为 `_control_blob_required()`（`os.name == "nt"` 或 `sys.platform == "darwin"`）；`account_config` 在 Windows/macOS 或显式上下文下，通过 `control_git.verified_control_file` 要求默认 `production_account_config.json` 工作树字节等于 `GITHUB_WORKFLOW_SHA` 的 Git blob；缺失/无效 SHA、CRLF、篡改、Git 失败均 `PolicyError`。macOS 上 `assemble_dmg` 的 build-info、stage 的 build-info 均走此校验。
- `.github/workflows/desktop-build.yml`（`macos_dmg`）
  - `needs: [linux_tar_policy, release_admission, macos, inputs_macos, agent_macos, agent_macos_smoke, admit]`（`admit` 用于 `*native-source` 候选检出；`release_admission`/`macos`/agent/smoke 为 `load_inputs`/`load_agent_inputs` 直接 locator 上游）。
  - 保留全部原 `if` 条件，追加 `needs.inputs_macos.result == 'success'`、`needs.inputs_macos.outputs.pins != ''`、`needs.agent_macos.result == 'success'`、`needs.agent_macos_smoke.result == 'success'`。
  - 步骤增加 `- *native-source`（候选检出，禁用换行转换，仅作 Git 对象数据）；prepare 步骤用显式 `NATIVE_INPUT_PINS: ${{ needs.inputs_macos.outputs.pins }}` 和显式 locator env 读取全部 `release_admission`/`macos`/`agent_macos`/`agent_macos_smoke` 输出；`pins` 不进入 `run:` 文本；`NATIVE_ARTIFACT_TOKEN: ${{ github.token }}` 仅出现在 prepare 与 readback 两个下载步骤，stage/upload 无令牌；`INTCAD_NATIVE_CONTROL`/`INTCAD_NATIVE_REPOSITORY` 指向 `github.workspace` 的 control/candidate。
  - 删除 `environment:`（`intcad-linux-tarball-approval`）、作业级 `NATIVE_PIN_NAME`（`INTCAD_DMG_ENVIRONMENT_PIN`）、prepare 的 `NATIVE_APPROVAL_PIN` 与 `secrets[env.NATIVE_PIN_NAME]`。本作业只运行控制代码与受信 Apple 工具，不运行候选程序/脚本/冒烟；冒烟仍在 `agent_macos_smoke`。
  - 完成后 `desktop-build.yml` 中仅 `release_readiness` 还保留 `environment:` 与 `secrets[...]`；无 `secrets[` 其他位置。

## 删除的名称

- 工作流 `macos_dmg`：删除 `environment:`（`name: intcad-linux-tarball-approval`）、`NATIVE_PIN_NAME`、`INTCAD_DMG_ENVIRONMENT_PIN`、`NATIVE_APPROVAL_PIN`、`secrets[env.NATIVE_PIN_NAME]`。
- Python：删除 `native_package_workflow.select_approval` 与读取 `NATIVE_APPROVAL_PIN` 的旧 prepare 分支；DMG 不再下载/解析扁平 `intcad-dmg-approval` artifact（`assemble_dmg` 仅生成本地 approval 文件交给 stage，再由 upload/readback 上传/回读 `intcad-private-dmg`）。
- 新增名称：`native_package_workflow._prepare_dmg`、`_stage_prepared_dmg`、`_finish_dmg_stage`、`_control_directory`、`_repository_directory`、`_locator_number`、`_require_pin`、`_RUN_ROUTE`/`_JOBS_ROUTE`/`_RUN_BYTES`/`_JOBS_BYTES`；`desktop_build_policy._control_blob_required`。

## macOS / Python 版本说明

- `macos_dmg` 继续使用工作流已有的 `python3`（macos-15 runner 自带），未新增解释器或安装 Python。
- 新增/修改代码不依赖 Python 3.10 专有行为，也不使用 3.11+ 专有语法或标准库：`_prepare_dmg`、`_stage_prepared_dmg`、`_finish_dmg_stage`、`Reader` 路由与 `control_git` 均使用既有 `pathlib`/`re`/`json`/`subprocess`/`types` 等 3.10+ 通用 API；沿用 `package_inputs`/`agent_inputs`/`package_assemble_native` 现有 API。代码路径要求 **Python >= 3.10**（与既有 release-drafts/scripts 一致），已在 Jammy Python 3.10.12 与宿主 Python 3.14.7 两套完整套件通过。
- macos-15 实际 runner 的 `python3` 具体小版本未在本机测量（本任务禁止云端运行），按 NOT_RUN 记录，需 T12/真实 macOS runner 确认；不声称 3.10-only 行为。
- macOS 上控制文件求摘要路径：DMG prepare 的工具锁经 `control_git.verified_control_file`；`assemble_dmg`/stage 的 build-info 经 `desktop_build_policy.account_config`（`sys.platform == "darwin"` 触发 `control_git` blob 校验）；`load_inputs`/`load_agent_inputs` 本身的 control 文件读取已通过 Git blob 路径。

## 测试与 Apple 模拟说明

- 测试中 `hdiutil`/`codesign` 全部为**明确模拟**：`DmgNativePrepareTests` 使用 `SameRunAssemblyFixture` 的 fixture 字节与 `CodesignStandIn`/`run` 模拟工具（注释标注 “Explicitly simulated Apple tools: fixture bytes and stand-ins”）；没有真实 `hdiutil`/`codesign` 二进制标识、`com.apple.hdiutil` 推断或真实 DMG 回读。这些真实项及 DMG 回读仍为 NOT_RUN（T12）。
- 覆盖：真实 7.4b DMG pins 形状与唯一 `stage-manifest.json` 外层成员；正向 prepare（外层按 ID 测量一次、同 run lane/agent 加载、Git 对象导出候选、`assemble_dmg` 产出模拟 Apple kit、输出 approval 摘要）、main 显式 env 路径、旧 stage 直接使用已装配 approval/stage/kit 并以既有 seal/produce 产出且篡改 stage 被拒绝；CRLF 控制工具锁与 CRLF 账号配置（macOS 分支）拒绝；错 run/attempt/workflow/lane/binding/工具锁/payload/receipt/admission/agent/smoke locator 与 pins 不一致、absent/empty/non-canonical pins、错 upload ID/摘要、缺失/额外外层成员、外层 manifest 篡改、清单摘要/字节错误、manifest 与重建 stage 不符（patch `_kit_plan`/`_fetch_kit` 断言未取得 kit）、disabled policy；Reader 对默认未授权、其他 run ID、错误 run/jobs/listing 上限拒绝，授权 run 的 listing/run/jobs 路由接受。

### 红（测试先行）

环境：宿主清理 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/全部 `SCCACHE_*`。

- DMG prepare 新测试：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py' -k DmgNativePrepareTests` — FAIL — `Ran 8 tests`, `failures=1, errors=38`（`prepare()` 无 `image`/DMG 新路径，`_prepare_dmg` 未实现，`_dmg_upload` 等 fixture 路径拒绝）；日志 `/tmp/opencode/t8c2-red-dmg.log`
- Reader 授权路由：`test_native_package_readback.py -k authorized_run_listing` — FAIL — `Ran 1 test, errors=1`（授权 run 的 run/jobs 路由未允许）；日志 `/tmp/opencode/t8c2-red-reader.log`
- macOS/Windows 账号配置 blob：`test_desktop_build_policy.py -k control_blob` — FAIL — `errors=3`（`_control_blob_required` 未实现）；日志 `/tmp/opencode/t8c2-red-policy.log`
- DMG 工作流静态：`test_desktop_release_caller.py -k macos_dmg` — FAIL — `needs` 缺少 inputs/agent/admit；`-k only_release_readiness` — FAIL — `macos_dmg` 仍含 environment/secrets；日志 `/tmp/opencode/t8c2-red-static-dmg.log`、`/tmp/opencode/t8c2-red-static-env.log`

### 绿（聚焦）

- `test_package_inputs_workflow.py -k DmgNativePrepareTests`：PASS — `Ran 9 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-dmg4.log`
- `test_package_inputs_workflow.py` 全套：PASS — `Ran 46 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8c2-green-piw.log`
- `test_native_package_readback.py`：PASS — `Ran 48 tests`, `OK`（Reader 路由测试；已删去旧 `select_approval` 测试）；日志 `/tmp/opencode/t8c2-green-npr2.log`
- `test_package_assemble_native.py`：PASS — `Ran 20 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-pan.log`
- `test_package_assemble_same_run.py`：PASS — `Ran 13 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-pasr.log`
- `test_desktop_release_caller.py`：PASS — `Ran 38 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-caller.log`
- `test_desktop_build_policy.py`：PASS — `Ran 28 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-policy.log`
- `test_desktop_build_native.py`：PASS — `Ran 37 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-dbn.log`
- `test_agent_jobs_workflow.py`：PASS — `Ran 9 tests`, `OK`；日志 `/tmp/opencode/t8c2-green-agentjobs2.log`

### 绿（最终完整套件，提交树）

- Jammy release-drafts 全套（只读离线容器 `intcad-t1-jammy-venv:local`，`--network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work`）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 944 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8c2-jammy-release2.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：
  容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 583 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8c2-jammy-scripts2.log`
- 受保护 caller lint（宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER` 与全部 `SCCACHE_*`）：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 38 tests`, `OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8c2-lint2.log`
- `git diff --check`：PASS — exit 0。

## 局限

- 仅在 Linux / Jammy 离线环境运行测试；未在真实 macOS-15 runner 运行，真实 `hdiutil`/`codesign` 标识、`com.apple.hdiutil` 推断、Apple 平台签名验证、DMG 真实生产与回读均 NOT_RUN（留待 T12）。测试中的 Apple 工具全部显式模拟。
- 未运行真实 hosted `upload-artifact`/GitHub API；使用 FakeReader 与合成 7.4b pins/外层 ZIP；真实 macos-15 runner `python3` 版本未测量。
- 账号配置 blob 校验在 Windows/macOS 或显式上下文启用；Linux 控制作业（LF 检出）及显式测试路径保持原行为。工具锁的 `control_git` 校验在 DMG prepare/agent_tree 控制消费者上强制执行；`linux_tarball_workflow._load_tool_lock` 的 Linux 格式路径沿用 8c.1 行为。
- `native_package_workflow.stage` 保留旧 `work/approval.zip` 分支供既有单元测试/旧布局使用；工作流新 DMG prepare 不生成/下载扁平 approval artifact，只走 `work/dmg` 已装配 approval/stage/kit 分支。
- 未改 `.gitattributes`、`release_readiness`、`active_release_aggregate.py`、`GATE_ENVIRONMENT`、`load_release` 与打包开关。
