# Task 10 报告：release_stage 发布暂存与校验

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t10-stage`
- 分支：`release/release-stage`
- 基线：`8cfdcc3e8d26dd51e7852293c1f36ec81f68d09d`（T9 已审查通过，叠加在 PR #283 上）
- 本地具名提交：`783c3e2bb3e21f0604912dece803455dfe0c8896`
  - `Add release_stage manifest staging and verification`
  - 文件：`.github/release-drafts/release_stage.py`、`.github/release-drafts/test_release_stage.py`、`.github/scripts/test_release_stage_jobs.py`、`.github/scripts/test_desktop_build_native.py`（仅把新作业加入既有作业集合断言）、`.github/workflows/desktop-build.yml`
- 工作树：提交后 clean。仅本地提交；未委派、未推送、未创建 PR、未运行云端、未读取 secret、未签名、未启用打包或发布。
- 发布契约文件 `client_release_formats.v1.json` 与 `platform_eligibility_approvals.json` 未改动（按 brief 裁定，Git 源码由工具锁 `git-source` 条目独立核对）。

## 工作流作业（`.github/workflows/desktop-build.yml` `release_stage`）

- `runs-on: ubuntu-22.04`，`timeout-minutes: 45`，权限仅 `contents: read`、`actions: read`；**无 environment、无 secrets**。
- `needs: [admit, release_admission, linux_tar_policy, linux_tar_input, linux_tar, linux_deb, linux_rpm, linux_appimage, linux_arch, linux_flatpak, windows_msi, macos_dmg, inputs_flatpak]`。
- 门禁：`!cancelled()`、受保护调用方 `desktop-release.yml@refs/heads/main`、dispatch/call、仓库/仓库 ID、受保护 `main`、actor `61653609`、`run_attempt == '1'`、`linux_tar_policy.outputs.enabled == 'true'`；要求 `admit`、`release_admission`（approved、run/attempt/workflow/source 一致）、`linux_tar` 冒烟 `smoke_verified == 'true'`、`inputs_flatpak` pins 非空，以及八个打包作业全部 `result == 'success'`、`verified == 'true'`、artifact ID/外层摘要/包摘要/字节数（tar 作业含 tarball 与 handoff、AppImage 含三个 zsync 输出）非空且 `binding_sha256` 等于 admission binding。
- 所有上游输出只经 job 级显式 env 传递（无 `toJSON(needs)`、无 `${{ }}` 插入 `run:` 文本、无 `secrets.`/`vars.`）。
- 检出：`*control`（`github.workflow_sha`，`path: control`）与候选数据检出（`needs.admit.outputs.source_commit`，`path: candidate`），均 `persist-credentials: false`。
- 令牌：`INTCAD_RELEASE_STAGE_TOKEN: ${{ github.token }}` 只存在于 staging 步骤 `steps.stage.env`；Python 入口在解析/校验/任何 Git 子进程之前从传入 env、进程 `os.environ` 中移除该令牌，只把局部令牌交给 `package_inputs.GitHubReader`。Git 查询使用 `control_git` 的最小环境白名单。
- 上传：`intcad-release-manifest`，`retention-days: 90`、`compression-level: 0`、`if-no-files-found: error`，仅上传 `manifest.json`、`SHA256SUMS`、`SHA256SUMS.txt`、`release-notes-<version>.md` 四个元数据成员，不重传包字节。
- 作业输出（供 T11）：
  - `artifact_id: ${{ steps.upload.outputs.artifact-id }}`
  - `archive_sha256: ${{ format('sha256:{0}', steps.upload.outputs.artifact-digest) }}`
  - `manifest_sha256: ${{ steps.stage.outputs.manifest_sha256 }}`

## Python API（`.github/release-drafts/release_stage.py`）

- CLI：`python3 -B control/.github/release-drafts/release_stage.py stage`
  - 参数错误、上下文/校验失败只输出固定类别 `Release staging refused.`；未预期控制错误只输出 `Release staging failed: unexpected control error.`；不回显路径、参数或令牌。成功输出固定 `PASS: exact release files staged, verified and measured; no signing or publication.`。
- `stage_from_environment(environ=None, *, reader=None, now=None, token=None) -> dict`
  - 返回并写入 `$GITHUB_OUTPUT`：`publish`、`manifest`、`manifest_sha256`、`sums`、`sums_txt`、`notes`。
  - 先校验受保护上下文/开关，从 control checkout 的 `github.workflow_sha` Git blob 读取并 `load_contract`，以 Git blob 校验方式加载 `package_tools.lock.json`；严格解析并绑定 `inputs_flatpak` pins（`package_inputs_workflow.parse_input_pins(..., "flatpak", context, tools_lock)`），再独立核对 `gitSource` 与工具锁 `git-source`（`git-source`、`2.56.1`、`git-2.56.1.tar.xz`、字节数与 SHA-256）。
  - 从候选 checkout 验证 `ADMIT_SOURCE_COMMIT` 解析为 admitted commit 且其 tree 等于 admission `source_tree`。
  - 先按 Git blob 读取发布说明（失败即止，不写输出）。
  - 通过 `package_inputs.GitHubReader`（或测试注入 reader）按 `package_inputs._artifact_listing` / `_located_artifact` / `_download_checked` 的 by-ID、外层摘要、有效期与大小规则下载每个来源 artifact；拒绝缺失、重复名称、重复/不独立 artifact ID，以及 run 中额外交付的 `intcad-private-*` / `intcad-client-linux-*` 未列名包 artifact。
  - 用 `linux_tarball_workflow._measure_zip_entries` 流式测量外层 ZIP 的精确成员集合、声明的压缩/存储方式、CRC/描述符与流式摘要；再核对 ZIP central 声明大小与各作业回读输出的大小完全相等。用 `_extract_outer_member` 流式写出唯一包成员并重新测量大小/摘要。`linux_tar_input` 的外层上传包含 tarball 与 `tar-handoff.json` 两个成员，两者均按回读输出流式校验；只暂存 tarball。
  - 八种格式/名称通过 `client_release_formats.v1.json` 的 `load_contract` 与 `check_inventory` 核对（观察到的行与独立期望比较，拒绝缺失、多余、重复、通用/未列平台）；`check_inventory` 不支持的额外来源二进制字段在本阶段用精确包摘要填充（见局限）。
  - 对暂存的 AppImage 读取实际字节（不执行）：先 `linux_appimage_producer.read_update_info` 解析 ELF `.upd_info`，再以实际 `len(raw)`、`hashlib.sha1(raw)` 和 admitted `SOURCE_DATE_EPOCH` 调用 `linux_appimage_zsync.verify_zsync` 重验 `.zsync`；不信任 T9 的测量输出，仅额外核对 zsync 成员摘要等于作业输出。
  - Git 源码按 pins `gitSource` 定位下载 `intcad-git-source`，唯一成员 `git-2.56.1.tar.xz`，大小与 SHA-256 等于工具锁 `git-source` 条目，按上游文件名暂存。
  - 写五个字节副本别名：`intcad-linux-x86_64.AppImage`、`intcad-linux-x86_64.deb`、`intcad-linux-x86_64.rpm`、`intcad-linux-x86_64.flatpak`、`intcad-windows-x64.msi`；每个副本以独占创建写出并重新测量大小/摘要。DMG 无别名，无 `solidcraft-*`/`solvecraft-*` 名称。
  - 校验发布目录恰好为 15 个发布文件（8 包 + 5 别名 + `.zsync` + Git archive），逐个重新测量暂存文件摘要；写两份相同的校验清单并读回校验。
  - 读取并校验发布说明后写入 `release-notes-<version>.md`；构造、校验并写回比对 `manifest.json`。
- `read_release_notes(repository, revision, version) -> bytes`
  - 以 `git --no-replace-objects` 最小环境读取 admitted commit 的 Git blob：`ls-tree -z <commit> -- docs/release-notes-<version>.md` 必须恰为普通 `100644` blob（拒绝缺失、未跟踪、目录、符号链接/非普通文件），用 `cat-file -s` 先检查大小，再 `cat-file blob`；
  - 拒绝空（0 字节）、超过 64 KiB（64 * 1024）、非 UTF-8、包含 `intgral-ai/intcad-client`（大小写不敏感）或 `@mention`。不读工作树内容。
  - `@mention` 精确定义：`(?<![A-Za-z0-9_])@[A-Za-z0-9-]`，即 `@` 位于文本开头或前一个字符不是 ASCII 单词字符（字母、数字、下划线），且紧随一个 GitHub 登录名字符（ASCII 字母、数字或连字符）。因此 `@hyjing`、`(@foo.bar)`、换行后的 `@someone`、`@-dash` 被拒；`user@example.com`、`prefix@foo`、`foo_@bar`、单独的 `@` 不被视为 mention。
- `updater_expected_sha256(sums, name)`：逐行模拟 develop 上 `desktop/crates/ui-egui/src/update/install.rs:184–190` 的 `expected_sha256`：`line.trim()`、首个空白分隔 hash/name、name `trim_start()` 后去掉全部前导 `*`、hash 必须 64 位 ASCII 十六进制、返回首个匹配并转小写。
- `_validate_checksum_lists(raw, expected)`：严格校验 15 行、LF、排序、名称精确集合与摘要，并对每个名称用 `updater_expected_sha256` 回解析比对。

## Manifest schema（`manifest.json`）

规范 JSON：`json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"`（UTF-8，排序键紧凑 JSON + 单个 LF）。

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-release-manifest",
  "run": {
    "id": 47414539506,
    "attempt": 1,
    "workflowSha": "<40 位小写十六进制>"
  },
  "bindingSha256": "sha256:<64 hex>",
  "version": "0.1.4",
  "source": {
    "revision": "<40 hex>",
    "tree": "<40 hex>",
    "lockSha256": "sha256:<64 hex>"
  },
  "sourceDateEpoch": 1700000000,
  "files": [
    {
      "name": "<暂存文件名>",
      "bytes": 123,
      "sha256": "sha256:<64 hex>",
      "role": "package|alias|zsync|source",
      "sourceArtifact": {
        "name": "<来源 upload-artifact 名称>",
        "artifactId": 8101,
        "outerDigest": "sha256:<64 hex>",
        "member": "<外层 ZIP 内成员名>"
      }
    }
  ]
}
```

- `files` 恰为 15 项、按 `name` 升序；`role` 计数为 package=8、alias=5、zsync=1、source=1。
- 包/别名的 `sourceArtifact` 指向对应打包作业上传 artifact 的 ID 与外层摘要，alias 的 `member` 为其源规范包名；`.zsync` 指向 `intcad-linux-appimage-zsync`；Git archive 指向 `intcad-git-source`。
- 上传 artifact 的成员固定为：`manifest.json`、`SHA256SUMS`、`SHA256SUMS.txt`、`release-notes-<version>.md`。

## SHA256SUMS / SHA256SUMS.txt 格式与 updater 兼容

- 两份文件字节完全相同；恰好 15 行，每行 `<64 位小写十六进制>  <名称>\n`（两个空格）；仅 LF；按名称 ASCII 升序；无其他行，不签名。
- 覆盖文件：8 个规范包、5 个别名、`intcad-<version>-linux-x86_64.AppImage.zsync`、`git-2.56.1.tar.xz`。
- 回解析与 in-app updater 的 `expected_sha256` 相同规则（支持 trim、首个空白分列、去掉前导 `*`、64 位 ASCII 十六进制、首个匹配、转小写）；每个期望名称都必须解析到其实际摘要。输出本身只写规范的小写/两空格形式，测试同时覆盖了 updater 接受大写 hex/`*` 的兼容行为以及缺行、多行、重复、乱序、CRLF、大写、单空格、无末尾 LF、空行、错误摘要的拒绝。

## 红（测试先行）

环境：`intcad-t1-jammy-venv:local`、`--network none`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,nosuid,size=2g`、只读挂载 `/work`；宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、全部 `SCCACHE_*`。

