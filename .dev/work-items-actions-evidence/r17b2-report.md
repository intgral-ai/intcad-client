# R17b part 2 report — controls that match the host and plain failure wording

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c`, branch `feat/work-items-r17b`.
Starting SHA `44012d9b` (task 1 handoff). Final task 2 SHA `8366c10c`; tree clean.

## Status by group

- **A1 — visible controls match native eligibility: DONE.** Tests-only `2e2e3733`, fix
  `69148c69`, bundle `b2f36f14`. A private fixture extends the visible-button proof.
- **A2 — every `Action::ALL` outcome on a private fixture copy: DONE.** The private fixture
  `browser-r17b2` passes all five copied fixtures three times; the shared
  `work-items-tickets-evidence/browser/check-panel.mjs` legitimately fails on the reworded
  exclusive-access text (see below). Patch: `r17b2-fixture.patch`.
- **A3 — `assert_closed` checks details unconditionally: DONE.** Tests-only `bd8ffc09`
  (coverage; it already passes against current constructors, split only for variants that
  carry no original text).
- **B — failure/next-step/record vocabulary: DONE for the scoped keys.** Tests-only
  `e3e069b5`, fix `bf4a658d`, snapshot fix `410873dd`. The vocabulary test is
  `locale_ids::failure_words_stay_plain_and_deferred_keys_are_explicit` plus
  `page_error_summary::every_situation_and_refusal_speaks_without_git_words`.
- `SOURCES.tsv` hash update is the last commit, `8366c10c`.

## A. Control / eligibility table

| state | control shown | message posted | host outcome | test |
|---|---|---|---|---|
| saved design failed, retryable (`record.path` Some) | Retry | `ticket_work_items_record_retry` | `retry_record` accepts the saved design | `record_status_controls_match_the_route_that_can_succeed`; private `check-record` |
| failed **Record now** (`record.path` null) | no Retry; next says Refresh | nothing | `retry_record` would refuse "not a saved design"; host publishes `action=none` | same host test; private `check-record` |
| non-retryable `NotRecorded` saved design | no Retry; next says Save the design again | nothing | `action=none` with `SavedNotRecordedNoRetry` | same host test |
| missing identity | Set Git name and email | `ticket_work_items_identity` | identity form route | existing private `check-record`; host matrix |
| interrupted recovery; running recovery | Recover (disabled while running) | `ticket_work_items_recovery_run` when enabled | host recovery route; second submit refused while running | private `check-record` (`Recover` disabled + banner running visible) |
| signed out, record/retry/recover notice | Sign in to record saved changes | `ticket_work_items_sign_in` | opens the title-bar account panel, starts no sign-in | private `check-record`; host task-1 item 4 test |
| stale request refusal | Refresh | `ticket_work_items_refresh` | refresh route | private `check-record` |
| read-only slow failure | Try again | `ticket_work_items_refresh` | read retry never records/recovers | private `check-record` |
| `action=none` | no control | nothing | — | private `check-record` (zero message delta) |
| every `Action::ALL` code | exactly its one label | exactly one full message | route matrix | private `check-record` compares the entire posted delta; `sign_in` has no context, the others include `context:'1'` |

The A2 private fixture also keeps keyboard activation, collapsed Technical details and Copy
checks. Reproducible host mapping is in `record_status_controls_match_the_route_that_can_succeed`
and the existing `tickets_*` host route tests; the fixture remains outside the repo as the
controller requested.

## B. Wording

Fixed keys use new `_plain` overlay keys; page camelCase names and their host mappings are
unchanged, so the host still supplies the new catalog text. Deferred keys are static labels
or evidence fields of normal views, not failure/refusal/waiting/next-step messages.

### Changed key families (EN/ZH highlights)

- **def:** exclusive access no longer names repository/Git/worktree; uncertainty and
  missing-receipt no longer say "local branch".
- **goal:** uncertainty no longer says "proposed commit"/"confirmation receipt"; history
  reading/empty/stale and the pre-confirm procedure now speak of the chosen goal version and
  this project folder, not pins/tips/branches/repository.
- **history:** pending/limited/unavailable/empty/stale/empty failures and next steps say
  "saved versions" instead of local branches/tips/pins.
- **change:** stale/uncertain/recorded/undo/restore/window/exclusive/detached wording speaks
  of versions, project history and this project, not branches/commits/repositories.
- **read-only:** comment uncertainty checks project history; candidate/publish/delivery
  scope/status says task/project rather than task branch/Git client.
- **record:** `Recorded locally {commit}` became "Recorded locally."; the bottom status line
  no longer interpolates the raw failure reason; the unrecorded hint says "not recorded in
  version history".
- **snapshot/result:** preview-unavailable and the two definition-absent messages no longer
  say "pinned commit"/"result commit".
- **situations/refusals:** every `Situation::ALL` and `RefusalReason::ALL` summary/next is
  scanned for Git words; the retry message now says "Review or put back those changes".

### Deferred to the new panel

The explicit deferred list is in `locale_ids.rs` and the test prints every key. It covers
copy/branch labels, goal/history/change/record/snapshot/result evidence rows and scope notes
that show version or copy identifiers but are not failure or next-step messages. The full
106-row table follows, marking fixed / deferred / gone / already plain.

<!-- KEY TABLE -->
| key | status | old EN | new EN | old ZH | new ZH | why / deferred reason |
|---|---|---|---|---|---|---|
| `ui.work_items_copy_editing_branch` | deferred to the new panel | Editing branch {branch} (not a Work Item) | — | 正在编辑分支 {branch}（不是工作项） | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_copy_detached` | deferred to the new panel | Detached at {commit} — read-only | — | 分离头指针于 {commit} — 只读 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_def_exclusive` | fixed | Only write with exclusive editing access to this repository. Stop other Git operations, including those in other worktrees, before submitting. | Only write when no other program is editing this project folder. Close other programs that use the folder, including copies opened elsewhere, before submitting. | 请仅在独占此仓库的编辑权时写入。提交前请停止其他 Git 操作，包括其他工作树中的操作。 | 请仅在无其他程序编辑此项目文件夹时写入。提交前请关闭使用该文件夹的其他程序，包括在其他位置打开的副本。 | new key in the pending overlay |
| `ui.work_items_def_refused` | already plain | The definition was not recorded. Resolve the issue, then submit again when ready. Your draft is unchanged. | The definition was not recorded. Resolve the issue, then submit again when ready. Your draft is unchanged. | 定义未记录。请解决下方问题，准备好后再提交。草稿内容未变。 | 定义未记录。请解决下方问题，准备好后再提交。草稿内容未变。 | checked by the vocabulary test, no Git word |
| `ui.work_items_def_uncertain` | fixed | Could not verify whether the definition was recorded. Use Refresh to check the local branch, or copy your draft for safekeeping. Do not submit again. | Could not verify whether the definition was recorded. Use Refresh to check the project, or copy your draft for safekeeping. Do not submit again. | 无法确认定义是否已记录。请点击“刷新”检查本地分支，或复制草稿以便保留。不要再次提交。 | 无法确认定义是否已记录。请点击“刷新”检查项目，或复制草稿以便保留。不要再次提交。 | new key in the pending overlay |
| `ui.work_items_def_missing_receipt` | fixed | No recording result was received. Use Refresh to check the local branch, or copy your draft for safekeeping. Do not submit again. | No recording result was received. Use Refresh to check the project, or copy your draft for safekeeping. Do not submit again. | 未收到记录结果。请点击“刷新”检查本地分支，或复制草稿以便保留。不要再次提交。 | 未收到记录结果。请点击“刷新”检查项目，或复制草稿以便保留。不要再次提交。 | new key in the pending overlay |
| `ui.work_items_goal_reading` | already plain | Checking the pinned goal… | Checking the pinned goal… | 正在检查目标的固定版本… | 正在检查目标的固定版本… | checked by the vocabulary test, no Git word |
| `ui.work_items_goal_history_reading` | fixed | Reading closure history at the pinned goal tip… | Reading closure history at the chosen goal version… | 正在读取目标固定版本的达成历史… | 正在读取所选目标版本的达成历史… | new key in the pending overlay |
| `ui.work_items_goal_uncertain` | fixed | The closure may have been recorded. Do not submit again. Use Refresh, then read goal closure history and compare the proposed commit. History is not a confirmation receipt. | The closure may have been recorded. Do not submit again. Use Refresh, then read goal closure history and compare the version it would record. History is not a confirmation. | 目标达成可能已记录。请勿再次提交。请刷新后读取目标达成历史，并比对拟记录的提交。历史记录不是确认回执。 | 目标达成可能已记录。请勿再次提交。请刷新后读取目标达成历史，并比对将要记录的版本。历史记录不是确认回执。 | new key in the pending overlay |
| `ui.work_items_goal_history_empty` | fixed | No locally verified goal closure records at this pinned tip. | No locally verified goal closure records at the chosen version. | 此固定提交没有经过本地核验的目标达成记录。 | 所选版本没有经过本地核验的目标达成记录。 | new key in the pending overlay |
| `ui.work_items_goal_history_stale` | fixed | The displayed goal pin changed. Refresh and explicitly read the history of the new tip. | The displayed goal version changed. Refresh and explicitly read the history of the new version. | 显示的目标版本已变化。请刷新，再主动读取新版本的历史。 | 显示的目标版本已变化。请刷新，再主动读取新版本的历史。 | new key in the pending overlay |
| `ui.work_items_goal_scope` | deferred to the new panel | Read-only history of this exact local goal tip. Historical evidence is not a fresh passing review or a formal delivery. | — | 仅查看指定本地提交的历史。历史证据不代表当前检查已通过，也不是正式交付。 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_goal_procedure` | fixed | Review the pinned goal and measured evidence before confirming. Only the explicit confirmation records closure. It does not deliver the work. Do not open the goal branch in another Git client when recording, and ensure exclusive access to the local repository. | Review the chosen goal and measured evidence before confirming. Only the explicit confirmation records closure. It does not deliver the work. Do not open this project folder in another program when recording, and make sure nothing else is using it. | 确认前，请查看目标的固定版本和实测证据。只有主动确认才会记录目标达成，不会交付工作。记录时不要在其他 Git 客户端打开目标分支，并确保独占本地仓库。 | 确认前，请查看所选目标和实测证据。只有主动确认才会记录目标达成，不会交付工作。记录时不要在其他程序中打开此项目文件夹，并确保没有其他程序正在使用它。 | new key in the pending overlay |
| `ui.work_items_goal_reference` | deferred to the new panel | Local goal ref | — | 本地目标引用 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_goal_tip` | deferred to the new panel | Goal commit reviewed | — | 检查的目标提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_goal_tree` | already plain | Goal tree reviewed | Goal tree reviewed | 检查的目标树 | 检查的目标树 | checked by the vocabulary test, no Git word |
| `ui.work_items_goal_blob` | already plain | Exact blob | Exact blob | 固定的 Git blob | 固定的 Git blob | checked by the vocabulary test, no Git word |
| `ui.work_items_goal_commit` | deferred to the new panel | Closure commit | — | 达成记录的提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_goal_present` | deferred to the new panel | Original records match at the selected tip | — | 原始记录在所选提交中一致 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_goal_absent` | deferred to the new panel | Original records are missing or changed at the selected tip | — | 原始记录在所选提交中缺失或已更改 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_goal_current_tip` | deferred to the new panel | Now displayed goal commit | — | 当前显示的目标提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_scope` | deferred to the new panel | Read-only receipts for this Work Item at a chosen local branch tip. This does not switch branches or close any goals. | — | 只读检查此工作项在所选本地分支顶端提交处的交付回执。此操作不会切换分支或关闭目标。 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_branch` | deferred to the new panel | Local branch | — | 本地分支 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_choose` | deferred to the new panel | Choose a local branch | — | 选择本地分支 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_reload` | deferred to the new panel | Reload local branches | — | 重新读取本地分支 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_inspect` | deferred to the new panel | Inspect pinned history | — | 检查指定提交的交付历史 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_targets_pending` | fixed | Reading local branches… | Reading the project's saved versions… | 正在读取本地分支… | 正在读取项目的已保存版本… | new key in the pending overlay |
| `ui.work_items_history_targets_limited` | fixed | The branch read reached its limit. A complete list is unavailable. | The version list reached its limit. A complete list is unavailable. | 分支读取已达到限制，无法列出完整的分支。 | 版本列表读取已达到限制，无法列出完整列表。 | new key in the pending overlay |
| `ui.work_items_history_targets_unavailable` | fixed | Could not read local branches. | Could not read the project's saved versions. | 无法读取本地分支。 | 无法读取项目的已保存版本。 | new key in the pending overlay |
| `ui.work_items_history_targets_empty` | fixed | No local branches are available to inspect. | No saved versions are available to inspect. | 没有可供检查的本地分支。 | 没有可供检查的已保存版本。 | new key in the pending overlay |
| `ui.work_items_history_pending` | already plain | Checking delivery receipts… | Checking delivery receipts… | 正在检查交付回执… | 正在检查交付回执… | checked by the vocabulary test, no Git word |
| `ui.work_items_history_stale` | fixed | The selected branch moved or disappeared. Reload local branches and choose a pin again. | The selected version moved or disappeared. Reload the versions and choose one again. | 所选分支已更新或不存在。请重新读取本地分支并选择要检查的提交。 | 所选版本已变化或不存在。请重新读取版本并再次选择。 | new key in the pending overlay |
| `ui.work_items_history_empty` | fixed | No verified delivery receipts at this branch tip. | No verified delivery records at this version. | 此分支的顶端提交处没有已验证的交付回执。 | 此版本没有已验证的交付记录。 | new key in the pending overlay |
| `ui.work_items_history_commit` | deferred to the new panel | Receipt commit | — | 回执提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_path` | deferred to the new panel | Receipt path | — | 回执路径 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_target` | deferred to the new panel | Previous target commit | — | 交付前的目标提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_source` | deferred to the new panel | Source commit | — | 来源提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_candidate` | deferred to the new panel | Candidate tree | — | 候选树 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_present` | deferred to the new panel | Original receipt bytes match at this tip | — | 此顶端提交中的回执内容与原始回执相同 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_history_absent` | deferred to the new panel | Original receipt bytes are missing or changed at this tip | — | 此顶端提交中的原始回执缺失或内容已改变 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_change_undo_scope` | fixed | Undo reverses the verified delivery, not the branch history. Only confirmation can record a commit on the selected local branch. | Undo reverses the verified delivery, not the project's history. Only confirmation records the change in the project. | 撤销会反转已验证的交付，不会改写分支历史。只有确认后才会在所选本地分支记录提交。 | 撤销会反转已验证的交付，不会改写项目历史。只有确认后才会在项目中记录更改。 | new key in the pending overlay |
| `ui.work_items_change_window_update` | fixed | This branch is open in this window. Confirming updates this window's files to the changed version. | This version is open in this window. Confirming updates this window's files to the changed version. | 此分支已在当前窗口打开。确认后，当前窗口的文件将更新为更改后的版本。 | 此版本已在当前窗口打开。确认后，当前窗口的文件将更新为更改后的版本。 | new key in the pending overlay |
| `ui.work_items_change_restore_write_scope` | fixed | Only confirmation can record the chosen file version on the selected local branch. | Only confirmation records the chosen file version in the project. | 只有确认后才会将文件所选版本记录到选定的本地分支。 | 只有确认后才会将文件所选版本记录到项目中。 | new key in the pending overlay |
| `ui.work_items_change_delivery_version` | deferred to the new panel | Delivery commit | — | 交付提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_change_tip` | deferred to the new panel | Pinned branch tip | — | 选定的分支顶端提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_change_exclusive` | fixed | I have exclusive editing access to this local repository. | I have exclusive editing access to this local project. | 我拥有此本地仓库的独占编辑权限。 | 我拥有此本地项目的独占编辑权限。 | new key in the pending overlay |
| `ui.work_items_change_ready` | already plain | Preview ready. Review the pinned evidence before confirming. | Preview ready. Review the pinned evidence before confirming. | 预览已就绪。请核对选定的依据后再确认。 | 预览已就绪。请核对选定的依据后再确认。 | checked by the vocabulary test, no Git word |
| `ui.work_items_change_recorded` | fixed | The change was recorded on the local branch. Reload local branches to inspect its new tip. | The change was recorded in the project. Reload the versions to inspect the new one. | 更改已记录到本地分支。请重新读取本地分支以检查新的顶端提交。 | 更改已记录到项目中。请重新读取版本以检查新版本。 | new key in the pending overlay |
| `ui.work_items_change_commit` | deferred to the new panel | Delivery change commit | — | 交付更改提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_change_stale` | fixed | The pinned history or open project is no longer current. Nothing was recorded. Reload local branches and choose a pin again. | The chosen history or open project is no longer current. Nothing was recorded. Reload the versions and choose one again. | 选定的历史或当前项目已变化，未记录任何内容。请重新读取本地分支并选择提交。 | 所选历史或当前项目已变化，未记录任何内容。请重新读取版本并再次选择。 | new key in the pending overlay |
| `ui.work_items_change_uncertain` | fixed | The change may have been recorded. Inspect the local branch. Do not retry. | The change may have been recorded. Inspect the project's history. Do not retry. | 此更改可能已记录。请检查本地分支，不要重试。 | 此更改可能已记录。请检查项目历史，不要重试。 | new key in the pending overlay |
| `ui.work_items_change_detached` | fixed | No branch open | No project version open | 未打开分支 | 未打开项目版本 | new key in the pending overlay |
| `ui.work_items_change_actual_source` | deferred to the new panel | Pinned restore source | — | 选定的恢复来源 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_baseline_repository` | gone | Repository | — | 仓库 | — | key no longer exists |
| `ui.work_items_baseline_repository_create` | gone | Create a new repository at {root} | — | 在 {root} 创建新仓库 | — | key no longer exists |
| `ui.work_items_baseline_repository_existing` | gone | This project is already a Git repository | — | 此项目已经是 Git 仓库 | — | key no longer exists |
| `ui.work_items_baseline_create` | already plain | Create one root commit with the files below | Save the files below as the first version | 用下列文件创建一个根提交 | 将下列文件保存为初始版本 | checked by the vocabulary test, no Git word |
| `ui.work_items_baseline_commit_project` | already plain | Commit the project files below on top of the current branch | Save the project files below as a new version | 在当前分支上提交下列项目文件 | 将下列项目文件保存为新版本 | checked by the vocabulary test, no Git word |
| `ui.work_items_baseline_existing` | already plain | The project already has a baseline commit | The project already has a first version | 项目已有基线提交 | 项目已有初始版本 | checked by the vocabulary test, no Git word |
| `ui.work_items_baseline_identity_intro` | already plain | Set the name and email this repository uses for commits. This action never creates a repository or commits project files. | Set the name and email shown with changes in this project’s version history. | 设置此仓库用于创建提交的姓名和邮箱。此操作不会创建仓库，也不会提交项目文件。 | 设置此项目的版本历史中随更改显示的姓名和邮箱。 | checked by the vocabulary test, no Git word |
| `ui.work_items_baseline_identity_needs_history` | already plain | This project has no Git repository yet. Set up version history first. | This project does not have a place to save your name and email yet. | 此项目还没有 Git 仓库。请先设置版本历史。 | 此项目还没有保存姓名和邮箱的位置。 | checked by the vocabulary test, no Git word |
| `ui.work_items_baseline_checkout_branch` | gone | Open a branch before committing the project files; without a branch there is none to advance. | — | 提交项目文件前请先打开一个分支；没有分支时无法推进。 | — | key no longer exists |
| `ui.work_items_baseline_target` | gone | Branch | — | 分支 | — | key no longer exists |
| `ui.work_items_baseline_identity` | already plain | Git needs a name and email to author commits. They are written to this repository only, never to your global Git configuration. | Your name and email will be saved for this project only. | Git 需要姓名和邮箱来创建提交。它们只会写入此仓库，不会修改全局 Git 配置。 | 姓名和邮箱仅为此项目保存。 | checked by the vocabulary test, no Git word |
| `ui.work_items_baseline_confirm` | gone | Create repository and baseline | — | 创建仓库和基线 | — | key no longer exists |
| `ui.work_items_baseline_branch` | gone | Branch | — | 分支 | — | key no longer exists |
| `ui.work_items_baseline_commit` | gone | Commit | — | 提交 | — | key no longer exists |
| `ui.work_items_locations` | deferred to the new panel | Branches and revisions | — | 分支和版本 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_submit_comment` | already plain | Submit comment | Submit comment | 提交评论 | 提交评论 | checked by the vocabulary test, no Git word |
| `ui.work_items_comment_stale` | already plain | The local work item changed. Refresh and submit again; your draft is still here. | The local work item changed. Refresh and submit again; your draft is still here. | 本地工作项已更新。草稿仍在，请刷新后重新提交。 | 本地工作项已更新。草稿仍在，请刷新后重新提交。 | checked by the vocabulary test, no Git word |
| `ui.work_items_comment_uncertain` | fixed | Could not verify whether the comment was saved. Keep the draft and check the local branch before retrying. | Could not verify whether the comment was saved. Keep the draft and check the project's history before retrying. | 无法确认评论是否已保存。请保留草稿，先检查本地分支再重试。 | 无法确认评论是否已保存。请保留草稿，先检查项目历史再重试。 | new key in the pending overlay |
| `ui.work_items_orphan_draft` | already plain | Unsubmitted comment — item not found | Unsubmitted comment — item not found | 评论未提交：找不到工单 | 评论未提交：找不到工单 | checked by the vocabulary test, no Git word |
| `ui.work_items_candidate` | fixed | Private result prepared. The task branch has not changed. | Private result prepared. The task has not changed. | 已生成本地候选。工单分支未改变。 | 已生成私有候选结果。工单未改变。 | new key in the pending overlay |
| `ui.work_items_publish_task` | already plain | Publish to local task | Publish to local task | 发布到本地工单分支 | 发布到本地工单分支 | checked by the vocabulary test, no Git word |
| `ui.work_items_task_published` | fixed | Published to local task. No delivery or push. | Published to the local task. No delivery or push. | 已发布到本地工单分支，未交付或推送。 | 已发布到本地工单，未交付或推送。 | new key in the pending overlay |
| `ui.work_items_publish_scope` | fixed | Only the local task branch will change. Do not open the task in another Git client while publishing. | Only the local task will change. Do not open the task in another program while publishing. | 此操作只更新本地工单分支。发布期间，请勿在其他 Git 客户端打开该工单分支。 | 此操作只更新本地工单。发布期间，请勿在其他程序中打开该工单。 | new key in the pending overlay |
| `ui.work_items_delivery_target` | deferred to the new panel | Local delivery branch | — | 本地交付分支 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_delivery_window_update` | fixed | This branch is open in this window. Confirming updates this window's files to the delivered version. | This version is open in this window. Confirming updates this window's files to the delivered version. | 此分支已在当前窗口打开。确认交付后，当前窗口的文件将更新为交付的版本。 | 此版本已在当前窗口打开。确认交付后，当前窗口的文件将更新为交付的版本。 | new key in the pending overlay |
| `ui.work_items_delivery_source` | fixed | Source task | Source task | 来源工单分支 | 来源工单 | new key in the pending overlay |
| `ui.work_items_delivery_prepare` | already plain | Freeze delivery candidate | Freeze delivery candidate | 冻结交付候选 | 冻结交付候选 | checked by the vocabulary test, no Git word |
| `ui.work_items_delivery_frozen` | already plain | Frozen delivery candidate · read-only | Frozen delivery candidate · read-only | 固定交付候选 · 只读 | 固定交付候选 · 只读 | checked by the vocabulary test, no Git word |
| `ui.work_items_delivery_scope` | fixed | Confirm only the tree and destination shown here. This records a local receipt, not a measurement or a push. Do not open the destination in another Git client during delivery. | Confirm only the result and destination shown here. This records a local delivery, not a measurement or a push. Do not open the destination in another program during delivery. | 只确认此处显示的候选树和目标版本。此操作记录本地交付回执，不表示测量通过，也不会推送。交付期间，请勿在其他 Git 客户端打开目标分支。 | 只确认此处显示的结果和目标版本。此操作记录本地交付，不表示测量通过，也不会推送。交付期间，请勿在其他程序中打开目标版本。 | new key in the pending overlay |
| `ui.work_items_delivery_recorded` | fixed | Delivery recorded on the local target. Not pushed. | Delivery recorded in the local project. Not pushed. | 已在本地目标分支记录交付，未推送。 | 已在本地项目中记录交付，未推送。 | new key in the pending overlay |
| `ui.work_items_delivery_blocked` | already plain | Close this review and refresh before confirming a new candidate. | Close this review and refresh before confirming a new candidate. | 请关闭本次审阅并刷新，再确认新的候选。 | 请关闭本次审阅并刷新，再确认新的候选。 | checked by the vocabulary test, no Git word |
| `ui.work_items_delivery_no_changes` | already plain | The frozen tree matches the reviewed target tree. | The frozen tree matches the reviewed target tree. | 固定候选树与审阅时的目标树相同。 | 固定候选树与审阅时的目标树相同。 | checked by the vocabulary test, no Git word |
| `ui.work_items_delivery_models` | already plain | Models in the frozen tree | Models in the frozen tree | 固定候选中的模型 | 固定候选中的模型 | checked by the vocabulary test, no Git word |
| `ui.work_items_delivery_validated` | already plain | Model and Work Item validation passed for this tree. This is not a measurement. | Model and Work Item validation passed for this tree. This is not a measurement. | 此候选树已通过模型和工单校验。这不代表测量通过。 | 此候选树已通过模型和工单校验。这不代表测量通过。 | checked by the vocabulary test, no Git word |
| `ui.work_items_preview_unavailable` | fixed | This stage cannot be matched to a file at the same path in its pinned commit. | This version cannot be matched to a file at the same path in the chosen version. | 无法在此版本的固定提交中找到同一路径的匹配文件。 | 无法在所选版本中找到同一路径的匹配文件。 | new key in the pending overlay |
| `ui.work_items_record_recorded` | fixed | Recorded locally {commit} | Recorded locally. | 已在本地记录 {commit} | 已在本地记录。 | new key in the pending overlay |
| `ui.work_items_record_unrecorded_hint` | fixed | These saved project files are modified in the open project but not committed. | These saved project files are modified in the open project but not recorded in version history. | 这些已保存的项目文件在当前项目中已修改，但尚未提交。 | 这些已保存的项目文件在当前项目中已修改，但尚未记录到版本历史。 | new key in the pending overlay |
| `ui.work_items_record_base` | deferred to the new panel | Committed blob | — | 已提交的数据对象 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_record_current` | deferred to the new panel | Current blob | — | 当前数据对象 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_requirement_uncertain` | already plain | The requirement may have been recorded. Do not submit again. Refresh, then inspect the goal and its requirement link. | The requirement may have been recorded. Do not submit again. Refresh, then inspect the goal and its requirement link. | 该要求可能已被记录。请勿再次提交。刷新后检查目标及其要求链接。 | 该要求可能已被记录。请勿再次提交。刷新后检查目标及其要求链接。 | checked by the vocabulary test, no Git word |
| `ui.work_items_snapshot_scope` | deferred to the new panel | Model and Work Item records from the verified delivery commit. The model is shown in a fixed isometric view. Your open design and branch do not change. | — | 模型和工作项记录来自已验证的交付提交。模型以固定等轴测视图显示，当前打开的设计和分支不会改变。 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_snapshot_commit` | deferred to the new panel | Delivery commit | — | 交付提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_snapshot_stale` | already plain | This snapshot selection expired. Return to delivery history and select a verified receipt again. | This snapshot selection expired. Return to delivery history and select a verified receipt again. | 此快照选择已失效。请返回交付历史并重新选择已验证的回执。 | 此快照选择已失效。请返回交付历史并重新选择已验证的回执。 | checked by the vocabulary test, no Git word |
| `ui.work_items_result_scope` | deferred to the new panel | Model and Work Item records from the exact commit recorded by this delivery change. The model is shown in a fixed isometric view. Your open design and branch do not change. Refresh retires this view and offers no new write. | — | 模型和工作项记录来自此交付更改记录的指定提交。模型以固定等轴测视图显示。当前打开的设计和分支不会改变。刷新后此视图不再提供，也不会提供新的写入。 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_result_version_delivery` | already plain | Delivery version | Delivery version | 交付提交 | 交付提交 | checked by the vocabulary test, no Git word |
| `ui.work_items_result_commit` | deferred to the new panel | Result commit | — | 结果提交 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_result_definition_absent` | fixed | No Work Item definition exists at this result commit. This undo removed the item's first delivery. | No Work Item definition exists in this resulting version. This undo removed the item's first delivery. | 此结果提交中没有工作项定义。此次撤销移除了该工作项的首次交付。 | 此结果版本中没有工作项定义。此次撤销移除了该工作项的首次交付。 | new key in the pending overlay |
| `ui.work_items_result_definition_absent_restore` | fixed | No Work Item definition exists at this result commit. The restore changed only the selected file. | No Work Item definition exists in this resulting version. The restore changed only the selected file. | 此结果提交中没有工作项定义。此次恢复仅更改了选定的文件。 | 此结果版本中没有工作项定义。此次恢复仅更改了选定的文件。 | new key in the pending overlay |
| `ui.work_items_result_definition` | deferred to the new panel | Work Item definition at the result commit | — | 结果提交时的工作项定义 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_result_activity` | deferred to the new panel | Work Item activity at the result commit | — | 结果提交时的工作项活动 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_result_no_activity` | deferred to the new panel | No Work Item activity exists at the result commit. | — | 结果提交时没有此工作项的活动记录。 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_result_model` | deferred to the new panel | Model at the result commit | — | 结果提交时的模型 | — | static label or evidence field of a normal view, not a failure/next-step message |
| `ui.work_items_result_path` | deferred to the new panel | Model path at the result commit | — | 结果提交时的模型路径 | — | static label or evidence field of a normal view, not a failure/next-step message |

## Checks and results

Logs `r17b2-*.log` start with a clean committed SHA and end with `EXIT=`; every recorded run
was preceded by `test -z "$(git status --porcelain)"`. No `cargo clean` was run.

- `cargo test -p intcad-project`: PASS; `--features test-support`: PASS.
- Host `goal_tests` 121, `work_items_record_tests` 91 (1 ignored), `work_items_read_tests` 10,
  `new_project_` 46, `tickets_` 87.
- ui-egui `locale_ids` 8, `web_text_order` 14, `notice_words` 4,
  `work_items_recovery_guard` 1.
- `page_error_summary` 12.
- clippy `-p intcad-project --tests -- -D warnings`; wasm check; bundle `--check`.
- Private fixtures: all five `browser-r17b2` fixtures pass three runs each
  (`r17b2-final-private-browser.log`); shared tickets-evidence panel fails only on the
  reworded exclusive-access assertion. Shared `browser/check-panel.mjs` and
  `browser/check-record.mjs` also fail on old literal wording; the private patch
  `r17b2-fixture.patch` updates them. Exact shared break to apply at integration:
  `/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/browser/check-panel.mjs`
  waits for `/exclusive editing access/`; it must wait for
  `/Only write when no other program is editing this project folder/`.
- `python3 tests/test_product_attribution.py`: 14 OK. Inventory `stale=0 verbatim_changed=0`.
  `git diff --check 44012d9b..8366c10c`: clean.

## Concerns

- No Windows/real-window run; browser fixtures are headless Chromium against the real dist.
- The shared tickets-evidence panel must be patched with the one assertion above; the private
  patch covers the five copied fixtures.
- Deferred keys are deliberately left for the new panel; the test prints them each run.
- The A1 signed-out/recovery gating is proven in the private fixture, not a shared fixture.
