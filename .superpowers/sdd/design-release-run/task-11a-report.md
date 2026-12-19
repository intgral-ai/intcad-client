# Task 11a 报告：publish_preflight、release-publish.yml 与 release_publish.py

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t11-publish`
- 分支：`release/release-publish`
- 基线：`7d5df9789facdfa51cdb98acb70ae7252b0f510b`（T10 release_stage 已审查通过）
- 本地具名提交：`56a7a53c817ea61b3ce269140b5241c9faea9852`
  - `Add release preflight, signing and publication`
- 工作树提交后 clean；仅本地提交；未委派、未推送、未创建 PR、未运行云端、未读取任何真实 secret、未签名真实资产、未启用打包或发布。
- 未修改 `linux_tarball_policy.json`（`enabled` 仍为 `false`）、`client_release_formats.v1.json`、`platform_eligibility_approvals.json`、`verify-release-secrets.yml` 或任何 GitHub 设置；未添加 `RELEASE_APP_CLIENT_ID` 值。
- 未实现 11b 的 `reuse_run_id`。

## 改动文件

- `.github/release-drafts/release_publish.py`：控制面预检、准备、签名、发布、清理实现。
- `.github/release-drafts/test_release_publish.py`：38 项离线 Python 契约测试（含 1 项真实 minisign 可选测试，因本机/容器没有锁定 0.12 可执行文件而按明确原因跳过）。
- `.github/workflows/desktop-release.yml`：根部新增 `publish_preflight`（在 `qualify` 之前，`qualify` 需其成功），并新增仅调用 `release-publish.yml` 的 `publish` 调用作业。
- `.github/workflows/release-publish.yml`：新增仅可由受保护发布调用方调用的可复用发布工作流；`publish` 作业唯一引用 `release-signing`，并发组 `intcad-releases-publish`、`cancel-in-progress: false`，仅 attempt 1。
- `.github/workflows/desktop-build.yml`：`workflow_call.outputs` 增加 `release_manifest_artifact_id`、`release_manifest_archive_sha256`、`release_manifest_sha256`、`release_source_revision`，把 T10 的 manifest 产物 ID/摘要与 admission 源提交显式交给调用方。
- `.github/scripts/release_workflow_rules.py`：`SIGNING_CALLERS` 仅允许 `desktop-release.yml` 的 `publish` 调用 `release-publish.yml`；`SECRET_WORKFLOWS`/`SECRET_READ_ALLOWED` 纳入 `release-publish.yml` 并精确列出新增允许读取项（仅发布作业的 `MINISIGN_SECRET_KEY`、`MINISIGN_PASSWORD`、`RELEASE_APP_PRIVATE_KEY`；第 1 轮已移除 `desktop-release.yml` `publish_preflight` 的 App 私钥白名单）。
- `.github/scripts/test_release_publish_jobs.py`：13 项静态工作流测试。
- 更新既有静态测试：`test_desktop_release_caller.py`、`test_release_control_workflows.py`、`test_desktop_build_native.py`（仅适配新增作业、权限、凭据白名单和 workflow_call 输出）。

## Python API（`release_publish.py`）

- CLI：
  - `preflight`、`prepare`、`sign`、`publish`、`cleanup`，由工作流以固定命令 `python3 -B control/.github/release-drafts/release_publish.py <phase>` 调用；`run:` 中无任何 `${{ }}`。
  - 参数解析使用 `_RefusingArgumentParser`（`-h`/`--help`/未知命令均归一到固定错误类别，不回显 argv）。各阶段固定错误类别：
    - `Release preflight refused.` / `Release preflight failed: unexpected control error.` / `PASS: release preflight verified; no signing or publication.`
    - `Release publication refused.` / `Release publication failed: unexpected control error.`（prepare/publish）
    - `Release signing refused.` / `Release signing failed: unexpected control error.`
    - `Release cleanup refused.` / `Release cleanup failed.`
    - 唯一例外：检测到遗留草稿时抛出 `StaleDraftRefused`，输出 `Release publication refused: stale draft release <id> (tag <tag>) exists.`（只包含已验证的正整数草稿 ID 和经过换行拒绝的 tag）。
- 函数：
  - `preflight_from_environment(environ=None, *, transport=None, sleep=None) -> dict`
    - 校验受保护 dispatch/call 上下文（`workflow_ref == desktop-release.yml@refs/heads/main`、仓库/ID、`refs/heads/main` 且 protected、actor `61653609`、attempt 1），从控制 checkout 的 `github.workflow_sha` Git blob 经 `package_inputs._approved_release` 取得可信版本，移除 token 后调用 API。
    - 返回并写入 `$GITHUB_OUTPUT`：`passed=true`、`version`、`latest_release_tag`、`immutable_releases`（`true|false|unknown`）；403 读取 immutable 设置时 `unknown` 并报警告，不致命。
  - `prepare_from_environment(environ=None, *, transport=None, sleep=None, now=None) -> dict`
    - 校验上下文、`VERSION`/`SOURCE_REVISION`/manifest artifact ID、outer digest、manifest 文件摘要，按可信 admission 构造期望 binding SHA；验证候选 checkout 的 commit/tree 与控制文件 `docs/release-notes-<version>.md` Git blob 及 committer 时间；下载 `intcad-release-manifest` 和全部 15 个文件的来源 artifact，重建私有 `publish/`（15 文件 + 两份校验清单），写私有 `notes.bin`、`manifest.json`、`state.json`。
  - `sign_from_environment(environ=None, *, minisign_path=None, sleep=None, now=None) -> dict`
    - 校验签名前状态与校验清单；加载受信任 Git blob 的 tool lock；验证候选 checkout 的 `desktop/crates/ui-egui/src/update/trusted-release-key.pub` 与 `verify-release-secrets.yml` 的 `TRUSTED_RELEASE_KEY` 常量一致；经锁定 `minisign` 工具签名并验签；返回 `{version, signature, trustedComment, keyId}`。
  - `publish_from_environment(environ=None, *, transport=None, minisign_path=None, sleep=None, now=None) -> dict`
    - 校验状态/输入/18 个本地文件私有模式与摘要；写 `draft-request.json`；执行步骤 3–8；写并读回 `release-record.json`，向 `$GITHUB_OUTPUT` 输出 `record=<绝对路径>` 供 `upload-artifact` 上传 `intcad-release-record`。
  - `cleanup_from_environment(environ=None, *, transport=None, sleep=None) -> dict`
    - 仅读取本作业私有 `draft.json` 记录的 ID；按 ID 读取 release，只有 `draft is true` 且 tag 与记录一致时才按 ID 删除并读回 404；非草稿（含 PATCH 后）绝不回滚；无状态/无 `draft.json` 时零 API 调用直接返回。
  - `validate_signature(signature, *, public_key, version) -> dict`：纯 Python 签名格式/公钥/密钥 ID/可信注释校验。
  - `load_release_key(control, candidate, workflow_sha, source_revision) -> dict`：嵌入公钥与控制常量一致性校验。
  - `is_newer(latest, current) -> bool`：按客户端 `update.rs` 与 semver 1.0.28 排序规则比较（含 u64 核心版本上限、prerelease、build metadata Ord 与 nightly 可比规则）；第 1 轮已修正为精确语义。
  - `ApiClient(transport, token, *, sleep=None)`：固定路由、边界响应、令牌 Bearer 头、重试/退避；`UrllibTransport`：固定 `api.github.com`/`uploads.github.com` 主机、空 ProxyHandler、仅允许 GitHub 资产下载重定向主机且重定向不转发 Authorization。
- 令牌/密钥处理：
  - `_take_sensitive` 在每个阶段入口复制环境并从传入 env、进程 `os.environ` 中移除所有 `INTCAD_RELEASE_PUBLISH_*TOKEN`、`MINISIGN_*` 及名称以 `_TOKEN`/`_SECRET`/`_SECRET_KEY`/`_PASSWORD`/`_PRIVATE_KEY` 结尾的变量；令牌仅以局部变量传给 `ApiClient`；Git 子进程使用 `control_git` 最小白名单环境；`minisign` 子进程使用仅含 `PATH`/`LC_ALL`/`HOME`/`TMPDIR` 的隔离环境。
  - 签名私钥写入本次私有目录的 0600 独占临时文件，`minisign` 结束后（成功或失败）在 `finally` 中删除；密码只经 stdin 传入，不写文件、不进 argv、不进日志。
  - 工作流中 token/secret 只出现在所需步骤的 `env` 或 `create-github-app-token` 的 `with`：`publish_preflight` 的 App 只读 token 仅在 preflight 步骤；`prepare` 的 `github.token` 仅在 prepare 步骤；`MINISIGN_SECRET_KEY`/`MINISIGN_PASSWORD` 仅在 sign 步骤；写 App token 仅在 publish/cleanup 步骤 env；日志与夹具不含真实 secret。

## 步骤与 GitHub API 路由

`publish_preflight`（`desktop-release.yml` 根部，先于 `qualify`）：

| 检查 | 方法/路由 |
|---|---|
| App 只读 token 安装范围仅 `intgral-ai/intcad-releases` | `GET installation/repositories?per_page=100` |
| 发行仓库公开且默认分支 `main` | `GET repos/intgral-ai/intcad-releases` |
| `release-signing` 环境与分支策略恰为 `main`（自定义分支、非 protected 通配，策略列表恰为 `[("main","branch")]`） | `GET repos/intgral-ai/intcad-releases/environments/release-signing`；`GET .../deployment-branch-policies?per_page=100&page=N` |
| 不存在 tag `v<version>` | `GET repos/intgral-ai/intcad-releases/git/ref/tags/v<version>`（404 期望） |
| 不存在已发布同 tag release（忽略草稿） | `GET repos/intgral-ai/intcad-releases/releases?per_page=100&page=N` |
| `releases/latest` 严格旧于版本（客户端 semver/ nightly 规则） | `GET repos/intgral-ai/intcad-releases/releases/latest` |
| 记录 immutable-releases 设置（403 记为 `unknown` 并报告，不致命；404 记为 `false`） | `GET repos/intgral-ai/intcad-releases/immutable-releases` |

`release-publish.yml` 调用方（`desktop-release.yml` 的 `publish` 作业）：`needs: [qualify, publish_preflight]`，显式 `with` 传入 version、source_revision、manifest artifact ID、manifest outer digest、manifest sha256；不传 secrets；权限仅 `actions: read`、`contents: read`。`qualify` 增加 `needs: publish_preflight`，预检失败直接跳过构建以节省分钟数。

`publish` 作业（`release-publish.yml`，仅 `workflow_call`，环境 `release-signing`，并发组 `intcad-releases-publish`，`cancel-in-progress: false`，attempt 1 及全部受保护根门禁）：

| 步骤 | 实现与路由 |
|---|---|
| 0 | 检出 control (`github.workflow_sha`) 与 candidate (`inputs.source_revision`) 为数据，均 `persist-credentials: false` |
| 1 | `prepare`：Client Actions 产物列表 `GET repos/intgral-ai/intcad-client/actions/runs/{run_id}/artifacts?per_page=100&page=N`、按 ID 元数据 `GET .../actions/artifacts/{id}`、ZIP `GET .../actions/artifacts/{id}/zip`；下载 manifest 产物与 10 个唯一来源产物，验证外层 ID/摘要/同 run/有效期、流式 ZIP 成员集合、逐文件字节和 manifest schema/roles/绑定/源/epoch/notes Git blob；两份校验清单必须与暂存字节完全一致 |
| 2 | `sign`：用受信任 tool lock 的 `minisign` 0.12 条目（`package_tools.fetch_tool` 验证归档与可执行文件摘要；重试包装在超时/5xx 时重试，4xx/摘要不符不重试）签名 `SHA256SUMS.txt`，`-t "Intcad v<version>"`，随后完整校验签名与 `minisign -V` |
| 3 | 写 App token（`create-github-app-token@f418cff...`，`client-id: vars.RELEASE_APP_CLIENT_ID`，`private-key: secrets.RELEASE_APP_PRIVATE_KEY`，`repositories: intcad-releases`，`permission-contents: write`）；另签发不限定 repository 的安装范围 metadata 只读 token（同 SHA、`permission-metadata: read`），仅分页 `GET installation/repositories?per_page=100&page=N` 并要求恰列 `intcad-releases`；第 1 轮已移除 `permission-administration` |
| 4 | 重复预检（含草稿，使用写 token 可见全部 release）：完整重复 `_run_preflight(include_drafts=True)`；任何草稿都拒绝并点名其 ID/tag；仍要求无同 tag 已发布 release、无 tag、公开 `main`、`release-signing` 恰 `main`、latest 更旧 |
| 5 | 创建草稿 `POST repos/intgral-ai/intcad-releases/releases`，`body_file` 为 Python 写入的 `draft-request.json`（`tag_name=v<version>`、`target_commitish=main`、`name=Intcad <version>`、`body=notes`、`draft=true`、`prerelease=false`）；立即将草稿 ID 写入私有 `draft.json` 供清理；校验返回草稿身份/字段/正文 |
| 6 | 上传 18 个资产：`POST uploads.github.com/repos/intgral-ai/intcad-releases/releases/{draft_id}/assets?name=<urlencoded>`（15 文件 + `SHA256SUMS` + `SHA256SUMS.txt` + `SHA256SUMS.txt.minisig`）；读回 release `GET .../releases/{id}`、资产元数据分页 `GET .../releases/{id}/assets?per_page=100&page=N`（18 个名称/ID 唯一、`uploaded`、大小、`digest`），再按资产 ID 逐个读取字节 `GET .../releases/assets/{asset_id}`（流式摘要，文件名/大小/摘要逐一相等）；把读回的 checksum 与签名写私有 `readback/`，再次校验格式并运行 `minisign -V` |
| 7 | `PATCH repos/intgral-ai/intcad-releases/releases/{id}`，`body_file` 为 Python 写入的 `patch-request.json`：`{"draft": false, "make_latest": "true"}`；读回 release `GET .../releases/{id}`、`GET .../releases/latest`、tag `GET .../git/ref/tags/v<version>`；此后不回滚 |
| 8 | Python 写 `release-record.json`（release ID、18 个资产 ID/大小/摘要/角色、manifest 产物 ID/digest、manifest sha、notes sha、全部来源 artifact ID/outerDigest/成员与文件摘要、校验清单/签名摘要与 key ID/可信注释、预检 latest/immutable），读回并输出 `$GITHUB_OUTPUT.record`；`upload-artifact@ea165f...` 上传 `intcad-release-record`（保留 90 天、`compression-level: 0`、`if-no-files-found: error`） |
| Cleanup | 独立步骤 `if: failure() || cancelled()`：`cleanup` 读取本作业私有 `draft.json`，`GET .../releases/{id}` 校验 ID/tag/draft；仅当 `draft is true` 时 `DELETE .../releases/{id}` 并读回 404；删除失败即报错，遗留草稿使下一次 publish 以 `StaleDraftRefused` 点名拒绝 |

## 签名验证规则

- 公钥格式：base64 严格解码 42 字节、前两字节 `Ed`，后 8 字节为 key ID；控制常量必须唯一存在于控制 checkout `workflow_sha` 的 `.github/workflows/verify-release-secrets.yml` 的 `TRUSTED_RELEASE_KEY`。
- 嵌入公钥：候选 checkout `source_revision` 的 `desktop/crates/ui-egui/src/update/trusted-release-key.pub` 工作树字节必须等于该提交 Git blob（`control_git.verified_control_file`），单行 56 字符 base64，且字符串与上述控制常量逐字节相等；否则签名前拒绝。
- 签名格式（纯 Python `validate_signature`）：ASCII/LF、无 CR、恰好 4 行 + 末尾 LF；第 1 行为 `untrusted comment: ...`；第 2 行严格 base64 解码为 74 字节、前 2 字节为 `ED`（预哈希），第 2–10 字节 key ID 等于嵌入公钥 key ID；第 3 行精确等于 `trusted comment: Intcad v<version>`；第 4 行严格 base64 解码为 64 字节。
- 之后必须运行锁定 `minisign -V -P <公钥> -m <文件> -x <签名>` 并成功；`sign` 步骤验证暂存文件签名，`publish` 第 6 步在读回字节后再次验证签名。
- `minisign -S` 仅对 `SHA256SUMS.txt` 使用 `-t "Intcad v<version>"`；私钥只在临时 0600 文件，密码只在 stdin；校验失败删除签名并按固定类别拒绝。

## 重试与清理语义

- 重试策略：`MAX_ATTEMPTS = 4`（首次请求 + 3 次重试），退避 1/2/4 秒（可注入 sleep，测试不等待）；仅对超时与 HTTP 5xx 重试；HTTP 4xx、其他非重试传输错误立即失败；摘要/大小/元数据不符在任何请求重试之外判定，不重试。适用于所有固定 API 请求（含 Artifact 元数据/下载）、资产上传/读回下载，以及锁定 minisign 工具下载（4xx 不重试、工具摘要由 `package_tools` 在请求成功后校验且不重试）。
- 清理语义：清理只按本作业写下的 ID 删除，不列举或删除其他草稿；仅当 API 返回 `draft is true` 才 DELETE；删除后读回必须 404；若已 PATCH（`draft is false`）或已不存在，清理不动作、不回滚；若删除失败，草稿保留，下一次 publish 在重复预检中点名该草稿并拒绝（`StaleDraftRefused`）。无 11b 的 `reuse_run_id`。

## 红（测试先行）

环境：`intcad-t1-jammy-venv:local`、`--network none`、`--user 1000:1000`、`-e HOME=/tmp`、`--tmpfs /tmp:rw,exec,nosuid,size=2g`、只读挂载 `/work`；宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER` 与全部 `SCCACHE_*`。

