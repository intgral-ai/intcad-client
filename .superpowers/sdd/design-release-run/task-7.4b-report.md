# Task 7.4b 报告 — 同 run 输入作业与控制专用 CLI

**状态：** 已按 brief 完成本地实现、测试和两个本地提交；未推送、未建 PR、未运行云端任务、未访问 secret、未委派。
**分支：** `release/same-run-inputs`
**基线：** `c023de599bfce88431d1184ee843e0cb269bc136`
**本地提交：**
1. `085017e903dae13755ea27cb700a32a70ee61a70` — `Add control-only same-run package input entrypoint`
   - `.github/release-drafts/package_inputs_workflow.py`
   - `.github/release-drafts/test_package_inputs_workflow.py`
2. `6612998c5a5845ec4038dffc151e905ad0eab922` — `Wire same-run package input jobs`
   - `.github/workflows/desktop-build.yml`
   - `.github/scripts/test_package_inputs_workflow_jobs.py`
   - `.github/scripts/test_agent_jobs_workflow.py`
   - `.github/scripts/test_desktop_build_native.py`
3. `52338da7d3f4728473f951208f99fdc156d9a5ec` — `Bind package input pins to the measured handoff`（第 1 轮审查修复）
   - `.github/release-drafts/package_inputs_workflow.py`
   - `.github/release-drafts/test_package_inputs_workflow.py`
   - `.github/scripts/test_package_inputs_workflow_jobs.py`
   - `.github/workflows/desktop-build.yml`

本报告按前序任务惯例保持未跟踪。未改动策略（`linux_tarball_policy.json` 仍为 `enabled: false`）、签名、发布启用、现有作业身份/触发器、旧包格式消费者、`workflow_call.outputs` 或 Flatpak/payload_record。未实现 T8。

## 一、控制入口与接口

新增控制专用模块 `.github/release-drafts/package_inputs_workflow.py`，唯一入口命令：

```sh
python3 -B control/.github/release-drafts/package_inputs_workflow.py assemble
python3 -B control/.github/release-drafts/package_inputs_workflow.py pins
```

公开 Python 接口：

```python
assemble_from_environment(environ=None, *, reader=None, opener=None,
                          image=None, now=None, token=None) -> dict
emit_pins_from_environment(environ=None) -> str   # compact JSON pins, writes GITHUB_OUTPUT
member_set(lane) -> set[str]                      # exact inner member allowlist
# 常量：ARTIFACT_NAMES, ADMISSION_ENV, BUILD_ENV, LINUX_ENV, NATIVE_ENV,
#       AGENT_ENV, SMOKE_ENV, AUXILIARY_MEMBER, MANIFEST_MEMBER
```

### 1. 显式环境字段与 7.4a 精确输出集

工作流只通过 `env:` 传递固定 lane 字面量和 `needs` 输出，`run:` 中没有任何 `${{ }}` 插值：

- 固定控制字段：`INTCAD_PACKAGE_INPUTS_LANE`、`INTCAD_PACKAGE_INPUTS_CONTROL`、`INTCAD_PACKAGE_INPUTS_REPOSITORY`、`INTCAD_PACKAGE_INPUTS_POLICY_ENABLED`、`INTCAD_PACKAGE_INPUTS_ADMIT_SOURCE_COMMIT`；读取 token `INTCAD_PACKAGE_INPUTS_TOKEN` 只出现在 assemble 步骤。
- 精确 upstream 集（键与 7.4a 常量逐一相等）：
  - `ADMISSION_*` ← `needs.release_admission.outputs.*`（14 个，`approved … source_date_epoch`）
  - Linux：`BUILD_*` ← `needs.build.outputs.*`（18 个）；`LINUX_*` ← `needs.linux_build_payload.outputs.*`（19 个）
  - MSI/DMG：`NATIVE_*` ← `needs.windows/macos.outputs.*`（6 个）
  - Agent：`AGENT_*`（4 个）← `agent_linux` / `agent_windows` / `agent_macos`
  - 原生 smoke：`SMOKE_*`（4 个，含 `SMOKE_SHA256`）← `agent_windows_smoke` / `agent_macos_smoke`
