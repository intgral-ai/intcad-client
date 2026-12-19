# T8 整分支终审修复报告

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t8-consumers`
- 分支：`release/same-run-consumers`
- 基线：`b0cd3684e2a47ce7255be5d6a02f35b22c081d66`
- 本地提交：`18a54976b98b387782ceea5d09311d14c40a20af`
  - `Block token inheritance in control Git and agent fetch`
- 仅本地提交；未委派、未推送、未创建 PR、未运行云端、未读取 secret、未启用打包或发布；未改真实 `desktop-build.yml` / `desktop-release.yml` 文本。

## 改动

### P2（阻塞）Agent 下载令牌与 Git 子进程隔离

1. `.github/release-drafts/agent_tree.py`
   - 新增 `ARTIFACT_TOKEN_ENV = "INTCAD_AGENT_ARTIFACT_TOKEN"` 与 `_take_token(environ)`（复用 `native_package_workflow.py:186–193` 模式：先从传入 environ 读取令牌，读取不到再回退 `os.environ`，随后从传入 environ 与 `os.environ` 两处移除）。
   - `_fetch(platform, environ)` 的第一步调用 `_take_token`，之后才调用 `_job_paths`（会触发 `control_git` 工具锁 blob 校验与 Git 子进程）、`_current_context`、`Reader(令牌)`；子进程运行期间传入 environ 与进程环境中均无 `INTCAD_AGENT_ARTIFACT_TOKEN`。
   - `main` 对非 `fetch` 阶段（`build`/`smoke`）也调用 `_take_token`，避免意外携带该令牌进入后续子进程；`fetch` 阶段由 `_fetch` 在进入 `_job_paths` 前立即移除。`Reader` 仍正常收到局部令牌。
   - 工作流无需改动：`desktop-build.yml:1156,1218` 仍把 `github.token` 注入 fetch 步骤 env，由控制代码在首个 Git 子进程前取出并只交给 `Reader`。

2. `.github/scripts/control_git.py`
   - `_git_environment(home)` 不再 `dict(os.environ)`；改为从 `_GIT_ENVIRONMENT_KEYS` 白名单取父环境值，再写入既有 `GIT_NO_REPLACE_OBJECTS=1`、`GIT_TERMINAL_PROMPT=0`、`GIT_CONFIG_NOSYSTEM=1`、`GIT_CONFIG_GLOBAL=os.devnull`、`GIT_ATTR_NOSYSTEM=1`、`HOME=<临时 home>`、`XDG_CONFIG_HOME=<临时 home>`。
   - 任何 `*_TOKEN`、`GH_*`、`GITHUB_*`、代理、`LD_PRELOAD`/动态加载变量、Git hook/Pager/Config 环境变量等都不会传给 Git 子进程；即使 `os.environ` 被调用方污染也不传递。

### P3 表达式扫描规则

1. `.github/scripts/release_workflow_rules.py` 双引号拒绝
   - 显式 `${{ ... }}` 扫描器 `_scan_expressions` 与隐式 `if` 校验 `_validate_expression_fragment` 统一拒绝表达式内出现的任何双引号（包括双引号字符串、双引号索引、`format("x")`、单引号字符串内的 `"` 以及隐式 if 中的双引号），抛 `Refused`（带 workflow/行号）。
   - 单引号仍是唯一合法表达式字符串，支持 `''` 转义并跳过其中的 `}}`/`${{`。
   - YAML 外层双引号在 YAML 解析阶段已被剥离，不影响表达式扫描；测试覆盖带外层双引号的 `if:`、env 值及允许的 `secrets.PLATFORM_EVIDENCE_TOKEN` 读取。

2. `.github/scripts/release_workflow_rules.py` 表达式外孤立 `}}`
   - 删除顶层扫描中的“表达式外孤立 `}}` 一律拒绝”检查；只有进入 `${{` 后才严格要求在字符串外遇到闭合 `}}`。
   - 未闭合表达式、未闭合字符串、表达式内嵌套 `${{` 仍一律 `Refused`；普通 shell/文本中的 `}}` 不再拒绝。

