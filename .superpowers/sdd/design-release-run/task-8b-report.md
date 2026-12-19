# Task 8b 报告：Arch 与 Flatpak 消费者

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`6322d7a35fb12c6edd63d953acee5996adabab55`（T8a.2，Spec/Quality PASS）
- 本地提交：`ec24943cd7356727687d9fe1cecf558312655d84`
  - `Migrate Arch and Flatpak consumers to shared pins parsers`
- 仅本地提交；未推送、未开 PR、未运行云端、未读取 secret、未启用打包、未发布；未改 MSI/DMG/`release_readiness`/`GATE_ENVIRONMENT` 等待路径。

## API 变化

- `.github/release-drafts/package_inputs_workflow.py`
  - `PINS_LANES = ("linux", "msi", "dmg", "flatpak")`；`ARTIFACT_NAMES["flatpak"] = "intcad-package-inputs-flatpak"`。
  - `member_set("flatpak")` 返回精确 3 成员 allowlist；`member_limits("flatpak")` 复用共享规则（`approval-flatpak.zip` 256 MiB，两个 evidence 各 64 MiB）；`upload_limit("flatpak")` 按成员上限求和 + 1 MiB。
  - `parse_input_pins(raw, "flatpak", context, tools_lock)`：扩展共享解析器支持 7.4c Flatpak pins 形状，严格校验精确字段集、`PINS_KIND`、run/attempt/workflowSha、binding、source、version/date、artifacts/agent、members（精确 3 成员）、`formats.flatpak` 及 evidence 记录、嵌套 `linux` upload/stage/predictedTarball、`runtimeCheck` 三个身份与 `runtime.json`/`extra.tar` digest、`gitSource`（tool/version/member/memberSha256/bytes 与受控工具锁 `git-source` 绑定，且与主 upload artifactId 独立）。不另写第二份 parser。
  - `verify_input_upload` 支持 `flatpak` lane，复用 listing/by-ID、`upload_limit("flatpak")` 与 `_measure_zip_entries` 流式校验。
- `.github/release-drafts/linux_tar_formats.py`
  - 新增 `INPUT_PINS_ENV = "FORMAT_INPUT_PINS"`。
  - `prepare_format(kind, env, work, *, now=None)`：从显式 env 读取 pins，调用共享 `parse_input_pins`（arch → linux；flatpak → flatpak）；核对 release binding、source 与 predicted/read-back tarball 摘要；通过 opt-in gh reader 调用共享 `verify_input_upload` 下载并实测外层上传一次；用 `_extract_outer_member` 提取原始 `approval-arch.zip` / `approval-flatpak.zip`，核对 archive digest 与 approval JSON digest；复用 `_approval` 与工具摘要检查；Flatpak 额外将 `approval.tools["extra.tar"]` 绑定到 `pins.runtimeCheck.members["extra.tar"]`、将 `approval.runtimeAbiSha256` 绑定到 pins evidence digest，并在 prepare 阶段以临时目录执行 `extra.tar` → `install_extra_tree` 对 `approval.extraFiles` 校验。
  - `_approval(..., *, predicted_tarball_sha256=None)` 可同时核对 approval 的 `tarballSha256` 等于 pins predicted tarball；prepare 还要求 predicted sha 等于 `INTCAD_LINUX_TAR_TARBALL_SHA256` 读回值。
- `.github/release-drafts/linux_build_payload_github.py`（8a.2 P3）
  - 新增 `_validate_zip_limit`；`make_reader(..., max_zip_bytes=None)` 中默认值按当前 `MAX_PAYLOAD_BYTES` 解析；未显式 `allow_run_artifacts` 时禁止把 ZIP 上限抬高到模块默认以上；显式 opt-in 时上限必须是共享 `upload_limit(...)`（`PINS_LANES` 各值）之一；`_check_route` 同步执行该限制。
- `.github/workflows/desktop-build.yml`
  - `linux_arch` needs 追加 `inputs_linux`；`linux_flatpak` needs 追加 `inputs_flatpak`；两者在 `if` 中保留全部既有条件并追加对应 `inputs_*.result == 'success'` 与 `pins != ''`（移除不再使用的 `&fanout_gate` anchor，避免 actionlint unused-anchor）。
  - kit prepare 步骤经显式 env `FORMAT_INPUT_PINS: ${{ needs.inputs_*.outputs.pins }}` 读取；增加 `INTCAD_LINUX_TAR_GH_PATH`；移除 `FORMAT_PIN_NAME`、`FORMAT_RUNTIME_PIN`、`secrets[...]` 与 `environment:`；pins 不进入 `run:` 文本。

## 删除/替换的名称

