# Plan 2 Task 8 — Work Items session journey and handoff

Base: Task 7 at `c90aacd2`. The test-ready in-app Assistant is the only enabled fixture transport. External MCP is verified by its write-hold tests. Production dispatch is still off.

Tests are in `5e607f2a` and `67d4d12e`; the enablement changes are in `2c1b72ad`. Clean `5e607f2a` exposed missing type rejection, missing approval metadata, and the notice surviving an account switch (`p2-8-checklist-red.log`). The first retry test stopped during fixture setup; corrected on clean `67d4d12e`, it reproduced the stale notice after a successful retry (`p2-8-retry-red.log`). All eight journey tests passed on clean `67d4d12e` before the enablement changes (`p2-8-journey-arrival.log`).

## Enablement checklist

| Item | Resolution |
| --- | --- |
| Single continuation | The existing request retains the parsed action, lease, and pins through bridge admission. Resume checks all live guards again. |
| Unapproved notices | Account changes discard stale cancellations, and a successful scoped write clears an unapproved notice. Created-copy outcomes remain scoped and retained. |
| Copy opened, rebind failed | Returns `opened_not_bound` with accurate guidance. Only failure to open uses the “did not open” notice. |
| Checked-out task publication | Ruled out: the checked-out task guard already refuses publication. Supporting a new reload path would broaden the operation. |
| History stdin deadline classification | Ruled out: the narrow classification race still fails closed and the inbox retries; the distinction is diagnostic. |
| Unresolvable unused URDF sidecar | Ruled out: keep the conservative refusal rather than duplicate the export planner. |
| Always allow (two entries) | Hidden in the native and web approval cards. The test seeds an existing remembered approval and verifies two prompts. |
| Approval copy | Names the action in English and Chinese. |
| Decoder types | Checks the advertised input shape before bridge billing. |
| Valid write coverage | The journey tests exercise the valid write shapes and typed outcomes, including a paid save through its original bridge journal. A valid integration-cancel request without an outstanding integration returns `REVIEW_REQUIRED`. |

The fixes in `2c1b72ad` reuse the existing request and notice stores. Approval presentation uses the same per-call flag on the native and generated web cards.

## Seven approved cases

| # | Case | Test (prefix `window_work_end_to_end_`) |
| --- | --- | --- |
| 1 | Volume and envelope pass; create ticket, open copy, edit, save, record, integrate, close and deliver | `measured_pass` |
| 2 | Envelope miss, pending Decision on reopen, human waiver for the exact tree, refusal after tree change | `miss_human_waiver_and_changed_tree` |
| 3 | Unmeasurable requirement remains uncovered and leads to a Decision | `uncovered` |
| 4 | Pending extraction contributes zero confirmed requirements until native human confirmation | `pending_then_confirmed` |
| 5 | Protected edits, self-confirmation, choosing a Decision, and file-tool writes are refused | `protected_changes` |
| 6 | Paid save records immediately; record-worker failure returns `savedNotRecorded` and keeps the original settlement | `paid_save_and_record_failure` |
| 7 | Signed-out write returns `AUTH_REQUIRED` and leaves refs unchanged | `signed_out` |

`window_work_end_to_end_replayed_comment_request` verifies that replaying the same action ID leaves the first record intact. `window_work_tool_matrix` verifies the refusal with production readiness off. The successful delivery compares exact trees after removing only the delivery receipt.

## Plan 3 inherits

- One shared, revisioned inbox for the Tickets panel and Assistant, including pending requirements, open Decisions, and incomplete evidence. The display is read-only until native controls are bound.
- Native `apply_human` owns requirement confirmation, Decision choice and exact-tree waiver, and delivery-target selection. Its requests carry the inbox generation and the reviewed item tip.
- The readiness contract is still closed. Plan 3 Task 11 must supply live human controls and readiness before the in-app bridge advertises or admits these tools in production. Task 8 validates owner-thread logic; real Linux and Windows acceptance belongs to Plan 4.
- The in-app tools are `work_item.list`, `inspect`, `history`, `gate`, `open_decisions`, `create`, `comment`, `edit`, `link_requirement`, `open_decision`, `check`, `integrate`, `integrate_publish`, `integrate_cancel`, `close_goal`, `deliver_goal`, `save`, and `start_contribution`. All names use the `work_item.` prefix. Writes require explicit per-call approval and use the original bridge journal. External MCP remains held for writes.

## Plan 2 gate

