# Task 8c.1 报告：MSI 消费者与 8b 审查两项 P3

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`7e0622a479a8811a2078fe197afed56c4c5ef18a`
- 本地提交：`d0e1b3075178af8b59df5c7ee2564ca21315b233`
  - `Migrate MSI consumer to same-run inputs pins`
- 仅一个本地提交；未推送、未开 PR、未运行云端、未读取 secret、未启用打包、未发布；未改 `macos_dmg`、`release_readiness`、`active_release_aggregate.py`、`GATE_ENVIRONMENT`、`load_release` 或打包开关（仍为 false）。

## API 变化与实现

- `.github/release-drafts/native_package_workflow.py`
  - 新增 `INPUT_PINS_ENV = "NATIVE_INPUT_PINS"`（`windows_msi` prepare 步骤唯一显式 env 变量）。
  - `prepare(kind, env, work, context, *, now=None)` 新增可选关键字 `now`（默认由 `package_inputs._sampled_time` 采样当前 UTC 时间；兼容既有调用）。
  - 新增 `_prepare_msi(env, work, context, *, now=None)`，仅 `kind == "msi"` 走新路径：
    - 从 `NATIVE_INPUT_PINS` 读取 pins，经 `intake._load_tool_lock(env)` 加载受控工具锁，并调用共享 `package_inputs_workflow.parse_input_pins(..., "msi", context, tools_lock)`，绑定本次 run/attempt/workflow SHA/binding/工具锁。
    - 要求 pins 的 `bindingSha256` 等于 env `RELEASE_BINDING_SHA256`；要求 pins `artifacts.admission` 的 ID/摘要/名称等于 env `ADMISSION_ID`/`ADMISSION_SHA256`/`intcad-release-admission`；要求 pins `artifacts.payload` 的 ID/摘要/名称等于 `windows` 作业输出（env `PAYLOAD_ID`/`PAYLOAD_SHA256`）及名称 `intcad-native-package-payload-windows-2025`，随后按 pins 中的 ID/摘要/名称下载。
    - 调用共享 `package_inputs_workflow.verify_input_upload` 按 ID 实测外层 `intcad-package-inputs-msi` 一次（listing/by-ID/大小/摘要/有效期/共享 `member_limits("msi")`/`upload_limit("msi")` 流式成员校验）。
    - 用共享 `intake._extract_outer_member` 流式取出原始 `approval-msi.zip` 到 `approval.zip`，采用 `member_limits("msi")["approval-msi.zip"]`（共享 `native_workflow.ZIP_LIMIT == 2 GiB`），不重压缩、不取外层 mode；`approval.json` 单独以 `package_inputs_workflow.MSI_APPROVAL_BYTES`（16 MiB）读取并核对 `formats.msi.approvalSha256`；随后由既有 `stage` 调用原有 `extract_materials`。保留既有静态 CRT（`native.stage_native_payload`）与 build-info（`native.check_build_info`）检查不变。
    - 下载 admission/payload 使用 pins 身份，`same_run=context`；输出仍为 `approval_sha256`。
  - `Reader._read` 增加对同 run artifact listing 路由（`runs/<id>/artifacts?per_page=100&page=[1-5]`，仅允许 4 MiB 页上限）的支持；原 artifact 元数据/ZIP 按 ID 路由不变。
  - `select_approval` 与旧 `NATIVE_APPROVAL_PIN` 下载路径保留，供 `macos_dmg` 在 8c.2 迁移前使用。
- `.github/release-drafts/linux_tarball_workflow.py`
  - `_hash_path` 改为跨平台打开标志：`getattr(os, "O_NOFOLLOW"/"O_NONBLOCK"/"O_BINARY", 0)`，并拒绝 Windows reparse point（`st_file_attributes & FILE_ATTRIBUTE_REPARSE_POINT`）。
- `.github/release-drafts/package_inputs_workflow.py`
  - `_validate_flatpak_pins` 在原有 `gitSource.version == flatpak_git.GIT_VERSION` 基础上，额外要求 `gitSource.version == source_tool.version`（锁中 `git-source` 工具版本），补锁漂移拒绝。
