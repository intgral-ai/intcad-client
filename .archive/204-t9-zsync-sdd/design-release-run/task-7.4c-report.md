# Task 7.4c 报告 — Flatpak runtime 检查、输入组装与 Git 源码交接

**状态：** 已完成本地实现、测试和两个本地提交；未推送、未建 PR、未运行云端任务、未访问 secret、未委派。
**分支：** `release/same-run-inputs`
**基线：** `52338da7d3f4728473f951208f99fdc156d9a5ec`（T7.4b 已审查通过）
**本地提交：**
1. `15c5e25cd16e83e2edaf567c9f264887a813b7a5` — `Add Flatpak runtime check and inputs control entrypoints`
   - `.github/release-drafts/package_assemble_fanout.py`
   - `.github/release-drafts/flatpak_inputs_workflow.py`
   - `.github/release-drafts/test_flatpak_inputs_workflow.py`
   - `.github/release-drafts/test_package_assemble_fanout.py`
   - `.github/release-drafts/test_package_assemble_same_run.py`
2. `3f7fb7eee5307d2ed1b21a94058b34d73c5933bb` — `Wire isolated Flatpak runtime and inputs jobs`
   - `.github/workflows/desktop-build.yml`
   - `.github/scripts/test_flatpak_inputs_workflow_jobs.py`
   - `.github/scripts/test_desktop_build_native.py`
   - `.github/scripts/test_agent_jobs_workflow.py`

本报告按前序任务惯例保持未跟踪。未改动策略（`linux_tarball_policy.json` 仍 `enabled: false`）、工具锁、签名、发布启用、旧打包 lane/审批消费者或 `workflow_call.outputs`；旧等待-run 路径仍可用。

## 一、Python 接口与入口

新增控制模块 `.github/release-drafts/flatpak_inputs_workflow.py`，唯一 CLI 入口：

```sh
python3 -B control/.github/release-drafts/flatpak_inputs_workflow.py provision
python3 -B control/.github/release-drafts/flatpak_inputs_workflow.py prepare
python3 -B control/.github/release-drafts/flatpak_inputs_workflow.py runtime
python3 -B control/.github/release-drafts/flatpak_inputs_workflow.py assemble
python3 -B control/.github/release-drafts/flatpak_inputs_workflow.py pins
```

公开接口：

```python
provision_from_environment(environ=None) -> dict
require_flatpak_host(tools_lock) -> dict
prepare_from_environment(environ=None, *, reader=None, image=None, now=None, token=None) -> dict
runtime_from_environment(environ=None, *, runner=None, flatpak=..., host_check=None,
                         build_git_tree=None, check_runtime=None) -> dict
assemble_from_environment(environ=None, *, reader=None, opener=None, image=None,
                          now=None, token=None) -> dict
emit_pins_from_environment(environ=None) -> str
# 常量：RUNTIME_JOB_NAME, INPUTS_JOB_NAME, LINUX_INPUTS_JOB_NAME,
#       ARTIFACT_NAME, RUNTIME_ARTIFACT_NAME, GIT_SOURCE_ARTIFACT_NAME,
#       GIT_SOURCE_MEMBER, FLATPAK_MEMBERS, RUNTIME_MEMBERS,
#       LINUX_PINS_ENV, PREPARE_SHA_ENV, RUNTIME_ARTIFACT_ID_ENV, ...
```

`provision`、`runtime`、`pins` 为无凭据阶段：CLI 拒绝任何 `INTCAD_PACKAGE_INPUTS_TOKEN`；`prepare`/`assemble` 的读 token 只交给步骤内 `package_inputs.GitHubReader`，并在任何子进程前从进程环境移除。CLI 所有拒绝只输出固定类别 `Flatpak inputs refused: invalid or mismatched release inputs.` 或 `Flatpak inputs failed: unexpected control error.`，不输出路径/异常文本/token。成功输出也不含路径或候选表达式。

### 1. `RuntimeCheck` 与运行时检查扩展

`package_assemble_fanout.py` 中 `RuntimeCheck` 增加三个默认 `None` 的可选字段：
`sdk_commit`、`git_version`、`git_archive_sha256`。旧等待-run 调用保持兼容；同 run 路径 `_require_runtime_check` 额外要求：

