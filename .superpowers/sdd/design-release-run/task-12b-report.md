# Task 12b 报告 — `verify-release-secrets.yml` 中的草稿预演

**状态：** DONE（本地实现、测试先行、具名提交完成；未运行任何工作流，未委派、未推送、未创建 PR、未访问云端、未读取任何真实 secret，未启用正式打包或发布；12a 复审未做，由他人负责）。
**分支：** `release/rehearsal`（工作区 `/home/hyjing/Code/intgral/.worktrees/client-204-t12-rehearsal`）
**基线：** `f9ade2e261dd7a7cfadb849ae9c9be7727fa4831`（`origin/main`，PR #284 的 squash merge；树等于 `19822c39`）
**最终 HEAD：** `302889127beaa5c3be1511acadd3ae808d371925`
**本地提交（`origin/main..HEAD` 中本任务相关）：**
- `440f921d` `Require complete cold timings for every job of the rehearsal lane`（历史重写：移除 `.pyc` blob）
- `34c4ab87` `Give an over-cap releases listing its own fixed category`（重写父提交）
- `444528aa` `Require the admitted rehearsal purpose where a rehearsal enables packaging`（历史重写：移除 `.pyc` blob）
- `8de32a67` `Ignore Python bytecode caches`（原 `5781b9f0` 重写并改写说明，仅修改 `.gitignore`）
- `4a66a0ba` `Keep release input fixture artifacts from expiring`（原 `11ae29bf` 重写）
- `83391c15` `Add manual draft rehearsal to release secret verification`（原 `03ff88ee` 重写）
- `30288912` `Authenticate the draft rehearsal preflight with the write token`（独立复审 B-1 修复）

## 一、rebase 与 `.pyc` 清理

- 先执行 `git fetch origin`；随后 `git rebase --onto origin/main 19822c39 release/rehearsal` 无冲突应用 9 个提交，新提交为 `5195041d..97ef5379`。
- rebase 后 `git diff 5735ad75 97ef5379` 为空（树完全相等），确认后再继续。
- `8de32a67`（原 `5781b9f0` 历史重写后）：移除曾在 `440f921d`/`444528aa` 引入的两个 `.pyc` blob，分支历史中已无任何 `.pyc`；该提交仅剩 `.gitignore` 的 `__pycache__/` 与 `*.pyc` 两行（说明改为 `Ignore Python bytecode caches`）。`git ls-files | grep -c pyc` 为 0。

## 二、`verify-release-secrets.yml`

- `workflow_dispatch` 新增显式 `rehearsal` 布尔输入（默认 `false`）；并发组改为 `intcad-releases-publish`、`cancel-in-progress: false`。原有 `verify` 作业门禁（仓库、`refs/heads/main`、`ref_protected`、actor `61653609`、attempt 1）、`environment: release-signing`、`timeout-minutes: 10` 保持不变。
- 作业 `runs-on` 从 `ubuntu-24.04` 改为 `ubuntu-22.04`，与工具锁中 `minisign 0.12` 的 measured runner 及发布作业一致。
- 新增只读作业权限 `actions: read`、`contents: read`（顶层仍为 `permissions: {}`），供草稿预演用 `github.token` 检查 Client 的 `release-signing` 分支策略；无写权限。
- 新增步骤 1：以 `github.workflow_sha` 检出 `control`（`persist-credentials: false`）。作业 env 保留 `TRUSTED_RELEASE_KEY` 常量，并新增 `INTCAD_RELEASE_PUBLISH_CONTROL`。
- 原 apt 安装 `minisign` 的两个 shell 步骤删除；探针改为 `release_publish.py probe`：从工具锁取得锁定 `minisign 0.12` 并对控制常量验签，保留原 trusted comment `Intcad probe-<run_id>` 与原 PASS 文案。
- 发布者 App 的两个 `create-github-app-token` 步骤都改用 `client-id: ${{ vars.RELEASE_APP_CLIENT_ID }}`，删除 `app-id`；默认只读 token（`id: app`, `permission-contents: read`）与原有“确认 token 只到达 `intcad-releases`”步骤保留且默认路径行为不变。
- 仅当 `inputs.rehearsal == true` 时：创建 `permission-contents: write` 的 App token（`id: write`），再运行 `release_publish.py draft-rehearsal`（显式 env：`INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN`、`INTCAD_RELEASE_PUBLISH_WRITE_TOKEN`、`INTCAD_RELEASE_DRAFT_REHEARSAL`、两个 minisign secret）。另加 `if: (failure() || cancelled()) && inputs.rehearsal == true` 的 `draft-cleanup` 步骤，失败/取消时按本作业记录的 draft ID 与 tag 清理。
- 所有 `run:` 均为固定 Python/现有 shell 命令，无 `{{ }}` 插值；工作流不含 `release_publish.py publish` 调用、不含 `PATCH`、不含 `draft:false` 字面量，不调用 `release-publish.yml`。

