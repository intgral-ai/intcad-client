# 交接：v0.1.4 准备中发现的 Work Items 问题

来自：v0.1.4 发布准备（会话日期 2026-12-12）
交给：Work Items 负责团队（#101 `feat/work-items-91`、#145 `feat/work-items-desktop-actions`、`feat/work-items-agent-first`）

以下问题是把各分支在本地组合预演时发现的，代码归你们负责。我们没有改动你们的分支和工作树。证据都基于这些提交：

- #101 `76ad7a912df28d42ea032ca170ccb263d8e332c0`
- #145 `298e46a8f10f5c95c3e0093bd4f279854cb7f7c1`
- 助手分支 `f405cce1fc6a304461d8a8b8b4b70b10813bb80f`（后来你们更新到了 `f35365dba1e238584957dc056154d3ae4cff0a2b`，已纳入）

本地联合快照只在发布准备的机器上，不会推送；你们拿不到它的提交。最终版本是 `512081ffccbe39c321294bef8fa2e005ad6cac6a`（tree `078b2ec9249e5c88505b6a99671988241e3bbc93`），包含 #101、#145、助手分支 `f35365d` 和 #173、#175、#181、#176、#177。需要用到的改动都放在同目录的 `handoff-attachments/` 里，见第四节。代码路径都相对于 `desktop/`。

## 零、建议的合并顺序（每一步都需要单独批准）

1. #175 合入 `develop`。如果用 squash 合并，先把 #181 rebase 到新的 `develop` 上。
2. #181 改为指向 `develop`；等 Windows 验收通过后再合。
3. `develop` 同步进 #101。
4. #173 合入 #101。**必须同时准备好后续分支的适配**（见第四节附件 1），否则 #145 和助手分支下次同步时会编译失败。
5. #145 同步 #101 后，rebase #176 和 #177。它们改的是 `SOURCES.tsv` 的相邻两行（`298e46a` 上的第 1239、1240 行），后合的那个会有文本冲突，解决后用附件 5 核对全部行。
6. 助手分支合入时：
   - 补上 `trailers` 一行（附件 2）；
   - **不要接受 Git 自动选出的合并基**。助手分支和 #145 只共享很早的 `db460fd`，自动合并会把约 1370 行测试重复插进 `work_items_git.rs`，并在 `panel_goal.rs` 重复一个测试，导致编译失败。参考附件 3 的解法。

   每次同步后都要重跑 `assistant_ticket_writes_tests` 里的 `every_listed_read_passes_a_signed_out_chat_turn`。

## 一、需要你们修的问题

### 1. #145 与助手分支合并后，Project 库测试编译不过

- **原因**：助手分支 `326c21a`（"Validate attributed messages and require an agent's expected revision"）给 `work_items::panel_goal::Request` 加了 `trailers: String` 字段（`crates/project/src/work_items/panel_goal.rs:106`）。#145 的 `4188876`（"Test the goal review budget at Windows spawn cost"）新增的测试 `goal_review_budget_covers_windows_command_startup_and_reports_history`（约 `panel_goal.rs:1570`）构造 `Request` 时没有这个字段。
- **影响**：两个分支各自都能编译，合在一起后 `intcad-project` 的库测试编译失败。
- **建议修法**：合并时在该测试里补上 `trailers: Actor::human("alice").unwrap().trailers()`，与 `panel_definition.rs` 中同类测试写法一致。`review()` 只会克隆这个字段，不影响断言。本地快照的提交 `3c4c836` 就是这一行改动，可以参考。
- **验收**：合并后执行 `cargo test --locked -p intcad-project --features test-support --lib` 能编译并通过。

### 2. 助手分支的 Project 集成测试必须加 `--features test-support` 才能编译

- **原因**：在 `f405cce` 中，`tests/work_items_closure.rs` 使用 `set_test_before_delivery_publication`，`tests/work_items_commands.rs` 使用 `git_spawn_count` 和 `reset_git_spawn_count`。这些函数只在 `#[cfg(any(test, feature = "test-support"))]` 下编译（`git.rs:1330`、`deliver.rs:1131`，导出处 `work_items/mod.rs:43`）。但 `crates/project/Cargo.toml` 没有 `[[test]] required-features`，也没有在 dev-dependency 里启用该特性。
- **影响**：普通的 `cargo test --locked -p intcad-project` 编译失败（E0425/E0432），不加特性的人或 CI 会以为整个测试套件坏了。
- **建议修法**（二选一）：
  - 给这两个测试目标加 `[[test]] name = "..." required-features = ["test-support"]`；
  - 用 dev-dependency 自引用开启该特性。
