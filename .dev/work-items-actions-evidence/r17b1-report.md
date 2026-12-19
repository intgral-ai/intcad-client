# R17b part 1 report — four plain-language defects (#162)

Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-r17c`
Branch: `feat/work-items-r17b`, base `834ea8ef7d78781940393a093aa690a7ddeb54a1`
Final commit: `cac2b87f` (`Update indexed working hashes`); tree clean.

Items were done in the requested order 3, 1, 2, 4. Each has a tests-only commit with a
recorded behavioral RED, then the fix. The page bundle and `SOURCES.tsv` are separate commits.

## 3. Git terms in the New Project dialog

Typed/named source: the dialog's plan and step come only from
`desktop/crates/ui-egui/src/new_project_baseline.rs` (`dialog_step`, label/action at :465,
detached step at :518, plan rows at :672-:683). The raw saved commit is exposed by
`InitPlan::observed_head` (`desktop/crates/project/src/work_items/store.rs:208`) and is added
to the folded `baseline_plan` technical details only in the detached state.

Strings before → after (EN / ZH), all new keys in
`desktop/assets/locales/pending/work-items-project.json`; the old keys were removed and
`git grep` proves nothing else used them:

| old key/value | new key/value |
|---|---|
| `ui.work_items_baseline_repository` "Repository" / "仓库" | `ui.work_items_baseline_history` "Version history" / "版本历史" |
| `ui.work_items_baseline_repository_create` "Create a new repository at {root}" / "在 {root} 创建新仓库" | `ui.work_items_baseline_history_create` "Version history will be started for this project in {root}" / "将在 {root} 为此项目开始版本历史" |
| `ui.work_items_baseline_repository_existing` "This project already has a place to store version history" / "此项目已有保存版本历史的位置" | `ui.work_items_baseline_history_existing` "This project's version history is already set up" / "此项目的版本历史已存在" |
| `ui.work_items_baseline_confirm` "Create repository and baseline" / "创建仓库和基线" | `ui.work_items_baseline_start` "Start version history" / "开始版本历史" |
| `ui.work_items_baseline_checkout_branch` "Open a branch in the project, then choose “{check}” to re-read it." / "请在项目中打开一个分支，然后选择“{check}”重新读取。" | `ui.work_items_baseline_earlier_version` "This folder is showing an earlier saved version, not the latest version. Version history cannot be started here. Ask whoever set up this folder's version history to return it to the latest version, then choose “{check}” to check again." / "此文件夹当前显示的是较早保存的版本，而不是最新版本。无法在此开始版本历史。请让设置此文件夹版本历史的人将其放回最新版本，然后选择“{check}”再次检查。" |

The next step names the real **Check again** / **检查** control (`baseline_checkout_branch_next`
→ `dialog:refresh_preview`), which is laid out and enabled in that state; the test asserts
`button_enabled(output, "Check again") == Some(true)` and the primary is disabled. The window
cannot put the folder back on its line of work, so the sentence says who to ask and keeps
`HEAD <commit>` in the folded technical details (`new_project_detached_checkout_shows_a_plain_branch_step_and_rereads`).

Tests (tests-only `6721be90`, RED recorded in `r17b1-item3-red.log`: failed on the old
"Open a branch…" text):
- Forbidden visible words now include EN `repository/branch/checkout/head` and ZH
  `仓库/分支/检出/HEAD`, matched as words for EN and substrings for ZH.
- `assert_dialog_step` now asserts the visible summary of each plan row (version-history row
  and first-version row) on every step where those rows are laid out; the reworded values are
  literal expectations, not derived from the translation.
- The detached test opens Technical details and asserts `HEAD <hash>` is the raw state there.
- Coverage added with the fix: the raw-state detail assertion.

## 1. Refusal because the project has saved changes that are not recorded yet

Typed source found and covered:
- `GitError::UnrecordedChanges` (`desktop/crates/project/src/work_items/git.rs:38`) is the
  new typed source; it is **not** matched by message text.
- `Situation::UnrecordedChanges` code `unrecorded_changes`
  (`desktop/crates/project/src/work_items/situation.rs:40,70,123,185,714`), action
  `RecordNow`.
- Goal closure: `panel_goal::write_admission` now returns the typed variant with the dirty
  paths in details (`panel_goal.rs:904-915`).
- Delivery / undo / restore checked-out publication: `panel_history_change` maps
  `ActionError::Dirty` to the typed variant instead of `GitError::Repository`
  (`panel_history_change.rs:1004-1010`); `publish_target`'s `ActionError::Dirty` reaches the
  page typed through `From<ActionError> for DeliveryError` (`deliver.rs:90-101`) and
  `From<ActionError> for IntegrationError` (`integrate.rs:84-95`).
- Every other checkout-dirty admission (`Writer::begin`, `Writer::commit`,
  `require_publication_base`, Store/open and definition publication) already carries
  `ActionError::Dirty`; `Situation::of_action(ActionError::Dirty)` now maps it to
  `UnrecordedChanges` (`situation.rs:1184`).

Before → after:
- Before (observed): summary "This project cannot be used for Work Items." / "此项目无法用于工作项。";
  next "Check the project's version setup or settings, then try again." / "请检查项目的版本设置或配置，然后重试。";
  action `refresh`.
- After: summary "The project has saved changes that are not recorded yet." / "项目中存在已保存但尚未记录的更改。";
  next "Use Record now to record the saved changes, then try again." / "请使用“立即记录”记录这些已保存的更改，然后重试。";
  action `record_now`. Raw reason and paths stay in details, e.g.
  `save or recover checkout changes before confirming goal closure ( M Bracket.sc)`.

The named control is **Record now** / **立即记录**: `ErrorNotice.tsx:21` renders it for
`record_now`; `tickets.rs:3724` maps the label to `ui.work_items_record_now` ("Record now" /
"立即记录"); the same control is the banner button at `WorkItemsView.tsx:485`, which is
rendered when `unrecorded.paths.length > 0` and enabled when `workItemsCanComment`. The host
test confirms the state that offers it: the saved design is listed in
`workItemsUnrecorded.paths` as `Box.sc` and `workItemsCanComment` is true while the goal
review is open. The goal publication is refused before any write.

Tests (tests-only `439943b9`, RED logs `r17b1-item1-red-{project,goal,delivery,host}.log`):
- Project: real `write_admission` on a dirty scratch repo maps to `unrecorded_changes` with
  EN/ZH words and `record_now` (`goal_closure_admission_names_saved_changes_that_are_not_recorded`).
- Project: real checked-out delivery with a saved design refuses with the same situation and
  does not move the target (`a_checked_out_delivery_refuses_saved_changes_without_publishing`).
- Mapping: `Situation::of_action(ActionError::Dirty)` words/action
  (`error_variants_map_to_their_typed_situation`).
- Host/page EN and ZH: real goal review + confirm with a saved `Box.sc`; page state carries
  `situation=unrecorded_changes`, `action=record_now`, the exact summary/next, raw text only
  in details, the banner path and `canComment=true`, and the goal ref did not move
  (`tickets_goal_confirm_with_saved_changes_names_recording_them_first`).
- Coverage in the fix: mapping for `GitError::UnrecordedChanges` and Delivery/Integration
  carriers through `page_error_summary`'s exhaustive variant loop.

## 2. Reviewing the same task again after its delivery was undone

Typed source found: `prior_delivery` / `PriorDelivery` in
`desktop/crates/project/src/work_items/deliver.rs:145-181`, shared by the delivery path
(`deliver.rs:280`), `Integration::finish_review` (`integrate.rs:663-675`) and
`Comparison::start` (`panel_compare.rs:334-346`). The refusal is typed as
`IntegrationError::DeliveryUndone` / `DeliveryError::Undone` and classified as
`Situation::DeliveryUndone` code `delivery_undone` (`situation.rs:42,71,127,189,715,1221,1279,1292`).
`Comparison::start` refuses before creating a scratch worktree, so the page never opens a
comparison whose freeze control the host would reject; `finish_review` also refuses direct
calls. The item definition is not carried over and re-delivery remains unsupported
(`deliver` still refuses the same source while the undo is in effect).

Before → after:
- Before (observed): "Something went wrong and this was not completed. Nothing was changed."
  with details "the candidate does not contain the work item being reviewed".
- After: summary "This task's delivery was undone and the task has not changed since." /
  "此任务的交付已被撤销，且任务此后没有更改。"; next "Change the task and review it again,
  or restore the delivered files from the task's history." / "请更改任务后重新审查，或从任务历史中恢复已交付的文件。";
  action `none` (no notice button).

Routes named by the next step and proof they exist:
- Change the task and review again: the task branch and the normal edit/review route; the
  project test changes the definition and design, resolves the real modify/delete and design
  conflicts with the existing comparison choices, freezes, and delivers the changed task.
- Restore the delivered files from the task's history: the item detail's
  **View project history** button (`WorkItemsView.tsx:575-576`), the per-receipt
  **Review delivery undo / Review one-file restore** controls (`WorkItemsHistoryView.tsx:207-220`),
  the one-file restore form (`WorkItemsDeliveryChangeView.tsx:182-209`), and the native
  restore commit (`panel_history_change.rs:679-700`). The browser suite passes the
  "separate delivery undo and one-file restore" fixture. The wording says files (per-file),
  not a whole-delivery undo-of-undo, which the window does not offer.

Tests (tests-only `551be858`, RED logs `r17b1-item2-red-project.log` / `r17b1-item2-red-host.log`):
- Project: deliver, real undo (no restore), then `Integration::start` +
  `finish_review(Some(item))` returns `delivery_undone`, writes no candidate ref and moves
  nothing; the changed-task journey then reviews and delivers.
- Host/page EN and ZH: real deliver → history undo → delivery open of the unchanged task;
  the host returns an error, `workItems.comparison` is null, page state carries the typed
  summary/next and `action=none`, and details contain the undone source.
- Coverage: the existing `work_items_git` delivery-receipt test now expects the typed refusal
  at review instead of a candidate + late delivery refusal (`2d1d6b74`).

## 4. The Work Items "Sign in" action that appears to do nothing

Typed/handler source: `ticket_work_items_sign_in` at
`desktop/crates/ui-egui/src/tickets.rs:2800-2806` now calls
`account::request_account_panel` (`account/panel.rs:414-425`) instead of opening the
Assistant. It inserts the same panel request the title-bar entry consumes
(`account_button`, `panel.rs:273-307`), requests focus on `titlebar:account`, and starts no
account action. The title-bar account button remains the visible path. The page state adds
`workItemsAccountEntry` (`tickets.rs:2431`), derived from
`account_entry_shown` (`panel.rs:407-410`).

Page behavior when the entry is absent: `View.tsx:114` provides `AccountEntry` and
`ErrorNotice.tsx:6,21,39-49` suppresses the `sign_in` button, replacing it with
`ui.work_items_sign_in_unavailable` ("Signing in is not available in this app. Ask whoever
installed it to enable your account." / "此应用无法登录。请让安装此应用的人启用账户。"). No
control is offered where the title-bar entry does not exist, and the words say what to ask
for. No sign-in is ever started from the page message; only a trusted press in the account
panel can do that.

Tests (tests-only `29b40a88`, RED log `r17b1-item4-red.log`: old handler left the hidden
Assistant open):
- Host, real message, AI features off: after two real frames, `titlebar:account` is laid
  out, `dialog:report:account_panel_title` is visible, `account:sign_in` is offered, the
  Assistant is not opened, and no `SignIn`/`SignInWithBrowser`/`RetrySignIn` action is queued.
- Host, same message with a ticket opened large (`expanded` + selected): the same visible
  account panel and sign-in control, same no-sign-in assertion.
- Host: without an account entry, page state carries `workItemsAccountEntry=false`; the TS
  suppression is source/bundle-level (no browser fixture was edited).

## Checks and results

All logs are in `.dev/work-items-actions-evidence/r17b1-*.log`; each begins with the clean
SHA and ends with the real `EXIT=`. Commands used `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target
CARGO_BUILD_JOBS=4`, `--locked --offline`, no native `--target`.

- `cargo test -p intcad-project`: PASS (`275` unit + `11/18/80/67/17` integration + doc).
- `cargo test -p intcad-project --features test-support`: PASS (`275` unit + `11/18/80/68/17`).
- `assistant_web::goal_tests`: 119 passed. `assistant_web::work_items_record_tests`: 90
  passed, 1 ignored. `assistant_web::work_items_read_tests`: 10 passed.
  `assistant_web::new_project_`: 46 passed. `tickets_`: 85 passed.
- ui-egui: `locale_ids` 7, `web_text_order` 14, `notice_words` 4,
  `work_items_recovery_guard` 1 — all passed.
- `crates/project/tests/page_error_summary.rs`: 11 passed.
- `cargo clippy -p intcad-project --tests -- -D warnings`: EXIT=0.
- wasm check `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`: EXIT=0.
- bundle `build.mjs --check`: EXIT=0. `build.mjs --write` was run first; bundle/inventory are
  in commit `df7f214a`.
- `run-browser.sh`: `FAILED_RUNS=0`, EXIT=0.
- `python3 tests/test_product_attribution.py`: 14 tests OK.
- `inventory-audit.py`: `INVENTORY rows=1320 checked=1317 stale=0 verbatim_changed=0`.
- `git diff --check 834ea8ef..HEAD`: EXIT=0; tree clean at `cac2b87f`.

## Fix round 1 (task 1 review at cac2b87)

Task 1 ends at `44012d9b` (`Update indexed working hashes`) on top of the tests commit
`3bcc27a0`. Tree clean. RED was recorded on `3bcc27a0`; every final green log is on a clean
committed tree, and no `cargo clean` was run.

- **P2 — dirty-change classes.** `ActionError` now carries three typed dirty classes:
  `Dirty` (only saved changes `record_current` accepts), `OtherChanges`, and
  `UnfinishedChanges` (`action.rs`). `classify_dirty` reuses `try_unrecorded_changes` — the
  same eligibility predicate `record_current` uses — and also treats unmerged statuses or an
  active merge/rebase/operation as unfinished. Mixed checkouts take `OtherChanges`. New
  `Situation::OtherProjectChanges` / `UnfinishedProject` carry plain summaries and no action;
  `GitError` carries the same classes through goal/delivery/undo/restore paths.
  Tests: the recordable host test presses Record now and then confirms the same goal
  (`tickets_goal_confirm_with_saved_changes_names_recording_them_first`); an untracked note
  and a real conflicted merge each assert `other_project_changes` / `unfinished_project`,
  `action=none`, exact EN/ZH words, raw text only in details, and an unchanged goal ref.
  Project test `goal_closure_admission_does_not_offer_record_now_for_other_or_unfinished_changes`
  covers the same classes; the recordable project test records and re-admits the write.
  The `Writer::begin`/publication tests now expect `OtherChanges` for untracked files.
- **P3 — record-action gate when signed out.** `ErrorNotice` consumes
  `WorkItemsCanWrite`, supplied by `View.tsx` from the same `workItemsCanComment` the banner
  uses. A `record_now` notice while signed out becomes the existing sign-in route (or the
  account-unavailable text when no entry exists), never a Record now button the host would
  refuse.
- **P3 — detached wording.** New key `ui.work_items_baseline_not_on_normal_line` says the
  folder is not on the project's normal line of work, that version history cannot be started
  or continued here, and to ask whoever set it up to put it back; Check again remains the
  read-only re-check. EN/ZH; the old "earlier saved version" key is removed.
- **P3 — "commit" in retry.** `SavedNotRecordedForeignChanges` now says "Review or put back
  those changes, then use Retry." / "请检查或放回这些更改，然后使用“重试”。" and
  `visible_words_do_not_name_git_internals` forbids `commit`/`提交` for that family.
- **P3 — direct undo path.** `a_frozen_review_confirmed_after_an_undo_takes_the_direct_refusal`
  freezes a review, records the delivery, undoes it, and confirms the frozen review; the
  direct `DeliveryError::Undone` path is exercised and writes nothing.

Checks (logs `r17b1-fix1-*.log`): project default and `--features test-support` PASS; host
`goal_tests` 121, `work_items_record_tests` 90 (1 ignored), `work_items_read_tests` 10,
`new_project_` 46, `tickets_` 87; ui-egui 7/14/4/1; `page_error_summary` 11; clippy
`-D warnings`; wasm; bundle `--check`; browser `FAILED_RUNS=0`; attribution 14; inventory
`stale=0 verbatim_changed=0`; `git diff --check cac2b87f..44012d9b` clean.

Remaining concerns: no Windows/real window; the signed-out notice gate is source/bundle
level (no browser fixture was edited); a merge in progress without conflicted entries is
classified `OtherChanges` unless the operation markers are present, but it never offers
Record now.

## Gaps and concerns

- No Windows window and no real GUI acceptance (`intcad-e2e` was not run, per the brief);
  all evidence is headless Linux with real Git.
- Item 1 leaves the legacy import-clean check (`migrate::require_clean_import_base`) on its
  existing `Changed` wording; it is an import route outside the delivery/undo/comparison
  siblings named in the brief. Record-failure adoption also intentionally keeps
  `ForeignChanges` for "other project changes blocked recording".
- Item 1's `record_now` notice button is not gated by sign-in; after a sign-out a stale
  notice could still show it and the host would refuse with the existing Sign in refusal.
  The saved-changes banner itself is gated by `workItemsCanComment`. Not part of the observed
  signed-in state.
- Item 2's restore is a one-file restore from a delivery receipt (repeated per file), not a
  whole-delivery undo-of-undo; the wording deliberately says "the delivered files".
- Item 4's impossible-entry state is proven at host/page-state level; the actual button
  suppression is covered by the TypeScript source and bundle check, not by a new browser
  fixture.
- The shared target directory repeatedly served stale `intcad-project` artifacts (a missing
  `observed_head`, then missing new enum variants), producing misleading compile errors.
  I forced a scoped `cargo clean -p intcad-project` (and once `--target wasm32-unknown-unknown`)
  in that shared target; this may have removed other checkouts' `intcad-project` build
  artifacts, though no other package artifacts were cleaned. All final runs are green after
  a forced rebuild.