## 三、`release_publish.py` 复用与新增

- 新增 `_verify_context()` / `_draft_rehearsal_context()`：要求精确 `verify-release-secrets.yml@refs/heads/main`、`workflow_dispatch`、受保护 `main`、正确仓库/仓库 ID/actor/attempt 1，草稿路径还要求 `INTCAD_RELEASE_DRAFT_REHEARSAL == "true"`（严格字符串）。
- `validate_signature` 扩展可选 `trusted_comment`（与 `version` 互斥）；`_sign_file` 从 `_sign_sums` 抽出并校验 trusted comment，既有发布签名仍传 `Intcad v<version>`。`_verify_signature_files` 同样支持 rehearsal comment。
- 预演预检 `_run_draft_rehearsal_preflight` 复用 `_check_repository`、`_check_branch_policy`、`_tag_exists`、`_latest_release`、`_list_releases`（发布用 write-token client `api` 读取，含 drafts，与发布 `publish` 路径一致）及新抽出的 `_preflight_release_listing`/`_refuse_stale_drafts`；与发布预检一样拒绝任何既有 draft（`StaleDraftRefused` 带 id/tag），拒绝已有 `rehearsal-<run_id>` tag/发布、缺少 `releases/latest`，并记录 `release_listing_pages` / `response_bytes` / `page_size=100` / `response_limit=4 MiB`。
  - 预检与发布共享所有分页/4 MiB 上限/固定错误类别逻辑；不要求也不虚构版本号。
- `draft_rehearsal_from_environment`：
  - 固定小资产集（3 个）：`rehearsal.txt`（含 run id 与 workflow sha）、`SHA256SUMS.txt`（1 条校验和，用 `release_stage._build_checksum_list(..., expected_count=1)` 生成）、`SHA256SUMS.txt.minisig`。
  - 使用锁定 `minisign` 签名，trusted comment 精确为 `Intcad rehearsal-<run_id>`；本地验签后再创建 draft。
  - 通过 `api.create_draft_once` 创建 tag 与 name 均为 `rehearsal-<run_id>` 的 draft（`target_commitish: main`、`draft: true`、`prerelease: false`），body 使用现有 `marked_draft_body` 标记归属；创建不确定时复用 `_reconcile_uncertain_draft` 对账；创建后立即写入私有状态 `rehearsal-draft.json`（kind `intcad-client-release-draft-rehearsal`，绑定 run id/attempt/workflow sha/tag）。
  - 上传后读取 release 与 assets 元数据，逐个按 ID 回读字节，二次校验签名；全部失败路径在 `finally` 中按 draft ID/tag 删除。
  - 删除复用 `_delete_rehearsal_draft`：按 release ID 删除 draft（要求仍是 draft 且 id/tag 匹配），GET 确认 404；若 tag ref 存在则 `DELETE git/refs/tags/rehearsal-<run_id>` 后 GET 确认 404（若服务端未创建 tag，GET 404 即确认不存在）。**全程不发送任何 PATCH，更不会发送 `draft:false`。**