- `test_release_stage.py`（实现前）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_release_stage.py' -v`
  FAIL — `Ran 1 test`, `errors=1`（`ModuleNotFoundError: No module named 'release_stage'`）；日志 `/tmp/opencode/t10-red-stage.log`
- `test_release_stage_jobs.py`（实现前）：
  `python3 -B -m unittest discover -s .github/scripts -p 'test_release_stage_jobs.py' -v`
  FAIL — `Ran 4 tests`, `failures=4`（作业缺失、env/steps/needs 缺失）；日志 `/tmp/opencode/t10-red-jobs.log`

## 绿（聚焦与完整套件）

环境统一为上面的 Jammy 离线只读容器；scripts 套件在容器内离线安装哈希锁定 SDK 并设 `INTCAD_REQUIRE_PINNED_SDK=1`；宿主清空 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、`SCCACHE_*`。

- 聚焦：
  - `test_release_stage.py -v`：PASS — `Ran 21 tests`, `OK`；日志 `/tmp/opencode/t10-green-stage3.log`
  - `test_release_stage_jobs.py -v`：PASS — `Ran 4 tests`, `OK`；日志 `/tmp/opencode/t10-green-jobs2.log`
- Jammy release-drafts 全套：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 952 tests`, `OK (skipped=17)`；日志 `/tmp/opencode/t10-jammy-release-final.log`
- Jammy scripts 全套（哈希锁定 SDK）：
  `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && INTCAD_REQUIRE_PINNED_SDK=1 exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 607 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t10-jammy-scripts-final.log`
  - 说明：首次运行（`/tmp/opencode/t10-jammy-scripts.log`）有 1 项既有 `test_desktop_build_native.py` 精确作业集合断言因新增 `release_stage` 失败；已在该测试中把 `release_stage` 加入期望集合，随后全套通过。
- protected caller lint（清理上述环境变量）：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 37 tests`, `OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t10-lint-final.log`
- `git diff --check`：PASS — exit 0。