- Python 契约测试（实现 `release_publish.py` 前）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_release_publish.py' -v`
  FAIL — `Ran 1 test`, `errors=1`（`ModuleNotFoundError: No module named 'release_publish'`）；日志 `/tmp/opencode/t11a-red-python.log`。
- 静态工作流测试断言与新工作流接线一起加入；它们对缺失的 `publish_preflight`/`publish`/`release-publish.yml` 作失败关闭断言（实现前这些作业/文件不存在），并在实现后通过（见下）。

## 绿（聚焦与完整套件）

环境统一为上面的 Jammy 离线只读容器；scripts 套件在容器内从 `.superpowers/sdd/design-release-run/wheels/` 离线安装哈希锁定 SDK 并设 `INTCAD_REQUIRE_PINNED_SDK=1`；宿主清理上述变量（含 `SCCACHE_SERVER_UDS`）。

- 聚焦：
  - `test_release_publish.py -v`：PASS — `Ran 38 tests`, `OK (skipped=1)`；唯一跳过 `RealMinisignTests`，原因 `locked minisign 0.12 executable is unavailable`（经 `real_tools.missing` 按仓库规则跳过）；日志 `/tmp/opencode/t11a-green-python-final.log`。
  - `test_release_publish_jobs.py`：PASS — `Ran 13 tests`, `OK`；日志 `/tmp/opencode/t11a-green-jobs3.log`（及后续 focused 运行）。
  - 既有 caller/rules/native 聚焦：`test_desktop_release_caller.py` `Ran 37, OK`；`test_release_control_workflows.py` `Ran 45, OK`；`test_desktop_build_native.py` `Ran 37, OK`。
