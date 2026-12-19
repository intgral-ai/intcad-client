# Task 8a.1 报告：终审遗留加固

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`46064b264e832e60bb603acda26d6ac65a397083`（PR #280 头，T7 已通过整分支终审，未合并）
- 本地提交：`8c84a8e994810d219e30011173d41ba7479a1b0e`
  - `Harden same-run input pins, Flatpak archive limits and integer checks`
- 仅本地提交；未推送、未开 PR、未改 YAML、未改 policy schema/锁，未运行任何云端或 secret 操作。

## 新 API

在 `.github/release-drafts/package_inputs_workflow.py` 新增：

- `parse_input_pins(raw_text, lane, context, tools_lock) -> (document, raw, sha256)`
  - 校验字符串非空、UTF-8 编码后长度 ≤ `MAX_HANDOFF_BYTES`；
  - 要求规范紧凑 JSON（`json.dumps(..., sort_keys=True, separators=(",", ":"))` 与原文完全相等）和精确字段集（Linux 多 `stage`，无 `upload` 之外的宽松字段）；
  - `schemaVersion` 严格 `type(...) is int` 且等于 1；`kind` 严格 `type(...) is str` 且等于 `PINS_KIND`；`lane` 精确匹配；
  - `upload` 精确字段集、`artifactName == ARTIFACT_NAMES[lane]`、`artifactId` 严格 int 且 `0 < id < 10**20`、`digest` 符合单个 `sha256:` + 64 位小写 hex；
  - 转成 handoff 形状后复用 `_validate_handoff` 校验 run（id/attempt/workflowSha）、版本、binding、source、epoch、toolLock、artifact pins、agent、members、formats、stage；
  - 要求 `document["run"] == {id: context["run_id"], attempt: context["attempt"], workflowSha: context["workflow_sha"]}` 且 `toolLockSha256 == tools_lock.sha256`。
- `verify_input_upload(reader, context, document, destination, *, now, min_lifetime) -> ArtifactPin`
  - 复用 `package_inputs._artifact_listing`、`_located_artifact`、`_download_checked`（含 by-ID 重读、同 run 绑定、元数据大小/摘要、收到字节摘要与最短有效期）；
  - 使用 `upload_limit(lane)` 作为外层上限，`_measure_zip_entries(destination, member_limits(lane), ...)` 流式核对精确成员集合与每个成员摘要，返回实测的 `ArtifactPin`。

调用方：
- `flatpak_inputs_workflow.py`：删除重复的 `_parse_linux_pins`，改调用 `parse_input_pins(..., "linux", ...)`；只保留 `_validate_linux_pins_parts`、stage/tarball 重建与 approval JSON 摘要等 lane 语义校验。
- `payload_record_workflow.py`：删掉重复解析与 `_verify_input_upload`，`_load_input_pins` 只保留 lane 的 version/binding/source/date 与 admission/payload/receipt pins 语义校验，并调用共享 `verify_input_upload`。

## 改动

1. **共享 pins 解析与实测外层上传**
   - `.github/release-drafts/package_inputs_workflow.py` 新增上述两个函数；
   - `.github/release-drafts/flatpak_inputs_workflow.py`、`.github/release-drafts/payload_record_workflow.py` 改用共享函数，各自仅保留 lane 语义校验。
2. **Flatpak 归档上限与流式读取**
   - 删除自定 `MAX_LINUX_ARTIFACT_BYTES = 1 GiB` 与 `_linux_member_limits()`；
   - `_verify_linux_outer_upload` 改用 `verify_input_upload`（`member_limits("linux")` / `upload_limit("linux")` + 共享流式 `_measure_zip_entries`），不再 `_read_zip_entries` 整块读取外层成员；
   - `_zip_approval_digest` 改为从已校验外层的指定成员中流式打开嵌套 approval ZIP，只在需要时按内部上限（arch 64 KiB / 其他 16 MiB）读取 `approval.json`，外层成员不使用 approval JSON 上限；删除不再使用的 `io` import。
3. **严格整数**
   - `.github/release-drafts/package_inputs.py`：native receipt 的 `run.run_attempt` 增加 `type(...) is int`；
   - `.github/release-drafts/flatpak_inputs_workflow.py`：`_validate_prepare_handoff` 的 `schemaVersion`/`kind`/`run{id,attempt,workflowSha}` 与 `_validate_flatpak_handoff` 的 `schemaVersion`/`kind` 全部严格类型校验（`run` 原有 id/attempt 严格检查保留）；
   - 测试补齐 `True`、`1.0`、`"1"` 反例（以及 `2`/`None` 回归）。
4. **`_measure_zip_entries` 直接拒绝测试**
   - `.github/release-drafts/test_linux_tarball_workflow.py` 新增 `MeasureZipEntriesTests` 五条：加密标志、符号链接外部属性、CRC 不符、descriptor 不符、ZIP64 成员；分别命中 `unsupported ZIP options`、`member is not a regular file`、`member CRC mismatch`、`member descriptor is inconsistent`、ZIP64 `Blocked -> Refused` 分支。