- **空 cache_handoff**：`_collect_outputs` 只对 `BUILD_CACHE_HANDOFF` / `NATIVE_CACHE_HANDOFF` 接受“环境变量缺失”或空字符串，并归一化为 `""` 传给 `package_inputs.load_inputs`；任何非空值（暖缓存）在读取任何 artifact 前拒绝；其他必需字段缺失或为空一律拒绝，不删键、不默认补空。

### 2. 可信上下文与 API 复用

- `_trusted_context` 校验 `GITHUB_RUN_ID`、`GITHUB_RUN_ATTEMPT == 1`、`GITHUB_WORKFLOW_SHA`、`GITHUB_WORKFLOW_REF == desktop-release.yml@refs/heads/main`、event、repository/ID、`refs/heads/main`、`GITHUB_REF_PROTECTED == true`、`GITHUB_ACTOR_ID`、策略开关 `true`；`assemble` 还校验 `admit.source_commit` 与 admission/binding 源一致。
- 复用真实 API，无重复解析：
  - `package_inputs.load_inputs`（T7a）
  - `agent_inputs.load_agent_inputs`（T7.2）
  - `package_inputs.export_candidate`（Git 对象导出，不执行候选代码）
  - `agent_inputs._control_tool_lock`（从 control 提交 blob 读取的受信任 `package_tools.lock.json`）
  - `package_assemble.stage` / `assemble`、`package_assemble_fanout.predict_tarball`、`package_assemble_native.stage_dmg`（T7.3）
- 读取器与打包工具下载分离：GitHub artifact reader 为 `package_inputs.GitHubReader(token)`；打包工具下载使用无凭据的 `package_tools.tool_opener()`；token 在调用子进程前从环境和进程环境中移除，Git/tar 子进程不继承 token。工作区根目录为 `RUNNER_TEMP/intcad-package-inputs-<lane>`，模式 `0700`，publish 目录 `0700`；所有读取均有上限（handoff 1 MiB、approval JSON 16 MiB/64 KiB、evidence/inventory 64 MiB、manifest 16 MiB、ZIP/ZIP 归档流式复制并校验大小/摘要）。
- 不运行候选可执行文件、脚本或 smoke；`local_reference` 从不传入（同 run 路径默认拒绝）。Linux 仅运行受信任的 Jammy `tar`/`gzip` 做 tar 预测；MSI 下载/解包锁定的 WiX kit；DMG 仅 `stage_dmg`，从不调用 `_kit_plan`/`_fetch_kit`、不计划或获取 Apple 工具。

## 二、上传成员集与 `pins` 合同

每个 lane 一个外层 `actions/upload-artifact`（`compression-level: 0`、`retention-days: 90`、`if-no-files-found: error`），只上传控制代码显式 allowlist 中的 `publish` 文件；内部 ZIP 逐字节复制，POSIX 模式随原 ZIP 字节保留。工作流显式列出每个成员的路径（Linux 31 项 / MSI 7 项 / DMG 1 项）。

### Linux（外层 artifact：`intcad-package-inputs-linux`，共 31 个成员）

- `approval-tar.zip`、`approval-deb.zip`、`approval-rpm.zip`、`approval-appimage.zip`、`approval-arch.zip`
- `auxiliary.zip`（**全格式共享一次**；tar/deb/rpm/appimage 复用同一 `stage` 的 auxiliary；arch 也引用同一 stage/预测 tarball）
- `evidence-{tar,deb,rpm,appimage}-{releasePlatform,clientValidation,noticeDisposition,agentDisposition,toolchain}.json`（20 个）
- `inventory-{tar,deb,rpm,appimage}.json`（4 个）
- `evidence-arch-toolchain.json`（arch 无独立 inventory）

### MSI（`intcad-package-inputs-msi`，共 7 个成员）

- `approval-msi.zip`（已包含 Windows WiX `files/` 与 `kit/`，不含两个 payload 可执行文件）
- `evidence-msi-{releasePlatform,clientValidation,noticeDisposition,agentDisposition,toolchain}.json`
- `inventory-msi.json`

### DMG（`intcad-package-inputs-dmg`，共 1 个成员）

- `stage-manifest.json`（不传松散 DMG 文件，不获取 Apple 工具）

### `pins`（唯一作业输出：`needs.inputs_<lane>.outputs.pins`）