- **验收**：不加特性时 `cargo test --locked -p intcad-project` 能编译。加特性时，在联合快照上是 627 通过、26 忽略。
- **状态（2026-12-13）**：你们已在 `feat/work-items-agent-first` 的 `8079f90` 给这两个测试加了 `#[cfg(feature = "test-support")]` 门控，`f35365d` 同时刷新了 7 行来源清单哈希。我们已把 `f35365d` 合入本地联合快照并确认：不加特性的 `cargo test --locked -p intcad-project` 现在能编译，622 通过、26 忽略；加特性时 627 通过、26 忽略。

### 3. 合并三个分支时，来源清单必须按实际字节刷新

- **现象**：直接三方合并 #101、#145 和助手分支，`desktop/SOURCES.tsv` 会冲突。如果只做文本合并，`tests/test_product_attribution.py` 会失败，例如 `apps/solidcraft-cli/src/main.rs` 的 `desktop_sha256` 已经过期。
- **建议修法**：合并时保留所有行的并集，再按合并后的文件逐行重算 SHA-256。文件内容改变的 `verbatim` 行改成 `derived`，不新增任何输入都没有的行。根目录的 `LICENSE-APACHE`、`LICENSE-MIT`、`NOTICE` 三行对应的是 `assets/render/notices/` 下的文件，哈希一致，不是缺失。
- **验收**：每行都与实际字节一致；`verify_vendor_notices.py --check`、`test_product_attribution.py`（14 项）、`.github/scripts` 合同测试（16 项）都通过。联合快照已验证这个做法：1319 行，全部一致。

### 4. 项目层先 `git init`，后检查 Git 版本（旧版 Git 会留下 `.git`）

- **位置**：`crates/project/src/work_items/store.rs`：
  - `apply_init` 先执行 `git init`（`store.rs:440-443`），之后 `Git::open`（`store.rs:456`）才检查 2.26 下限（`git.rs:90-95`，调用处 `git.rs:202`），而且只返回纯文本的 `GitError::Repository`；
  - 没有仓库的文件夹做预览时，根本不检查版本（`store.rs:319-320`）。
- **影响**：Git 低于 2.26 时，预览成功，确认后 `.git` 已经创建，随后才报错。
- **我们已做的部分**：草稿 PR #177（目标是你们的 #145 分支）让对话框在 `reload` 和 `confirm` 时先用 `git::version()` 比较 2.26，拒绝确认并给出升级指引。但其他调用 `apply_init` 的入口仍然会留下 `.git`。
- **建议修法**：
  - 在 `plan_init` 和 `apply_init` 里先做版本检查，再执行任何写入；
  - 返回类型化错误，例如 `StoreError::GitTooOld { found, required }`，这样 UI 不用解析字符串。
- **验收**：用一个报告 2.25.x 的 Git 包装脚本（参考 #177 测试里的 PATH 包装器）调用 `apply_init`，不会产生 `.git`，并返回类型化错误。

### 4b. 版本历史步骤里"不纳入基线"三行是写死的英文

- **位置**：`crates/project/src/work_items/store.rs:425-427`。`InitPlan` 的排除说明是固定英文字符串，UI 原样显示：
  - ".intcad/cache/ (local cache, never committed)"
  - "draft staging and recovery journals under .git/intcad-work-items/"
  - "Files not named in the baseline preview are excluded. Select additional project dependencies explicitly."
- **证据**：联合快照 `ca0f2b1` 的 Linux 真实窗口，中文界面下这三行仍是英文（本地证据 `c1-zh-applied2.png`，不公开）。
- **建议修法**：`InitPlan` 返回结构化的排除项，例如枚举加路径；UI 再按语言渲染。不要在 UI 层按英文字符串匹配来翻译。
- **验收**：中文界面下这三行显示为中文，英文界面不变。

### 4c. 来源清单的类型和数量与实际不符（#145 基线上就已存在）