5. **新增其他测试**
   - `.github/release-drafts/test_package_inputs_workflow.py` 新增 `SharedPinsParserTests` 两条，覆盖规范 JSON/字段集/`kind` 严格类型/run/upload 身份/工具锁/成员 pin，以及 `verify_input_upload` 的 by-ID 实测、成员摘要、同名换 ID、多余成员、共享成员上限；
   - `.github/release-drafts/test_flatpak_inputs_workflow.py` 新增 `FlatpakArchiveLimitTests`（收紧共享 `member_limits`、收紧 `upload_limit`、禁止对 Linux 外层调用整块 `_read_zip_entries`）与 `HandoffIdentityTests`（两个 handoff 的 schema/run 严格整数反例）。

工作流 YAML 未改动。

## 红绿命令与结果

所有容器命令均在 `intcad-t1-jammy-venv:local`、`--network none`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,mode=1777`、将工作区只读挂载到 `/work` 下执行；宿主执行前清理 `RUSTC_WRAPPER` 与 `SCCACHE_*`。

### 红（仅先写测试，未实现改动）

- `test_package_inputs.py -k native_receipt_run_attempt`：FAIL — `Ran 1 test`, `failures=4`（msi/dmg 的 `True`、`1.0` 未被拒绝）；日志 `/tmp/opencode/t8a1-red-receipt.log`
- `test_package_inputs_workflow.py -k SharedPinsParserTests`：FAIL — `Ran 2 tests`, `errors=2`（缺少 `parse_input_pins` / `verify_input_upload`）；日志 `/tmp/opencode/t8a1-red-shared.log`
- `test_flatpak_inputs_workflow.py -k FlatpakArchiveLimitTests -k HandoffIdentityTests`：FAIL — `Ran 3 tests`, `failures=9`（未使用共享限制/仍整块读；schemaVersion 与 prepare run id/attempt 的 `True`/`1.0` 未拒绝）；日志 `/tmp/opencode/t8a1-red-flatpak.log`
- `test_linux_tarball_workflow.py -k MeasureZipEntriesTests`：PASS — `Ran 5 tests OK`；基线实现已有这五个拒绝分支，直接拒绝测试作为回归证据先行加入，当前实现满足；日志 `/tmp/opencode/t8a1-red-zip.log`

### 绿（实现后）

- 聚焦：
  - `test_package_inputs.py -k native_receipt_run_attempt`：PASS — `Ran 1 test OK`；`/tmp/opencode/t8a1-green-receipt.log`
  - `test_package_inputs_workflow.py -k SharedPinsParserTests`：PASS — `Ran 2 tests OK`；`/tmp/opencode/t8a1-green-shared2.log`
  - `test_flatpak_inputs_workflow.py` 全套：PASS — `Ran 17 tests OK`；`/tmp/opencode/t8a1-green-flatpak-full.log`
  - `test_payload_record_workflow.py` 全套：PASS — `Ran 18 tests OK`；`/tmp/opencode/t8a1-green-payload.log`
  - `test_linux_tarball_workflow.py -k MeasureZipEntriesTests`：PASS — `Ran 5 tests OK`；`/tmp/opencode/t8a1-red-zip.log`
- `docker run ... python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`：PASS — `Ran 901 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8a1-jammy-release.log`
- scripts 全套（哈希锁定 wheel / SDK）：
  `docker run ... sh -c 'python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p "test_*.py"'`
  PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8a1-jammy-scripts.log`
