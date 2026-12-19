# Task 7.4d 报告 — 保留 payload 记录（复用与重打包）

**状态：** 已按 brief 完成本地实现、测试和两个本地提交；未推送、未建 PR、未运行云端任务、未访问 secret、未委派。
**分支：** `release/same-run-inputs`
**基线：** `f7bc349e819edfdbc6ec4f6e0898bee717a855bb`（T7.4a–c 已审查通过）
**本地提交（仅具名路径）：**
1. `753285785d7a063dd560beb005cb7bd47540687b` — `Add retained payload record control entrypoint`
   - `.github/release-drafts/payload_record_workflow.py`
   - `.github/release-drafts/test_payload_record_workflow.py`
2. `e31eda213c58854cb48bacb7301fd8582df24a14` — `Wire retained payload record job`
   - `.github/workflows/desktop-build.yml`
   - `.github/scripts/test_payload_record_workflow_jobs.py`
   - `.github/scripts/test_desktop_build_native.py`

本报告按前序任务惯例保持未跟踪。未改动策略（`linux_tarball_policy.json` 仍 `"enabled": false`）、工具锁、签名、发布启用、旧消费者/旧审批路径或 `workflow_call.outputs`；既有普通构建与旧等待-run 路径保持原样。

## 一、控制入口与 API

新增控制专用模块 `.github/release-drafts/payload_record_workflow.py`，CLI 唯一入口：

```sh
python3 -B control/.github/release-drafts/payload_record_workflow.py assemble
python3 -B control/.github/release-drafts/payload_record_workflow.py pins
```

公开接口与常量：

```python
assemble_from_environment(environ=None, *, reader=None, now=None,
                          token=None) -> dict
emit_pins_from_environment(environ=None) -> dict   # writes GITHUB_OUTPUT
# 常量：RECORD_JOB_NAME, INPUTS_JOB_NAMES, ARTIFACT_NAME="intcad-payload-record",
#       RECORD_MEMBER="payload-record.json", KIND="intcad-client-payload-record",
#       LANES, MAX_RECORD_BYTES, TOKEN_ENV, CONTROL_ENV, REPOSITORY_ENV,
#       POLICY_ENV, ADMIT_SOURCE_ENV, ADMISSION_ENV, BUILD_ENV, LINUX_ENV,
#       WINDOWS_ENV, MACOS_ENV, INPUTS_MSI_PINS_ENV, INPUTS_DMG_PINS_ENV,
#       UPLOAD_ID_ENV, UPLOAD_DIGEST_ENV, RECORD_SHA_ENV,
#       REFUSED_MESSAGE, FAILED_MESSAGE
```

- **三条 lane 独立加载、共同 admission**：`linux`、`msi`、`dmg` 各自调用 `package_inputs.load_inputs`，分别下载并验证 live admission/payload/receipt 及原生收据、二进制格式、GUI build-info。随后要求三者 `run_id/run_attempt/workflow_sha/created_at/binding/bindingSha256/admission/admission_artifact/version/source_date_epoch` 完全一致；admission、三条 payload、三条 receipt 共 7 个 artifact pin 的名称和 ID 全局互不相同，摘要来自实测下载/元数据。
- **原生 inputs 作业复核**：从运行 jobs API 独立要求 `inputs_windows`、`inputs_macos` 成功；严格解析 `needs.inputs_*.outputs.pins`（compact 规范 JSON、完整字段、复用 `inputs_workflow._validate_handoff`、artifactName/upload 严格校验），并逐项对照实测 lane 与 binding（run、version、bindingSha256、source、sourceDateEpoch、toolLockSha256、admission/payload/receipt pin）；不符即拒绝。
- **release_env 从候选 Git 数据计算**：候选 checkout 仅作为 Git 数据，`desktop_build_policy.release_env(candidate)` 读取已准入 commit 的 Git 对象；`desktop_build_policy.release_evidence(env, commit=...)` / `validate_release_evidence` 给出规范环境与 account 文件摘要；`SOURCE_DATE_EPOCH` 与 `needs.release_admission.outputs.source_date_epoch` 精确相等（非同日/同日秒差均拒绝）。每条 lane 的 GUI build-info 记录独立对照 release_env 的 release/version/commit/UTC date/account digest。调用前核对已提交政策常量与 binding/admission 一致，且 `desktop_build_policy.RUST_TOOLCHAIN == desktop_build_native.RUST == desktop_build_run.RUST`。
- **不执行候选代码**：仅 Git 对象读取子进程（control/候选 `git` 命令）；无候选程序/脚本/smoke 执行；token 只从 assemble 步骤读取并在子进程前移出环境。
- **CLI 固定错误类别**：共用 `_RefusingArgumentParser`（`add_help=False`，参数错误/`-h` 只输出固定类别，退出 1）；`Refused` 输出 `Payload record refused: invalid or mismatched release inputs.`，其他异常输出 `Payload record failed: unexpected control error.`，不泄露路径/异常/token。`pins` 阶段拒绝任何 read token。
- **产物与输出**：`assemble` 写私有 `publish/payload-record.json`（canonical compact JSON + 换行，≤256 KiB，0600/0700），输出 `publish` 与 `record_sha256`；`pins` 阶段重读并校验成员字节摘要、规范 JSON、完整 schema、run、控制工具锁、外层 upload ID/digest（正整数、单 `sha256:` 前缀；拒绝与成员摘要相同或与已记录 artifact ID 重复），分别输出 `artifact_id`、`artifact_digest`、`record_sha256`。