## 测试覆盖摘要

- 正例：全部八个 fixture 打包作业 + AppImage `.zsync` + Git source 的完整 staging；验证 15 个发布文件、五个别名字节副本、DMG 无别名、无 legacy 名称、两份校验清单一致且 15 行、manifest 规范 JSON/字段/角色/来源、notes Git blob、只上传元数据。
- 拒绝：缺 lane 输出（无 reader 请求、无输出）、成员名/摘要/大小不匹配、额外/缺失成员、缺失/重复/摘要错误 artifact、未列名/通用平台包 artifact、tar handoff 错配、`.zsync` 绑定到另一 AppImage、暂存 AppImage 无有效 `.upd_info`、Git archive 错误/与工具锁不一致、重复别名、契约缺失/多余/重复/通用平台、校验清单各类格式/内容错误、notes 缺失/未跟踪/空/超 64 KiB/仓库名/mention/符号链接/工作树不信任、令牌不进入 Git 子进程且只交给 Reader、CLI 固定错误类别不回显 token。
- 工作流静态：作业隔离与权限、needs、全部上游显式 env、门禁真值与每个 lane/输出/策略/attempt/actor/cancelled 反例、无 environment/secrets/缓存、两个 checkout、令牌仅一处、上传 4 个显式元数据成员与保留/压缩设置、作业输出映射。