Clean `2c1b72ad`: journey (8), `window_work` (61), seven UI suites (119), project default (737), project `test-support` (746), MCP (14), and separate #174 and #193 regressions passed. Inbox budget held at 64 Git spawns for 12 goals and 218 for 50. Strict project Clippy, desktop and CLI checks, wasm, bundle `--check`, attribution (15), source inventory (1,326 checked, zero stale), and `git diff --check c90aacd2..HEAD` passed. Logs: `p2-8-*.log`.

Whole host ran once: 875 passed, 4 failed, 1 ignored (`p2-8-whole-host.log`).

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` — known unapplied texture-delta failure.
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme` — known black theme assertion.
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working` — known unapplied texture-delta failure.
- `keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it` (#174) — lock reacquisition failed at `keyring_store.rs:96`, the same symptom and location as `p2-3-baseline-host.log`. Both isolated runs passed, including after the whole-host run. #193 passed both in isolation and within whole host.

The ignored host test was `assistant_web::work_items_record_tests::record_after_ref_read_failure_child`, a fixture launched by its parent test.

<details>
<summary>Ignored project tests (same 27 in both modes)</summary>

All are subprocess fixtures invoked by their parent tests.

- `work_items::action::tests`: `adoption_after_ref_child`, `adoption_branch_race_child`, `adoption_concurrent_index_child`, `adoption_fifo_swap_child`, `adoption_hook_child`, `adoption_identity_missing_child`, `adoption_interrupt_child`, `adoption_journal_remove_child`, `adoption_late_index_hook_child`, `adoption_staged_other_child`, `delivery_auto_crlf_child`, `interrupt_import_child`, `interrupt_publication_candidate_child`, `interrupt_publication_child`, `interrupt_writer_child`, `trusted_command_filter_child`, `trusted_command_hooks_child`.
- Other Work Items fixtures: `contribution_identity_missing_child`, `archived_undo_child`, `checked_out_delivery_crash_child`, `history_pipe_child_fixture`, `old_git_floor_child`, `integration_start_symlink_child`, `interrupt_guard_child`.
- Integration subprocesses: `panel_delivery_text_undo_scratch_child`, `resume_checkpoint_in_child`, `third_editor_child_waits_for_eof`.

</details>

## Merge of 43241f4d

Merge `8a012b44` keeps `2c1b72ad` as first parent and `43241f4dc6dbb602f2a9f6c99e2fb6e0536c3721` as second parent. The final merge preserves the inventory's existing row order.

| Conflict | Resolution |
| --- | --- |
| `desktop/crates/ui-egui/src/tickets/goal.rs` | Kept W12's Read/Confirmation/Publication phases and cancellation for closure. Starting a confirmation clears the previous panel notice at the exact checkout/design/account key, preserving Assistant cancellations and created-copy notices. |
| `desktop/crates/ui-egui/src/tickets.rs` | Save, the Save As picker, and Quit read the same live checkout owners. The paid Assistant request holds the affected checkouts while waiting for admission and during the write; Quit keeps polling it. |
| `desktop/crates/project/src/work_items/action.rs` | Kept both batched payload reads and W12's index refresh before all four two-tree checkout operations. |
| `desktop/SOURCES.tsv` | Took the union and recomputed working hashes; frozen hashes and rights metadata stayed intact. |

Undo notices retain W12's design names in English and Chinese. The added `window_work_confirmed_write_holds_save_and_quit_through_bridge_admission` regression checks that an unapproved request does not block saving, approval blocks Save and the Save As picker, and Quit lets the original write finish once before closing.

On clean `8a012b44`, the W11/W12 goal suite (182), `record_quit` (3), in-app journey (8), `window_work` (62), Task 4 save (16), and Task 5 inbox (16), human-only (2), and budget (5) passed. Inbox stayed at 64/218 Git spawns for 12/50 goals. Tickets (137), Work Items (201, one ignored), and Assistant ticket writes (58) passed. Bundle `--check`, attribution (15), inventory (1,326 hashes, zero stale), and `git diff --check` passed. Final evidence uses `p2-merge-43241f4-*-final.log`.

All seven formal UI suites passed (119). The project crate passed in default mode (737) and with `test-support` (746), each with the same 27 ignored subprocess fixtures listed above. MCP (14), strict project Clippy, and wasm passed.

Whole host ran once on `8a012b44`: 886 passed, one ignored, and the three known failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Both #174 and #193 passed in the whole-host run. The ignored host test is the same record subprocess fixture listed above. The branch is clean.