## 二、记录 schema（`payload-record.json`）

顶层精确字段：`schemaVersion=1`、`kind="intcad-client-payload-record"`、`provenance`、`reusable`、`lanes`、`packageInputs`。

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-payload-record",
  "provenance": {
    "repository": {"name": "intgral-ai/intcad-client", "id": 1472230509},
    "actorId": 61653609,
    "run": {"id": 123, "attempt": 1, "workflowSha": "<40 hex>"},
    "bindingSha256": "sha256:...",
    "admission": { "...": "已验证 admission 文档（schema/kind/repositoryId/runId/runAttempt/workflowSha/bindingSha256/qualificationSha256/engineRevision/source/platform）" },
    "admissionArtifact": {"name": "intcad-release-admission", "artifactId": 1,
                          "digest": "sha256:...", "size": 123}
  },
  "reusable": {
    "version": "0.1.4",
    "source": {"revision": "<40 hex>", "tree": "<40 hex>",
               "lockSha256": "sha256:..."},
    "sourceDateEpoch": "1797316305",
    "engine": {"repository": "intgral-ai/intcad-platform", "revision": "<40 hex>"},
    "releaseEnvironment": {"environmentSha256": "sha256:...",
                           "accountConfigSha256": "sha256:..."},
    "buildToolchain": {
      "rust": "1.99.1",
      "targets": {
        "linux": {"platform": "linux-x64", "target": "x86_64-unknown-linux-gnu", "rustflags": {}},
        "msi": {"platform": "windows-x64", "target": "x86_64-pc-windows-msvc",
                "rustflags": {"CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS": "-C target-feature=+crt-static"}},
        "dmg": {"platform": "macos-arm64", "target": "aarch64-apple-darwin", "rustflags": {}}
      }
    },
    "packagingTools": {"toolLockSha256": "sha256:..."}
  },
  "lanes": {
    "linux": {
      "platform": "linux-x64",
      "target": "x86_64-unknown-linux-gnu",
      "payloadArtifact": {"name": "...", "artifactId": 2, "digest": "sha256:...", "size": 123},
      "receiptArtifact": {"name": "...", "artifactId": 3, "digest": "sha256:...", "size": 123},
      "facts": {
        "binaries": {"intcad": {"sha256": "sha256:...", "bytes": 1},
                     "intcad-cli": {"sha256": "sha256:...", "bytes": 1}},
        "archiveSha256": "sha256:...", "archiveBytes": 123,
        "inventorySha256": "sha256:...", "inventoryBytes": 123
      },
      "buildInfo": [{"slice": "elf", "offset": 0,
                     "fields": {"release": "1", "version": "0.1.4",
                                "commit": "<40 hex>", "date": "YYYY-MM-DD",
                                "account": "sha256:..."}}]
    },
    "msi": {"platform": "windows-x64", "target": "x86_64-pc-windows-msvc",
            "payloadArtifact": {}, "receiptArtifact": {},
            "facts": {"binaries": {"intcad.exe": {}, "intcad-cli.exe": {}}},
            "buildInfo": [{"slice": "pe", "offset": 0, "fields": {}}]},
    "dmg": {"platform": "macos-arm64", "target": "aarch64-apple-darwin",
            "payloadArtifact": {}, "receiptArtifact": {},
            "facts": {"binaries": {"intcad": {}, "intcad-cli": {}}},
            "buildInfo": [{"slice": "macho", "offset": 0, "fields": {}}]}
  },
  "packageInputs": {
    "msi": {"pinsSha256": "sha256:...",
            "upload": {"artifactName": "intcad-package-inputs-msi",
                       "artifactId": 910001, "digest": "sha256:..."}},
    "dmg": {"pinsSha256": "sha256:...",
            "upload": {"artifactName": "intcad-package-inputs-dmg",
                       "artifactId": 910002, "digest": "sha256:..."}}
  }
}
```

- **来源身份与可复用身份分离**：`provenance` 只保存本次运行身份、binding 与 admission pins；`reusable` 只保存跨 run 比较所需的版本/源树/Cargo.lock/Engine/精确提交秒/release_env 摘要/Rust 工具链与目标构建设置/打包工具锁摘要。`packagingTools.toolLockSha256` 与 `buildToolchain` 明确分开。
- **无本机路径、无环境转储**：只保留 `environmentSha256`/`accountConfigSha256` 与 GUI 记录中的 account digest，不写 `SOLIDCRAFT_*`/`INTCAD_*` 值或任何控制/候选/临时目录路径；整个记录为 bounded canonical compact JSON。
- **严格类型校验**：`_validate_record` 逐字段检查精确键集、`type is int`（拒绝 bool/float/str 等值）、字符串正则、pin 独立性、GUI 字段与可复用身份的版本/commit/日期一致性及跨 lane account 一致性。

## 三、工作流接线（`.github/workflows/desktop-build.yml`）

新增作业 `payload_record`（显示名 `Record the verified release payloads for reuse`，与 `RECORD_JOB_NAME` 一致）：

- 直接 `needs: [admit, release_admission, linux_tar_policy, build, windows, macos, linux_build_payload, inputs_windows, inputs_macos]`；不依赖任何打包 lane、发布作业或 `flatpak_runtime_check`/`inputs_flatpak`，打包失败后仍能产生记录。
- 门禁：`!cancelled()`、受保护 `desktop-release.yml@main`（event/repo/ID/ref/protected/actor/attempt 1）、`admit` 成功且 source 非空、`release_admission` 成功且 approved/run/attempt/workflow/source/source_date_epoch 匹配、`linux_tar_policy` 成功且 enabled、`build` 成功且关键输出非空、`linux_build_payload` 成功且 `verified == 'true'`、`windows`/`macos` 成功且 payload/binary pins/receipt 输出非空、`inputs_windows`/`inputs_macos` 成功且 pins 非空。
- `runs-on: ubuntu-22.04`、`timeout-minutes: 45`，无 environment/secrets/OIDC/cache；权限仅 `actions: read`、`contents: read`。
- 两个 checkout：`*control`（`github.workflow_sha`，`persist-credentials: false`）与候选 `path: candidate`（`needs.admit.outputs.source_commit`，`persist-credentials: false`，仅作 Git 数据）。
- 作业 `env` 只通过显式映射传固定字段与 `needs` 输出（无 `${{ }}` 进入 `run:`）；token 仅在 `assemble` 步骤 env 出现一次。
- 步骤：`assemble` → 单成员 `upload-artifact`（`name: intcad-payload-record`、路径 `publish/payload-record.json`、`retention-days: 90`、`compression-level: 0`、`if-no-files-found: error`）→ `pins`（接收 upload ID/digest 与成员摘要，校验后分别写入输出）。
- 作业输出：`artifact_id`（外层 upload ID）、`artifact_digest`（外层 upload ZIP 摘要）、`record_sha256`（成员 `payload-record.json` 原始字节摘要）。

## 四、TDD 红/绿命令与结果

所有 Python 命令清除了 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_*` 并使用 `python3 -B`。

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 入口测试（实现模块前） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_payload_record_workflow.py'`（临时移开新增模块） | FAIL — `ModuleNotFoundError: No module named 'payload_record_workflow'`；日志 `/tmp/opencode/t74d-red-release.log` |
| 红 — 工作流作业测试（接线前） | `python3 -B -m unittest discover -s .github/scripts -p 'test_payload_record_workflow_jobs.py'` | FAIL — `Ran 5 tests`, `failures=4, errors=1`：缺少 `payload_record` job/门禁/环境/步骤/上传；日志 `/tmp/opencode/t74d-jobs1.log` |
| 绿 — 本地聚焦入口 | 同上 `-p 'test_payload_record_workflow.py'` | PASS — `Ran 12 tests`, `OK`；日志 `/tmp/opencode/t74d-focused4.log` |
| 绿 — 本地聚焦作业 | 同上 `-s .github/scripts -p 'test_payload_record_workflow_jobs.py'` | PASS — `Ran 5 tests`, `OK`；日志 `/tmp/opencode/t74d-jobs2.log` |
| 绿 — 本地 release-drafts 全套 | 同上 `-s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 884 tests`, `OK (skipped=34)`；日志 `/tmp/opencode/t74d-local-release2.log` |
| 绿 — 本地 scripts 全套 | 同上 `-s .github/scripts -p 'test_*.py'` | PASS — `Ran 578 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74d-local-scripts2.log` |
| 绿 — Jammy release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 884 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74d-jammy-release1.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74d-jammy-scripts1.log` |
| 绿 — 受保护 caller lint（ShellCheck） | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t74d-lint2.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |

新增测试覆盖：

- **正例确定性**：同一输入两次运行产生逐字节相同的记录；记录单成员、常规单链接、canonical compact JSON + 换行；长度有界；不含临时/控制/候选路径、环境变量名/账户原值； provenance/reusable/lanes/packageInputs 字段、target、Windows 静态 CRT、二进制事实与 GUI 记录、payload/receipt pin、inputs pins 摘要与上传身份；外层 upload ID/digest 与成员摘要分别输出且不相等。
- **跨 lane/run 与替代产物**：一条 lane 的 binding/run/epoch/admission 与其它 lane 不一致、重复 payload/receipt pin、跨 lane 重复 artifact ID 全部拒绝；6 个 payload/receipt 缺省、字节替代、改名替代全部拒绝且不写 `publish` 输出。
- **工具链/环境漂移**：`desktop_build_native.RUST` 或 `desktop_build_run.RUST` 与 policy 不一致拒绝；account 配置漂移导致 release env 与 GUI account 不符拒绝；篡改 `release_evidence.environmentSha256` 拒绝。
- **同日秒级 epoch 错配**：admission `source_date_epoch` 与候选 commit committer 时间相差同日 ±1 秒（GUI 日期相同，`load_inputs` 仅凭日期会通过）被本步骤精确比较拒绝。
- **取消/禁用/上下文保护**：policy false/空、直接 dispatch、push 事件、attempt 2、其他 actor/ref/repo/id、相对 control 路径、缺失候选路径均在读 artifact 前拒绝（错误 source 拒绝但不伪造空请求）；工作流静态门禁覆盖 `cancelled`、禁用策略与各上游失败/空输出。
- **inputs pins 与作业结果**：缺失/空/非规范 JSON/非法 JSON、错误 binding/version/source/date/toolLock/payload pin/receipt pin/错 lane pins，以及运行 jobs API 中 `inputs_windows` 失败均拒绝；静态契约核对 `inputs_*` 作业显示名与常量一致。
- **打包失败独立性**：静态门禁断言 `needs` 与门禁不引用任何打包/发布/Flatpak 作业，打包 job 失败上下文下门禁仍通过；运行时 fixture 加入失败的打包/Flatpak 作业行后记录仍成功产生。
- **无候选执行**：监听 `subprocess.run`/`Popen`，仅出现 `git` 命令，候选目录里的可执行脚本从未执行、未改变工作树、token 不进入子进程环境。
- **pins 阶段与 CLI**：成员篡改/额外成员/符号链接、缺失或畸形 upload ID/digest、成员摘要、与已记录 artifact 重复 ID、外层摘要等于成员摘要、token 均拒绝且不写输出；CLI 参数错误/`-h`/未知 phase 与 `Refused`/普通异常只输出固定类别，不回显参数/路径/token；成功路径 token 只传给 assemble。

## 五、局限

1. 未运行真实 GitHub Actions、托管 runner 或真实 `actions/upload-artifact` 外层 ZIP 传输；记录与单成员上传合同为离线 fixture 与静态 workflow 验证，云端下载/上传未实测（BLOCKED：无云端授权）。
2. 正例采用既有合成 T7a/T7.2/T7.3/T7.4b fixture（真实 `load_inputs`、`agent_inputs`、打包工具 fixture 离线 kit）；未在真实 Windows/macOS runner 上编译或测量，也未重新执行候选 GUI。
3. 本任务不实现 T11 复用准入：记录只提供可复用身份与 artifact pins，不判断先前 run 的过期、actor、source 或新 binding；这些必须在 T11 重新验证。
4. `packageInputs` 按 brief 仅消费并记录 `inputs_windows`/`inputs_macos` 的 pins；Linux 输入由 `linux_build_payload` 与 `load_inputs` 实测核验，不等待 `inputs_linux`、Flatpak 或任何打包 lane。
5. 未改策略启用、工具锁、制成品 lane、签名/发布配置、旧审批环境或旧等待-run `load_release` 路径；未推送、未开 PR、未访问 secret、未委派。

## 六、对 T11 / T13 的交接

- **外层与成员摘要三层区分**：`payload_record` 作业输出 `artifact_id`/`artifact_digest` 是外层 `intcad-payload-record` upload-artifact 的 ID 与 ZIP 摘要，`record_sha256` 是其中唯一成员 `payload-record.json` 原始字节的 SHA-256；不要假设外层摘要等于成员摘要。
- **T11 复用准入（不由本任务实现）**：先按 run 元数据独立验证先前 `desktop-release.yml@main` run、attempt 1、同 actor、`payload_record` 成功、artifact 未过期；按外层 ID/digest 下载并校验外层字节与成员摘要、规范 JSON 与完整 schema；用 `reusable` 与当前 run 的 control/candidate 计算结果比较 `version`、`source`（revision/tree/lockSha256）、`engine`、`sourceDateEpoch`、`releaseEnvironment.environmentSha256/accountConfigSha256`、`buildToolchain`（含 Windows 静态 CRT）与 `packagingTools.toolLockSha256`；随后必须以新 run 重新 admission 并创建新 binding，不能复用 `provenance` 中的旧 run/binding/admission 作为本次准入。复用 payload/receipt 时使用 `lanes.<lane>.payloadArtifact` 与 `lanes.<lane>.receiptArtifact` 的精确名称/ID/摘要/大小，并重新核对 live 元数据与字节。
- **T13 重打包**：用 `lanes.<lane>` 的 payload/receipt pin、`facts`（二进制事实与 Linux archive/inventory 摘要）、`buildInfo`（GUI 记录）和 `reusable.buildToolchain`/`packagingTools` 判断控制侧改动是否仅涉打包工具；按当前 control 重新验证 retained artifacts 并重建输入/lane，记录中的 `provenance` 与 `packageInputs` 可作为旧 run 溯源，不作为新绑定或新审批。
- **T7.4c/T8 后续**：`packageInputs` 目前只记录 MSI/DMG inputs pins 摘要与 upload 身份；`inputs_linux` 的 pins/approval/auxiliary/stage 仍由 7.4b 输出直接消费，Flatpak pins 仍由 7.4c 输出直接消费。T11/T13 不应依赖任何未在此记录中的候选路径或候选自报成功。

## 七、第 1 轮审查修复（提交 `2c075de357e6ee3f5713cedcf0aa0d009d1ff5e0`）

基线 `e31eda213c58854cb48bacb7301fd8582df24a14`；独立审查提出的三项问题全部修复，未改其他范围。

1. **P1：原生 inputs 外层上传必须实测下载与成员核对**
   - `payload_record_workflow._load_input_pins` 在 `inputs_windows`/`inputs_macos` pins 结构、lane/binding/toolLock 校验通过后，不再信任 pins 中自报 upload 身份：新增 `_verify_input_upload`，复用 `package_inputs._artifact_listing`、`_located_artifact` 与 `_download_checked`，按当前 run、唯一名称、精确 ID、pins 摘要、未过期与 `MIN_LIFETIME` 最短有效期、by-ID metadata 大小/摘要与实际下载字节摘要校验；下载文件落在私有工作目录。
   - 复用 `inputs_workflow.member_set(lane)` 与 `intake._read_zip_entries`（不新增 ZIP 解析器），要求外层成员集合严格等于 pins `members`（含 MSI approval/evidence/inventory、DMG manifest 上限），重测每个成员 SHA-256 与 pins 中 `members` 摘要一致；记录写入的是实测 `ArtifactPin`（名称/ID/摘要）。
   - 新增拒绝用例：缺失 artifact、同名替换为其他 artifact ID、pins 摘要错误、live metadata/字节摘要不符、expired/有效期不足（24h < 72h）、成员被篡改（外层摘要更新后仍按成员摘要拒绝）、外层多余成员；未改动上传成功用例保持通过。
2. **P2：inputs pins `kind` 严格校验并引用生产端常量**
   - 在 `.github/release-drafts/package_inputs_workflow.py` 定义生产常量 `PINS_KIND = "intcad-client-package-inputs-pins"` 并在 T7.4b `emit_pins_from_environment` 使用；`payload_record_workflow` 在转换为 handoff 前先要求 `type(document["kind"]) is str` 且等于该常量，之后才为复用 `_validate_handoff` 将 handoff kind 设为 `PLACEHOLDER`。
   - 新增错误值（`intcad-client-package-inputs`）与错误类型（整数 `1`）拒绝用例。
3. **P2：九项 artifact 摘要统一去重并修正模块说明**
   - `_require_distinct_artifacts` 与 `_validate_record` 现在把 admission、三条 payload、三条 receipt 以及 `inputs_windows`/`inputs_macos` 两个外层上传的实测 pin 合并检查：名称、ID、摘要各自全局互异（不同 ID 但相同摘要拒绝）。
   - 新增不同 ID/同摘要拒绝用例（Linux receipt 摘要等于 payload 摘要、inputs 外层上传摘要等于 lane payload 摘要、admission 摘要等于 lane receipt 摘要、两条 lane payload 同摘要），并更新模块 docstring 描述实测外层下载/成员核对与九项摘要互异。

### 第 1 轮红/绿证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 聚焦入口（测试先写，旧实现） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_payload_record_workflow.py'` | FAIL — 新拒绝用例 6 项失败：错误 kind 值/类型、重复摘要 validator、外层上传缺失/替换/摘要/成员未校验；日志 `/tmp/opencode/t74d-r1-red-focused.log`、`/tmp/opencode/t74d-r1-red-dup.log` |
| 绿 — 本地聚焦入口 | 同上 `-p 'test_payload_record_workflow.py'` | PASS — `Ran 15 tests`, `OK`；日志 `/tmp/opencode/t74d-r1-focused2.log` |
| 绿 — 本地聚焦作业 | 同上 `-s .github/scripts -p 'test_payload_record_workflow_jobs.py'` | PASS — `Ran 5 tests`, `OK`；日志 `/tmp/opencode/t74d-r1-jobs-focused.log` |
| 绿 — 本地 release-drafts 全套 | 同上 `-s .github/release-drafts -p 'test_*.py'`（清 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_*`） | PASS — `Ran 887 tests`, `OK (skipped=34)`；日志 `/tmp/opencode/t74d-r1-local-release.log` |
| 绿 — 本地 scripts 全套 | 同上 `-s .github/scripts -p 'test_*.py'`（同环境清理） | PASS — `Ran 578 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74d-r1-local-scripts.log` |
| 绿 — Jammy release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 887 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74d-r1-jammy-release.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同容器内 venv + `pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后跑 `test_*.py` | PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74d-r1-jammy-scripts.log` |
| 绿 — 受保护 caller lint（ShellCheck） | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，仅已知 `concurrency.queue` 诊断；日志 `/tmp/opencode/t74d-r1-lint.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |

## 八、第 2 轮审查修复（提交 `46064b264e832e60bb603acda26d6ac65a397083`）

基线 `2c075de357e6ee3f5713cedcf0aa0d009d1ff5e0`；第 2 轮新增 P1 回归已修复，未改策略、工具锁或其他范围。

1. **共享每 lane 成员上限单一来源**
   - 在 `.github/release-drafts/package_inputs_workflow.py` 新增 `member_limits(lane)`：`msi` 的 `approval-msi.zip` 使用生产端 `native_workflow.ZIP_LIMIT`（2 GiB），Linux 各 `approval-*.zip` 与 `auxiliary.zip` 使用 `intake.MAX_APPROVAL_ARCHIVE_BYTES`/`MAX_AUXILIARY_ARCHIVE_BYTES`（256 MiB），DMG `stage-manifest.json` 使用 `package_assemble_native.MAX_STAGE_MANIFEST_BYTES`（16 MiB），evidence/inventory 仍为 `EVIDENCE_LIMIT`（64 MiB）；内部 `approval.json` 上限（Linux 16 MiB / arch 64 KiB / MSI 16 MiB）、manifest 与 evidence 解析上限保持原值。
   - `upload_limit(lane)` 由 `member_limits(lane)` 推导（成员上限之和 + 1 MiB ZIP 框架余量），移除消费端独立 1 GiB 常量。生产端 `_format_record`（approval ZIP 与 evidence/inventory）、`_assemble_linux`（auxiliary）、`_assemble_dmg`（manifest）及 `_validate_publish`（逐成员大小上限）均引用 `member_limits`；`payload_record_workflow` 消费端直接引用 `member_limits(lane)` 与 `upload_limit(lane)`。