- `.github/workflows/desktop-build.yml`（仅 `windows_msi`）
  - `needs: [linux_tar_policy, release_admission, windows, inputs_windows]`。
  - `if` 保留全部 11 条原条件，追加 `needs.inputs_windows.result == 'success'` 与 `needs.inputs_windows.outputs.pins != ''`。
  - prepare 步骤 env 以 `NATIVE_INPUT_PINS: ${{ needs.inputs_windows.outputs.pins }}` 显式传入 pins；run 文本中无 pins 表达式。令牌 `NATIVE_ARTIFACT_TOKEN: ${{ github.token }}` 只保留在下载步骤（prepare 与 readback）；stage/upload 无令牌。

## 删除的名称

- `windows_msi` 作业：删除 `environment:`（`name: intcad-linux-tarball-approval`）、作业级 `NATIVE_PIN_NAME`（`INTCAD_MSI_ENVIRONMENT_PIN`）、prepare 步骤 `NATIVE_APPROVAL_PIN` 与 `secrets[env.NATIVE_PIN_NAME]`。
- 未删除 `macos_dmg` 的 `environment:`、`NATIVE_PIN_NAME`、`NATIVE_APPROVAL_PIN`（按 brief 留待 8c.2）；未删除 `select_approval`（旧 DMG 路径仍需）。
- 新增名称：`native_package_workflow.INPUT_PINS_ENV`、`_prepare_msi`、`_LISTING_BYTES`、`_LISTING_ROUTE`；工作流新增 `NATIVE_INPUT_PINS`、`inputs_windows` 依赖/条件。

## Windows 兼容性说明

- 该作业在 `windows-2025` 上继续使用工作流已有的 `python`（不加 `python3` 或新解释器）。
- MSI prepare 路径不调用 `os.fchmod`、`os.getuid`/`geteuid` 或依赖 POSIX 权限位语义：
  - `intake._hash_path` 以 `getattr` 组合 portable 打开标志并拒绝 Windows reparse point，与 `make_linux_tarball._regular` 的 Windows 处理一致；`_download_artifact` 的常规文件校验在 Windows 上可用。
  - `_load_tool_lock`/`_read_regular` 经既有 `producer._regular`（含 `O_BINARY` 与 reparse 属性检查）读取；工具锁解析、`parse_input_pins` 均为纯 Python。
  - 外层 upload ZIP、`approval-msi.zip` 与 `approval.json` 均以二进制文件流（`rb`/`xb`）经 `zipfile` 与流式块读取；`_measure_zip_entries` 在 seek/read 二进制流上工作，`_extract_outer_member` 以 1 MiB 块流式复制并核对摘要；`os.chmod` 仅传入含写位的模式（Windows 上只影响只读位），`work.mkdir(mode=0o700)` 的 mode 在 Windows 被忽略但路径/创建可用。
  - 大 `approval-msi.zip` 只受共享 2 GiB 成员上限约束；16 MiB 仅用于内部 `approval.json`（`_read_zip_member`），不套用于 ZIP 本体。新增 >16 MiB 合成 approval 归档（16 MiB + 1024 B 填充）正例验证流式提取通过。
- 局限：本机仅能运行 Linux/Jammy 离线测试，未在真实 Windows runner 上执行该路径；Windows 兼容性由代码审计、跨平台标志与 Linux 二进制流/合成测试支持，真实 Windows `python`/runner 行为留待云端验证（本任务禁止云端运行）。

## 红绿命令与结果

环境：`intcad-t1-jammy-venv:local`、`--network none`、只读挂载 `/work`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,nosuid,size=2g`；scripts 全套用 `.superpowers/sdd/design-release-run/wheels` 哈希锁定 venv 并设 `INTCAD_REQUIRE_PINNED_SDK=1`；宿主 lint 前清除 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER` 及全部 `SCCACHE_*`。

### 红（测试先行）

- MSI prepare 与 Flatpak 锁漂移反例：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs_workflow.py' -k MsiNativePrepareTests -k test_flatpak_git_source_version`
  FAIL — `Ran 7 tests`, `FAILED (failures=2, errors=26)`：`prepare()` 尚无 `now`/新路径；锁漂移反例未拒绝；日志 `/tmp/opencode/t8c1-red-native.log`
- MSI 工作流静态门禁：
  `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_release_caller.py' -k windows_msi`
  FAIL — `Ran 1 test`, `FAILED (failures=1)`：`windows_msi` 缺少 `inputs_windows` 成功与 pins 非空条件；日志 `/tmp/opencode/t8c1-red-static.log`