## 白名单取舍（`control_git._GIT_ENVIRONMENT_KEYS`）

- `PATH`：Linux/macOS 定位 `git` 及 Windows 定位其子程序；白名单不包含 `GIT_EXEC_PATH`、`GIT_TEMPLATE_DIR` 等可改变 Git 行为的变量。
- Windows Git 运行必需项：
  - `SYSTEMROOT`、`SYSTEMDRIVE`、`WINDIR`：Git for Windows / MSYS2 定位系统目录与 DLL；
  - `COMSPEC`、`PATHEXT`：命令解释器与可执行后缀解析；
  - `TEMP`、`TMP`：Git 临时对象/索引/锁文件所需临时目录；
  - `OS`、`PROCESSOR_ARCHITECTURE`、`NUMBER_OF_PROCESSORS`：Windows 运行时/并行度查询；
  - `PROGRAMFILES`、`PROGRAMFILES(X86)`、`PROGRAMDATA`：Git for Windows 安装与系统数据目录解析。
- POSIX/macOS 项：`TMPDIR`、`LANG`、`LC_ALL`（临时目录与稳定 C/UTF-8 locale；不继承 `LD_*`/`DYLD_*`/代理/凭据）。
- 隔离项始终覆盖写入：`HOME` 与 `XDG_CONFIG_HOME` 指向每次调用的临时 home，`GIT_CONFIG_NOSYSTEM=1`、`GIT_CONFIG_GLOBAL=/dev/null`、`GIT_ATTR_NOSYSTEM=1`、`GIT_NO_REPLACE_OBJECTS=1`、`GIT_TERMINAL_PROMPT=0`。
- 验证：Linux 宿主上真实 `control_git.control_blob` 在该最小环境下成功读取提交 blob；Windows/macOS 通过保留上述平台必需项和既有 Git 查找路径确保 Git 可启动，不含任何令牌或调用方可注入变量。

## 回归与边界测试

- `test_agent_tree.py` 新增 `CommandTests.test_fetch_removes_token_before_git_and_hands_it_only_to_reader`：
  - 对 `windows-x64` 与 `macos-arm64` 分别运行 `agent_tree.py fetch`；
  - 拦截 `subprocess.run`，检查每个 `git` 子进程 env 不含 `INTCAD_AGENT_ARTIFACT_TOKEN` 与虚拟令牌值；
  - 检查 `main` 返回后传入 environ 与 `os.environ` 均无令牌；`Reader.__init__` 恰好收到虚拟令牌一次。
- 新增 `.github/scripts/test_control_git.py`：
  - `_git_environment` 精确等于白名单 + 隔离项（含 Windows 键与 POSIX 键；虚拟 `*_TOKEN`/`GH_TOKEN`/`GITHUB_TOKEN`/`AWS_SECRET_ACCESS_KEY`/`LD_PRELOAD` 全部不出现）；
  - 用真实临时 Git 仓库调用 `control_blob`，拦截 `subprocess.run` 确认 Git 子进程 env 只含白名单变量且不泄漏令牌，同时 Linux 真实 Git 查询成功。
- `test_release_control_workflows.py` 新增/调整：
  - 双引号反例（显式 `${{ "OTHER" }}`、`${{ secrets["OTHER"] }}`、`${{ format("x") }}`、单引号内 `"`、隐式 `if` 双引号）均 `Refused`；
  - YAML 外层双引号（`if: "${{ ... }}"`、`env: "${{ ... }}"`、允许的 Platform secret 读取）通过；
  - 普通文本含 `}}`（`echo '}}' && printf '{{}}'`、`name: plain }} text`）不被拒绝；合法单引号表达式字符串（`${{ '}}' }}`、`${{ '${{' }}`、`${{ 'it''s }}' }}`）通过；原有未闭合表达式/字符串/嵌套 `${{` 失败关闭用例继续被拒；
  - 真实 `desktop-build.yml` 与 `desktop-release.yml` 通过 `RepositoryTests`（含 `check_secret_reads`、`unclassified_secret_reads == set()` 与 retired 名称检查）。