- **现象**：在 `298e46a`，约 20 行 `verbatim` 的 `desktop_sha256` 已经和冻结来源 `70e6855` 不同。按 `SOURCES.md:248-255` 的定义，`verbatim` 指与 `70e6855` 逐字节一致，所以这些行应该是 `derived`。`SOURCES.md` 里"Byte-faithful 331 / Deliberate derived 19"的计数也已过时。
- **我们的做法**：#176 和 #177 只把自己有意修改的文件改成 `derived`，其余行不动，也没有改 `SOURCES.md`。
- **建议**：合并时统一核对所有 `verbatim` 行：把与来源不一致的改为 `derived` 并说明原因，再更新 `SOURCES.md` 的计数和清单。目前 `test_product_attribution.py` 只检查固定的几个文件，查不出这类问题，可以考虑加一项全量检查。

### 4d. 新建项目的拒绝原因没有类型化错误

- **现状**：`ProjectError` 只区分 `TargetExists` 和 `AlreadyInProject`；"文件夹在另一个项目里"、"在另一个 Git 仓库里"和名称错误都返回同一个 `Invalid { file: "project" }`。#177 只能在拒绝之后检查磁盘来选择说明文字。少数情况下（损坏的 `.git`、跨文件系统、符号链接）可能选错说明，原始原因仍在技术详情里。
- **建议**：为这几种拒绝增加类型化变体，UI 直接按类型选择说明。

## 二、需要你们补的功能缺口

### 5. 桌面端没有执行 Client 工单命令的路径（#154）

- **现状**：在 #145 和联合快照中，窗口的 `engine.execute` / `command` 路由（`crates/ui-egui/src/control.rs` 约 2616-2629 行）只会调用 Engine 注册表。`ticket.create` 和 `ticket.draft` 被显式挡住，其余 `ticket.*`、`goal.*`、`work_item.*` 都返回 "unknown command"。桌面端没有任何代码调用 `intcad_project::command::execute`（`crates/project/src/command/mod.rs:66`）。
- **相关**：草稿 PR #176（目标是你们的 #145 分支）在 `crates/ui-egui/src/execution_guard.rs` 的 `check_application` 里加了登录规则。助手（带 chat turn 的请求）未登录时，写工单、目标或 Work Items 一律返回 `AUTH_REQUIRED`，读不受限。这条规则是用户在 2026-12-12 批准的。它和 `save_job::panel_write_allowed` 共用 `save_job::signed_in_writer`。目前只能验证到"守卫的判断"这一步。
- **请在实现 #154 路径时**：
  - 新路径必须经过 `execution_guard::admit` / `check_application`，不能绕开；
  - 补一个端到端测试：未登录的助手写请求被拒，项目里的工单文件不变；已登录时能写入。可以基于 #176 的 `apps/solidcraft/src/assistant_ticket_writes_tests.rs`。
  - 新增命令时，要在 `RECORD_READS` 里登记哪些是只读的。没登记的 `ticket.*`、`goal.*`、`work_item.*` 一律按写处理。`CommandSpec` 目前没有只读标记；如果加一个，守卫就不需要手工维护名单。

## 三、需要你们审查的 PR（目标是你们的分支）

- **#173 → `feat/work-items-91`**（#165，只改测试）：让 Work Items 测试持有临时目录直到最后使用，成功或 panic 都会清理。合到 #145 和助手分支时，`action.rs`、`work_items_commands.rs`、`work_items_git.rs`、`SOURCES.tsv` 会冲突，另外还有约 20 处新的 `.keep()` 需要改成持有守卫。可参考的解法见第四节附件 1（适配）和附件 4（合并冲突解法），已经过独立审查。
- **#176 → `feat/work-items-desktop-actions`**：Tickets 默认显示，以及助手写入需要登录。说明里列了两个附带问题：
  - MCP 拦截名单（`crates/mcp/src/document_guard.rs`）缺 `work_item.fetch` 和裸 `script` 包装；
  - 窗口队列的拒绝分支（`crates/ui-egui/src/lib.rs` 约 3726、3729 行）建议先调用 `release_unstarted`。
- **#177 → `feat/work-items-desktop-actions`**：Git 缺失或版本过旧时的指引、技术详情可折叠可复制、可能写入后必须先读回。

只读命令名单的误拒问题（`work_item.gate`、`work_item.open_decisions`）已由我们在 #176 的 `4eb6e64` 修复，不用你们处理。合入助手分支后，请重跑 `assistant_ticket_writes_tests` 里的 `every_listed_read_passes_a_signed_out_chat_turn`。