紧凑确定性 JSON（`json.dumps(..., sort_keys=True, separators=(",", ":"))`，无路径/时钟；相同输入与上传身份下逐字节稳定）：

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-package-inputs-pins",
  "lane": "linux|msi|dmg",
  "run": {"id": 123, "attempt": 1, "workflowSha": "<40 hex>"},
  "version": "0.1.4",
  "bindingSha256": "sha256:<64 hex>",
  "source": {"revision": "<40 hex>", "tree": "<40 hex>", "lockSha256": "sha256:<64 hex>"},
  "sourceDateEpoch": "1797316305",
  "toolLockSha256": "sha256:<64 hex>",
  "artifacts": {
    "admission": {"name": "...", "artifactId": 1, "digest": "sha256:...", "size": 1},
    "payload":   {"name": "...", "artifactId": 2, "digest": "sha256:...", "size": 1},
    "receipt":   {"name": "...", "artifactId": 3, "digest": "sha256:...", "size": 1},
    "agentTree": {"name": "...", "artifactId": 4, "digest": "sha256:...", "size": 1},
    "agentSmoke": {"name": "...", "artifactId": 5, "digest": "sha256:...", "size": 1}
  },
  "agent": {"lane": "...", "platform": "...", "target": "...",
            "treeSha256": "sha256:...", "recordSha256": "sha256:...",
            "smokeSha256": "sha256:..."},
  "upload": {"artifactName": "intcad-package-inputs-linux", "artifactId": 910001,
             "digest": "sha256:<outer upload digest>"},
  "members": {"<inner member name>": "sha256:<inner member file hash>"},
  "formats": {
    "tar": {"approvalMember": "approval-tar.zip",
            "approvalArchiveSha256": "sha256:<ZIP bytes>",
            "approvalSha256": "sha256:<approval.json inside ZIP>",
            "approvalArtifact": "intcad-client-linux-tarball-approval",
            "evidence": {"releasePlatform": {"member": "...", "sha256": "..."}, "...": {}},
            "inventory": {"member": "inventory-tar.json", "sha256": "..."}},
    "msi": {"approvalMember": "approval-msi.zip", "approvalArchiveSha256": "...",
            "approvalSha256": "...", "approvalArtifact": "intcad-msi-approval",
            "evidence": {...}, "inventory": {...}},
    "dmg": {"manifestMember": "stage-manifest.json",
            "manifestSha256": "sha256:<stage manifest>", "manifestBytes": 1234}
  },
  "stage": {
    "identity": "sha256:<package_assemble staged identity>",
    "auxiliaryMember": "auxiliary.zip",
    "auxiliarySha256": "sha256:<shared auxiliary ZIP bytes>",
    "predictedTarball": {"name": "intcad-0.1.4-linux-x86_64.tar.gz",
                         "sha256": "sha256:<predicted tar>", "bytes": 1234}
  }
}
```

- `dmg` 无 `stage`；`linux` 的 `artifacts` 无 `agentSmoke`；`stage` 仅 Linux。`agent.smokeSha256` 仅原生 lane 有。
- **三层摘要严格区分**：`upload.digest` 是外层 upload-artifact ZIP 摘要；`members[...]` 是外层内成员文件摘要（其中 `approval-*.zip`/`auxiliary.zip` 是原 ZIP 字节摘要）；`formats.*.approvalSha256` 是 approval ZIP 内 `approval.json` 摘要；DMG 为 `formats.dmg.manifestSha256`。
- 发射前校验（assemble 写 `publish` 输出前与 pins 步骤写 `pins` 输出前各做一次）：handoff 字段/模式、原始 artifact pins、agent 元数据、成员 allowlist、publish 目录逐文件常规单链接与 SHA-256 重测、各 approval ZIP 内 `approval.json` 摘要重测、DMG manifest 字节数/摘要重测；pins 步骤还校验 `upload-artifact` 输出 ID（正整数十进制）和 digest（单个 `sha256:` + 64 位小写 hex，拒绝缺失、裸 hex、双前缀、大写、错误长度）。任何篡改、增删、符号链接或畸形上传身份都拒绝，且不写 `pins` 输出。

## 三、工作流接线（`.github/workflows/desktop-build.yml`）

新增作业（均 `runs-on: ubuntu-22.04`、`timeout-minutes: 45`、无 `environment`/secrets/OIDC）：

| 作业 | 直接 `needs` |
|---|---|
| `inputs_linux` | `[admit, release_admission, linux_tar_policy, build, linux_build_payload, agent_linux]` |
| `inputs_windows` | `[admit, release_admission, linux_tar_policy, windows, agent_windows, agent_windows_smoke]` |
| `inputs_macos` | `[admit, release_admission, linux_tar_policy, macos, agent_macos, agent_macos_smoke]` |

- 公共门禁：`!cancelled()`、受保护 `desktop-release.yml@main`（event/repository/ID/ref/ref_protected/actor/attempt）、`admit` 成功且 source 非空、`release_admission` 成功且 `approved == 'true'`、run/attempt/workflow SHA/source/date_epoch 与当前 run 一致、`linux_tar_policy` 成功且 `enabled == 'true'`；再要求本 lane 的 producer/verifier/tree/smoke 全部成功且关键输出非空。直接 `desktop-build.yml` 调度、取消、策略关闭、任一前置失败/跳过/输出为空均不启动。
- 权限仅 `actions: read`、`contents: read`；两个 checkout 都 `persist-credentials: false`（control 用 `github.workflow_sha`，candidate 用 `needs.admit.outputs.source_commit` 作为数据）；仅 pinned `actions/checkout` 与 `actions/upload-artifact`。
- token 只在 assemble 步骤的 `env`（`INTCAD_PACKAGE_INPUTS_TOKEN: ${{ github.token }}`）出现一次；pins/upload/checkout 步骤无显式 token；上传步骤显式列出 `publish` 目录下的成员路径；作业输出仅 `pins: ${{ steps.pins.outputs.pins }}`。
- 现有作业身份、触发器、旧消费者、策略与启用开关均未改；仅同步更新了两处现有静态测试的预期：`test_desktop_build_native.py` 增加三个新作业名；`test_agent_jobs_workflow.py` 将“尚无消费者”改为“只有 `inputs_*` 控制作业消费 agent 作业，旧打包 lane 仍不消费”。

## 四、TDD 红/绿证据

所有 Python 命令均清除 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_DIR`/`SCCACHE_BASEDIR` 并使用 `python3 -B`。

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 入口测试（先写测试） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py'` | FAIL — `ImportError: No module named 'package_inputs_workflow'`；日志 `/tmp/opencode/t74b-red-release.log` |
| 红 — 作业测试（先写测试） | `python3 -B -m unittest discover -s .github/scripts -p 'test_package_inputs_workflow_jobs.py'` | FAIL — `ImportError: No module named 'package_inputs_workflow'`；日志 `/tmp/opencode/t74b-red-jobs.log` |
| 红 — 现有作业集合断言 | `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build_native.py'` | FAIL — `Ran 37 tests`, `FAILED (failures=1)`：缺少 `inputs_linux/windows/macos`；日志 `/tmp/opencode/t74b-red-native-workflow.log` |
| 绿 — 聚焦本地入口 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py'` | PASS — `Ran 17 tests`, `OK (skipped=1)`（本地无精确 Jammy tar/gzip，Linux 正例经 `real_tools.missing` 跳过）；日志 `/tmp/opencode/t74b-final-local-focused.log` |
| 绿 — 聚焦本地作业 | 同上 `-s .github/scripts -p 'test_package_inputs_workflow_jobs.py'` | PASS — `Ran 4 tests`, `OK`；日志 `/tmp/opencode/t74b-final-local-jobs-focused.log` |
| 绿 — 本地 release-drafts 全套 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 849 tests`, `OK (skipped=27)`；日志 `/tmp/opencode/t74b-final-local-release.log` |
| 绿 — 本地 scripts 全套 | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 568 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74b-final-local-scripts.log` |
| 绿 — Jammy 聚焦入口（真实 Jammy tar/gzip） | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py'` | PASS — `Ran 17 tests`, `OK`（含 Linux 31 成员全流程与预测 tar）；日志 `/tmp/opencode/t74b-final-jammy-focused.log` |
| 绿 — Jammy release-drafts 全套 | 同一容器 `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 849 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74b-final-jammy-release2.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同一容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 568 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74b-final-jammy-scripts.log` |
| 绿 — 受保护 caller lint | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0；仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t74b-final-lint.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |

新增测试覆盖：

- **正例成员/输出合同**：MSI 7 成员、DMG 1 成员、Linux 31 成员（Jammy 实测）；校验 `pins` 字段、确定性/紧凑性、无路径泄漏、`members` 与发布文件哈希、approval ZIP 内 `approval.json` 摘要、evidence/inventory 对应、Linux 共享 `auxiliary.zip` 只上传一次且 `stage` 身份/预测 tar 固定、WiX 材料可被 `native_package_workflow.extract_materials` 读取、DMG 仅 manifest 且 `_kit_plan`/`_fetch_kit` 从未调用。
- **缺失/错配 locator**：缺失或空必需字段、错误 artifact ID/digest、错误的 agent/smoke/收据 locator、admission digest 错配、错误 admit source、直接 dispatch、取消/禁用策略/错误 actor/attempt/ref/repo/event/lane/路径、非空 `cache_handoff`（在读取任何 artifact 前拒绝）。
- **空 cache 处理**：三个 lane 的缺失/空 `cache_handoff` 都归一化为 `""` 并保留精确 7.4a 键集；必需字段缺失/为空拒绝。
- **上传与产物篡改**：非法 upload ID（空、0、前导零、非数字、负数、超长）、非法 digest（空、裸 hex、双前缀、大写、错误长度、错算法、换行）、错误 lane、缺失 work root、publish 多余/缺失/篡改/符号链接文件、篡改 approval ZIP/approval.json 摘要、篡改 handoff 字段/lane 全部拒绝且不写 `pins`。
- **工具不可用不伪造成功**：MSI opener 离线拒绝；Linux 模拟 `/usr/bin/tar` 不可用拒绝；均不产生 publish/handoff 输出。
- **无候选执行**：记录 `subprocess.run/Popen`，只允许 Git 对象读取与 Jammy `/usr/bin/tar`、`/usr/bin/gzip`，不含候选程序/脚本。
- **显式 allowlist**：publish 目录只含 `member_set(lane)` 精确集合，排除 candidate/control/tools/stage/kit/source 等；工作流上传步骤逐项列出 `publish` 下允许成员。
- **作业门禁/权限**：三个作业均确认 Jammy、精确直接 `needs`、无环境/secret/OIDC/cache、`actions: read`+`contents: read`、checkout `persist-credentials: false`、pinned actions、显式 env 映射精确匹配 7.4a 输出集、token 仅 assemble 步骤、上传 90 天/`compression-level: 0`、`pins` 唯一输出、门禁对直接调度/取消/策略禁用/任一前置失败/所有 run 绑定错配均拒绝，且不等待无关平台作业。

