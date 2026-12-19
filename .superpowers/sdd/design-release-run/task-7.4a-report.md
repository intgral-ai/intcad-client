# Task 7.4a 报告 — 绑定 producer 收据并对齐发布保留期

**状态：** 已完成本地实现、测试和本地提交；未推送、未建 PR、未运行云端任务、未访问 secret，未委派。
**分支：** `release/same-run-inputs`
**基线：** `272727fd1cd321ba57afe95a69c787cd5cf26d64`
**本地提交：** `c023de599bfce88431d1184ee843e0cb269bc136`
**提交范围（4 个文件）：**
- `.github/workflows/desktop-build.yml`
- `.github/release-drafts/package_inputs.py`
- `.github/release-drafts/test_package_inputs.py`
- `.github/scripts/test_desktop_build_native.py`

本报告按前序任务惯例保持未跟踪。未改旧审批/等待-run 路径、包格式消费者、策略、签名、发布启用、rehearsal 或其他文件。

## 实现摘要

### 1. producer workflow（`.github/workflows/desktop-build.yml`）

- 给共享 native 收据上传步骤 `&native-receipt` 增加 `id: native_receipt`；`macos` 仍通过 `*native-receipt` 复用同一个锚定步骤。
- `windows` 与 `macos` 两个 job 都暴露：
  - `receipt_artifact_id: ${{ steps.native_receipt.outputs.artifact-id }}`
  - `receipt_artifact_digest: ${{ format('sha256:{0}', steps.native_receipt.outputs.artifact-digest) }}`
- Linux `build` job 在既有 `receipt_artifact_id` 旁新增：
  - `receipt_artifact_digest: ${{ format('sha256:{0}', steps.receipt_upload.outputs.artifact-digest) }}`
- 既有 Linux evidence pin（`artifact_id`、`archive_sha256` 等）与 native payload pin（`package_payload_id`、`package_payload_sha256`、`package_binary_pins`）保持不变。
- 未新增顶层 `workflow_call.outputs`；admission、policy 与 build gate 未改。

### 2. 保留期

以下正式发布产物按受保护的调用方身份保留 90 天，普通直接构建保留 7 天：
`${{ github.workflow_ref == 'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main' && 90 || 7 }}`
- `release_admission` 上传的 admission 证据；
- `build` 上传的 Linux evidence 与 Jammy 上传收据；
- 共享锚定步骤上传的 native scope receipt 与 native package payload。

未改：
- 所有 cache handoff 上传仍为 1 天；
- 旧包格式消费者上传（tar/deb/rpm/AppImage/smoke/arch/flatpak/msi/dmg）仍为 7 天；
- agent tree/smoke 已为 90 天，保持；
- 直接构建的 cache 权限与行为未改。

### 3. same-run intake（`.github/release-drafts/package_inputs.py`）

严格扩展的精确 locator 集合（缺失或多余键都拒绝）：
- `admission.outputs`：14 个既有键不变。
- `linux_build_payload.outputs`：19 个既有键不变。
- `build.outputs`：18 个键，新增 `receipt_artifact_digest`。
- `windows.outputs` / `macos.outputs`（native）：6 个键：
  `package_payload_id`, `package_payload_sha256`, `package_binary_pins`,
  `cache_handoff`, `receipt_artifact_id`, `receipt_artifact_digest`。

收据校验：
- Linux receipt 同时按 `build.receipt_artifact_id` 与 `build.receipt_artifact_digest` 通过 `_located_artifact` 匹配唯一预期名称、run 列表、ID 与 digest；
- Windows/macOS receipt 同样按 `windows/macos` 的 `receipt_artifact_id` / `receipt_artifact_digest` 定位，不再用 `_single_artifact` 仅按名称回退；
- 两者随后经 `_download_checked` 走既有 `intake._download_artifact`，校验 by-ID metadata、大小、过期时间和下载字节；
- receipt 内容校验（Linux producer receipt、native run/candidate/build/cache 校验）与 native `package_binary_pins` 实测绑定检查保留；
- 旧 `load_release` waiting-run 合同未改，仍按既有名称路径选择收据并保留旧审批测试。

### 4. 消费者测试与空 cache handoff

`test_agent_inputs.py`、`test_package_assemble_same_run.py` 等消费者继续共用 `SameRunFixture.make_locators`，其 build 与两个 native output 均显式传入 `"cache_handoff": ""`，并已包含新的收据 locator。新增 intake 拒绝测试确认三类 lane 省略 `cache_handoff` 都会被拒绝，而非默认补空。未改变直接构建 cache 权限或行为。

## TDD 红绿证据