### 绿（聚焦）

- `test_package_inputs_workflow.py`（含新 `MsiNativePrepareTests` 与锁漂移测试）：PASS — `Ran 36 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8c1-green-piw2.log`
- `test_native_package_readback.py`：PASS — `Ran 49 tests`, `OK`；日志 `/tmp/opencode/t8c1-green-native-readback2.log`
- `test_package_assemble_native.py`：PASS — `Ran 20 tests`, `OK`
- `test_linux_tarball_workflow.py`：PASS — `Ran 48 tests`, `OK`（含四作业完整门禁断言与两种 `secrets` 写法禁止）
- `test_linux_tar_formats.py`：PASS — `Ran 25 tests`, `OK`
- `test_linux_fanout_consumers.py`：PASS — `Ran 29 tests`, `OK (skipped=1)`（arch/flatpak 完整门禁与两种 `secrets` 写法禁止）；日志 `/tmp/opencode/t8c1-green-fanout2.log`
- `test_desktop_release_caller.py`：PASS — `Ran 35 tests`, `OK`
- `test_desktop_build_native.py`：PASS — `Ran 37 tests`, `OK`

### 绿（最终完整套件）

- Jammy release-drafts 全套（最终提交树）：
  `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 933 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8c1-jammy-release2.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：
  同一容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 579 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8c1-jammy-scripts2.log`
