# Task 8a.2 报告：Policy schema 与四个 Linux 消费者

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`df120512e302675d5c16ea0492fcb6fecacd834b`（8a.1 第 1 轮修复通过）
- 本地提交：`6322d7a35fb12c6edd63d953acee5996adabab55`
  - `Migrate four Linux consumers to same-run inputs pins`
- 仅本地提交；未推送、未开 PR、未运行云端、未读取 secret、未启用打包、未发布；未改 Arch/Flatpak/MSI/DMG/`release_readiness`/`linux_tar` 冒烟规则。

## API 变化

- `linux_tarball_workflow.py`
  - `authorize_from_environment(environ=None, *, format_name=TARBALL_FORMAT)`：从显式 `INTCAD_LINUX_TAR_INPUT_PINS` 读取 pins，调用 `package_inputs_workflow.parse_input_pins(..., "linux", context, tool_lock)`；校验 `bindingSha256` 与 release admission 一致；按 format 选择 `formats[<kind>]` 与共享 `auxiliary.zip` 成员，写私有 selection（含 `policySha256`、`bindingSha256`、`pinsSha256`、`pin`）。
  - `acquire_from_environment(environ=None, *, format_name=TARBALL_FORMAT, now=None)`：重验 selection；下载并验证 admission 后，调用 `package_inputs_workflow.verify_input_upload` 按 ID 实测外层 `intcad-package-inputs-linux`（listing/by-ID/大小/摘要/有效期/共享 `member_limits("linux")`/`upload_limit("linux")` 流式成员校验）；用 `_extract_outer_member` 提取原始 `approval-<kind>.zip` 与 `auxiliary.zip` 字节，核对 pins 内层摘要与 approval JSON 摘要后交给现有 `_read_zip_entries` / `_validate_approval` / `_check_auxiliary` / `_extract_auxiliary`；payload 与 admission 的下载路径保持原样。
  - `stage_from_environment(environ=None, *, format_name=TARBALL_FORMAT)`：校验 selection format；approval 摘要改用 `pin["approval"]["approvalSha256"]`。
  - `_validate_pin(pin, *, context, binding_sha256, format_name)`：新的 selection pin 校验器（替代旧 runtime-pin 校验语义）；严格检查 lane、binding、run（`type is int`）、version/source/date/tool lock、upload 身份、完整成员 allowlist、选中 `formats[<kind>]` 记录与 auxiliary 成员。
  - `_extract_outer_member(archive_path, member, digest, limit, destination)`：流式提取单个原始成员，校验摘要与大小上限，不重压缩、不从外层取 mode。
  - CLI 增加 `--format {tar.gz,deb,rpm,appimage}`（`authorize`/`acquire`/`stage`）；迁移阶段错误只输出固定类别 `REFUSED` / `HELD_MESSAGE`，`smoke`/`intake`/`track` 保留原规则与详细文本。
- `linux_deb_workflow.py`
  - `stage` 传递 `format_name` 并读取 `pin["approval"]["approvalSha256"]`。
  - CLI 使用 `intake._RefusingArgumentParser`，拒绝只输出固定 `REFUSED_MESSAGE = "Linux package refused."`。
- `linux_build_payload_github.py`
  - `make_reader(..., allow_run_artifacts=False, max_zip_bytes=MAX_PAYLOAD_BYTES)`：默认行为不变；仅显式 opt-in 时允许精确同仓库 run artifact listing 路由及共享 upload 上限内的 ZIP 下载（供 `verify_input_upload` 的 gh CLI 传输使用）。
- `package_inputs.py`
  - 旧等待路径的 `GATE_ENVIRONMENT` 改为字面量 `"intcad-linux-tarball-approval"`（保留至 8d 清理等待路径）。

## 删除/替换的名称

- `linux_tarball_policy.json` / `POLICY_FIELDS`：删除 `environment`；`POLICY_FIELDS = {"schemaVersion", "kind", "enabled"}`；`schemaVersion = 2`；`enabled` 仍为 `false`。
- 删除 `POLICY_ENVIRONMENT`、`RUNTIME_PIN_KIND`、`RUNTIME_PIN_FIELDS`、`APPROVAL_PIN_FIELDS`、`AUXILIARY_PIN_FIELDS`、`MAX_SECRET_BYTES`、`_load_runtime_pin`、旧 `_pin_paths` 与旧 runtime-pin `_validate_pin` 语义。
- 工作流删除四个作业的 `environment:`、`INTCAD_LINUX_TAR_ENVIRONMENT_SECRET`、`INTCAD_LINUX_TAR_RUNTIME_PIN` 与 `secrets[...]` 读取。
- 新增常量/字段：`POLICY_SCHEMA_VERSION`、`SELECTION_PIN_FIELDS`、`SELECTION_APPROVAL_FIELDS`、`SELECTION_AUXILIARY_FIELDS`、`APPROVAL_ARTIFACT_NAMES`、`INPUT_PINS_ENV`、`TOOL_LOCK_NAME`、`HELD_MESSAGE`。

## 改动摘要