所有 Python 命令都清除了 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、`SCCACHE_DIR`、`SCCACHE_BASEDIR` 并使用 `python3 -B`。

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — release-drafts | `env -u RUSTC_WRAPPER -u RUSTC_WORKSPACE_WRAPPER -u SCCACHE_DIR -u SCCACHE_BASEDIR python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` | FAIL — `Ran 103 tests`, `FAILED (failures=92, errors=8)`；新 locator 键被旧精确集合拒绝，新收据 digest/空 cache 测试失败。日志 `/tmp/opencode/t74a-red-release.log` |
| 红 — scripts | 同上模式，`-s .github/scripts -p 'test_desktop_build_native.py'` | FAIL — `Ran 37 tests`, `FAILED (failures=9)`；旧 workflow 精确输出/保留期断言与新增 native 锚定/保守期测试失败。日志 `/tmp/opencode/t74a-red-scripts.log` |
| 绿 — 聚焦 release-drafts | 同上 `test_package_inputs.py` | PASS — `Ran 103 tests in 14.663s`, `OK`。日志 `/tmp/opencode/t74a-green-release-focused.log` |
| 绿 — 聚焦 scripts | 同上 `test_desktop_build_native.py` | PASS — `Ran 37 tests in 0.981s`, `OK`。日志 `/tmp/opencode/t74a-green-scripts-focused.log` |
| 绿 — 本地 release-drafts 全套 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`（本地 Python；未注入 SDK） | PASS — `Ran 832 tests`, `OK (skipped=26)`。日志 `/tmp/opencode/t74a-local-release.log` |
| 绿 — 本地 scripts 全套 | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 564 tests`, `OK (skipped=11)`。日志 `/tmp/opencode/t74a-local-scripts.log` |
| 绿 — Jammy release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — Python 3.10.12；`Ran 832 tests`, `OK (skipped=14)`。日志 `/tmp/opencode/t74a-jammy-release.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同一容器挂载参数，容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Successfully installed botocore-1.43.79 jmespath-1.1.0 python-dateutil-2.9.0.post0 six-1.17.0 urllib3-2.7.0`；`Ran 564 tests`, `OK (skipped=4)`。日志 `/tmp/opencode/t74a-jammy-scripts.log` |
| 差异检查 | `git diff --check`（提交前） | PASS，exit 0 |

说明：本地 SDK 缺失导致的 skip 数量高于 Jammy 注入 hash-locked SDK 后的数量；两套 workflow 结构检查均在上述全套中通过（含 `test_release_control_workflows` 严格 workflow 解析、`test_desktop_release_caller`、`test_linux_tarball_workflow` 与 `test_desktop_build_native`）。

## 新增/调整测试覆盖

- 两个 native job（`windows` 与 `macos` 共享 `&native-receipt` / `*native-receipt`）均解析到唯一 `id: native_receipt` 并暴露 `receipt_artifact_id` / `receipt_artifact_digest`；保留原 native payload pin 与 `cache_handoff`。
- Linux `build` job 输出精确集合及 `receipt_artifact_digest` 单前缀表达式；顶层 `workflow_call` 输出不新增。
- 错误/缺失收据 locator：缺失 `receipt_artifact_id` / `receipt_artifact_digest`、错误 ID、把 payload ID 当收据、错误 digest、裸 hex、`sha256:sha256:` 双前缀、大写 hex 均拒绝。
- 实际 digest 格式：workflow 使用一次 `format('sha256:{0}', ...)`；intake 用 `intake.SHA` 校验 `sha256:<64 小写 hex>`。
- 收据 by-ID metadata 与下载字节篡改仍被拒绝（Linux 既有 + native 新增）。
- 保留期表达式用本地求值测试：受保护 release caller 得 90，直接 `desktop-build.yml@main` 得 7，其他 caller 得 7；cache 仍 1；旧包消费者仍 7。
- 旧 `load_release` waiting-run 全部既有测试保持通过；直接构建 cache 测试保持通过。
- 精确 workflow output 名称与 `package_inputs` 常量一致，避免脱节。

## 遗留项与限制

1. 本任务仅改 producer 输出与 intake 校验；T7.4b/7.4c/7.4d 的 `inputs_*` job、control-only lane 接线、Flatpak runtime/Git 与 `payload_record` 尚未接线，本任务提供的收据 locator 可供后续消费。
2. 没有真实 GitHub Actions 运行、云端 artifact 上传/下载或真实 Windows/macOS runner 证据；全部验证为静态 workflow 断言与离线合成 fixture。真实上传动作的 `artifact-digest` 为裸 hex、经 `format('sha256:{0}', ...)` 输出单前缀，已有既有 Linux `archive_sha256` 惯例与测试支撑，但未在托管 runner 实测。
3. 保留期表达式以 `github.workflow_ref` 精确匹配受保护 release caller；job 级既有 gate 仍独立要求 repository/ref/protected/actor/attempt，未放宽。
4. 旧包消费者、签名、发布启用和独立 rehearsal workflow（T12）按要求未触碰；旧审批环境路径保持原样。
5. 无推送、PR、云端任务、secret 访问、策略或工具锁改动，无委派。