## 五、交接与已知局限

### 给 T8

- 消费 `needs.inputs_<lane>.outputs.pins`（单行紧凑 JSON），先按 `upload.artifactId` / `upload.digest` 下载外层 upload-artifact 并按 `members` 校验外层解包后的每个 inner member 字节哈希；不要假设 `upload.digest` 等于任何 ZIP 摘要。
- Linux 各格式从 `formats.<kind>.approvalMember` 取 approval ZIP，统一使用 `stage.auxiliaryMember`（`auxiliary.zip`，只上传一份）和 `formats.<kind>.approvalSha256` 校验 approval ZIP 内 `approval.json`；evidence/inventory 路径与摘要在 `formats.<kind>` 中给出。MSI 同理（无 auxiliary）；DMG 仅取 `stage-manifest.json` 并用 `formats.dmg.manifestSha256` 校验。
- `pins` 携带 `run`、`bindingSha256`、`source`、`sourceDateEpoch`、`toolLockSha256`、`version`、`artifacts`（原始 artifact pins）和 `agent` 元数据，可直接绑定到 lane 校验策略；未提供本地路径或候选代码输出。

### 给 T7.4c / T7.4d

- Linux `pins.stage` 提供 `identity`（`package_assemble` 的 staged identity）、共享 `auxiliarySha256`、`predictedTarball`（名字/摘要/字节数），加上 `pins.artifacts`（admission/payload/receipt/agentTree）与 `agent` 摘要、`source`、`sourceDateEpoch`、`toolLockSha256`、`version`、`bindingSha256`，供 T7.4c 从原始 artifact 与 Git 导出的候选独立重建相同 stage/tar 并核对，不需要接收松散可执行文件。Flatpak 本身未实现。
- T7.4d 可按 `pins.artifacts`、`pins.upload`、`pins.formats` 汇总输入 artifact 与 approval/manifest 身份；`payload_record` 本身未实现。

### 局限