- Jammy release-drafts 全套：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 994 tests`, `OK (skipped=18)`；日志 `/tmp/opencode/t11a-jammy-release-final.log`。
- Jammy scripts 全套（哈希锁定 SDK）：
  `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && INTCAD_REQUIRE_PINNED_SDK=1 exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 621 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t11a-jammy-scripts-final.log`。
- protected caller lint：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 37 tests`, `OK`，仅接受已知 actionlint 1.7.12 `queue` 诊断；日志 `/tmp/opencode/t11a-lint-final.log`。另外对 `.github/workflows/release-publish.yml` 单独运行同一 actionlint + shellcheck，exit 0。
- `git diff --check`：PASS — exit 0。

## 测试覆盖摘要

- Python fake GitHub transport（内存模拟 API，不联网）：完整 happy path（preflight → prepare → sign → publish → 18 资产上传/元数据/字节读回/再次验签/PATCH/latest/tag/record 上传输出）；每个 preflight 拒绝（私有/非 main 仓库、已有发布 release、已有 tag、非更新版本、分支策略非恰为 main、安装多仓库、immutable 403/404/200 严格类型）；重复预检遇到已有 tag/release/草稿、非更新 latest、安装多仓库；legacy stale draft 点名拒绝且不创建草稿；暂存 manifest/checksum/文件摘要/binding/notes/额外成员错配；外层产物摘要错配不重试；签名格式纯 Python 覆盖（错误可信注释、key ID、`Ed` 算法、73/74/75 字节、坏 base64/行结构、公钥格式）；签名阶段假程序覆盖错误注释/密钥 ID/长度/签名失败/验签失败；候选嵌入密钥与控制常量/工作树 blob 不一致；资产读回元数据摘要/大小/状态与字节错配后清理删除 own draft；5xx 后成功、4xx 不重试、超时后成功、四次 5xx 后拒绝；摘要不符不重试；cleanup 仅删 own draft、发布后不回滚、删除失败遗留并在下一次 publish 点名；CLI 固定错误类别不回显 token/路径/argv；工具下载重试策略。
- 静态工作流测试：`release-signing` 引用恰为 `release-publish.yml` `publish` 与 `verify-release-secrets.yml` `verify`；`SIGNING_CALLERS` 仅允许 `desktop-release.yml` `publish` 调用 `release-publish.yml`，其他调用方/作业被拒；`release-signing` 只出现在发布的 `publish` 作业；并发组 `intcad-releases-publish`、`cancel-in-progress: false`；attempt 1 与受保护根门禁真值和逐项拒绝；`publish_preflight` 在 `qualify` 之前、`qualify` needs 预检；第 1 轮更新后：preflight 无 App token/无 secrets；写 token 的 `contents: write` 与独立安装范围 metadata token 作用域、Client `github.token` 与安装 token 仅用其接口、作业只读权限且无 `id-token`/写权限；令牌/密钥只出现在所需步骤；`prepare` env 仅 `github.token`、`sign` env 仅两个 minisign secret、`publish`/`cleanup` env 仅写 token；cleanup `if: failure() || cancelled()`；所有 `run:` 为固定 Python 命令且无 `${{ }}`；所有表达式不含 notes/body，notes 仅经 Python 写 JSON 文件；`intcad-release-record` 上传名称/保留 90 天/压缩 0/缺失失败；secret allowlist 精确。