2. **外层成员有界流式读取**
   - 在共享模块 `.github/release-drafts/linux_tarball_workflow.py` 新增 `_measure_zip_entries(path, limits, label)`，复用 `verify_release_bytes.read_local_header`、`measure_payload` 与 `ZIP_DESCRIPTOR`，逐成员流式测量而不把大成员整块读入内存；严格检查成员集合精确匹配、无重复名、无目录/符号链接、仅 stored/deflated、未加密、声明大小不超共享上限、local/central 头一致、data descriptor 一致、CRC 一致、实际解压字节数等于声明大小；返回成员 SHA-256。
   - `payload_record_workflow._load_input_pins` 改用该共享流式校验器核对外层成员摘要与 pins `members`，不再使用整块读取的 `_read_zip_entries`；DMG 与 Linux 既有校验行为保持通过。
3. **回归测试**
   - 合法 >16 MiB MSI approval ZIP（在既有 approval ZIP 中加入 17 MiB 低熵 `files/mastra-agent/node.exe`，ZIP_STORED 控制文件体）被接受；旧消费端的 16 MiB 上限会拒绝该用例。
   - 超过共享上限（DMG manifest 超 16 MiB）、外层成员声明大小与实际解压字节不符（local/central 头声明大小减 1）、外层重复成员名均被拒绝。
   - 新增生产端/消费端共享上限一致性测试：MSI approval ZIP 上限等于 `native_workflow.ZIP_LIMIT`（>内部 `MSI_APPROVAL_BYTES`），Linux/DMG 共享上限与生产常量和 `member_set` 一致，`upload_limit` 由成员上限推导；通过收紧 `member_limits("msi")["approval-msi.zip"]` 证明生产端实际引用共享上限。
   - 只读本地核对 R4 实物 `~/.cache/opencode-r4/msi/msi/approval.zip`（86,400,050 字节，未提交、未修改）：包成单成员外层后经 `_measure_zip_entries` 流式校验通过，测得 `sha256:4881f6d511e85eff364f56a6bc1b82aa52318961e1a85ad57f8ecd27cf5e0fd4` 与文件摘要一致，MSI 共享上限为 2,147,483,648 字节。

