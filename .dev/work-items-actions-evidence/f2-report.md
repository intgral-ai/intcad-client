# F2 — desktop host final-review fixes

Base `635513fa833e1b7ece626d32aaa297a82e843667`, branch `feat/work-items-f2`, in `intcad-client-wi-p2t3`.

1. **B1, originating activation.** The page stamps every Tickets message. The native door uses the existing access table to require and verify activation for writes; legacy reads retain their equality check. On `5fe58c9a`, the stale-activation matrix reached definition dispatch instead of being refused. Its current-activation acceptance coverage includes the existing valid legacy, definition, requirement, comparison, recovery and contribution fixtures.
2. **B2, deferred writes.** The parked recovery removed its journal after revocation on `cc0bb2cb`. The fixed test proves recovery and Record now report a typed sign-in refusal without changing project evidence. The worker audit and remaining scope are below.
3. **B3, Inspect.** `7034d2c4` refused signed-out Inspect. The green pin reads the saved file's comparison hashes without changing the project; checkout, owner, busy and stale-selection rules still apply.
4. **A2-3 / C6 / C16, recovery settlement.** On `eefc7461`, recovery left an unverified record status and also released an unresolved manual hold. The tests cover a verified landed adoption, a verified saved-but-not-recorded adoption, and a second Recover while the manual archive remains. Cleanup never clears checkout-wide holds if any archive or journal is unresolved.
5. **A2-5, archive restore.** The pre-fix test restored bytes and recorded them while the reopened tab still held the old model (`f2-a2-5-red-model.log`). The fix uses the existing reload queue for the installed paths; the test checks both a shown tab and a tab reopened through the dialog and then left inactive. It also checks that the sibling tab stays intact.
6. **A2-6, normal Quit.** The structural RED test shows the native exit path did not drain record work. The native path now uses the same tested shutdown routine that drains the pending Save and an already-running record, with a shared 10-second record deadline. The tests reopen the design and verify the saved version and an empty saved-changes banner.
7. **A2-8, recovery guard.** The direct guard test was red for `paused_recovery.clear()`. The path comparisons now operate on `Path` values; a temporary disabled access in `tickets.rs` exercises the real source walker separately from the direct token tests.

## Page-started write workers

| Path | Boundary |
|---|---|
| Explicit Recover, Recover anyway, Recover lock | The captured writer is checked after opening and verifying the checkout, before `recover_tracked`. |
| Record now | The captured writer is checked in the project layer's existing final checkout callback, after the saved-change read and before adoption. |
| Retry record | The captured writer is checked after checkout verification and before `snapshot_saved`, the first mutation-capable call (which writes the blob). |
| Goal closure, delivery undo / one-file restore | The owner rechecks the live account between preparation and publication. The publication worker then verifies its checkout, but currently does not recheck the writer. The implementation is in `tickets/goal.rs`, outside the brief's file fence. |
| Contribution start | The worker checks its captured checkout before the writer lock and again before creating a contribution. The callback does not check the writer. The implementation is in `tickets/contribution.rs`, outside the brief's file fence. |
| Confirm formal delivery, publish comparison, archive Restore / Keep / Discard | These calls run synchronously on the native owner, through the activated page door. Archive Restore's resulting record is part of its already-started transaction; ordinary Save's record has no account writer. |
| Legacy attachment picker | The callback already rechecks both captured writer and activation before attaching. |

Comparison and history readers, Inspect and contribution planning have no project write boundary. Setup/identity confirmation is part of the separate dialog package. The checkout's existing automatic project-open admission remains unchanged.

## Browser and bundle

`2bfa037f` contains the generated bundle and its inventory only. The bundle check passed. The unedited shared R23 fixture stopped at its old exact expectation that the Tickets Sign in message has no activation (`f2-browser.log`). The F2 private copy expects the stamp and also checks it on create, edit and requirement writes; that run passed (`f2-browser-activation.log`). The shared fixture was left intact.

## Native verification

At `62f96206`, the eight focused host invocations passed: `record_` 133 (one ignored); `tickets_` 117; Assistant ticket writes 58; Goals 145; Work Items record 119 (one ignored); Work Items read 11; Contributions 10; New Project 59. Recovery guard (3), locale IDs (8), and notice wording (4) passed. The working-tree guard probe in `f2-a2-8-red-temporary.log` failed with `src/tickets.rs: paused_recovery`; the script restored the file and the clean suite passed.