- 工作流：删除 `linux_arch`/`linux_flatpak` 的 `environment:`、`FORMAT_PIN_NAME`、`FORMAT_RUNTIME_PIN`、`secrets[env.FORMAT_PIN_NAME]`，以及未再使用的 `&fanout_gate`/`*fanout_gate` alias。
- `linux_tar_formats.prepare_format`：删除 `FORMAT_RUNTIME_PIN` runtime-pin JSON 解析与独立 `intcad-<kind>-approval` artifact 下载路径；改为共享 pins 解析、外层实测与原始成员提取。
- 新增共享常量/字段：`PINS_LANES`、`FLATPAK_EVIDENCE_KEYS`、`FLATPAK_RUNTIME_ARTIFACT`、`FLATPAK_GIT_SOURCE_ARTIFACT`、`FLATPAK_RUNTIME_MEMBERS`、`ARTIFACT_NAMES["flatpak"]`、`INPUT_PINS_ENV`。

## 红绿命令与结果

环境：`intcad-t1-jammy-venv:local`、`--network none`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,mode:1777`、只读挂载 `/work`；宿主清理 `RUSTC_WRAPPER` 与 `SCCACHE_*`。

### 红（测试先行）

- `test_package_inputs_workflow.py -k flatpak`：FAIL — `Ran 1 test`, `errors=1`（`ARTIFACT_NAMES` 无 flatpak / parser 不支持 flatpak 形状）；日志 `/tmp/opencode/t8b-red-shared-flatpak.log`
- `test_linux_tar_formats.py -k PrepareFormatTests`：FAIL — `Ran 10 tests`, `errors=53`（旧 `FORMAT_RUNTIME_PIN` 路径，共享 pins/flatpak 校验未实现）；日志 `/tmp/opencode/t8b-red-prepare.log`
- `test_linux_build_payload_github.py -k zip_limit_cannot`：FAIL — `Ran 1 test`, `failures=5, errors=1`（未限制无 opt-in 抬高上限与任意 opt-in 值）；日志 `/tmp/opencode/t8b-red-transport.log`
- `test_linux_fanout_consumers.py -k RegisteredFanoutWorkflowTests`：FAIL — `Ran 11 tests`, `failures=44`（旧 needs/gate/environment 契约）；日志 `/tmp/opencode/t8b-red-static.log`
- `test_flatpak_inputs_workflow.py -k round_trip`：FAIL — `Ran 1 test`, `errors=1`（共享 parser 拒绝 flatpak lane）；日志 `/tmp/opencode/t8b-red-flatpak-emit.log`

### 绿

- 聚焦：
  - `test_package_inputs_workflow.py -k flatpak`：PASS — `Ran 1 test OK`；`/tmp/opencode/t8b-green-shared-flatpak.log`
  - `test_linux_tar_formats.py` 全套：PASS — `Ran 25 tests OK`；`/tmp/opencode/t8b-green-tarformats.log`
  - `test_linux_build_payload_github.py` 全套：PASS — `Ran 37 tests OK`；`/tmp/opencode/t8b-green-transport2.log`
  - `test_linux_fanout_consumers.py` 全套：PASS — `Ran 29 tests OK`；`/tmp/opencode/t8b-green-fanout2.log`
  - `test_flatpak_inputs_workflow.py -k round_trip`：PASS — `Ran 1 test OK`；`/tmp/opencode/t8b-green-flatpak-emit.log`
  - `test_linux_tarball_workflow.py` 全套：PASS — `Ran 48 tests OK`；`/tmp/opencode/t8b-green-tarworkflow.log`
- Jammy release-drafts 全套：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 925 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8b-jammy-release.log`
- scripts 全套（哈希锁定 SDK）：
  `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 578 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8b-jammy-scripts.log`
- 受保护 caller lint：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，34 tests OK，仅已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8b-lint.log`
- `git diff --check`：PASS — exit 0。

## 局限

- 仅在离线 Jammy 容器验证；使用 fake gh CLI 与合成真实形状 pins/外层 ZIP，未执行真实 hosted `upload-artifact`、gh CLI、真实 Arch/Flatpak 构建或真实 Git source 下载/发布（按 brief 留待 T10）。
- Flatpak 消费者不下载 `runtimeCheck` 或 `gitSource` artifact；仅通过共享 parser 的严格字段/摘要结构、受控工具锁 `git-source` 绑定、`approval.tools["extra.tar"] == pins.runtimeCheck.members["extra.tar"]`、`approval.runtimeAbiSha256` 与 evidence pin 绑定，以及 `extra.tar` → `install_extra_tree(approval.extraFiles)` 建立身份链。
- 工具锁仍从与控制 policy 同目录的 `package_tools.lock.json` 读取（沿用 T8a.2 的同一控制工作树信任边界）。
- 共享 Flatpak pins 校验未额外要求 `gitSource.version` 与工具锁中 `source_tool.version` 相等（要求等于 7.4c 常量 `flatpak_git.GIT_VERSION`，并要求 tool/digest/bytes 与工具锁一致）；实际受控锁版本一致。
- `linux_arch`/`linux_flatpak` 的 gate 已从共享 YAML anchor 拆出以加入各自 `inputs_*` 条件，既有条件逐条保留；`linux_tar` 仍保持原逻辑。
- 打包开关仍为 false；MSI、DMG、`release_readiness`、`GATE_ENVIRONMENT` 等待路径及其他未迁移作业未改动。