## 局限与说明

1. 仅本地离线容器验证；未运行真实 GitHub Actions、hosted `upload-artifact`、`gh` CLI 或网络下载；`GitHubReader` 的网络实现未连网，正例使用内存 fake reader，令牌测试使用替换的 Reader 构造器。真实 0.1.4 包、真实 `git-2.56.1.tar.xz`（工具锁 8,494,608 字节 / `sha256:f0b0bf89…a607f`）未下载；测试用小型 fixture 工具锁行验证相同的名称、大小、摘要约束路径。
2. `linux_tar_input` 的现有 upload-artifact 事实上包含 tarball 与 `tar-handoff.json` 两个成员（T8 消费者需要 handoff）；本模块流式测量并核对两者与回读输出一致，只把 tarball 暂存进 15 文件集合，其余七个包 artifact 为单成员。未改变既有打包作业上传布局。
3. 按 brief 裁定未改发布契约；`check_inventory` 需要 `sourceBinarySha256` 与证据字段，本阶段没有单独的源二进制 pin 跨入，使用精确包摘要填充/比对来源二进制与证据字段，实际独立验证的是契约八身份、规范包名/格式、包摘要与来源外层 artifact 身份。后续若契约补充源二进制 pin，可在此替换为独立值。
4. `aggregate_release_draft.py` **未删除**：它仍被 `.github/release-drafts/desktop-release.yml` 的 dormant `aggregate` 作业直接调用（`test_desktop_release_workflow.py` 与 `test_linux_fanout_consumers.py` 亦断言该 dormant 作业与命令保持原样）。因此不存在“无工作流调用”的删除前提，未做删除提交；`verify_release_bytes.py` 未改动，仍被 `linux_appimage_zsync.py`、`linux_build_payload_github.py`、`linux_tarball_workflow.py` 等引用。
5. 未实现 T11 发布/预检/签名、T12/T13；未启用 `enabled`，packaging policy 仍为 disabled；作业只在本地 commit 中，需后续审查与授权后推送/PR。

---

# 第 1 轮修复（基线 `783c3e2bb3e21f0604912dece803455dfe0c8896`）

## 提交

- 本地具名提交：`7d5df9789facdfa51cdb98acb70ae7252b0f510b` — `Bind release stage to tar smoke evidence and discard archives`
- 仅本地提交；未委派、未推送、未创建 PR、未运行云端、未读取 secret、未签名、未启用打包或发布；工作树 clean。

## 修复内容

### P2：核验 tar 冒烟证据与暂存包的绑定