## 局限

1. 本机与 Jammy 容器均没有锁定 `minisign` 0.12 可执行文件；真实 minisign 签名/验签测试按 `real_tools.missing` 规则跳过并写明原因，真实 Ed25519 密码学验签未在本机执行。纯 Python 已覆盖签名格式、密钥 ID、可信注释、公钥/控制常量一致性及验签流程；真实锁定 minisign 需在具备该锁定工具的 CI/发布环境执行。`/nix/store` 中的 minisign 2.0.1 未使用（不是锁定版本）。
2. 全部 GitHub API 交互经内存 fake transport 验证；未连接真实 GitHub、未运行 hosted Actions、未验证真实 upload-artifact ZIP 布局、真实 release asset 上传/下载响应、分页边界、immutable-releases 403/404 实际响应形状、GitHub 发布完成时自动创建 tag 的行为或 `package_tools.fetch_tool` 的真实网络下载。
3. 真实 15 个资产（约 300 MB 级）未下载/签名/上传；测试使用合成小文件。大文件流式读回与磁盘/内存峰值留待 T12 实测。
4. 发布预检的 `immutable-releases` 无 admin read，固定记录为 `unknown` 并输出警告，不阻断，owner 需确认其关闭；Client `release-signing` 分支策略用 `github.token` 读取，发行仓库公开事实匿名读取；`publish` 的写 token 只请求 `contents: write`，另用独立 metadata 只读安装 token 验证 App 安装范围（第 1 轮更正）。
5. 发布工作流 `/tmp` 工作目录私有状态文件用于跨步骤衔接；测试验证了私有模式和内容身份，真实 runner 上仍未执行。未实现 11b `reuse_run_id`、T12 演练/草稿彩排、T13 重打包。
6. `package_inputs._approved_release` 内部 Git 环境助手仍复制 `os.environ`；本模块在调用前已从传入 env 和 `os.environ` 移除所有令牌/密钥类变量，且直接 Git 使用 `control_git` 最小白名单；未修改共享模块。