- `sdk_commit == FLATPAK_RUNTIME_COMMITS["sdk"]`；
- `git_version == flatpak_git.GIT_VERSION`（`2.56.1`）；
- `git_archive_sha256` 匹配验证后的 `GitTree.archive_sha256`。

`check_flatpak_runtime(..., git_tree=...)` 在同一个 pinned runtime 沙箱中：

- 通过 `flatpak_git.verify_git_tree(git_tree)` 重测 Git 树和 `extra.tar`；
- 以 `--filesystem=<git_tree.root>:ro` 只读挂载，并以绝对路径 `--command=<git_tree.root>/bin/git` 执行 `--version`；
- 要求输出精确为 `git version 2.56.1`，不使用宿主 PATH 或 `/usr/bin/git`；
- 在 `RuntimeCheck` 绑定 Sdk commit、Git 版本和归档摘要。带 `git_tree` 只允许 staged-tree 检查，拒绝 bundle 检查。

`_runtime_checks` 对旧记录保持原 `checks`/`measured` 字段不变；新记录额外报告 `gitRunsInRuntime: PASS`、`sdkCommit`、`gitVersion`、`gitArchiveSha256`。

### 2. 候选作业 `flatpak_runtime_check`

工作流作业直接 `needs: [admit, release_admission, linux_tar_policy, build, linux_build_payload, agent_linux, inputs_linux]`；门禁与 `inputs_linux` 相同的受保护 caller/attempt 1/策略/上游字段，并要求 `inputs_linux` 成功且 `pins != ''`；无其他平台依赖，无 environment/secrets/OIDC/cache，权限仅 `actions: read`、`contents: read`。

步骤顺序：

1. `*control`（`github.workflow_sha`，`persist-credentials: false`）。
2. `provision`：在候选 checkout 之前运行，无 token。校验 Ubuntu 22.04 x86_64；要求锁定的 `/usr/bin/flatpak`/`/usr/bin/ostree` 字节摘要与锁一致；若不存在则用显式 Jammy 源列表 `sudo -n apt-get` 按锁中精确版本安装后再测；已存在但漂移则立即拒绝，不覆盖、不跳过。随后要求 `dbus-run-session`、`bwrap`（含 user namespace 探测）、`flatpak-validate-icon`、system bus socket（`/run/dbus/system_bus_socket`），以及 `/usr/bin/tar`/`/usr/bin/gzip` 等于 `make_linux_tarball.JAMMY_TOOLS`。缺失/漂移一律失败。
3. `Check out the admitted candidate commit as data`（`needs.admit.outputs.source_commit`，`persist-credentials: false`）。
4. `prepare`（唯一带 token 步骤）：校验受保护上下文；严格解析并核对 `needs.inputs_linux.outputs.pins`（compact 规范 JSON、完整 handoff 结构、run/tool lock 一致）；用 7.4b 显式 locator 调用 `package_inputs.load_inputs` + `agent_inputs.load_agent_inputs`；`package_inputs.export_candidate` 从 Git 对象导出候选；下载并核对 `inputs_linux` 外层的唯一 live 元数据、ID、摘要、大小和收到字节；按 pins 逐成员核对全部 31 个内层成员与各 approval ZIP 内 `approval.json` 摘要；`package_assemble.stage` 重建 staged tree，`package_assemble.assemble("tar")` + `package_assemble_fanout.predict_tarball` 重建预测 tarball；要求 staged identity、binding/source/date/tool lock/payload/agent pins 与预测 tarball 名称/摘要/字节数均等于可信 Linux pins。写私有 `handoff.json` 并输出 `handoff_sha256`。
5. `runtime`（无 token）：读取并校验 `handoff.json` 原始字节摘要/结构/run/tool lock/staged 文件表；调用 `package_assemble._verify_staged` 重测 staged tree 与辅助 ZIP；再次 `require_flatpak_host`；无凭据运行 `package_assemble_fanout.build_git_tree`（pinned Sdk）与 `check_flatpak_runtime(..., git_tree=...)`。结果按自报运行时记录写为 bounded `runtime.json`（≤64 KiB）+ `extra.tar`（≤128 MiB），发布目录只含两个成员。
6. `upload`：单个 artifact `intcad-flatpak-runtime-check`，显式两条路径 `runtime.json`/`extra.tar`，`retention-days: 90`、`compression-level: 0`、`if-no-files-found: error`。作业输出仅 `artifact_id` 与 `artifact_digest` 两个 artifact locator，候选执行后不输出任何可信断言。