- 受保护 caller lint（宿主清理环境变量后）：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 35 tests`, `OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8c1-lint2.log`
- `git diff --check`：PASS — exit 0。

## 覆盖与局限

- 测试覆盖：真实 7.4b MSI pins 形状与 7 个外层成员（`_msi_upload` 由实际 assemble 输出的 7 成员构造）；正向 prepare（按 ID 测量外层一次、原始 approval ZIP 字节保持、admission/payload 按 pins 下载、输出 `approval_sha256`）、`main` 显式 env 路径、缺失/空/非规范/错 run/attempt/workflow/lane/binding/工具锁/payload ID/摘要/admission ID/摘要的拒绝且不创建 Reader；错 upload ID/摘要、missing/extra 外层成员、inner approval 摘要、approval JSON 摘要、>16 MiB approval 归档流式正例、disabled policy；锁漂移 Flatpak 反例；Reader listing 路由正反例；Linux 四消费者与 arch/flatpak/msi 完整门禁及 `secrets.`/`secrets[` 双禁止。
- 局限：未运行真实 Windows/macOS runner、gh CLI、hosted `upload-artifact` 嵌套传输或真实 MSI 打包；`R4` 真实 86,400,050 B approval ZIP 未在本地构造（以 16 MiB+1024 B 合成归档验证不套用 approval.json 上限，2 GiB 共享上限由常量与 `member_limits` 断言）；`macos_dmg`、`release_readiness`、`active_release_aggregate.py`、`GATE_ENVIRONMENT`、`load_release` 与打包开关按范围未改动。

## 第 1 轮修复（基线 `d0e1b3075178af8b59df5c7ee2564ca21315b233`）

- 本地提交：`f20c57ae57ba552795ffdcb69489734fb2d00215`（`Harden Windows control checkouts and native reader scope`）
- 范围：P1 Windows 控制检出换行转换、P2 native Reader listing 授权、P2 `_hash_path` 复用 regular 文件守卫；仍仅本地提交，无委派/推送/PR/云端/secret/启用打包。

### 第 1 轮修复内容

1. **P1(a) 共享控制检出禁用自动转换**
   - `.github/workflows/desktop-build.yml` 的共享 `&control`（`path: control`）步骤增加与 `&native-source` 相同的显式 env：`GIT_CONFIG_COUNT: '1'`、`GIT_CONFIG_KEY_0: core.autocrlf`、`GIT_CONFIG_VALUE_0: 'false'`，对 Linux 为无操作。所有使用 `*control` 的 Windows 作业（`windows`、`agent_windows_smoke`、`windows_msi`）一致；`macos_dmg`/Linux 作业共用该 anchor。未添加 `.gitattributes`。
2. **P1(b) 纵深防御：控制工作树字节必须等于受信 workflow SHA 的 Git blob**
   - 新增 `.github/scripts/control_git.py`：以 `git --no-replace-objects -C <control> cat-file blob <workflow_sha>:<relative>` 读取受信 blob（清除系统/全局配置、`GIT_NO_REPLACE_OBJECTS=1`、拒绝 `refs/replace/`、校验 commit 对象、超时）；以单链接常规文件 + reparse 属性检查读取工作树字节并比较。差异、缺失、Git 失败、无效 SHA 全部失败关闭。
   - **取舍**：选择“校验工作树字节等于 blob 后再使用工作树字节”，而非直接以 blob 替代工作树读取。原因：保留现有调用方 API 与路径语义，同时把 CRLF 转换、工作树篡改与链接替换都变成显式拒绝；代价是依赖受控检出中的 git 对象（actions/checkout 总是提供），缺少 git/对象时失败关闭。
   - 工具锁：`package_tools.load_tool_lock` 增加可选 `control/workflow_sha/relative` 校验上下文；`native_package_workflow._prepare_msi` 与 `agent_tree._job_paths` 显式传入并在不匹配时拒绝（`agent_inputs._control_tool_lock` 原本即从 Git blob 读取）。`linux_tarball_workflow._load_tool_lock` 的 Linux 格式路径保持不变（Linux 检出无 CRLF 问题，且该调用不在 Windows 作业上）。
   - 账号配置：`desktop_build_policy.account_config` 在 Windows（`os.name == "nt"`）或显式传入上下文时，失败关闭地要求默认 `production_account_config.json` 工作树字节等于 `GITHUB_WORKFLOW_SHA` 对应 Git blob；缺少 `GITHUB_WORKFLOW_SHA`、无效 SHA、CRLF 或缺失 Git 对象均抛 `PolicyError`。Linux/macOS 现有调用（及直接显式路径测试 API）保留原行为。
   - `.github/scripts/desktop_build_policy.py` 加入 scripts 目录到 `sys.path` 后导入 `control_git`，兼容以脚本或模块导入两种方式。
3. **P1 影响到的已合入作业（`main` 上使用 `runs-on: windows-*` 与共享 `*control` 的作业及共用路径）**
   - `windows`（已合入）：`desktop_build_native.py` 的 `release_env`/`release_evidence` 经 `policy.account_config()` 计算 `accountConfigSha256`；CRLF 会令其与 Linux 控制侧期望不同。已由 `&control` 禁转换 + `account_config` Windows blob 校验覆盖。
   - `agent_windows_smoke`（已合入）：`agent_tree.py` `_job_paths` 加载 `package_tools.lock.json` 后由其 sha 参与 `toolLockSha256` 拒绝；已由 `&control` + 工具锁 blob 校验覆盖。`agent_linux`/`agent_windows`/`agent_macos` 构建作业共用 `_job_paths`，现在同样校验（其 Linux 检出 LF 正常通过）。
   - `windows_msi`（T8c.1 分支新增 consumers）：`_prepare_msi` 的 `toolLockSha256` 校验已改用受控工具锁 blob 校验；其 `stage` 经 `native_package_readback.release_build_info` 调用 `account_config`，在 Windows 上受账号配置 blob 校验保护。
   - `linux` 的 `build`/`linux_build_payload` 等 Linux 作业为 LF 控制检出，未受 Windows 换行影响；`macos_dmg` 为 macOS 作业且本次未迁移（8c.2）。
4. **P2：native Reader listing 默认禁用并绑定 MSI 可信 run**
   - `Reader(token, *, listing_run_id=None)`：默认拒绝 listing；仅当显式传入严格正整数 `listing_run_id` 时允许该 run 的 `artifacts?per_page=100&page=[1-5]` 路由，且必须恰好 4 MiB 页上限；其他 run ID、错误页码、错误上限仍拒绝。`_prepare_msi` 显式传 `listing_run_id=context["run_id"]`；DMG prepare、readback、agent fetch 等默认无 listing 能力。
5. **P2：`_hash_path` 复用 `producer._regular`**
   - `linux_tarball_workflow._hash_path` 改为通过 `producer._regular`（lstat 拒绝链接/reparse、`O_NOFOLLOW`/`O_BINARY`、打开后 `samestat`）读取，保留 `st_nlink == 1` 与读取长度一致检查；`producer.Refused`/`OSError` 映射为固定 `intake.Refused`。Windows 缺 `O_NOFOLLOW` 时不会先用 `os.open` 跟随链接。

### 第 1 轮红绿命令与结果

红（先在基线 `d0e1b307` 的临时副本上运行加入的新测试；宿主清理 `RUSTC_WRAPPER`/`SCCACHE_*`）：

- Windows 控制检出禁转换静态测试：`test_desktop_release_caller.py -k windows_job_control` — FAIL（`&control` 无 env），日志 `/tmp/opencode/t8c1r1-red-static2.log`
- MSI prepare（新 pins/Reader 授权 + CRLF 工具锁）：`test_package_inputs_workflow.py -k MsiNativePrepareTests` — FAIL（`Ran 7 tests, failures=2`），日志 `/tmp/opencode/t8c1r1-red-msi2.log`
- Agent 工具锁 CRLF：`test_agent_tree.py -k crlf_tool_lock` — FAIL（`failures=1`），日志 `/tmp/opencode/t8c1r1-red-agent2.log`
- 账号配置 CRLF/blob：`test_desktop_build_policy.py -k control_blob` — FAIL（`errors=1`），日志 `/tmp/opencode/t8c1r1-red-policy2.log`
- Reader listing 授权：`test_native_package_readback.py -k authorized_run_listing` — FAIL（`failures=1`），日志 `/tmp/opencode/t8c1r1-red-reader2.log`
- `_hash_path` 守卫：`test_linux_tarball_workflow.py -k HashPathTests` — FAIL（`errors=1`），日志 `/tmp/opencode/t8c1r1-red-hashpath2.log`

绿（聚焦，宿主清理环境变量）：

- `test_package_inputs_workflow.py`：PASS — `Ran 37 tests, OK (skipped=4)`；MSI 聚焦 7 tests OK；日志 `/tmp/opencode/t8c1r1-green-piw.log`、`/tmp/opencode/t8c1r1-green-msi2.log`
- `test_agent_tree.py`：PASS — `Ran 50 tests, OK`；日志 `/tmp/opencode/t8c1r1-green-agent2.log`
- `test_linux_tarball_workflow.py`：PASS（含新 `HashPathTests`）；日志 `/tmp/opencode/t8c1r1-green-ltw.log`
- `test_native_package_readback.py`：PASS — `Ran 49 tests, OK`；日志 `/tmp/opencode/t8c1r1-green-readback.log`
- `test_desktop_build_policy.py`：PASS — `Ran 28 tests, OK`；日志 `/tmp/opencode/t8c1r1-green-policy3.log`
- `test_desktop_build_native.py`：PASS — `Ran 37 tests, OK`；日志 `/tmp/opencode/t8c1r1-green-dbn.log`
- `test_desktop_release_caller.py`：PASS — `Ran 36 tests, OK`；日志 `/tmp/opencode/t8c1r1-green-caller.log`
- `test_payload_record_workflow.py`：PASS — `Ran 18 tests, OK`；日志 `/tmp/opencode/t8c1r1-green-payload.log`

绿（最终完整套件，提交树）：

- Jammy release-drafts 全套（只读离线容器，`--user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g`）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 936 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8c1r1-jammy-release2.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：
  同一容器内 venv 安装 `.superpowers/sdd/design-release-run/wheels` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 581 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8c1r1-jammy-scripts2.log`
- 受保护 caller lint（宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER` 与全部 `SCCACHE_*`）：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 36 tests, OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8c1r1-lint2.log`
- `git diff --check`：PASS — exit 0。

### 第 1 轮局限

- 仍未在真实 Windows runner 上运行；CRLF 场景通过合成 Git 控制仓库 + 工作树 CRLF 副本与模拟 Windows 分支（patch `desktop_build_policy._windows`）测试，真实 `actions/checkout` 的 `core.autocrlf` 禁用在 Linux 容器中为静态与无操作验证（`&control` env 与 `&native-source` 相同写法）；云端 Windows 行为留待授权运行验证。
- `control_git` 依赖控制检出中可用的 `git` 对象；若 Git 不可用/对象缺失则按设计失败关闭。账号配置校验在 Windows（`os.name == "nt"`）或显式上下文下启用；Linux/macOS 的既有 `account_config` 测试 API 保持原行为，Linux Jammy 控制检出无 CRLF 转换。
- 未改 `.gitattributes`、`macos_dmg`、`release_readiness`、`active_release_aggregate.py`、`GATE_ENVIRONMENT`、`load_release`、打包开关。