## owner 需做的设置（未由本任务执行；第 1 轮更新）

1. 添加仓库变量 `RELEASE_APP_CLIENT_ID`（值由 owner 提供；本任务未添加或改动任何 GitHub 设置），随后按 §10 移除 `RELEASE_APP_ID`。
2. **不再需要仓库级 App 私钥**：`publish_preflight` 不读取 App 私钥、无 `secrets.`/`vars.` 引用，只用 `github.token` 与公开仓库匿名读取。`RELEASE_APP_PRIVATE_KEY` 仅保留在 `release-signing` 环境，供 `release-publish.yml` 的 `publish` 作业签发写 token 与安装范围 metadata 只读 token；现有 `MINISIGN_SECRET_KEY`、`MINISIGN_PASSWORD` 同样仅在该环境。
3. owner 确认 `intgral-ai/intcad-releases` 的 **immutable releases 已关闭**（无 admin read 的 preflight 固定记录 `unknown` 并告警，由 owner 确认，Q8）。
4. owner 确认发布 App **仅安装到 `intgral-ai/intcad-releases`**，且 App 权限具有 `contents: write` 与 `metadata: read`（写 token 请求 `repositories: intcad-releases` + `contents: write`；安装范围检查 token 不限定 repository + `metadata: read`；不需要 `administration: read`）。
5. 按 §10 顺序处理其余 owner actions：移动 candidate pin/Platform 资格（期限前）、合并 `enabled: true`（本任务未启用打包）、删除旧 `intcad-linux-tarball-approval` 环境与九组 pin/验收 pin、配置 rulesets/CODEOWNERS，并在首次 dispatch 前完成 T12 彩排。