`runtime.json` 精确字段（canonical compact JSON + 换行）：
`schemaVersion=1`、`kind=intcad-client-flatpak-runtime-check`、`run{id,attempt,workflowSha}`、`bindingSha256`、`version`、`stage{identity}`、`runtime{ref,commit}`、`sdk{ref,commit}`、`git{version,archiveSha256,bytes}`、`nodeVersion`、`nativeAddons`、`flatpakSha256`、`subject="staged-tree"`、`bundleSha256=null`、`checks{nodeRunsInRuntime=PASS,nativeAddonsLoadInRuntime=PASS,gitRunsInRuntime=PASS,agentSmokeInRuntime=NOT_RUN}`。它是自报记录；控制作业独立重测后才使用。

### 3. 控制作业 `inputs_flatpak`

直接 `needs: [admit, release_admission, linux_tar_policy, build, linux_build_payload, agent_linux, inputs_linux, flatpak_runtime_check]`；门禁同候选作业，另要求 `flatpak_runtime_check` 成功且 `artifact_id`/`artifact_digest` 非空。权限仅 `actions: read`、`contents: read`，无 environment/secrets/OIDC/cache。

步骤：

1. `*control`。
2. `provision`（同上，位于候选 checkout 之前，无 token）。
3. 候选 commit 作为数据 checkout（`persist-credentials: false`）。
4. `assemble`（唯一带 token 步骤）：复用与候选相同的 Linux pins 校验、显式 locator 加载、Git 导出、外层下载与 exact member 检查、stage/tar 重建；独立通过 run jobs API 要求 `inputs_linux` 与 `flatpak_runtime_check` 均成功；查找唯一 live 的 `intcad-flatpak-runtime-check` 元数据/ID/摘要/大小并下载重测收到字节；用 `intake._read_zip_entries` 要求外层 exact 成员 `runtime.json`/`extra.tar` 及大小上限；把 `extra.tar` 原始字节交给 `flatpak_git.read_git_archive`，重测每个 pinned 文件的路径/模式/大小/摘要；严格校验 `runtime.json` schema/身份/结果（run/attempt/workflow、binding、version、stage identity、runtime/SDK commits、Git 版本与真实树摘要、flatpak 工具摘要、Node 版本、add-on 数、checks）；构造严格 `RuntimeCheck`，用 T7.3 `package_assemble.assemble("flatpak", ..., staged, tarball=predicted, runtime_check, git_tree)` 组装。控制作业不执行候选程序，也不运行 Git 二进制（只做 7.4b 可信 Git 对象导出）。
5. 发布 Flatpak inputs：`publisher` 显式 allowlist 只含 `approval-flatpak.zip`、`evidence-flatpak-runtimeAbi.json`、`evidence-flatpak-toolchain.json`；组装后再次读回 approval/ZIP 与证据并核对 `runtimeAbiSha256`。通过 `package_tools.fetch_tool(tools_lock, "git-source", <work>, opener)` 在 `<work>/git-source/archive` 取得原始 `git-2.56.1.tar.xz` 字节，确认 `COPYING` 存在，按锁摘要/字节数重新测量后精确复制（不重打包）到 `publish-git-source/git-2.56.1.tar.xz`；写 `handoff.json` 并输出 `publish`、`publish_git_source`、`handoff_sha256`。
6. `upload`：`intcad-package-inputs-flatpak` 显式 3 成员路径，`retention-days: 90`、`compression-level: 0`、`if-no-files-found: error`。
7. `upload_git_source`：`intcad-git-source` 唯一路径 `git-2.56.1.tar.xz`，`retention-days: 90`、`compression-level: 0`、`if-no-files-found: error`。
8. `pins`（无 token）：先校验 assembly 步骤测得的 `handoff.json` 摘要再解析；校验结构、run、控制工具锁、Git 源条目与锁一致、两个 publish 目录 allowlist/常规单链接/字节摘要、approval JSON 内 digest、evidence 绑定及 runtimeAbi 中 Git 测量结果；严格校验两个 upload ID/digest（单 `sha256:` 前缀、正整数、互相独立）；写唯一作业输出 `pins`（compact 确定性 JSON）。