1. 未运行真实 GitHub Actions：`actions/upload-artifact` 外层 ZIP 形状/由显式文件列表生成的内成员名、托管 runner 的 `github.token`/`ImageVersion` 行为仅有静态契约与离线 fixture 验证；真实上传/下载未实测（BLOCKED：无云端授权）。
2. 本地离线测试用 fixture reader/opener 与既有 fixture 打包工具；真实打包工具网络下载与真实 runner 镜像测量未执行。Linux 完整正例（含真实 Jammy tar/gzip 预测，及 zstd 压缩 `.deb` 工具解包时调用锁定 host-zstd 的路径）在 `intcad-t1-jammy-venv:local` 中运行；本机因无精确 `/usr/bin/tar`、`gzip` 通过 `real_tools.missing` 跳过该正例（`INTCAD_REQUIRE_REAL_TOOLS=1` 下会失败而非跳过），并有本地失败关闭用例。zstd 路径使用锁定摘要一致的 fixture host-zstd 程序，未测量真实 `/usr/bin/zstd` 字节。
3. 没有 Windows/macOS 真实 runner 证据；DMG 按 brief 仅停在 Linux `stage_dmg`，未获取 Apple 工具、未生成最终 DMG approval。
4. Flatpak、payload_record、T8 消费者迁移、策略启用、旧审批环境/旧消费者移除均留给后续任务；本任务未改策略或旧路径。
5. 未推送、未开 PR、未运行云端、未访问 secret、未委派。


## 六、第 1 轮审查修复（提交 `52338da7d3f4728473f951208f99fdc156d9a5ec`）

审查结论 Spec FAIL / Quality FAIL 的三个问题已全部处理：

1. **CLI 拒绝仅输出固定错误类别，不泄露路径/异常文本**
   - `main` 不再打印 `Refused` 文本；`REFUSED_MESSAGE = "Package inputs refused: invalid or mismatched release inputs."`，`FAILED_MESSAGE = "Package inputs failed: unexpected control error."`，两阶段均为固定类别字符串。候选路径（如 `agent_tree._rows` 拒绝中的路径）或任何异常消息都不会出现在 stdout/stderr。
   - 回归测试 `test_cli_refusals_print_only_fixed_categories_without_sensitive_text` 对 assemble/pins 两阶段分别注入含 `SENTINEL`、候选路径、secret token 的 `Refused` 与普通异常，断言退出码 1、stdout 为空、stderr 精确等于固定类别且不含敏感标记/路径。

2. **pins 发射绑定已测量 handoff，并严格检查 allowlist 与嵌入文档**
   - assemble 在写出 handoff 原始字节后，将 `handoff_sha256=<原始字节 sha256:…>` 写入受信 `GITHUB_OUTPUT`（`steps.assemble.outputs.handoff_sha256`）。
   - 三个 lane 的 pins 步骤通过显式 env `INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256: ${{ steps.assemble.outputs.handoff_sha256 }}` 接收摘要；`emit_pins_from_environment` 先校验摘要格式，再读取 handoff 原始字节比对摘要，之后才做 JSON 解析与字段校验（缺失/非法摘要、旧摘要配篡改 JSON 或畸形 JSON 均在解析前以 “handoff … measured digest” 拒绝）。
   - 生产代码在 `_validate_handoff`、`_validate_publish` 及 `_Publisher` 完成后均严格检查实际成员集合等于 `member_set(lane)`；`_validate_publish` 还以 embedded approval.json、evidence/inventory JSON 和 DMG manifest 交叉校验 handoff 的 binding/source/run/version、artifact pins，以及 Arch `tarballSha256` 对 `stage.predictedTarball.sha256`。
   - 新反例测试（均为合法格式、补齐/不补齐可信摘要两种情况）：
     - `test_handoff_digest_is_required_and_checked_before_parsing`：缺失/畸形/旧摘要、合法格式错误 binding、畸形 JSON 均拒绝；
     - `test_valid_format_wrong_binding_and_artifact_pins_are_refused`（MSI/DMG）与 `test_linux_valid_format_binding_artifact_pin_and_members_are_refused`：合法格式错误 binding、artifact pin、缺失/额外 member，旧摘要按 measured digest 拒绝，更新为新摘要后按 binding/artifact pins/members 等语义检查拒绝；
     - `test_valid_format_wrong_stage_identity_is_refused`（Linux）：合法格式错误 `stage.identity` 被 measured digest 拒绝；
     - `test_handoff_and_publish_member_sets_must_equal_the_lane_allowlist`：handoff 缺/多成员（新摘要匹配）与 publish 缺/多成员（合法 handoff+摘要）均按 allowlist 拒绝；
     - workflow 静态测试同步断言三个 lane 的 pins env 精确包含 `steps.assemble.outputs.handoff_sha256`。