## 四、附件（同目录 `handoff-attachments/`）

都是普通补丁或脚本，不含私人路径或凭据；补丁可以用 `git apply` 或对照阅读。

1. **`joint-e1a-adaptation.diff`**：把 #173 的"测试持有临时目录"适配到 #145 和助手分支。约 20 处 `Temp::new(...).keep()` 改为持有守卫，包括外部和兄弟目录、返回守卫的夹具、手动 `drop(guard)` 的位置。只改 `#[cfg(test)]` 代码，已经过独立审查。适配后用强制失败（`GIT_CONFIG_COUNT=invalid`）跑 Project 测试，残留目录从 385 个降到 0。
   - **注意**：守卫在删除失败时会 panic，而原来的 `let _ = remove_dir_all` 会静默忽略。在 Windows 上如果有文件句柄没关，这些测试可能会从"静默"变成"失败"；Windows 上还没测过。
2. **`joint-trailers-fix.diff`**：#145 的 `goal_review_budget_covers_windows_command_startup_and_reports_history` 测试补上 `trailers` 字段（第一节第 1 项）。
3. **`joint-agent-first-merge-resolution.diff`**：本地快照合入助手分支 `f35365d` 时的冲突解法（`git show --remerge-diff`）。结果等于"快照 + `f405cce..f35365d`"，只多两行 `cfg` 门控。
4. **`joint-165-merge-resolution.diff`**：#173 合入组合分支时的冲突解法。保留了较新的断言、回滚预期和 `signed_in("fixture")`，同时保留 #173 的守卫和回调修复。
5. **`sources_check.py`、`reconcile_sources.py`**（注意：在 #145 的 `298e46a` 上会因为第 4c 项里约 20 行已经与来源不一致的 `verbatim` 行而报错退出，这是我们开始之前就存在的问题；`develop` 和联合快照上没有这种行）：核对 `desktop/SOURCES.tsv` 每一行哈希与实际文件是否一致。根目录的三条声明行对应 `assets/render/notices/`。用法：`python3 -I sources_check.py <desktop目录>`。现有的 `test_product_attribution.py` 只检查固定的几个文件，文本冲突解错了也能通过，建议把全量检查加进仓库测试。

## 五、其他记录

- **测试残留**：主机测试套件仍有已存在的测试辅助函数留下目录（最新一次 9 个）。`src/project/mod.rs` 的 `name_test_parent` 和 `src/path.rs` 的测试在强制失败时也会残留。不影响产品，但会污染共享临时目录。
- **提交作者**：我们推送的提交作者都是占位身份 `OpenCode <opencode@localhost>`，合并时你们可以 squash 或重新署名。

## 六、对你们答复的核对（2026-12-13，只读核对 `7f6bb71`）

你们答复里的各项说法都已在 `7f6bb71` 上核实；来源清单 1321 行、0 个问题。与我们的 PR 相比，有四处差异，供你们参考：

1. #176 的注释更正（`d61e420`）还没移植。你们说会随 R24 一起移植，我们等推送后确认。
2. 已登录的助手写工单现在会被统一拦截，返回 `UNSUPPORTED_CAPABILITY`，比 #176 更严，不是安全退化。等 #154 路径开放时，请补上"已登录可写入"的端到端测试（第二节第 5 项）。
3. **建议**：主机测试里的只读命令是手工列出的 10 个（`assistant_ticket_writes_tests.rs` 约 710–725、869–883 行）。以后分类表新增只读命令时，这里不会自动覆盖。建议改为遍历 `command::RECORD_COMMANDS` 里的只读项，就像 #176 原来的 `every_listed_read_passes_a_signed_out_chat_turn`。
4. Windows 上临时目录删不掉时只记日志，不让测试失败。这是你们有意的选择（`47106d9e`），我们接受。

关闭安排：#145 推送后，我们关闭 #173（已包含）和 #177（已取代；后半部分以 R24 为准）。#176 等 `d61e420` 进入 #145 后再关闭。

## 不要做的事

- 不要把本地联合快照分支当成正式输入。它只是预演，不会推送。
- 不要放宽助手写权限。用户已决定：未登录时助手不能写工单、目标或 Work Items。
