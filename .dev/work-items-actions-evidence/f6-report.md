# F6 — final Work Items fixes

Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-p2t3`, branch `feat/work-items-f6`, base `7ce7bf6f5aa69630690b645099d13231d516cd10`.

| Item | Result | Commits and RED evidence |
|---|---|---|
| 1 — Publish to the open task | The refusal and disabled Publish use the same factual sentence. The project gate checks the on-disk task reference. File → Open, closing a design tab, and opening a contribution in a new window do not change that reference in the task's folder. The host test confirms successful publication only after the fixture explicitly leaves the task by changing the reference outside the app. | Test `f23a283b`; `f6-1-red.log` shows the old instruction. Fix `f192cec4`. |
| 2 — Unrecordable path | The same EN/ZH sentence covers both the design name and its enclosing folders. The host test covers `a:b.sc` and `a:b/Box.sc`, with neither Retry nor Record now for that path. | Test `8f8175f3`; `f6-2-red.log` shows the filename-only guidance for `a:b/Box.sc`. Fix `52f5af0e`. |
| 3 — Pending definition | Header Back is withheld while create or edit waits or is uncertain. Same-version pushes and unrelated receipts preserve the draft and request; the original matching receipt settles it. The verified reread settlement remains available. | Test `069532fc`; `f6-3-red.log` found Back during a pending create. Fix `52c0be3e`. |
| 4 — Record now recovery | After journal settlement, Record now can read the checkout again with no `Cleaned` result in that pass. A stable tip and no tracked changes settle as recorded; tracked changes settle as not recorded with the existing Record now banner. Failed status or tip reads leave the retryable warning. | Test `71380035`; `f6-4-red.log` shows the second check stranded after the first status read failed. Fix `35411280`. |
| 5 — Partial discovery | The read counter stays unchanged when any discovered tip has a definition read error. A complete reread advances it. | Test `1f7c38d6`; `f6-5-red.log` shows a partial list advancing the counter. Fix `74366bd2`. |
| 6 — Source disposition | The real `App::on_exit` regression constructs the concrete navigation fields without starting the hardware readers. Neither native type has an existing inert constructor or `Default`; the production `start` methods launch readers and SpaceMouse can start a macOS driver client. Both rows therefore become `derived` and document the test-only constructors. `desktop/SOURCES.md` has no app-wide byte-exact assertion; it identifies the per-file dispositions as the record. | Existing full-inventory test and audit reproduced both invalid `verbatim` entries in `f6-6-attribution-red.log` and `f6-6-inventory-red.log`. |

## Final sentences

| Key | English | 中文 |
|---|---|---|
| `ui.work_items_publish_open_task` | This task is open in this window, so the compared result cannot be published to it here. | 此任务已在此窗口中打开，因此无法在这里将比较结果发布到此任务。 |
| `ui.work_items_saved_design_name` | The design was saved, but its name or a folder name in its location cannot be kept in version history because the design would not open on every computer; save it under another name or in another folder. | 设计已保存，但设计名称或所在位置的文件夹名称会导致设计无法在所有电脑上打开，因此不能记入版本历史；请换个名称或保存到其他文件夹。 |

Bundle-only commit: `7e4a9ebe`. The browser regression is `desktop/packages/assistant-web/tools/check-definition-pending.mjs`. `f6-f5-browser.patch` updates the standalone F5 script's old wording assertion; it is relative to this evidence folder. The shared fixtures were copied from `browser-final/` to `browser-f6/` without edits.

## Final verification

Delivered range: `7ce7bf6f..31e81a9b` (12 commits). The last commit changes only `desktop/SOURCES.tsv`: five refreshed working digests and two corrected dispositions. The branch is clean; all 29 F6 logs begin with a clean committed SHA and end with `EXIT=<n>`.

| Check | Result |
|---|---|
| Focused host at `7e4a9ebe` | `record_` 138 passed / 1 ignored, `tickets_` 123 passed, Goals 151 passed, Work Items record 124 passed / 1 ignored. |
| UI and project checks | `locale_ids` 8, `notice_words` 4, `web_text_order` 14, `work_items_recovery_guard` 3, `page_error_summary` 14; all passed. |
| Browser and bundle | Pending create and edit passed. All 18 shared-fixture runs passed. R23, F2 activation, patched F4 and the private F5 copy passed. Original F5 stops at its old open-task sentence (`f6-f5-browser-original.log`); `f6-f5-browser.patch` updates that one assertion. Bundle `--check` passed. |
| Attribution and inventory at `31e81a9b` | All 15 attribution tests passed. Inventory: 1,323 rows, 1,320 checked, `stale=0 verbatim_changed=0`. |
| Whole host at `7e4a9ebe` | 782 passed, 4 failed, 1 ignored (`f6-whole-host.log`), run once. #174 passed. |

The three known whole-host failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The fourth failure was `assistant_web::work_items_record_tests::recovery_archive_multi_file_confirmation_uses_every_digest`: it got `injected replacement failure at 1` from the pre-existing process-wide hook armed by the parallel rollback test. Both passed in the two focused host suites and in the serialized archive rerun (`f6-archive-serial.log`, 12 passed). The hook and archive code are unchanged in F6.

## Shared test hooks

The archive route calls `recovery_archive` from the Tickets dispatcher. `run_archive_write` invokes the closure directly; `restore_recovery_archive_tracked` reaches `write_restored_files` before the dispatch returns. The replacement loop can therefore take its hook from the calling thread after staging. The Inspect route takes its gate on the owner thread before it spawns the reader.

| Hook | Scope and reason |
|---|---|
| `action::TEST_FAIL_REPLACE` | Thread-local, taken once when the replacement loop starts. The rollback test no longer needs to reset a global switch. |
| `work_items_record` Inspect gate (formerly `TEST_INSPECT_GATES`) | Thread-local, taken before spawning the Inspect worker. Another test's owner cannot take that gate. |
| `action::TEST_FAIL_AFTER_REF` | Global but only read by its own armed fixture: the sole setter runs in an ignored child test launched by exact name in its own single-test process. Its Save worker runs in that process. |
| `panel::TEST_BEFORE_CHANGE_LOCK`, `panel::TEST_READ_FAILURES` | Fixture-scoped: checkout path (and phase for the writer gate). |
| `panel_goal::TEST_FORCE_UNCERTAIN`, `panel_history_change::TEST_FORCE_OUTCOMES` | Fixture-scoped: checkout path, consumed by that checkout's publication. |
| `work_items_record::TEST_RECOVERY_OUTCOMES`, `TEST_LOCK_OUTCOMES` | Fixture-scoped: `RootKey`, taken by the matching recovery worker. |
| `goal::TEST_PANIC_NEXT_PUBLICATION`, `TEST_FAIL_PUBLICATION_SPAWN`, `work_items_read::TEST_GATES` | Fixture-scoped: checkout path or `RootKey`, consumed only for the matching checkout. Read-start instrumentation (`TEST_STARTS`) is also keyed by `RootKey`. |
| Publication failure, definition commit, Git fault/budget, Save/record and recovery launch hooks | Already thread-local. When the operation runs elsewhere, the owner takes its hook before launching the worker. |

The project contribution gate `GATE_CLOSED`/`GATE_OPENED` is compiled only for `cfg(test)` project unit tests, not for `test-support` or the native host. It is outside the host injection changes. Native GTK/commit-gate counters observe activity; they do not inject faults.

Deterministic regressions: `f6-hook-replace-red.log` reproduced leakage to a second restore thread and `f6-hook-replace-green.log` passed after the fix. `f6-hook-inspect-host-red.log` reproduced a different project's Inspect stealing the gate. The initial UI-lib attempt (`f6-hook-inspect-red.log`) could not compile the existing UI unit-test target because two test modules are absent; the test was moved to the native host and verified there.

The baseline loop at `31e81a9b` ran 30 times: two failed with the shared replacement injection in `recovery_archive_multi_file_confirmation_uses_every_digest`. `f6-hook-before.log` contains the complete loop and `EXIT=1`; the outer wrapper reported a parsing error after closing that log because its file was edited to add the F7 prefix while the loop was running. The post-fix loop at `c5b40730` passed all 30 runs (`f6-hook-after.log`, 139 passed / 1 ignored per run), including the native Inspect isolation regression. It used a private snapshot of the host binary so subsequent F7 builds could not change it between runs. No indexed files changed in the hook fix.

The single hook-stage full run (`f6-hook-whole-host.log`) had 782 passed, 5 failed, 1 ignored. There was no archive or Inspect failure. Besides the three baseline failures named above, two tests read the live F7 TypeScript source from disk while running the hook-stage binary, and therefore expected its new `workItemsRecordCheckSettled` key from the older binary: `assistant_web::goal_tests::tickets_page_strings_cover_every_key_the_page_declares_in_english_and_chinese` and `assistant_web::goal_tests::tickets_work_items_words_never_show_a_raw_locale_key_in_english_or_chinese`. The hook-stage full run was not repeated; the final F7 whole-host run uses matching source and binary.

## F7

| Item | Result | Regression |
|---|---|---|
| Leave an unsettled definition | Back returns to the list while one mounted, hidden form retains the create or edit draft and its original request. The retained-draft button reopens it. A reply or complete reread can settle it even while hidden. No other definition can be started while the draft is parked. | `072d234d` / `f7-1-red.log` pinned the missing Back control; `5665035b` / `f7-1-green.log` cover both create and edit, a non-advancing reread, timeout while away, unrelated receipts, and matching settlement. |
| Only claim a verified record | Recovery provides the exact commit of a verified landed adoption, or its existing verified not-landed result. The CLI keeps the existing `cleaned` wire outcome. When no single verified adoption is available, a clean read ends in the neutral state without a commit claim or action. Dirty tracked changes and failed reads keep their existing Record now or Recover paths. Named-Save comparison is unchanged. | `78dda695` / `f7-2-red.log` reproduced the false Recorded and the lost verified nonpublication result. Fix `ba4611f1`; coverage includes the restored old design, a previous verified nonpublication with a failed read, both EN/ZH notices, and both same-pass verified outcomes. |

Neutral wording, `ui.work_items_record_check_settled`:

- EN: No saved changes are waiting to be recorded. The earlier recording could not be verified.
- ZH: 没有等待记录的已保存改动。之前的那次记录无法核实。

Bundle-only commit: `6ce93f61`. `bc021e5a` covers the neutral state in the native Retry dispatcher. The original F5 browser script still has the F6 wording mismatch; use the same documented private wording patch. The F5-patched F4 standalone script expected Back to be absent while uncertain; `f7-f4-browser.patch` updates that case to leave, resume, and receive a matching reply while away. The private copy passed. All 18 shared-fixture runs passed using an unedited copy of `browser-final/`.

Final branch: `feat/work-items-f6` at `43c57e2e` (clean). The hook fixes are `31e81a9b..c5b40730`; F7 is `c5b40730..43c57e2e`. The last commit only refreshes the five indexed working hashes. All seven hook logs and 28 F7 logs have a commit SHA first and an `EXIT=<n>` footer.

| Verification | Result |
|---|---|
| Focused host at `bc021e5a` | `record_` 140 passed / 1 ignored, Work Items record 126 passed / 1 ignored, Work Items read 14 passed. |
| Project and UI at `bc021e5a` | Both project modes passed, including `page_error_summary`. Locale IDs, notice wording, text order and the unchanged recovery guard passed. |
| Browser and bundle at `6ce93f61` or later | Pending create/edit, all 18 shared runs, R23, F2 activation, both private standalone copies, and bundle `--check` passed. |
| Whole host at `bc021e5a` | 785 passed, 3 failed, 1 ignored. Only the three baseline failures named above remained; both hook-stage locale mismatches passed with the matching source. #174 passed. |
| Attribution and inventory at `43c57e2e` | 15 tests passed; `stale=0 verbatim_changed=0`. |