### 第 2 轮红/绿证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 聚焦入口（测试先写，基线 `2c075de` 临时副本） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_payload_record_workflow.py' -k large_msi -k shared_member_limits -k outer_member_over` | FAIL — `Ran 3 tests`, `errors=3`：旧消费端对 >16 MiB MSI approval ZIP 抛出 `artifact member exceeds its size limit`；缺少共享 `member_limits`；日志 `/tmp/opencode/t74d-r2-red-focused.log` |
| 绿 — 本地聚焦入口 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_payload_record_workflow.py'` | PASS — `Ran 18 tests`, `OK`；日志 `/tmp/opencode/t74d-r2-focused1.log` |
| 绿 — 本地 release-drafts 全套 | 同上 `-s .github/release-drafts -p 'test_*.py'`（清 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_*`） | PASS — `Ran 890 tests`, `OK (skipped=34)`；日志 `/tmp/opencode/t74d-r2-local-release.log` |
| 绿 — 本地 scripts 全套 | 同上 `-s .github/scripts -p 'test_*.py'`（同环境清理） | PASS — `Ran 578 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74d-r2-local-scripts.log` |
| 绿 — Jammy release-drafts 全套 | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 890 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74d-r2-jammy-release.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同容器内 venv + `pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后跑 `test_*.py` | PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74d-r2-jammy-scripts.log` |
| 绿 — 受保护 caller lint（ShellCheck） | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，仅已知 `concurrency.queue` 诊断；日志 `/tmp/opencode/t74d-r2-lint.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |
| R4 实物只读核对 | 本地脚本将 `~/.cache/opencode-r4/msi/msi/approval.zip`（86,400,050 字节）包入 `/tmp/opencode` 临时外层后用 `intake._measure_zip_entries` 校验 | PASS — 实测摘要与文件一致；未提交/未修改该文件 |