- `draft_rehearsal_cleanup_from_environment`：失败/取消清理路径，复用同样的显式输入/受保护上下文、私有状态校验和 `_delete_rehearsal_draft`；无工作目录/无状态/无 token 时先返回 no-op。
- `probe_from_environment`：复用 `_minisign_program`、`_sign_file`、`validate_signature`、`_run_minisign -V`；临时文件私有 0600，不访问网络 API。
- 路由白名单只新增 `GET repos/intcad-releases/git/ref/tags/rehearsal-<id>` 与 `DELETE repos/intcad-releases/git/refs/tags/rehearsal-<id>`（严格正整数）。
- CLI 新增 `probe` / `draft-rehearsal` / `draft-cleanup` 三个阶段与固定错误类别 `PROBE_REFUSED`/`PROBE_FAILED`、`DRAFT_REHEARSAL_REFUSED`/`DRAFT_REHEARSAL_FAILED`、`DRAFT_REHEARSAL_CLEANUP_REFUSED`/`DRAFT_REHEARSAL_CLEANUP_FAILED` 及固定 PASS 文案；`StaleDraftRefused`、`DraftCreateRefused`、`ReleaseListingOverCap` 保持既有处理。
- `_take_sensitive` 在读取控制 Git blob、工具锁与调用 minisign 前移除所有 token/secret；minisign 子进程只接收固定最小环境（`PATH`/`LC_ALL`/`HOME`/`TMPDIR`）。

## 四、`release_workflow_rules` 守卫扩展

- `SECRET_WORKFLOWS` 加入 `workflows/verify-release-secrets.yml`，并在 `SECRET_READ_ALLOWED` 精确允许 `verify` 作业读取 `secrets.MINISIGN_SECRET_KEY`、`secrets.MINISIGN_PASSWORD`、`secrets.RELEASE_APP_PRIVATE_KEY`；其他 secret（含旧 `RELEASE_APP_ID`）均未列入，`secrets[...]`/`toJSON(secrets)` 仍被拒。
- 未放宽 `SIGNING_JOBS`、`SIGNING_CALLERS`、`CACHE_JOBS`、环境或退役审批名规则；`verify` 仍是两个允许的 `release-signing` 引用之一。

## 五、测试先红后绿证据

先新增测试后实现（未保存红灯日志文件，以下为当时命令的终端结果）：
- `python3 -B -m unittest discover -s .github/release-drafts -p 'test_release_verify_secrets.py'` → 红：`FAILED (errors=71)`（缺少 `probe_from_environment` / `draft_rehearsal_from_environment` / `draft_rehearsal_cleanup_from_environment`、固定类别常量、`trusted_comment` 参数与新 CLI 阶段）。
- `python3 -B -m unittest discover -s .github/scripts -p 'test_release_publish_jobs.py'` → 红：`Ran 21 tests ... FAILED (failures=7, errors=1)`（旧工作流缺输入、并发组、权限、锁定 minisign 步骤、client-id token、预演/清理步骤与无 publish 静态断言）。
- `python3 -B -m unittest discover -s .github/scripts -p 'test_release_control_workflows.py'` → 红：`Ran 46 tests ... FAILED (failures=1)`（`verify-release-secrets.yml` 尚未进入 `SECRET_WORKFLOWS` 且 secret 未分类）。

实现后新增测试覆盖：
- 探针正例/假 minisign 模式（bad_comment/bad_keyid/bad_length/verify_fail/sign_fail）/上下文逐字段拒绝/控制常量与签名不符。
- 草稿预演正例（3 资产上传、元数据+字节回读、二次验签、draft+tag 删除确认、匿名预检读取、client token 分支策略、write token 上传/删除、无 PATCH、无 `draft:false`、trusted comment 非 `Intcad v`、环境秘密清除、无残留 key 文件）；服务端未创建 tag 时不发 tag DELETE 且确认不存在；预检拒绝 stale draft/仓库/分支策略/已有 tag/缺 latest；draft 创建超时对账；上传/回读失败仍删除 draft+tag；本地签名/验签失败不创建 draft；显式输入与上下文字段/缺失 token 逐项拒绝；路由白名单正负例；源码静态断言 rehearsal/probe 路径无 publish/prepare/sign 调用、无 PATCH、无 `draft: False`。
- 清理正例/无状态 no-op/缺 token/foreign state/已发布 release 拒绝/删除无效确认失败；CLI 三阶段 PASS/固定拒绝与异常类别、不回显 secret。
- 工作流静态：输入默认 false、手动触发、并发组、门禁真值/负例、受保护环境、只读权限、唯一 checkout、无 apt、锁定 minisign probe 命令与环境、两个 App token 均 `client-id` 且无 `app-id`/`RELEASE_APP_ID`、默认读/条件写权限、显式输入门禁、失败清理条件、固定 Python 命令且 rehearsal 路径无 publish 调用、无 `${{ }}` run 插值、secret 次数。
- `test_release_publish_jobs.py` 的 `RepositoryRuleTests` 增加 verify workflow secret 精确集合与 `RELEASE_APP_ID` 缺失检查；`test_release_control_workflows.py` 同步期望。

