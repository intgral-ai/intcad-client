# Task 8 — Delivered result and undo

The goal reads its explanation from the verified delivery receipt. The receipt, requirement definitions, and input pins refer to the exact delivered version. The explanation neither reruns checks nor reads live decisions. The history worker also supplies the exact receipt and current target generation to the read-only model and human-only undo routes.

## What the person reads

| Evidence | Result |
| --- | --- |
| App-measured pass | Requirement title, passing status, and recorded volume or envelope with units. |
| Human-checked | Requirement title and the person who checked it, from the receipt's exact accepted-row set. |
| Waived, matching decision version recorded | Requirement title, person and reason from the verified decision version, with its recorded measurement if available. |
| Waived, decision details unavailable | The receipt records a waiver. The person and reason are unavailable. A live decision cannot supply them. |
| Unchecked | Requirement title and “Not checked.” |
| Legacy / missing | The verified delivery and its recorded attribution remain visible; evidence is unavailable. |
| Malformed / stale | Unusable evidence is unavailable. The app does not substitute measurements or a newer version. |

The delivered model, acceptance review, and decision review share the detached camera controls. Signed-out visitors can read the result and turn the delivered model. Undo runs through the existing publication owner and changes the result only after verification. An uncertain target stays held until recovery verifies it. After a verified undo, the panel says Stopped when continuation is unavailable.

## Undo refusal-to-test map

| Refusal or boundary | Evidence |
| --- | --- |
| Wrong receipt, generation, or expired view | `deliveryWhyAndUndo`, `tickets_delivery_host_drops_ready_confirmation_on_rail_close_and_rejects_old_page`, `tickets_snapshot_host_refresh_retires_ready_or_working_snapshot_without_releasing_the_worker_or_ids` |
| Changed or unsaved target / in-flight edit | `tickets_delivery_and_undo_refuse_unsaved_edits_in_the_checked_out_target`, `tickets_delivery_confirmation_rechecks_the_guard_before_publishing`, `tickets_delivery_preview_guard_refusal_is_a_failed_page_reply`, `panel_delivery_change_refuses_late_moves_and_symbolic_targets_even_at_the_same_oid` |
| Signed out, agent caller, or account changed after admission | `revoked_writer_refuses_parked_undo_preparation`, `revoked_writer_refuses_parked_delivery_undo`, `tickets_result_host_account_transition_drops_a_pending_confirmation`, `panel_undo_and_one_file_restore_name_the_person_and_refuse_an_agent` |
| Unsafe path or configuration | `windows_unsafe_name_in_old_history_is_explicitly_refused_for_undo_and_restore`, `panel_delivery_undo_does_not_execute_configured_drivers_or_signers` |
| Later edits conflict, or wrong parent | `panel_delivery_undo_reports_overlapping_edits_as_a_conflict_without_publication`, `panel_delivery_restore_then_undo_accepts_only_proven_mainline_omissions` |
| Target open elsewhere, another writer, or unfinished checkout | `panel_delivery_change_refuses_a_late_linked_checkout_and_cooperating_writer`, `panel_delivery_change_refuses_a_target_owned_by_a_detached_rebase` |
| Read limit or incomplete local objects | `panel_delivery_owner_refuses_a_journal_inventory_over_budget`, `panel_delivery_result_fix_refuses_a_partial_clone` |
| Concurrent Save / Save As / Quit | `tickets_confirmed_undo_preparation_blocks_ctrl_s`, `tickets_confirmed_undo_preparation_blocks_ctrl_shift_s`, `tickets_caption_quit_waits_for_an_admitted_restore_but_not_for_checkout_verification`, `record_quit` |
| Missing read-back or lingering hold | `an_unverified_notice_and_its_hold_outlive_a_newer_delivery`, `panel_delivery_change_lost_ack_is_recorded_after_a_fresh_ref_check`, `forced_uncertain_and_needs_recovery_notices_keep_the_hold_and_survive_the_project` |
| Exact model and verified undo after reopening | `panel_delivery_result_reads_evidence_and_undoes`, `tickets_undo_notice_replaces_the_delivery_notice_after_the_reload`, `deliveryWhyAndUndo` |

## Red and green

- RED `fc8a1052`: native `panel_delivery_result` returned no delivery receipt identity; the unchanged bundle's `deliveryWhyAndUndo` showed no recorded measurement. See `p3-8-native-red.log`, `p3-8-browser-red.log`, and `p3-8-browser-inputs-red.tar.gz`.
- GREEN preflight: `panel_delivery_result` passed in the host and project, including measured, human-checked, unchecked, legacy, malformed, and stale evidence. `check-panel.mjs`, `check-acceptance-review.mjs`, and `check-preview-review.mjs` passed in EN/ZH on all three preflight runs.
- Implementation `e8cca621`: native groups passed (345 tests), all seven browser fixtures passed across three EN/ZH runs, and bundle verification, attribution (15 tests), and inventory (1,326 files, zero stale) passed.
- Follow-up `92f9540f`: the browser exercises the exact signed-out model route and its camera message as well as verified undo. The resulting-version view folds paths and technical records, and the delivered-model copy describes its interactive read-only view. The optional TypeScript comparison found no new diagnostics against `2de252af`; the standalone check still reports 70 baseline diagnostics (`p3-8-type-regression-green.log`).

## Final verification

All focused checks ran on clean `92f9540f5aea3e98c4778e8a416ae52d7c664d9e`.

- `p3-8-native-green.log`: 345 passed. Includes `panel_delivery_result`, `tickets_delivery_and_undo`, delivery, undo, restore, closure, recovery, W11/W12, `record_quit`, `window_work`, and signed-out route coverage. The known fullscreen viewport case was left to the whole-host run.
- `p3-8-browser-green.log`: seven fixtures passed in EN/ZH on three runs each. `p3-8-browser-inputs-final.tar.gz` contains their exact inputs and locales.
- Project default mode: 746 passed, 27 ignored. Project `test-support`: 755 passed, 27 ignored. UI: 119 across seven suites. MCP: 14 passed. Both strict project Clippy modes and wasm passed.
- `p3-8-static-green.log`: bundle reproduced byte for byte; attribution passed 15 tests; inventory checked 1,326 files with zero stale hashes.
- The single whole-host run at the final SHA (`p3-8-whole-host-final.log`) had 922 passes, one ignored test, and the same three failures as the Task 7 baseline (exit 101):
  - `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
  - `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
  - `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

## Simpler alternatives

Use the existing verified receipt and undo path. A separate evidence history or recomputation would introduce another source for the same old result. The writer pins waiver decisions at publication; older receipts cannot reconstruct them from a live decision.

## Review fix 1

- RED `5764fea7`: the native result omitted verified closure checks and the verified waiver's author/reason; the browser could not select the delivered design in the presence of a same-name file.
- Fix `716f5cdd`: uses the verified closure reader with exact receipt matching, stores verified waiver versions in the delivery event, and selects the delivered design by exact project path. The real-Git waiver test supplies the author/reason through native projection; the browser covers unavailable waiver details and the same-name path case.
- Focused closure evidence (3) and host result/undo (2), both project modes, and bundle verification passed. The browser run reproduced only the two pre-existing Task 9 RED assertions. See `p3-8-fix1-*-final.log`.