## 参考依据

- 设计：`/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-release-run.md` §2、§3、§6、§7、§10 与 owner actions 3–6。
- T11 brief：`.superpowers/sdd/design-release-run/task-11-brief.md`；T10 报告：`task-10-report.md`；T8 终审修复报告：`task-8-final-fix-report.md`。
- 控制常量与验签参考：`.github/workflows/verify-release-secrets.yml`（第 27–28、31–57 行）；客户端 develop 参考只读读取（`git -C /home/hyjing/Code/intgral/intcad-client show origin/develop:...`）：`desktop/crates/ui-egui/src/update/install.rs`（`verify_signature` 与版本比较）与 `desktop/crates/ui-egui/src/update/trusted-release-key.pub`。
- 归档仓库 `intgral-ai/intcad@v0.1.3` 只读参考（`gh api` 读取并记录 SHA）：
  - `scripts/ci/release_handoff.py`：blob SHA `866c856a8896f6e02b8c0041c1929b99cc7450fd`（`verify_release_files`、`verify_signature`、`verify_draft`、`draft_release`、环境分支策略与上传流程）。
  - `.github/workflows/release.yml`：blob SHA `235208ee1984922e18f27982f12e78dc4e81416d`（旧发布参考确认仅构建/非发布，签名与发布由 release_handoff 承担）。

---

# 第 1 轮修复（基线 `56a7a53c817ea61b3ce269140b5241c9faea9852`）

## 提交