1. `.github/workflows/desktop-build.yml`
   - `linux_tar` 作业新增输出：
     `smoke_evidence_archive_sha256: ${{ format('sha256:{0}', steps.smoke_upload.outputs.artifact-digest) }}`，与既有 `smoke_evidence_id` 配对；只有一次 `sha256:` 前缀。
   - `release_stage` 门禁追加 `needs.linux_tar.outputs.smoke_evidence_id != ''` 与 `needs.linux_tar.outputs.smoke_evidence_archive_sha256 != ''`。
   - `release_stage` job env 显式接收 `LINUX_TAR_SMOKE_ARTIFACT_ID` 与 `LINUX_TAR_SMOKE_ARCHIVE_SHA256`；无 `toJSON(needs)`、无 environment/secrets、令牌仍只在 staging 步骤。
2. `.github/release-drafts/release_stage.py`
   - `_load_control` 额外按 Git blob 读取控制 checkout 的 `linux_tar_smoke_control.json`（`control_git.control_blob` + `intake._smoke_control_document`），得到工作流绑定的 control SHA、runner protocol/path/sha。
   - `_collect_smoke_locator` 严格校验 `LINUX_TAR_SMOKE_VERIFIED == 'true'`、正整数 artifact ID 与单个 `sha256:` 前缀外层摘要；缺失/非法值在读取任何 artifact listing 前拒绝。
   - 将 `intcad-linux-tar-smoke` 纳入 listing 唯一性定位（`_located_artifact`，按 ID 与摘要）、独立 artifact ID/名称检查，并用 `_download_checked` 按 ID/摘要/有效期下载；外层 ZIP 上限 `MAX_SMOKE_ARCHIVE_BYTES = 64 KiB + 1 MiB`。
   - 唯一成员 `smoke-evidence.json` 通过 `_measure_zip_entries` 流式校验成员集合、CRC/描述符/大小与摘要，再以 `_read_single_zip_member` 读取（成员上限 `MAX_SMOKE_EVIDENCE_BYTES = 64 * 1024`）；多余、缺失、超限成员均拒绝。
   - `_validate_smoke_evidence` 严格校验：
     - 原始字节为规范 JSON（排序键紧凑 JSON + 单个 LF，与 `smoke_from_environment` 写出格式一致），大小 ≤ 64 KiB；
     - 顶层 20 个精确字段；`schemaVersion == 1`、`kind == intcad-client-linux-tarball-smoke-evidence`、`consumer == 'tar'`、`inputVerified is True`、`qualified is False`、`lifecycle == 'PARTIAL'`、`productAcceptance == 'NOT_RUN'`；
     - 严格整数/字符串/布尔类型：`repositoryId`、`runId`、`runAttempt`、`workflowSha`、`bindingSha256`；与当前 run/attempt/workflow、admission `bindingSha256` 一致；
     - `target == x86_64-unknown-linux-gnu`、`controlSha256` 与控制 checkout 的 smoke control blob 摘要一致、`runner` 与控制文件精确一致；
     - `tarball` 精确字段与类型，且名称、字节数、SHA-256 等于 `release_stage` 刚独立测量并暂存的 tarball（不采信冒烟记录自报值）；
     - `host` 精确字段（label/environment/arch/imageOs/imageVersion/os/kernel/glibc/python/bubblewrap/userNamespaces/libraries；bubblewrap 版本/摘要、glibc、Python 路径、全部 Jammy runtime library 名称与类型）；
     - `install` 精确字段与严格类型（verified True、root 等于规范 tarball 根目录、files/directories/bytes 为正整数、inventorySha256 为摘要）；
     - `checks` 恰为 `desktop-version`、`cli-version`、`cli-save-reopen` 三项且 `status == 'PASS'`；版本值绑定当前 admission version，save/reopen 体积数组与字段类型严格校验；
     - `notRun` 精确等于 `intake.SMOKE_NOT_RUN` 固定列表。
   - 冒烟记录仍按自述证据处理：只核验其结构、类型与绑定，不重新执行任何候选程序或安装包。

### P3：磁盘占用

- 每个外层 ZIP 在成员验证并提取后立即用 `_discard_download` 删除，不再保留十份外层归档：
  - 八个包在 `_extract_and_hash` 后立即删除；
  - tar 冒烟在读取 `smoke-evidence.json` 后、证据解析前删除；
  - `.zsync` 在提取后删除；
  - Git source 在提取后删除。