- MSI/DMG native prepare 与 package_inputs_workflow 行为：现有测试确认未变——`MsiNativePrepareTests` 7 测试 OK、`DmgNativePrepareTests` 12 测试 OK、`EmitContextTests` 2 测试 OK；完整 Jammy 套件同时覆盖 `test_package_inputs_workflow.py` 与 `test_package_assemble_native.py` 等。

## 红（测试先行）

- Agent fetch 令牌：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_agent_tree.py' -k fetch_removes_token`
  FAIL — `Ran 1 test`, `failures=2`（Windows/macOS：`INTCAD_AGENT_ARTIFACT_TOKEN` 仍在 `os.environ` 且被 Git 子进程继承）；日志 `/tmp/opencode/t8-final-red-agent.log`
- control_git 白名单：`python3 -B -m unittest discover -s .github/scripts -p 'test_control_git.py'`
  FAIL — `Ran 2 tests`, `failures=2`（旧 `_git_environment` 复制了 `*_TOKEN`/`LD_PRELOAD`）；日志 `/tmp/opencode/t8-final-red-control-git.log`
- 规则双引号/孤立 `}}`：在基线规则代码 + 当前测试上运行 `test_release_control_workflows.py`
  FAIL — `Ran 45 tests`, `failures=5, errors=1`（双引号表达式未被拒、孤立 `}}` 被误拒）；日志 `/tmp/opencode/t8-final-red-rules-clean.log`

## 绿（聚焦与完整套件，提交树）

- Agent fetch 聚焦：PASS — `Ran 1 test`, `OK`；日志 `/tmp/opencode/t8-final-green-agent.log`
- `test_agent_tree.py` 全套：PASS — `Ran 51 tests`, `OK`；日志 `/tmp/opencode/t8-final-green-agent-tree-full.log`
- `test_control_git.py`：PASS — `Ran 2 tests`, `OK`；日志 `/tmp/opencode/t8-final-green-control-git.log`
- `test_release_control_workflows.py`：PASS — `Ran 45 tests`, `OK`；日志 `/tmp/opencode/t8-final-green-rules2.log`
- Native prepare / package inputs 聚焦：`MsiNativePrepareTests` `Ran 7, OK`（`/tmp/opencode/t8-final-green-MsiNativePrepareTests.log`）；`DmgNativePrepareTests` `Ran 12, OK`（`/tmp/opencode/t8-final-green-DmgNativePrepareTests.log`）；`EmitContextTests` `Ran 2, OK`（`/tmp/opencode/t8-final-green-EmitContextTests.log`）
- Jammy release-drafts 全套（只读离线容器，`--network none`）：PASS — `Ran 908 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t8-final-jammy-release.log`
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：PASS — `Ran 603 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t8-final-jammy-scripts.log`
- protected caller lint（清理 `RUSTC_WRAPPER` / `RUSTC_WORKSPACE_WRAPPER` / 全部 `SCCACHE_*`，`SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`）：PASS — exit 0，`Ran 37 tests`, `OK`，仅已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t8-final-lint.log`
- `git diff --check`：PASS — exit 0
- 真实工作流规则确认：`test_release_control_workflows.py` 的 `RepositoryTests` 45 测试通过，当前 `desktop-build.yml` 与 `desktop-release.yml` 仍通过全部规则。

## 测试数变化

- 上一轮（82fc5259 → b0cd3684 后）：release-drafts `907` + scripts `597` = `1504`
- 本次终审修复（18a54976）：release-drafts `908`（+1 `test_fetch_removes_token_before_git_and_hands_it_only_to_reader`）+ scripts `603`（+4 `test_release_control_workflows` 新方法 + 2 新 `test_control_git` 测试）= `1511`（skipped 14 / 4）
- 相对 T8d 基线 ec8549c8：`1527 -> 1511`（-16；删除 56、累计新增 40）。