## 六、验证命令与结果（提交树 `30288912`，本机 Linux，UTC 2026-12-18 / CST 2026-12-17）

| 检查 | 命令 | 结果 |
|---|---|---|
| Jammy 只读离线容器 release-drafts 全套 | `docker run --rm --network none --read-only --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — exit 0，`Ran 1131 tests in 91.861s`, `OK (skipped=18)`；日志 `.superpowers/sdd/design-release-run/logs-t12b/jammy-release.log` |
| Jammy 哈希锁定 SDK scripts 全套（`INTCAD_REQUIRE_PINNED_SDK=1`） | `docker run --rm --network none --read-only --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work --entrypoint /bin/sh intcad-t1-jammy-venv:local -ec 'python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links .superpowers/sdd/design-release-run/wheels -r .github/scripts/cache-copy-requirements.txt && INTCAD_REQUIRE_PINNED_SDK=1 exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p "test_*.py"'` | PASS — exit 0，`Ran 665 tests in 23.912s`, `OK (skipped=4)`；日志 `logs-t12b/jammy-scripts.log` |
| 受保护 caller lint | `direnv exec /home/hyjing/Code/intgral env SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | PASS — exit 0，`Ran 37 tests`, `OK`，仅接受已知 actionlint 1.7.12 `queue` 诊断；日志 `logs-t12b/lint.log` |
| 新工作流 actionlint 附加检查 | `direnv exec /home/hyjing/Code/intgral actionlint -shellcheck /nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck .github/workflows/verify-release-secrets.yml` | PASS — exit 0，无诊断；日志 `logs-t12b/actionlint-verify.log` |
| 差异检查 | `git diff --check origin/main...HEAD` | PASS — exit 0，无输出 |
| 策略开关 | `git show HEAD:.github/release-drafts/linux_tarball_policy.json` | `schemaVersion: 2`, `enabled: false`，未改 |
| 已跟踪编译文件 | `git ls-files \| grep -c pyc` | 0 |

测试数：release-drafts 1107 → 1131（+24），scripts 658 → 665（+7）；caller lint 仍 37。

## 七、偏离与说明

1. **测试夹具时间炸弹修复（独立提交 `11ae29bf`）。** 运行全套时（UTC 2026-12-18 02:00）发现 3 个既有测试因 `test_package_inputs.EXPIRES = "2026-12-20T12:00:00Z"` 与真实时钟只剩约 58h < 72h 门槛而失败（不在 12b 改动范围；`test_package_inputs_workflow` 的 3 个 `main()` prepare 测试）。将夹具默认过期时间改为其他 release-drafts 夹具已采用的 `2099-01-01T00:00:00Z`，不改变任何产品代码或界限测试（显式 2026 过期样本保留）。这是唯一超出 12b 的源码改动。
2. **runner 24.04 → 22.04。** 锁定 `minisign` 工具锁条目的 `runner` 为 `ubuntu-22.04`（`_minisign_program` 校验该字段），故将 `verify` 作业 runner 对齐为 `ubuntu-22.04`，与 `release-publish.yml` 一致。
3. **新增只读作业权限。** 草稿预演执行发布预检的 Client `release-signing` 分支策略读取，需要 `github.token` 具有仓库读权限；在顶层 `permissions: {}` 不变的前提下，为 `verify` 作业增加 `actions: read`、`contents: read`。默认探针路径不使用 `github.token`，行为不变。
4. **失败清理步骤。** 除 brief 要求的“结束前删除 draft 与 tag 并确认”外，增加了 `if: (failure() || cancelled()) && inputs.rehearsal == true` 的 `draft-cleanup` 步骤，并在 Python 函数 `finally` 中先尝试清理，避免失败/取消留下 stale draft 阻塞后续发布；默认（非预演）路径不执行任何预演阶段。
5. **draft 名称字段。** brief 指定 tag 为 `rehearsal-<run_id>`；本实现把 GitHub release 的 `name` 也设为 `rehearsal-<run_id>`（同时满足任务说明“named `rehearsal-<run_id>`”），并只用 `Intcad rehearsal-<run_id>` 作为签名 trusted comment。
6. **预检范围。** 草稿预演无版本号，因此执行公共预检（仓库 public/main、分支策略、无 stale draft、无既有 rehearsal tag/发布、latest 存在、releases 列表页大小/4 MiB/分页上限实测记录），不执行发布版本专属的 `v<version>`/最新版本比较；所有分页与上限检查复用同一实现。