- 正例测试断言 `downloads/` 目录存在且为空；聚焦正例覆盖所有 11 个来源 artifact（8 包 + `.zsync` + Git + 冒烟）均成功清理。
- AppImage 整体读入内存的问题保留现状：T9 的 `read_update_info(raw)` 严格要求 `type(raw) is bytes`（`_require_elf_x86_64_executable` 显式类型检查），不能直接传 `mmap` 而不改动 T9 已验证读取器；按审查意见在报告中说明，留待 T12 对真实 AppImage 内存峰值测量与后续优化。

### P3：契约适配说明

- `client_release_formats.v1.json` 未改动；`client_release_contract` 当前只有 `load_contract`/`check_inventory`，没有更窄的名称/格式检查入口。
- 在 `_contract_documents` 代码注释中明确：`sourceBinarySha256` 仅重复精确包摘要、`install/launch/upgrade` 证据项仅作为 `check_inventory` 当前 schema 的占位，用于八身份与名称/格式检查；它们**不进入** `manifest.json`，**不构成**安装/启动/升级验收证据。正例测试断言 `manifest.json` 原始字节不含 `sourceBinarySha256`、`evidence`、`install`、`launch`、`upgrade`。

## 第 1 轮红（先于实现）

环境同前：Jammy 只读离线容器 `--network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g`，清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、`SCCACHE_*`。

- `test_release_stage.py -v`：FAIL — `Ran 25 tests`, `failures=37`（缺少冒烟下载/校验、外层清理、占位字段/下载清理断言）；日志 `/tmp/opencode/t10-r1-red-stage.log`
- `test_release_stage_jobs.py -v`：FAIL — `Ran 5 tests`, `failures=4`（缺少冒烟外层摘要输出、gate 条件、显式 env）；日志 `/tmp/opencode/t10-r1-red-jobs.log`

## 第 1 轮绿（提交树）

- 聚焦：
  - `test_release_stage.py -v`：PASS — `Ran 25 tests`, `OK`；日志 `/tmp/opencode/t10-r1-green-stage.log`
  - `test_release_stage_jobs.py -v`：PASS — `Ran 5 tests`, `OK`；日志 `/tmp/opencode/t10-r1-green-jobs.log`
- Jammy release-drafts 全套（提交后最终重跑）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 956 tests`, `OK (skipped=17)`；日志 `/tmp/opencode/t10-r1-jammy-release-final.log`
- Jammy scripts 全套（哈希锁定 SDK，提交后最终重跑）：
  PASS — `Ran 608 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t10-r1-jammy-scripts-final.log`
- protected caller lint（`SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`）：PASS — exit 0，`Ran 37 tests`, `OK`，仅已知 actionlint 1.7.12 `queue` 诊断；日志 `/tmp/opencode/t10-r1-lint.log`
- `git diff --check`：PASS — exit 0。

## 第 1 轮测试覆盖新增

- 冒烟缺失/空 artifact ID/空外层摘要/缺失 artifact 记录/缺失成员/多余成员/外层摘要不符/超 64 KiB 成员。
- 冒烟记录错误 runId、runAttempt、workflowSha、repositoryId、bindingSha256、controlSha256、runner、tarball 名称/大小/SHA-256、install root 与版本值。
- 非规范 JSON、多余/缺失字段、严格类型反例（bool 当 int、字符串当 int、错误布尔/字符串/列表类型）、checks 非 PASS/缺失/乱序/多余字段、host 字段/库/版本错误。
- 工作流静态测试覆盖 `linux_tar` 新输出与一次 `sha256:` 前缀、`release_stage` gate 两个新条件、显式 env 与成功/拒绝真值表。
- 正例覆盖冒烟 route 下载、`downloads/` 清理为空、manifest 不含契约占位字段。

## 第 1 轮局限

- 冒烟证据仍为候选作业自述；本修复只严格核验其规范格式、字段/类型、PASS 状态及与当前 run、admission、控制文件和暂存 tarball 的绑定，不重新运行安装或候选程序。
- 测试夹具的 smoke control/evidence 为合成 canonical 证据（runner/host 为 fixture 常量），未连接 hosted 运行；真实 `smoke-evidence.json` 字段结构来自 `linux_tarball_workflow.smoke_from_environment` 与 `linux_tar_smoke_host.facts` 的生产代码。
- AppImage 全量内存读取未改为 mmap（见上），留待 T12 实测。
- 仍未推送、未开 PR、未运行云端或发布；`aggregate_release_draft.py` 仍保留（dormant workflow 调用）。