- 本地具名提交：`acf30b5340be87f79a6070bfa89fe0ace667cdeb` — `Scope release preflight credentials and harden publication`
- 仅本地提交；未委派、未推送、未创建 PR、未运行云端、未读取任何真实 secret、未签名真实资产、未启用打包或发布；工作树 clean。

## 修复内容（按审查裁定）

- **P1-1 凭据**：`desktop-release.yml` 的 `publish_preflight` 删除 `create-github-app-token` 与 `secrets.RELEASE_APP_PRIVATE_KEY`，步骤 env 仅 `INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN: ${{ github.token }}`；预检用 `github.token` 只读取 Client 的 `release-signing` 环境/分支策略，发行仓库公开事实用匿名 `ApiClient`（无 Authorization）；`release_workflow_rules.SECRET_READ_ALLOWED` 删除 `desktop-release.yml`/`publish_preflight` 的 `RELEASE_APP_PRIVATE_KEY` 例外；预检不再查询安装范围/immutable API，`immutable_releases` 固定记录 `unknown` 并在 CLI 输出固定告警。新增反向测试：预检无 App 私钥、无 `secrets.`/`vars.`/`create-github-app-token`；`release_workflow_rules` 拒绝 `RELEASE_APP_PRIVATE_KEY` 出现在 `publish_preflight`、`desktop-release.yml` 其他作业或 `release-publish.yml` 非 `publish` 作业。
- **P1-2 环境检查仓库**：`release-publish.py` 的 `_check_branch_policy` 改用 `repos/intgral-ai/intcad-client/environments/release-signing` 与 `.../deployment-branch-policies`；拆出 `client_api`（`github.token`）与 `dist_api`（预检匿名；发布写 token）；两次预检（`preflight` 与 `publish` 内重复检查）都用 `client_api` 查 Client 环境，发行 App token 不用于 Client API。测试修正路由并断言 Client 环境请求只携带 Client token、发行仓库不收到 Client token。
- **P1-3 Actions 产物重定向**：`UrllibTransport` 按 URL 类型选择 opener：`actions/artifacts/` 使用 `ClientArtifactRedirect` 策略（`_ArtifactRedirect` 默认委托 `native_package_workflow.ClientArtifactRedirect`，仅 `pipelines.actions.githubusercontent.com` 与 `productionresultssa[0-9]{1,3}.blob.core.windows.net`）；`releases/assets/` 使用 `_ReleaseAssetRedirect`（仅 `objects.githubusercontent.com`、`release-assets.githubusercontent.com`、`github-releases.githubusercontent.com`）；其他请求 `_RefuseRedirect`。所有重定向都丢弃 Authorization。测试包括生产策略允许/拒绝主机、按 URL 选策略，以及本地 `ThreadingHTTPServer` 模拟真实 urllib 302 确认重定向目标不收到 Authorization。
- **P1-4 资产字节回读 Accept**：`ApiClient` 支持显式 `Accept`；`download_hash` 默认 `application/octet-stream`，元数据/JSON 请求保持 `application/vnd.github+json`，Actions 产物 ZIP 下载维持原 JSON Accept。fake API 按 Accept 返回资产元数据或二进制；测试覆盖 200 直接返回、302 到 `objects.githubusercontent.com` 与 `release-assets.githubusercontent.com` 两种重定向，初始请求带 `Accept: application/octet-stream` 与写 token，重定向记录不含 Authorization。
- **P2-5 安装范围**：`release-publish.yml` 写 token 仅请求 `repositories: intcad-releases` + `permission-contents: write`（移除 `permission-administration`）；另增 `create-github-app-token`（同 SHA，`client-id` + `secrets.RELEASE_APP_PRIVATE_KEY`，`owner: intgral-ai`，不限定 repositories，仅 `permission-metadata: read`）步骤 `id: installation`；该 token 仅注入 `publish` 步骤 env，Python 只在 `_verify_installation` 分页 `GET installation/repositories?per_page=100&page=N` 使用后丢弃，要求结果恰为 `[intgral-ai/intcad-releases]`。测试覆盖写/安装/Client 三类 token 的接口隔离、101 仓库分页拒绝与多仓库安装拒绝。
- **P2-6 latest 缺失**：`_latest_release` 要求存在且严格旧于待发布版本；`releases/latest` 404 即拒绝；新增 preflight 与 publish 的缺失 latest 拒绝测试。
- **P2-7 草稿创建不确定结果**：`ApiClient.create_draft_once` 对 `POST /releases` 只发送一次，不自动重试；超时/无响应/5xx 归为不确定并调用 `_reconcile_uncertain_draft`，按 tag 与 name 列出草稿，要求恰有一个草稿的 body 精确等于本次运行唯一标记（`marked_draft_body` 在 notes 后追加 `<!-- intcad-release-publish run=<run_id> workflow=<workflow_sha> -->` 行），才记录 `draft.json` 并继续/清理；0 个、多个或无法证明归属的草稿均抛出 `DraftCreateRefused` 点名并停止，不写 `draft.json`、不删除任何草稿。正常创建与发布前 PATCH 将 body 恢复为原始 notes（`PATCH` JSON 增加 `body`），最终 release/readback body 精确等于 notes。测试覆盖服务端已创建但客户端超时、未创建、多匹配草稿、单个不可证明草稿；并断言 POST 请求恰一次、失败时无 DELETE。
- **P3-8 版本比较**：按 `update.rs` + semver 1.0.28 语义重写：核心 major/minor/patch 限制 u64；prerelease 数值按长度/字典序比较且不转大整数；build metadata 参与 `Version` Ord（数字前导零按 semver crate 规则比较），`comparable` 清空 current 的 build 并将 nightly prerelease 映射为空；`is_newer` 要求 latest 为稳定版且按上述 Ord 大于 comparable(current)。更新说明与边界测试（u64 超限、build metadata、超长数字 prerelease、build 标识符排序）。
- **P3-9**：删除 `test_release_publish.py` 行尾空白；按范围执行 `git diff --check 7d5df978..HEAD` 通过（见下）。