1. **Policy schema 2**：`_load_policy` 精确字段集、`type(schemaVersion) is int` 且等于 2、`kind`、`enabled` 为 bool；拒绝 schema 1（含旧 `environment` 字段或仅缺字段的 1）、bool/float/string schema、额外 `environment`、字符串 enabled。
2. **Selection**：token-free `authorize` 只读同一显式 `INTCAD_LINUX_TAR_INPUT_PINS`；`parse_input_pins` 校验 canonical JSON/字段/kind/lane/run/attempt/workflowSha/upload；绑定 release `bindingSha256`；工具锁从 policy 同目录的受控 `package_tools.lock.json` 读取并比对 `toolLockSha256`；selection 只含选中的 format 记录与 auxiliary 成员；保持 token-free/acquire/stage/readback 边界。
3. **Acquire**：外层只需下载一次：`verify_input_upload` 使用共享 `member_limits("linux")`/`upload_limit("linux")` 流式验证 31 个成员；随后只提取 `approval-<kind>.zip` 和 `auxiliary.zip` 原始字节，校验 `approvalArchiveSha256`/`approvalSha256`/auxiliary `sha256` 及 `member_limits`，再调用既有解包校验函数；内部 approval 工具文件、payload、admission 下载逻辑保持。
4. **工作流**：`linux_tar_input`/`linux_deb`/`linux_rpm`/`linux_appimage` 的 `needs` 追加 `inputs_linux`；`if` 追加 `needs.inputs_linux.result == 'success'` 和 `needs.inputs_linux.outputs.pins != ''`；authorize 步骤通过显式 env `INTCAD_LINUX_TAR_INPUT_PINS` 读取，不插入 `run:` 文本；deb/rpm/appimage 的 authorize 传对应 `--format`；`linux_tar_input` 所有输出名保持不变。
5. **测试**：更新 policy/authorize/acquire/stage 测试为真实 7.4b pins 形状与 31 成员名（fixture 用 `package_inputs_workflow.member_set/member_limits/_validate_handoff/parse_input_pins` 构造并校验）；新增覆盖错误 run/attempt/workflow/binding、policy 1、disabled、缺 pins、错误 upload ID/digest/name、外层同名替换/改名/缺失、missing/extra 成员、inner approval/auxiliary digest、外层压缩/mode 不复用、四种格式 selection/acquisition、DEB stage、CLI 固定错误类别、transport 可选 listing 路由与限额。

## 红绿命令与结果

环境：`intcad-t1-jammy-venv:local`、`--network none`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,mode:1777`、只读挂载 `/work`；宿主清理 `RUSTC_WRAPPER` 与 `SCCACHE_*`。

### 红（测试先行）

- `test_linux_tarball_workflow.py -k PolicyTests`：FAIL — `Ran 3 tests`, `failures=3`（旧 schema 1 policy、schema 1 environment 被接受）；日志 `/tmp/opencode/t8a2-red-policy.log`
- `test_linux_tarball_workflow.py -k AuthorizationTests`：FAIL — `Ran 5 tests`, `errors=25`（旧 runtime-pin API、缺少 `--format`、pins 校验缺失）；日志 `/tmp/opencode/t8a2-red-auth.log`
- `test_linux_build_payload_github.py -k optional_reader`：FAIL — `Ran 1 test`, `errors=1`（`make_reader()` 不接受 `allow_run_artifacts`）；日志 `/tmp/opencode/t8a2-red-transport.log`
- 其余新增 acquisition/static/CLI 测试与实现改动同步写入、在实现后验证；全部新测试位于提交的同一工作区变更中。

### 绿

- 聚焦：
  - `test_linux_tarball_workflow.py` 全套：PASS — `Ran 48 tests OK`；日志 `/tmp/opencode/t8a2-green-tarworkflow3.log`
  - `test_linux_build_payload_github.py -k optional_reader -k only_fixed`：PASS — `Ran 2 tests OK`；日志 `/tmp/opencode/t8a2-green-transport2.log`
  - `test_linux_deb_producer.py -k main_refusals`：PASS — `Ran 1 test OK`；日志 `/tmp/opencode/t8a2-green-debcli.log`
  - `test_linux_fanout_consumers.py`：PASS — `Ran 28 tests OK`；日志 `/tmp/opencode/t8a2-green-fanout.log`
  - `test_linux_tarball_smoke.py`：PASS — `Ran 32 tests OK`；日志 `/tmp/opencode/t8a2-green-smoke.log`
- Jammy release-drafts 全套：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 912 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8a2-jammy-release.log`
- scripts 全套（哈希锁定 SDK）：
  `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8a2-jammy-scripts.log`
- 受保护 caller lint：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，34 tests OK，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8a2-lint.log`
- `git diff --check`：PASS — exit 0。

## 局限

- 仅在离线 Jammy 容器运行；gh CLI、hosted `upload-artifact` 嵌套传输与真实打包/运行时未执行，使用本地 fake gh 与合成 7.4b pins/外层 ZIP。
- `verify_input_upload` 的 listing 路由需要 `linux_build_payload_github` 的显式 opt-in；默认 payload 验证仍拒绝 listing 路由与超过 256 MiB 的 ZIP 上限，未放宽默认调用方。
- 工具锁从与控制 policy 同目录的 `package_tools.lock.json` 读取（与该模块既有 policy 工作树读取同一信任边界），未改为 Git blob 读取。
- 旧等待路径 `package_inputs.GATE_ENVIRONMENT` 以字面量保留，其他未迁移作业的 `environment`/`*_ENVIRONMENT_PIN` 及 `linux_tar_formats.py` 的 `FORMAT_RUNTIME_PIN` 按范围保留到 8b–8d。
- CLI 仅迁移阶段固定错误类别；`smoke`/`intake`/`track` 保持既有详细拒绝文本以不破坏 `linux_tar` 冒烟与 fan-out 规则。
- 未构造真实 >100 MiB 或 >1 GiB 外层产物；共享上限路径通过代码与收紧上限测试验证。