### 4. T8/T10 交接物与摘要层级

控制作业输出 `pins`（`kind=intcad-client-package-inputs-pins`, `lane="flatpak"`）包含：

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-package-inputs-pins",
  "lane": "flatpak",
  "run": {"id": 1, "attempt": 1, "workflowSha": "<40 hex>"},
  "version": "0.1.4",
  "bindingSha256": "sha256:...",
  "source": {"revision": "...", "tree": "...", "lockSha256": "sha256:..."},
  "sourceDateEpoch": "...",
  "toolLockSha256": "sha256:...",
  "artifacts": {"admission": ..., "payload": ..., "receipt": ..., "agentTree": ...},
  "agent": {"lane": "linux", "platform": "linux-x64", "target": "...",
            "treeSha256": "...", "recordSha256": "..."},
  "members": {
    "approval-flatpak.zip": "sha256:<原始 ZIP 字节摘要>",
    "evidence-flatpak-runtimeAbi.json": "sha256:...",
    "evidence-flatpak-toolchain.json": "sha256:..."
  },
  "formats": {
    "flatpak": {
      "approvalMember": "approval-flatpak.zip",
      "approvalArchiveSha256": "sha256:<approval ZIP 字节>",
      "approvalSha256": "sha256:<ZIP 内 approval.json>",
      "approvalArtifact": "intcad-flatpak-approval",
      "evidence": {
        "runtimeAbi": {"member": "evidence-flatpak-runtimeAbi.json", "sha256": "..."},
        "toolchain": {"member": "evidence-flatpak-toolchain.json", "sha256": "..."}
      }
    }
  },
  "upload": {
    "artifactName": "intcad-package-inputs-flatpak",
    "artifactId": 910001,
    "digest": "sha256:<外层 upload-artifact ZIP 摘要>"
  },
  "linux": {
    "pinsSha256": "sha256:<inputs_linux pins 原始字符串摘要>",
    "upload": {"artifactName": "intcad-package-inputs-linux", "artifactId": 1, "digest": "..."},
    "stage": {"identity": "...", "auxiliaryMember": "auxiliary.zip",
              "auxiliarySha256": "...",
              "predictedTarball": {"name": "intcad-0.1.4-linux-x86_64.tar.gz",
                                   "sha256": "...", "bytes": 1234}}
  },
  "runtimeCheck": {
    "artifactName": "intcad-flatpak-runtime-check",
    "artifactId": 910002,
    "digest": "sha256:<外层 upload-artifact ZIP 摘要>",
    "members": {"runtime.json": "sha256:...", "extra.tar": "sha256:..."}
  },
  "gitSource": {
    "tool": "git-source", "version": "2.56.1",
    "member": "git-2.56.1.tar.xz",
    "memberSha256": "sha256:f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f",
    "bytes": 8494608,
    "upload": {
      "artifactName": "intcad-git-source",
      "artifactId": 910003,
      "digest": "sha256:<外层 upload-artifact ZIP 摘要>"
    }
  }
}
```

三层摘要严格区分：`upload.digest`/`gitSource.upload.digest`/`runtimeCheck.digest` 是各自外层 upload-artifact ZIP 摘要；`members[...]` 与 `gitSource.memberSha256` 是外层内原始成员文件摘要（含内层 approval ZIP 原始字节）；`formats.flatpak.approvalSha256` 是 approval ZIP 内 `approval.json` 摘要。T10 取得的是原始 `git-2.56.1.tar.xz` 单成员及其外层上传身份，不是重新打包的源码树。T8/旧消费者未在本任务实现。

### 5. 精确下载 ZIP 字节与重建内容的区分

- 下载的 `inputs_linux` 外层与运行时 artifact 外层均按 pins/上游 locator 下载，验证唯一 live 元数据、ID、摘要、大小与收到字节，先验证原始外层摘要再打开。
- `inputs_linux` 外层 31 成员及每个内层 approval ZIP 内 `approval.json` 均按 pins 摘要核对（精确字节）。
- 重建使用同一份原始 payload/agent/candidate 导出产生 staged tree 与 tar 预测；比较的是 staged identity、predicted tarball 与 pins，而不是重建 ZIP 的 deflate 字节。测试 `ZlibDifferenceTests` 在重建时强制 `ZIP_STORED`，确认重建 `auxiliary.zip` 摘要与 pins 不同时仍按 identity/predicted tarball 通过。
- 控制作业对 runtime artifact 精确成员 `runtime.json`/`extra.tar` 校验后，用 `read_git_archive` 按 pinned 文件大小/模式/摘要重测归档内容。

## 二、TDD 红/绿证据

所有 Python 命令均清除 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_*` 环境变量并使用 `python3 -B`。

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 旧基线 + 新 CLI 测试（无 `flatpak_inputs_workflow.py`） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_flatpak_inputs_workflow.py'`（基线 `52338da7`） | FAIL — `ModuleNotFoundError: No module named 'flatpak_inputs_workflow'`；日志 `/tmp/opencode/t74c-red-cli.log` |
| 红 — 旧基线 + 新 `RuntimeCheck` Git 测试 | 同上 `test_package_assemble_fanout.py -k git_tree_check`（基线 `52338da7`） | FAIL — `TypeError: check_flatpak_runtime() got an unexpected keyword argument 'git_tree'`；日志 `/tmp/opencode/t74c-red-fanout.log` |
| 红 — 旧基线 + 新作业静态测试 | `python3 -B -m unittest discover -s .github/scripts -p 'test_flatpak_inputs_workflow_jobs.py'`（基线 `52338da7`） | FAIL — `Ran 5 tests`, `failures=9, errors=1`，缺少两个作业/门禁/设置；日志 `/tmp/opencode/t74c-red-jobs.log` |
| 绿 — 本地聚焦 CLI 入口 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_flatpak_inputs_workflow.py'` | PASS — `Ran 12 tests`, `OK (skipped=4)`（本地无精确 Jammy tar/gzip，Linux 重建正例按 `real_tools.missing` 跳过）；日志 `/tmp/opencode/t74c-local-focused.log` |
| 绿 — 本地聚焦作业契约 | 同上 `-s .github/scripts -p 'test_flatpak_inputs_workflow_jobs.py'` | PASS — `Ran 5 tests`, `OK`；日志 `/tmp/opencode/t74c-local-jobs-focused.log` |
| 绿 — Jammy 聚焦 CLI 入口（全部正例/反例，含模拟 runtime 与 zlib 差异） | `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,mode=1777 -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_flatpak_inputs_workflow.py'` | PASS — `Ran 12 tests`, `OK`；日志 `/tmp/opencode/t74c-jammy-focused.log` |
| 绿 — 本地 release-drafts 全套 | 同一环境清理，`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 869 tests`, `OK (skipped=34)`；日志 `/tmp/opencode/t74c-local-release.log` |
| 绿 — 本地 scripts 全套 | 同上 `-s .github/scripts -p 'test_*.py'` | PASS — `Ran 573 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74c-local-scripts.log` |
| 绿 — Jammy release-drafts 全套 | 同一 Jammy 容器 `-p 'test_*.py'` | PASS — `Ran 869 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74c-jammy-release.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同容器内 `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` 后 `exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 573 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74c-jammy-scripts.log` |
| 绿 — 受保护 caller lint（ShellCheck） | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0；仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t74c-lint.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |

新增测试覆盖：

- 正例全链路：Linux pins → `prepare` → 模拟 runtime（明确以 `SimulatedRuntimeFlatpak` 与 fixture `GitTree` 代替真实 Flatpak/SDK；不安装、不启动真实 Flatpak）→ 外层 runtime artifact → 控制 `assemble` → `pins`；检查 runtime record 字段、`extra.tar` 字节等于 fixture 树归档、3 个 Flatpak 输入成员、Git 源单成员原始字节、approval/evidence 绑定与 pins 全部字段。
- 错误 runtime/SDK/Git 身份：runtime commit、SDK commit、Git 版本、Git archive 摘要/字节数、flatpak 工具摘要、Node 版本、add-on 数、stage identity、binding、run、checks、subject、bundle 字段；以及 `check_flatpak_runtime` 中 Git 只读挂载/精确版本/无 host Git 路径。
- 篡改与错配：篡改 Linux pins（source/member/stage）、篡改 Linux 外层成员、篡改 runtime record/tree、篡改 Git 源 publish 文件、篡改 handoff 摘要、重复/过期/错误 ID/摘要/元数据大小/收到字节/多余成员/超额成员、控制作业独立要求 runtime job 成功、同 upload ID 拒绝。
- 缺失/漂移宿主依赖：已满足主机不调用 apt；缺 flatpak 时按锁定版本和显式 Jammy 源安装后重测；apt 失败、已存在漂移、缺 `dbus-run-session`/`bwrap`/`flatpak-validate-icon`/system bus/user namespaces/tar/gzip/ostree 全部失败关闭。
- 无凭据阶段/CLI：`runtime`/`provision`/`pins` 收到 token 拒绝；所有阶段拒绝只打印固定类别，不含 `SENTINEL`、路径或 token。
- 精确 ZIP 字节 vs 重建内容：重建强制 `ZIP_STORED` 使 `auxiliary.zip` 摘要异于 pins 仍通过 staged identity/predicted tarball 验证。
- 工作流静态契约：两个 Jammy 作业的直接 needs（无其他平台）、隔离权限、无 environment/secrets/OIDC/cache、provision 在候选 checkout 前且无 token、token 仅 1 处、显式 upload 成员/90 天/`compression-level: 0`/`if-no-files-found: error`、候选作业仅 artifact locators 输出、控制作业仅 `pins` 输出、全部门禁与跨作业输出映射。

## 三、已知局限

1. 未运行真实 GitHub Actions、托管 runner、真实 upload-artifact 嵌套传输或云端下载；全部正例为离线 fixture + 明确标注的模拟 runtime；工作流静态契约、YAML/ShellCheck/actionlint 已通过本地检查。
2. 未在本机安装任何包、未启动真实 Flatpak/SDK、未下载 Flathub 或 kernel.org；runtime/SDK 的真实命令、`build_git_tree` 的长时构建、`git --version` 沙箱执行和 `apt` 精确版本安装仅由生产代码路径与模拟测试覆盖；真实 `git-2.56.1.tar.xz`（8,494,608 字节/f0b0…a607f）事实沿用父任务已核验记录，测试使用小型 fixture 源码归档并核对锁定工具条目与精确副本。
3. `provision` 的 Ubuntu Jammy apt 行为依赖宿主镜像存在对应精确版本；版本未来漂移时会失败关闭而非静默跳过，需要更新工具锁后才能恢复。
4. 候选 runtime 结果仍是自报；控制作业独立重测 staged tree、Git 树与记录字段后将其写入 `runtimeAbi` 证据，但不重新执行候选 Node/Git。`agentSmokeInRuntime` 保持 `NOT_RUN`。
5. T8 消费者、T10 发布阶段、`payload_record`、策略启用、旧打包 consumer 迁移、签名、发布和 rehearsal 均未在本任务实现或改动。
6. 未推送、未开 PR、未运行云端、未访问 secret、未委派。

## 六、第 1 轮审查修复（提交 `f7bc349e819edfdbc6ec4f6e0898bee717a855bb`）

独立审查（Astra 6.3 medium）Spec FAIL / Quality FAIL 的两个问题已全部修复，未改其他范围。

### 1. P2：候选 runtime 记录所有字段精确类型校验

`flatpak_inputs_workflow._validate_runtime_record` 先保留 canonical JSON 与精确字段集合检查，再逐字段严格校验：

- `schemaVersion`、`run.id`、`run.attempt`、`git.bytes`、`nativeAddons` 均要求 `type(value) is int`（拒绝 `True`/`False`、`1.0` 及字符串 `"1"`），再比较期望值；
- `kind`、`subject`、`run.workflowSha`、`bindingSha256`、`version`、`stage.identity`、`runtime.ref/commit`、`sdk.ref/commit`、`git.version/archiveSha256`、`nodeVersion`、`flatpakSha256` 均要求 `type(value) is str` 并核对 SHA/精确值；
- `run`、`stage`、`runtime`、`sdk`、`git` 均要求精确字典字段集合（缺字段/多字段拒绝）；
- `bundleSha256` 仅接受 JSON `null`；
- `checks` 要求精确字典键集合、每个键和值均为 `str` 且等于期望结果；不再用字典相等性绕过类型。

回归测试 `test_runtime_record_types_are_strict_for_every_candidate_field` 对每个字段补 `True`、`1.0`、`"1"` 及错误结构/类型反例，逐项证明检查生效。

### 2. P3：两个 CLI 入口参数错误收敛为固定拒绝类别

在 `package_inputs_workflow.py` 新增 `_RefusingArgumentParser(argparse.ArgumentParser)`：

- `add_help=False`：`-h`/`--help` 与其他参数错误一并收敛为固定拒绝，不打印 usage/help；取舍是命令行帮助不再是成功输出路径，避免任何 argparse 原样输出参数或 usage；
- 覆写 `error()`/`exit()` 只抛出 `Refused`；参数解析移入 `main` 的异常处理内，`Refused`/`SystemExit` 都只向 stderr 输出固定 `REFUSED_MESSAGE` 并返回 1，不输出 stdout、参数、usage 或 token；
- `package_inputs_workflow.main` 与 `flatpak_inputs_workflow.main` 共用该解析器；非法 phase、缺少参数、额外参数、未知选项、`-h`/`--help` 均已覆盖。

新增测试：`test_package_inputs_workflow.CliArgumentTests.test_argument_errors_print_only_fixed_category_without_echo`、`test_flatpak_inputs_workflow.RuntimeRefusalTests.test_cli_argument_errors_print_only_fixed_category`，非法参数中含 `SENTINEL`，断言退出 1、stdout 为空、stderr 精确等于固定类别且不回显 `SENTINEL`/`usage`/token/路径。

### 3. 第 1 轮红/绿证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| 红 — 类型严格性（测试先写） | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_flatpak_inputs_workflow.py' -k runtime_record_types` | FAIL — `Ran 1 test`, `failures=10`（`True`/`1.0` 等等值绕过被证实）；日志 `/tmp/opencode/t74c-r1-red-flatpak-types.log` |
| 红 — 两个入口非法参数（测试先写） | 同 `-k cli_argument_errors` 与 `-p 'test_package_inputs_workflow.py' -k 'CliArgumentTests'` | FAIL — `SystemExit: 2` 且 argparse 输出走原路径；日志 `/tmp/opencode/t74c-r1-red-flatpak-cli.log`、`/tmp/opencode/t74c-r1-red-package.log` |
| 绿 — 本地聚焦 Flatpak 入口 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_flatpak_inputs_workflow.py'` | PASS — `Ran 14 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74c-r1-green-flatpak-focused.log` |
| 绿 — 本地聚焦 package inputs 入口 | 同 `-p 'test_package_inputs_workflow.py'` | PASS — `Ran 25 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74c-r1-green-package-focused.log` |
| 绿 — Jammy 聚焦两入口 | 同一 Jammy 容器分别运行上述两个聚焦模块 | PASS — Flatpak `Ran 14 tests`, `OK`；package inputs `Ran 25 tests`, `OK`；日志 `/tmp/opencode/t74c-r1-jammy-flatpak-focused.log`、`/tmp/opencode/t74c-r1-jammy-package-focused.log` |
| 绿 — 本地 release-drafts 全套 | 清 `RUSTC_WRAPPER`/`RUSTC_WORKSPACE_WRAPPER`/`SCCACHE_*`，`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 872 tests`, `OK (skipped=34)`；日志 `/tmp/opencode/t74c-r1-local-release.log` |
| 绿 — 本地 scripts 全套 | 同上 `-s .github/scripts -p 'test_*.py'` | PASS — `Ran 573 tests`, `OK (skipped=11)`；日志 `/tmp/opencode/t74c-r1-local-scripts.log` |
| 绿 — Jammy release-drafts 全套 | 同 Jammy 离线只读容器 | PASS — `Ran 872 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t74c-r1-jammy-release.log` |
| 绿 — Jammy scripts 全套（哈希锁定 SDK） | 同 Jammy 容器内 venv + `pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt` | PASS — `Ran 573 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t74c-r1-jammy-scripts.log` |
| 绿 — 受保护 caller lint | `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，仅已知 `concurrency.queue` 诊断；日志 `/tmp/opencode/t74c-r1-lint.log` |
| 差异检查 | `git diff --check` | PASS（exit 0） |