## 八、范围与限制

1. 全部为离线 fake API / 合成夹具 / fake minisign；未实际运行任何 GitHub Actions 工作流，未访问真实 GitHub API，未读取真实 secret，未用真实 App/`client-id` 换 token，未测试真实 draft 创建/tag 删除/预检，也未在 ubuntu-22.04 上下载并运行真实锁定 `minisign`（Jammy 套件中真实 minisign 测试按既有条件跳过）。这些只能由合并后的托管运行证明。
2. owner 运行前需完成设计 §10 动作：合并本分支到受保护 `main`；添加仓库变量 `RELEASE_APP_CLIENT_ID`（同时保留 secret `RELEASE_APP_PRIVATE_KEY`、`MINISIGN_SECRET_KEY`、`MINISIGN_PASSWORD`）。之后 `RELEASE_APP_ID` 可删除；确认 `PLATFORM_EVIDENCE_TOKEN` 存在（12a 预演使用）。
3. 未启用或修改打包策略 `.github/release-drafts/linux_tarball_policy.json`（仍 `enabled: false`）；未实现 T13；未执行 12a 复审。

## 九、owner 合并后在 1 月配额重置后运行步骤

先确认在受保护 `main` 上，且仓库变量 `RELEASE_APP_CLIENT_ID` 已设置（并完成设计 §10 的其他 owner 动作）：

```sh
# 三条单平台预演（先前已确认 12a 报告；成本 linux ~200、msi ~320、dmg ~1220 Linux-equivalent 分钟）
gh workflow run desktop-rehearsal.yml --ref main -f lane=linux
gh workflow run desktop-rehearsal.yml --ref main -f lane=msi
gh workflow run desktop-rehearsal.yml --ref main -f lane=dmg

# 12b 草稿预演（verify-release-secrets.yml；显式 rehearsal=true）
gh workflow run verify-release-secrets.yml --ref main -f rehearsal=true
```

说明：不带 `-f rehearsal=true` 的 `gh workflow run verify-release-secrets.yml --ref main` 仅运行默认的锁定 minisign 探针与只读 App token 检查；预演运行应在日志中看到 `Intcad rehearsal-<run_id>` 签名、draft 标记 `draft: true` 且以 `PASS: draft rehearsal created, verified and deleted.` 结束。运行后确认 `intcad-releases` 中不存在 tag 或 release `rehearsal-<run_id>`，且原有发布的 release/tag 未变化。若预演失败，清理步骤会尝试删除；若仍残留，`draft:false` 永远不会被发送，可用日志中的 draft id/tag 手动清理后重跑。

## 十、独立复审修复（B-1 与 A-1）

**状态：** DONE（本地历史重写 + B-1 测试先行修复完成；未推送、未创建 PR、未运行任何工作流、未委派）。**新 HEAD：** `302889127beaa5c3be1511acadd3ae808d371925`。

### A-1 历史重写（先于 B-1 提交完成）

- 重写前 `03ff88ee^{tree}` = `8b9cc8a5e90f96ef1ee1358151bc53c6489d925f`。
- 执行 `git filter-branch --index-filter 'git rm -q --cached --ignore-unmatch .github/scripts/__pycache__/client_cache_pilot_policy.cpython-314.pyc .github/scripts/__pycache__/release_workflow_rules.cpython-314.pyc' origin/main..HEAD`，删除 `refs/original/refs/heads/release/rehearsal`；原 `5781b9f0` 重写为 `8de32a67` 并改说明为 `Ignore Python bytecode caches`（仅 `.gitignore` 两行）；其余后续提交依次重写为 `4a66a0ba`、`83391c15`。重写后且 B-1 之前 `83391c15^{tree}` 仍为 `8b9cc8a5e90f96ef1ee1358151bc53c6489d925f`（树完全相同）。
- 零 `.pyc` 历史证明：`git log --all --format=%H origin/main..HEAD | while read c; do git ls-tree -r --name-only $c | grep -c '\.pyc$'; done` 输出全部为 `0`（`sort | uniq -c` 为 `2302 0`）；`git rev-list origin/main..HEAD` 逐提交范围同样 0 个 `.pyc` 路径。最终 HEAD 树为 `95a62d94224858e3ca444a400b24807d1c49386e`（含 B-1 内容）。