The wasm check passed. The unchanged eight-test R23 selection passed all 50 concurrent runs (`f2-stress-final.log`), with no ownership-test failure.

The single whole-host run had 763 passed, one ignored, and exactly the three expected failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

#174 did not appear.

## Committed handoff

Review range: `635513fa..ce423745`. The working tree is clean; the last commit changes only the seven indexed hashes in `desktop/SOURCES.tsv`. The following commits carry the item fixes (the range also contains the preceding regression commits):

| Item | Fix commits |
|---|---|
| 1 | `ebe25442` |
| 2 (in-fence routes) | `8e27415c` |
| 3 | `2a056305` |
| 4 | `5a9b0afb`, `aaa34c3b`, `ef75ab0b`, `62f96206` |
| 5 | `cd33dca0`, `2e6fa040` |
| 6 | `198c81e9` |
| 7 | `7d77acea` |
| Bundle / hashes | `2bfa037f` / `ce423745` |

At the initial handoff, B2 was still open for goal closure, delivery undo/restore, and contribution start because their worker boundaries fell outside the original file fence.

## B2 completed

The follow-up fence included `tickets/goal.rs` and `tickets/contribution.rs`. On the tests-only commit `9a400a2c`, all four parked-writer cases failed because the revoked worker changed the project (`f2-fix1-red-*.log`). The fix is `9ef7d137`. The regressions check project evidence, the typed `sign_in` refusal, release of ownership and holds, and a successful retry after sign-in. Separate existing goal and restore tests park **after** the writer check where they need to demonstrate that an admitted transaction finishes across an account transition.

| Page-started path | Writer boundary |
|---|---|
| Goal closure, delivery undo, one-file restore | Captured at owner admission. The publication worker verifies the checkout, then calls `may_start()` once before entering the project publication job. The job still performs its own stale reads before acquiring its writer lock; there is no host callback at that internal lock boundary. |
| Contribution start | Captured at start. The worker checks once inside the first `run_verified` callback, after planning and checkout verification, immediately before the project writer lock. The second callback still verifies checkout identity and carries forward the writer decision. |
| Explicit, forced and lock recovery | After opening and verifying the checkout, before `recover_tracked`. Project-open automatic recovery uses its own admission. |
| Record now | In the final checkout verification callback, before adoption. |
| Retry record | Before entering `snapshot_saved`, the first mutation-capable project call. |
| Legacy attachment picker | At callback return, with the captured writer and originating activation, before attaching. |
| Archive decisions, formal delivery confirmation and comparison publication | Synchronous native owner writes through the Tickets page door. A restore's follow-on record belongs to its admitted action. |
| Inspect, contribution planning, comparison/history/preview readers | Read-only, with no project write boundary. |
| Ordinary Save and its record | An ordinary Save record uses local Git identity. The account writer is required for the separate Tickets closure Save admission. |

Existing signed-in passes include `tickets_goal_host_ready_worker_can_publish_in_the_still_visible_frame`, `tickets_undo_notice_replaces_the_delivery_notice_after_the_reload`, `tickets_restore_notice_survives_the_reload_and_replaces_the_delivery_notice`, and `contribution_plan_start_open_use_the_exact_page_payloads`.

The focused runs at `9ef7d137` passed: `tickets_` (117), Goals (148), and Contributions (11).

The requested `run-browser.sh` run passed all 18 runs on the unchanged bundle (`f2-fix1-browser.log`). The six shared fixtures do not provide `ticketActivation`, so none fails without the patch. The earlier failure was in the standalone `r23-browser.mjs`, outside both fixture directories, which does provide activation. `f2-fixture.patch` applies with `patch -p1` from `work-items-actions-evidence/browser`; it adds the activation-aware Sign in assertion to `check-record.mjs`. The patched scenario passed on a private copy (`f2-fix1-browser-patched.log`); neither shared fixture folder was edited.

The eight-test stress loop passed 50/50 and the wasm check passed. The single whole-host run had 767 passed, one ignored, and these three expected failures (`f2-fix1-whole-host.log`):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

#174 did not appear. Follow-up review range: `ce423745..71ea8fc8`. The last commit changes only `desktop/SOURCES.tsv`, refreshing the only already-indexed source changed in the follow-up (`tickets.rs`). The tree is clean; all ten follow-up log boundaries and the source hash were verified.