3. **文档与测试修正 zstd `.deb` 工具解包**
   - 模块 docstring 不再声称只启动 Git/tar/gzip：明确列出 Git 对象读取、Jammy `tar`/`gzip`，以及当固定工具以 zstd 压缩 `.deb` 分发时，`package_tools` 会把 host `zstd` 私有复制并校验其字节等于锁中 `zstd` 可执行摘要后才以最小 `PATH`/`LANG` 环境执行；token 不进入该环境。
   - 新测试 `ZstdDebTests.test_deb_extraction_runs_only_the_pinned_host_zstd` 使用 `data.tar.zst` 的 fixture `dpkg-deb` 与锁定摘要一致的 fixture host-zstd，在 Jammy 容器执行完整 Linux 输入组装，断言只出现一次 `host-zstd -d -c`（位于 runner 私有工作目录、环境仅 `PATH`/`LANG`、无 token），其余子进程仅 Git 与 Jammy tar/gzip；本地无精确 Jammy tar/gzip 时仍经 `real_tools.missing` 跳过而不伪造成功。

### 第 1 轮红/绿证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 入口（测试先写） | `env -u RUSTC_WRAPPER … python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py'` | FAIL — `Ran 23 tests`, `failures=1, errors=18`：缺少 `handoff_sha256` 输出、CLI 泄露 `SENTINEL`、新语义校验未实现；日志 `/tmp/opencode/t74b-r1-red-release.log` |
| 红 — 作业（测试先写） | 同上 `-s .github/scripts -p 'test_package_inputs_workflow_jobs.py'` | FAIL — 3 个 lane 的 pins env 缺少 `INTCAD_PACKAGE_INPUTS_HANDOFF_SHA256`；日志 `/tmp/opencode/t74b-r1-red-jobs.log` |
| 绿 — 本地聚焦入口 | 同上 `-p 'test_package_inputs_workflow.py'` | PASS — `Ran 24 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74b-r1-green-release3.log` |
| 绿 — 本地聚焦作业 | 同上 `-s .github/scripts -p 'test_package_inputs_workflow_jobs.py'` | PASS — `Ran 4 tests`, `OK`；日志 `/tmp/opencode/t74b-r1-green-jobs.log` |
| 绿 — Jammy 聚焦入口 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py'` | PASS — `Ran 24 tests`, `OK`（含 Linux binding/artifact/stage/member 反例与 zstd `.deb` 路径）；日志 `/tmp/opencode/t74b-r1-jammy-focused2.log` |
| 绿 — 本地 release-drafts 全套 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`（清 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_DIR`/`SCCACHE_BASEDIR`/`SCCACHE_CACHE_SIZE`/`SCCACHE_IGNORE_SERVER_IO_ERROR`） | PASS — `Ran 856 tests`, `OK (skipped=30)`；日志 `/tmp/opencode/t74b-r1-final-local-release.log` |
| 绿 — 本地 scripts 全套 | 同上环境清理，`-s .github/scripts -p 'test_*.py'` | PASS — `Ran 568 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74b-r1-final-local-scripts2.log`（注：本机 shell 现含 `SCCACHE_CACHE_SIZE`，必须一并清理，否则既有 cold-build 用例会报缓存变量而非本任务失败） |
| 绿 — Jammy release-drafts 全套 | 同 Jammy 容器 `-p 'test_*.py'` | PASS — `Ran 856 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74b-r1-final-jammy-release.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同 Jammy 容器内 venv + `pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后跑 `test_*.py` | PASS — `Ran 568 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74b-r1-final-jammy-scripts.log` |
| 绿 — 受保护 caller lint | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，仅已知 queue 诊断；日志 `/tmp/opencode/t74b-r1-final-lint.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |

说明：以上第 1 轮最终结果取代本报告前文初次验证中的 849/17/16 测试计数；其余接口、成员集、T8/7.4c/d 交接内容不变。