### B-1 草稿预检使用 write token（提交 `30288912`）

- 测试先行：`test_release_publish.FakeGitHub` 的 releases 列表现在对无 `Authorization` 的匿名调用过滤掉 `draft: true` 的条目（模拟真实 GitHub 只向有 push 权限者列出 draft）；`test_release_verify_secrets.py` 断言预演预检的发行版读取（含 drafts-included 列表）携带 `Bearer WRITE_TOKEN`，并断言 rehearsal stale-draft 错误名称。
- RED（修复前，日志 `logs-t12b/b1-red.log`）：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_release_verify_secrets.py'` → `Ran 24 tests ... FAILED (failures=3)`：
  - `test_preflight_refuses_stale_draft_before_any_creation`: `StaleDraftRefused not raised`（匿名列表看不到 draft，错误没有触发）；
  - `test_creates_reads_back_verifies_and_deletes_draft_and_tag`: 预检发行版读取的 Authorization 断言失败；
  - `test_without_server_created_tag_confirms_absent_tag_without_delete`: tag 预检读取 Authorization 为 `None` 而非 write token。
- 修复：`draft_rehearsal_from_environment` 删除匿名 `dist_api`，把 write-token client `api` 传给 `_run_draft_rehearsal_preflight(api, client_api, run_id)`，与发布 `publish_from_environment` 的 `_run_preflight(api, client_api, ..., include_drafts=True)` 完全镜像；Client 分支策略仍使用 `github.token` client。GREEN（日志 `logs-t12b/b1-green.log`）：同命令 `Ran 24 tests ... OK`。
- 发布路径回归：`test_release_publish.py` 在 fake 改成隐藏匿名 draft 后仍 `Ran 50 tests ... OK (skipped=1)`；没有任何发布路径测试依赖匿名 draft 可见性，因此无需改动发布测试（仅 fake 本身更新）。
- 文案修复：`_refuse_stale_drafts` 增加 `operation="Release publication"` 默认参数；草稿预演传 `operation="Draft rehearsal"`，输出 `Draft rehearsal refused: stale draft release <id> (tag <tag>) exists.`，发布默认文案保持不变。
- 注释修复：`.github/workflows/desktop-rehearsal.yml` 的 `id-token: write` 注释改为说明该声明只为满足 GitHub 对调用的 `desktop-build.yml` 缓存作业权限检查及其 Client cache role OIDC 请求；预演中缓存作业全部跳过、构建全冷、调用方本身没有请求 OIDC token 的步骤。未改动任何 `if:` 门禁语义。

### 复审修复后的全套验证（HEAD `30288912`，本机 Linux，UTC 2026-12-18）

| 检查 | 命令 | 结果 |
|---|---|---|
| Jammy 只读离线容器 release-drafts 全套 | 同第六节命令 | PASS — exit 0，`Ran 1131 tests in 91.861s`, `OK (skipped=18)`；日志 `logs-t12b/jammy-release.log` |
| Jammy 哈希锁定 SDK scripts 全套 | 同第六节命令 | PASS — exit 0，`Ran 665 tests in 23.912s`, `OK (skipped=4)`；日志 `logs-t12b/jammy-scripts.log` |
| 受保护 caller lint | 同第六节命令 | PASS — exit 0，`Ran 37 tests`, `OK`，仅已知 `queue` 诊断；日志 `logs-t12b/lint.log` |
| 工作流 actionlint | `direnv exec /home/hyjing/Code/intgral actionlint -shellcheck /nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck .github/workflows/verify-release-secrets.yml` | PASS — exit 0，无诊断；日志 `logs-t12b/actionlint-verify.log` |
| 差异检查 | `git diff --check origin/main...HEAD` | PASS — exit 0，无输出 |
| 零 `.pyc` 历史 | A-1 上述命令 | 全部 `0` |