## 第 1 轮红（实现前）

环境同前（Jammy 只读离线容器，清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、全部 `SCCACHE_*`）。在实现前运行新增/更新测试：

- `python3 -B -m unittest discover -s .github/release-drafts -p test_release_publish.py -v`：FAIL — `Ran 50 tests`, `FAILED (failures=12, errors=15, skipped=1)`（缺新 API/路由/重定向/标记/版本边界行为）。
- `python3 -B -m unittest discover -s .github/scripts -p test_release_publish_jobs.py -v`：FAIL — `Ran 14 tests`, `FAILED (failures=4)`（预检 App key/白名单/token 作用域未更新）。
- `python3 -B -m unittest discover -s .github/scripts -p test_desktop_release_caller.py`：FAIL — `Ran 37 tests`, `FAILED (failures=2)`（预检仍含 App token/私钥）。
- `python3 -B -m unittest discover -s .github/scripts -p test_release_control_workflows.py`：FAIL — `Ran 46 tests`, `FAILED (failures=1, errors=1)`（旧白名单允许 `publish_preflight` 读取 `RELEASE_APP_PRIVATE_KEY`）。
- 日志：`/tmp/opencode/t11a-r1-red-focused.log`。

## 第 1 轮绿（提交树 `acf30b53`）

- 聚焦：`test_release_publish.py -v` — `Ran 50 tests`, `OK (skipped=1)`；`test_release_publish_jobs.py` — `Ran 14 tests`, `OK`；`test_desktop_release_caller.py` — `Ran 37 tests`, `OK`；`test_release_control_workflows.py` — `Ran 46 tests`, `OK`；`test_desktop_build_native.py` — `Ran 37 tests`, `OK`；日志 `/tmp/opencode/t11a-r1-green-focused-final.log`。
- Jammy release-drafts 全套：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` — PASS `Ran 1006 tests`, `OK (skipped=18)`；日志 `/tmp/opencode/t11a-r1-jammy-release1.log`。
- Jammy scripts 全套（哈希锁定 SDK，`INTCAD_REQUIRE_PINNED_SDK=1`）：PASS `Ran 623 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t11a-r1-jammy-scripts1.log`。
- protected caller lint：`SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` — PASS exit 0，`Ran 37 tests`, `OK`，仅已知 actionlint 1.7.12 `queue` 诊断；日志 `/tmp/opencode/t11a-r1-lint1.log`。对 `.github/workflows/release-publish.yml` 单独运行 actionlint + shellcheck，exit 0。
- `git diff --check 7d5df978..HEAD`（提交后）：PASS — exit 0。

## 第 1 轮局限与说明

- 真实锁定 minisign 0.12 仍不可用，真实签名测试继续按 `real_tools.missing` 跳过；其余签名格式/流程为纯 Python 与假程序覆盖。
- P1-3/P1-4 的重定向契约测试使用本地 loopback HTTP 服务器（真实 urllib 302）及 fake API；未连接真实 GitHub 或签名下载 URL。
- `publish_preflight` 无法读取需 admin read 的 immutable releases 设置，按裁定固定记录 `unknown` 并告警，由 owner 确认关闭；不再请求 `administration: read`。
- 不确定创建草稿的归属证明通过在 `PATCH draft:false` 时同时把 body 恢复为原始 notes 实现；最终发布 release 的名字与正文与暂存 notes 完全一致，运行标记仅存在于草稿阶段与私有 `draft.json` 对账逻辑中。