- 受保护 caller lint：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，34 tests OK，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8a1-lint.log`
- `git diff --check`：PASS — exit 0。

## 局限

- 本任务仅做 8a.1 终审遗留加固；未改 policy schema，未迁移任何打包消费者（属 8a.2），工作流 YAML 未改。
- `_measure_zip_entries` 五条直接拒绝测试在基线上即通过，证明现有实现分支有效，而非新修复；其余新测试按要求先红后绿。
- Flatpak 运行时 artifact（`runtime-check-artifact.zip`，≤128 MiB `extra.tar` + ≤64 KiB 记录）仍使用既有 `_read_zip_entries`，不在本次评审点名的 Linux 外层 1 GiB/整块读取范围内。
- 没有实际构造 >1 GiB 的 Linux 外层；共享上限路径通过测试中收紧 `member_limits`/`upload_limit` 与禁止整块读取来验证。
- `_zip_approval_digest` 使用 Python 3.10.12 `ZipExtFile` 可 seek 流打开嵌套 ZIP；已在 Jammy 容器验证可读取，且仅按内部上限读取 `approval.json`，但读取每个 approval 时可能重复解压外层对应成员（内存有界，时间非最优）。
- hosted `upload-artifact` 真实嵌套传输、真实 Flatpak/SDK 运行时、网络下载与 Windows/macOS 运行未在本机执行；沿用 T7 测试的离线 fixture。

## 第 1 轮修复（基线 `8c84a8e994810d219e30011173d41ba7479a1b0e`）

- 本地提交：`df120512e302675d5c16ea0492fcb6fecacd834b`
  - `Check listing artifact expiry before download and pin ZIP64 refusal`
- 仅本地提交；未推送、未改 YAML/policy/锁。

### 修复

1. **P2 listing 记录有效期检查**：`package_inputs._download_checked` 在下载前先对传入的 listing `record` 调用 `_remaining_lifetime(record, name, now, min_lifetime)`，下载后仍保留按 ID 重读记录 `actual` 的 `_remaining_lifetime` 检查。所有调用方（`load_inputs`、`load_release`、`agent_inputs`、`payload_record`、共享 `verify_input_upload` 等）现在都先拒绝 listing 中缺失、格式错误、已过期或剩余不足最短有效期的记录，即使按 ID metadata 有效。
   - `flatpak_inputs_workflow.py` 的 `_verify_runtime_artifact`（原评审行 717）仍保留自己的 listing `_remaining_lifetime` 调用；它走的是直接 `intake._download_artifact` 而非 `_download_checked`，因此不是重复检查，无需去重。
2. **P3 ZIP64 分支直接证明**：`test_linux_tarball_workflow.py` 的 ZIP64 用例继续保留 `_measure_zip_entries` 的外层 `Refused` 断言，并追加直接调用 `verify_release_bytes.read_local_header`，断言抛出 `Blocked("unsupported ZIP64 transport member")`。

### 新增测试

- `test_package_inputs.py`：`LoadInputsTests.test_listing_artifact_expiry_is_checked_while_by_id_metadata_is_valid`，覆盖 listing `expires_at` 缺失、格式错误、已过期、剩余不足最短有效期（by-ID metadata 保持有效），均经 `load_inputs("linux")` 拒绝。
- `test_package_inputs_workflow.py`：`SharedPinsParserTests.test_verify_input_upload_checks_listing_expiry_before_download`，同样四种 listing 过期反例经共享 `verify_input_upload` 拒绝。
- `test_linux_tarball_workflow.py`：ZIP64 用例增加直接 `read_local_header` `Blocked` 断言。

### 红绿命令与结果

环境同前：`intcad-t1-jammy-venv:local`、`--network none`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,mode=1777`、只读挂载 `/work`；宿主清理 `RUSTC_WRAPPER` 与 `SCCACHE_*`。

- 红 — `test_package_inputs.py -k listing_artifact_expiry`：FAIL — `Ran 1 test`, `failures=4`（四种 listing 过期情况在基线下未被拒绝）；日志 `/tmp/opencode/t8a1-r1-red-load.log`
- 红 — `test_package_inputs_workflow.py -k verify_input_upload_checks_listing_expiry`：FAIL — `Ran 1 test`, `failures=4`；日志 `/tmp/opencode/t8a1-r1-red-verify.log`
- 基线直测 — `test_linux_tarball_workflow.py -k zip64_member`：PASS — `Ran 1 test OK`；`read_local_header` 的 `Blocked` 分支在基线已存在，本用例补充直接证明（外层 `Refused` 断言保留）；日志 `/tmp/opencode/t8a1-r1-red-zip64.log`
- 绿 — 聚焦：
  - `test_package_inputs.py -k listing_artifact_expiry`：`Ran 1 test OK`；`/tmp/opencode/t8a1-r1-green-load.log`
  - `test_package_inputs_workflow.py -k verify_input_upload_checks_listing_expiry`：`Ran 1 test OK`；`/tmp/opencode/t8a1-r1-green-verify.log`
  - `test_linux_tarball_workflow.py -k MeasureZipEntriesTests`：`Ran 5 tests OK`；`/tmp/opencode/t8a1-r1-green-zip.log`
  - `test_package_inputs.py` 全套：`Ran 105 tests OK`；`/tmp/opencode/t8a1-r1-green-package-inputs-full.log`
- 绿 — Jammy release-drafts 全套：PASS — `Ran 903 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8a1-r1-jammy-release.log`
- 绿 — scripts 全套（哈希锁定 SDK）：PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8a1-r1-jammy-scripts.log`
- 绿 — caller lint：PASS — exit 0，34 tests OK，仅已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8a1-r1-lint.log`
- 绿 — `git diff --check`：exit 0。

### 局限（第 1 轮）

- 仅检查 listing `record` 的 `expires_at`，没有改动 listing 记录其他字段校验；按 ID metadata 仍会在下载后检查。
- P3 直接断言在基线即通过，属于为既有 `read_local_header` 分支补证据；无生产代码改动对应该项。
