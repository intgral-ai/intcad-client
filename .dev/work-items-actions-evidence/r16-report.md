# R16 report (PR #145) — rolling checkpoint

Branch `feat/work-items-desktop-actions`, base fff94d3. Commit locally only.

## Commits
- `783abe0864d210dad04191ae2bf6a58fa23b61d9` — tests-only RED commit (test instrumentation under test-support plus new tests; no behavior fix).
- `80002a3de109e79014f081fb5e7c6ec440f48a48` — implementation: recovery holds on failure, per-root holds, save/publication exclusion both orders, one owner-operation gate, worker Inspect/lock recovery, always-run polling, direct exact-ref check, locale keys.
- `83d5d59f6dd49904f26a090ae6749f6ebd44af2e` — gate the host-only Inspect busy probe behind test support.
- `e957cbf3b74df58900d8066d6adabb6622ffde8e` — final commit: test that a recovery request waits for a save in the same checkout.

## RED evidence (on 783abe)
- `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r16-red-host.log` — 6 behavioral failures, 1 pre-existing pass; `EXIT=101`.
- `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r16-red-project.log` — project-switch hold failure; `EXIT=101`.

## Green evidence (on e957cbf, clean)
- `r16-green-host.log` — 10 targeted host tests (including both save/recovery orders); `EXIT=0`.
- `r16-green-project.log` — 4 targeted project tests; `EXIT=0`.

## Final checks (on e957cbf, clean)
- `r16-final-project.log` `EXIT=0`; `r16-final-project-support.log` `EXIT=0`
- `r16-final-host.log` `EXIT=0`; `r16-final-mcp.log` `EXIT=0`; `r16-final-locale.log` `EXIT=0`
- `r16-final-clippy.log` `EXIT=0`; `r16-final-desktop-cli.log` `EXIT=0`; `r16-final-wasm.log` `EXIT=0`
- `r16-final-solidcraft.log` `EXIT=101` with exactly the three known baseline failures:
  `msaa_tests::a_fresh_install…`, `nav_bridge::tests::each_frame…`, `viewport_tests::fullscreen_bar…`
- `r16-final-browser.log` `EXIT=0` (`FAILED_RUNS=0`); `r16-final-hygiene.log` `DIFFCHECK=0`, `EXIT=0`

## Per-item verdict
- P1-a FIXED: `poll_recovery` clears holds only on `Ok`; `Err`/stopped keeps holds and shows the banner error. `Panel::clear_recovery_holds` retains only the given root (`panel.rs:794`).
- P1-b FIXED: `save_job::start` refuses every save/Save As into a checkout owned by a publication/recovery (`save_job.rs` guard + `tickets::work_items_save_blocked`); reverse order refused at `goal::receive` and again at deferred admission in `goal::complete` (save/record/load/edit in flight).
- P2-c FIXED: one `owner_operation_busy` check refuses recover, inspect, lock-recover, record-now/retry, force and goal/delivery confirmations with `WaitForOperation`.
- P2-d FIXED: goal and delivery publication completions carry the admitted root (`GoalPublicationJob`/`Completion::root`, `DeliveryChangePublicationJob`/`Completion::root`); panel holds are keyed by `(root, item/target)`; project switch keeps old-root holds.
- P2-e FIXED: recovery (and Inspect/lock) workers request a repaint through a cloned `egui::Context`; `poll_background` runs from `SolveApp::logic` (always-run) and the Tickets tick.
- P2-f PARTLY: Inspect and lock-recover now run on workers with root/generation drop and the existing “Checking unfinished work…” state. The contribution scan is BLOCKED: it is built synchronously inside the panel read model (`panel.rs:1745` `detail(...)`, `panel.rs:2107` `detail`, `panel_compare.rs:56` `contributions`), and the checkout header label does another 5 s/512 + 1 s/1 probe (`panel.rs:2050-2058`). Moving it needs a pending-contribution read-model/generation split, which this round did not attempt.
- P3-g FIXED: `panel_goal::exact_ref` now uses one direct `rev-parse --verify --quiet` probe under the caller’s 1 s/1 budget instead of `direct_history_branches`.
- P3-h FIXED: per-handle fact-clear assertion via `Git::test_clear_count` (test-support); failed-recovery keeps holds; hidden-view uncertain publication keeps its hold; switch-project-while-publishing root keying.

## Assertions changed
- `recovery_runs_off_the_owner_and_reconciles_after_the_view_closes`: duplicate recovery error now `Wait...` instead of `already running` (P2-c unifies refusals under `WaitForOperation`).
- `record_reopen_banner_lists_saved_changes_and_record_now_commits`: Inspect is now asynchronous, so the test waits for `work_items_inspect_busy` before reading `inspect`.
- `a_live_lock_in_another_process_is_never_stolen_from_the_desktop`: lock recover is now a worker; the test waits for completion and reads the banner error instead of expecting a synchronous `Err`.
- New tests assert a wait status containing “recording” rather than “non-error” status, because the refusal is reported as an error status.

## Unresolved risks
- The contribution scan/header label still runs Git on the window thread (see P2-f above).
- `file_tree::save_copies`/`create_blank_design` call `session.execute("file.save_as")` directly. They only write dirty designs or a new blank file; dirty designs cannot normally exist while a publication is admitted (edits are refused), but this is not covered by the new save guard.
- Publication completion is polled by `assistant_web::logic` only while the Tickets page is the active page; a switch to the Assistant page can defer reconciliation (the worker still requests repaint).
- `force_recovery` still calls the synchronous banner tick; not moved in this round.
- P2-f Inspect test was added with the implementation, so it has no separate RED log.
- P3-g’s reported >1024-head failure could not be reproduced with the exact-ref pattern (Git matches only the named ref); the direct probe is still the safer implementation.

## R16b — ownership / mutual exclusion (base e957cbf)

### Commits
- `e6c52607216eddde760f15f40cbc9a878e78912c` — tests-only RED commit (root-scoped hooks, reload/panic instrumentation, new host tests).
- `ddb8210023725e4c69855147bbbcf862cca43633` — implementation: admitted-root Worker/owner state, destination-based save gate, queued-reload save gate, direct file-tree/sketch-text/dialog edit guards, deferred DeliveryConfirm owner check, bounded probe with typed failure, always-run protected reaping.
- `51686a02e551443adbb606812619b0bd51e2919c` — final: checkout-scoped test hooks (BTreeSet) and wasm fixes.

### RED evidence (on e6c5260)
- `r16b-red-host.log` — 7 behavioral failures of 8 (the real toolbar Save test already passed because the observed checkout was still A); `EXIT=101`.

### Green evidence (on 51686a0, clean)
- `r16b-green-host.log` — 12 targeted host tests; `EXIT=0`.

### Final checks (on 51686a0, clean)
- `r16b-final-project.log`, `r16b-final-project-support.log`, `r16b-final-host.log`, `r16b-final-mcp.log`,
  `r16b-final-locale.log`, `r16b-final-clippy.log`, `r16b-final-desktop-cli.log`, `r16b-final-wasm.log`,
  `r16b-final-browser.log` (`FAILED_RUNS=0`), `r16b-final-hygiene.log` (`DIFFCHECK=0`) all `EXIT=0`.
- `r16b-final-solidcraft.log` `EXIT=101` with exactly the three known baseline failures.

### Rulings addressed
1. `tickets::work_items_save_blocked` now uses `goal::State::publishing_root()` (Worker root fixed at admission) and recovery/lock roots, not the observed checkout. Save/Save As destinations inside the admitted checkout are refused after an A→B switch; uncertain holds use the completion's admitted root. `file_tree::save_copies`, `create_blank_design` (file-tree commit) and `sketch_text::preview` are guarded at native boundaries; `adopt_dialog` refuses direct applies when the owned checkout contains the active design. Cancel/discard/navigation remain unblocked.
2. Deferred `DeliveryConfirm` final admission now checks `owner_operation_busy` (publication/recovery/inspect/lock) and `session_update_blocker_error` (save/record/load/edit/dirty). The checkout probe uses one bounded `Git::final_probe` command; a failed/limited probe returns a typed refusal instead of “target unrelated”; detached/unborn HEAD remains unrelated.
3. `tickets::poll_background` reaps exactly one finished protected publication before its early return, on the real always-run path. It never touches an unadmitted preparation. Reload/holds use the admitted root; saves are refused while `reload_paths` covers the same project, until the Tickets frame reloads the design.

### Changed assertions
- None of the existing suite was weakened or removed. All new assertions are additive.
- The r16 `test_force_next_goal_publication_uncertain` and `test_panic_next_publication_worker` hooks were made checkout-scoped (they were test-only) to remove parallel-test races.

### Deviations / concerns
- There is no separate RED log for the direct file-tree copy test (added with the implementation); the dialog-apply and sketch-text preview guards are covered by code audit, not a host test, because page admission already refuses opening a dialog while a publication is admitted.
- The queued-reload save gate is tested through `test_apply_recovery`, not through a checked-out delivery publication; the delivery fixture leaves HEAD detached, so it produces no installed paths.
- `work_items_record.rs` retain/discard actions are still allowed while a publication runs (they are not designs); the one owner-operation gate covers recover/inspect/lock/record and confirmations as ruled.

## R16d — ownership fix round 1/5 (#172), base b8a3cfc (after R16c)

### Commits
- `899562aa828c4dfb135c8d651d922cd15dbff6a0` — tests-only RED (root-keyed reload, late Inspect/error, read deadline, recovery reload keying, typed status read).
- `005af1545d2912b64b9d2e23b829aa345e60cc05` — tests-only: late workers driven through the always-run logic path.
- `5064de90fc8e769022e22543d7afcd80c210ea4e` — implementation: root-keyed pending reloads with admitted session ids, late-result keying, bounded/typed reads, read-only Inspect, lock/recovery outcomes, same-root scan guard.
- `2aebc4f360c1883211b6c6cf5e3d1ad4e5596ec3` — final: compile bounded workers without test-support; production queued-reload probe.

### RED evidence (tests-only at 005af154)
- `r16d-red-host.log` — 5 behavioral failures, `EXIT=101`: checked-out publication reload across A→B, owner-mask of a pending reload, late Inspect clobber, hung Inspect, late recovery reload discard.
- Additional tests added with implementation (no separate RED): lock-recovery outcome queueing, dirty prompt/keep guard. Project typed-read test was RED in `899562a` (function stub returned `Ok`).

### Green evidence (on 2aebc4f, clean)
- `r16d-green-host.log` — 7 focused host tests, `EXIT=0`.
- `r16d-green-project.log` — typed status/HEAD read failure, `EXIT=0`.

### Final checks (on 2aebc4f, clean)
- `r16d-final-project.log`, `r16d-final-project-support.log`, `r16d-final-host.log`, `r16d-final-mcp.log`,
  `r16d-final-locale.log`, `r16d-final-clippy.log`, `r16d-final-desktop-cli.log`,
  `r16d-final-wasm.log`, `r16d-final-browser.log` (`FAILED_RUNS=0`), `r16d-final-hygiene.log`
  (`DIFFCHECK=0`) all `EXIT=0`.
- `r16d-final-solidcraft.log` `EXIT=101` with exactly the three known baseline failures
  (`msaa_tests::a_fresh_install…`, `nav_bridge::tests::each_frame…`, `viewport_tests::fullscreen_bar…`).

### Findings disposition
- **P1 keyed reloads:** `tickets::State.pending_reloads` is a map keyed by canonical admitted
  root, coalescing paths and remembering each open session's uid at admission. A tick reloads only
  its current checkout and preserves unseen-root entries; `reload_settled_for_root` clears a root
  only when every pre-install session has reloaded (uid changed), was explicitly kept, or closed.
  Reload prompts and kept decisions survive `file_tree::set_root`; closed tabs clear both.
  All producers now queue with the admitted root: delivery-change completion, ordinary delivery
  confirm, recovery scan/worker, lock recovery, test helper.
- **P2 owner mask:** `work_items_save_blocked` checks the running owner and the pending reload
  independently; either covering the destination refuses the save. Verified with A pending reload
  while B owns a recovery worker.
- **P2 late Inspect:** success rows and errors apply only when the replied root is current; a late
  error for another root is kept in `owner_errors` for that root. A banner scan is skipped only for
  workers on the same root.
- **P2 bounded workers:** Inspect opens a 60 s/2048-command bounded store, is read-only (an
  unfinished journal is refused, not recovered), and is released after 60 s with a typed Slow error
  if it hangs. Recovery and lock recovery run on a 60 s/2048-command bounded writer and are never
  abandoned. Lock recovery now keeps `Recovery` outcomes, clears only its root's proven holds,
  queues its installed reload per root, and keeps late errors local.
- **P2 typed reads:** `try_unrecorded_changes` propagates failed status/HEAD/tree reads; Inspect
  propagates blob/file/hash read failures. The banner scan reports them instead of showing empty.
- **Deleted/changed files:** reload covers every open design in the admitted root, so a removed or
  dependency-changed design is asked about/closed rather than silently kept.
- `work_items_record.rs` retain/discard actions remain allowed; no navigation or explicit
  keep/discard decision is blocked.

### Changed expectations
- `a_failed_recovery_keeps…` needed no assertion change: failed recovery now pins the banner key
  so its error survives the next tick.
- No prior assertion was weakened or removed. New tests are additive.
- The R16b direct file-tree/pending-reload tests were updated during R16d development only where
  the reload path now waits for the admitted root; earlier tests remain in place.

### Concerns / unverified
- Reload failure is not deterministically simulated. The guard treats an unchanged pre-install
  session uid as unsettled, so it retries; a failed async load is expected to keep the old session
  and the guard, but this was not host-tested.
- Inspect's bounded handle starts after `WorkItems::open`; a hung `git version`/project open before
  the bounded handle is covered only by Inspect's 60 s slot deadline, not for recovery/lock (they
  must not be abandoned while able to write).
- The checked-out publication test verifies exact files and session cleanliness, not byte equality
  of `Session` serialization (a reload sets the doc name from the file name).
- Lock-recovery and dirty-keep tests were added with the implementation, not a separate behavioral
  RED. No real-window claim was made.

### Controller verification of the fix-round handoff at `2aebc4f`

`run-r16d.sh` contains the final commands. `r16d-final-host.log` 182 passed (different
filter from R16c); `r16d-final-solidcraft.log` 481 passed, 3 known failures. I re-ran:

```
cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft --bin intcad -- a_checked_out_publication_reloads a_pending_reload_in_one a_late_inspect an_inspect_worker_past a_late_recovery_queues a_late_lock_recovery a_dirty_design_keeps
cargo test --manifest-path desktop/Cargo.toml --locked --offline -p intcad-project --lib a_failed_status_or_head_read_is_a_typed_error_not_an_empty_banner
```

`r16d-controller-host.log` 7 passed; `r16d-controller-project.log` 1 passed; both EXIT=0.
No reproducible project RED log found; do not count the stub as behavioral RED evidence.
The main checkout is attached for delivery change, but the fixture only adds Work Item
metadata to the task tree. No changed Box geometry is proved. Recovery outcomes are injected.
Keep lifetime, repeated reloads with multiple tabs, async failure after `reload_now` closes
the original tab, direct edits during pending reload, and bounds before store open need review.

Inventory caveat: the bundle build-check and diff-check are not a `desktop/SOURCES.tsv`
audit. The 2aebc4f revision has 11 stale working hashes across #145, to be reconciled at
the R16c fix1 handoff and independently checked again after each further change.

## R16e — ownership fix round 2/5 (#172), tests base cf49fed, implementation f09e982

### Commits
- `cf49fed61848c4116f3ab7e455f2cb8075796750` — tests-only RED base (per-install Keep, pending-reload direct copy, changed Box cross-project, reload failure, bounded startup/hash/manifest, owner probe spawn).
- `f09e982251572c2d3f9468c4592bc40bd30b9fe7` — implementation plus corrected tests and refreshed working hashes.
- `6c74acfd571feb215a9edfc8dcb3586823090337` — restore inventory row formatting after the hash refresh.

### RED evidence
- `r16e-red-host.log` on `cf49fed`: 4 behavioral failures (`EXIT=101`) — install-2 Keep/reload, failed reload, direct file-tree copy under pending reload, owner probe 3 spawns.
- `r16e-red-project.log` on `cf49fed`: bounded-open and stdin-budget tests failed behaviorally; the recovery test was a fixture error (NotAProject), now corrected to a bounded `Git` handle and green; manifest and clean-sibling tests unexpectedly passed before the fix (see Deviations).

### Targeted green (on 6c74acf, clean)
- `r16e-green-host.log`: 6 focused host tests, `EXIT=0`.
- `r16e-green-project.log`: 4 focused project tests, `EXIT=0`.
- `cargo clippy -p intcad-project --tests -- -D warnings` and the wasm `solidcraft-ui-egui` check both passed locally during the milestone.

### Findings disposition
- **Bounded startup:** `Git::open_bounded` creates one 60 s/2048-command allowance before `git version` and both `rev-parse` probes, then reuses it for later reads. `WorkItems::open_bounded` no longer resets the budget. A two-command allowance fails behaviorally.
- **Bounded stdin:** `Git::output_stdin` charges the shared allowance and captures stdin through `capture_history_output_stdin`; the child is started (Windows suspended job resumed) before writing stdin, following `bounded_ref_transaction` ordering. `hash-object --stdin` on an exhausted allowance returns `ReadLimited`.
- **Typed manifest:** `head_manifest_json_designs` uses `tree_entry` (absent vs failed) and `blob`, propagates failures, and keeps the oversized-manifest empty-list behavior.
- **Owner probe:** one public `Git::checkout_symbolic_ref(root)` runs exactly one root-pinned command under 1 s; no fabricated `Git` handle is exposed and parent discovery is refused when `.git` is missing. Detached/unborn stays unrelated; read failure refuses.
- **Per-install Keep:** admission clears the root's kept marks/prompts and a pre-install load when all active reads are in that checkout, refreshes admitted session uids, and clears its attempted-reopen state. Install 2 prompts again after install 1's Keep.
- **One reload per session:** the reload pass uses `entry.sessions`; only sessions still at the admitted uid are reloaded, so a clean sibling stays at its one new uid while a dirty prompt remains.
- **Failure vs close:** absence is not success; a failed load keeps the guard, allows one automatic reopen attempt, then waits for an explicit reopen. Explicit close is recorded per path and survives root switches; install admission clears closed marks for its root. The previously closed-tab tests remain.
- **Direct destinations:** `work_items_edit_blocked_path` covers both running owners and pending reloads; the file-tree commit checks the edited target, and `save_copies` checks each actual destination. Save As into the installed path is refused while a failed reload guard remains.
- **Real bytes/recovery:** the cross-project test writes a changed `Box.sc` (12×7×3) and verifies the reloaded serialized model, exact file bytes and unchanged main ref. A project test recovers an interrupted checked-out publication from a genuine journal on a bounded `Git` handle and checks relative installed paths and bytes.

### Changed expectations
- The failed-reload test now allows one deterministic automatic reopen attempt before asserting no endless retry and uses Save As (not a path-less `file.save`) to prove the overwrite guard.
- The clean-sibling test now switches to Box, dirties the active Box tab, and measures the inactive Other tab, asserting it is clean and its uid changes once.
- The per-install test explicitly closes the intervening tab after install 2 is admitted, then discards Box's prompt; this covers explicit close alongside install 2.
- No earlier assertion was removed. `head_manifest_json_designs` unit call now unwraps its new `Result`.

### Deviations / unresolved
- Manifest and clean-sibling tests passed before the implementation because the original test dirty/measured the same active tab and the manifest test exhausted an earlier read. Corrected tests are committed, but a fresh behavioral RED on the corrected test-only base was not re-run after the interruption; pre-fix behavior is inferred, not logged.
- Reload failure is forced with Unix mode 000; Windows behavior of the suspended-job stdin ordering is code-aligned with `bounded_ref_transaction` but not executed here.
- The automatic reopen attempt after a failed load is silent except for the new `ui.work_items_reload_failed` status shown when reopening; no persisted error banner was added.
- Final R16d verification suite is the next milestone; this checkpoint is targeted green only.

## R16e checkpoint — pre-review continuation (base 6c74acf)

### Commits
- `e98218d8f4391b26508ab717a7c3a2fe090e3009` — tests-only: relative-path reload retry, sibling uid stability, isolated manifest lookup/blob limits, bounded oversized-manifest check.
- `83dd69194ac2826169e9f8004607fb9ea0ecdc32` — production pump for tests and tick; relative installed-path retry; automatic-close vs explicit-close distinction; manifest size checked before blob.
- `e6370dbea9d6ef28f167dd12739b7d466d0bde3f` — refresh `desktop/SOURCES.tsv` working hashes for `file_tree.rs` and `tickets.rs`.

### RED / actual failures on tests-only base e98218d
- `r16e-checkpoint-red-host.log` — 5 behavioral failures, `EXIT=101`:
  `tickets_closed_tab_leaves_the_reload_queue`, `tickets_removed_dirty_design_prompts_as_removed`,
  `tickets_reload_asks_for_each_dirty_design_in_turn`,
  `a_pending_edit_blocks_updates_and_prompts_before_the_reload`, and the relative-path
  `a_failed_reload_keeps_the_guard_and_does_not_retry_endlessly`.
- `r16e-checkpoint-red-project.log` — `oversized_head_manifest_lists_no_json_designs` failed with
  `ReadLimited` because the blob was read before its size was checked; manifest lookup/blob
  isolation tests passed on the already-fixed propagation (kept for the controller’s historical replay).

### Targeted green on final e6370db, clean
- `r16e-checkpoint-green-host.log`: 10 focused host tests, `EXIT=0`.
- `r16e-checkpoint-green-project.log`: 6 focused project tests, `EXIT=0`.
- Project clippy `-D warnings`, wasm `solidcraft-ui-egui` check: pass.

### Full host validation on e6370db, clean
- `r16e-checkpoint-full-host.log`: 492 passed, exactly 3 known baseline failures
  (`nav_bridge`, `msaa_tests`, `viewport_tests`), `EXIT=101`.

### Fixes
- `test_reload_after_delivery` now queues once and runs the production pending-reload pump
  (`pump_current_pending_reload`), so the four existing tests exercise real sessions; repeated
  test calls describe the same install rather than a new admission.
- Recovery paths remain relative (`Box.sc`) and the missing-file retry maps them to absolute open
  sessions, so a failed load makes its one automatic reopen attempt, surfaces the reload-failed
  status, and then leaves the guard until an explicit reopen.
- A reload’s own close is tracked separately from a person’s explicit close; explicit close still
  settles its design and install admission clears per-root kept/closed/automatic marks.
- `head_manifest_json_designs` checks the committed size before loading the blob, propagates
  size/blob failures as typed reads, distinguishes absence, and stays within the 1 MiB command cap.
- Manifest tests use a clean project with no other dirty paths: lookup exhaustion (2 commands)
  and blob exhaustion (3 commands) are isolated from later `.sc` reads.

### Concerns / unverified
- Historical replay of the corrected manifest tests on pre-fix product is left to the controller
  as requested; their pass on the fixed code is not counted as RED.
- The remaining full R16 verification suite (project, MCP, locale, browser, build-check) was not run
  at this checkpoint, per instruction; only full host plus focused project checks.
- Windows suspended-job stdin ordering is code-aligned but not executed here.
- `tickets.rs` and `file_tree.rs` working hashes were updated; all `desktop/SOURCES.tsv` working
  hashes audit to zero mismatches. No default/write-hold or header changes.

### Controller historical comparison and review scope at e6370db

After the implementation, ran the **corrected** tests against pre-fix product code in
the existing isolated checkout. Local evidence commit `7ffa1a79c9172645979b284e0d6ab8c17c7ebbb3`
has parent `cf49fed`, and only the new version of `goal_tests.rs` plus the two
clean-project test functions from `action.rs`. See `r16e-replay.patch` and
`refs/work-items-evidence/r16e-replay`. Not part of the PR or retroactive test-first
evidence. Returned to the unchanged branch head e6370db. Both used
`cargo test --manifest-path desktop/Cargo.toml --locked --offline`:

- `-p intcad-project --lib -- a_manifest_lookup_budget_exhaustion a_manifest_blob_budget_exhaustion`
  → both failed: `[]` instead of an error (`r16e-replay-project.log`, EXIT=101).
- `-p solidcraft --bin intcad -- a_clean_sibling_reloads_once_while_a_dirty_prompt_remains a_keep_is_only_for_one_install_and_the_next_install_prompts_again a_failed_reload_keeps_the_guard_and_does_not_retry_endlessly`
  → all three failed: uid 11→15, lost second-install guard, failed load treated as
  success (`r16e-replay-host.log`, EXIT=101). On e6370db the same cases are green
  in `r16e-checkpoint-green-{host,project}.log`. 51/51 changed indexed paths match
  committed bytes vs 0996a1b; four working hashes changed since 2b9bee8.

Evidence limitations: e6370db adds a manifest size command before the blob, so
allowance 3 now reaches the size check, not the final blob. The changed Box.sc
test writes bytes then injects `PublicationCompleted`; the separate live publication
worker changes metadata. The bounded journal test uses real `model.txt` bytes.
These are complementary, not a single real changed-geometry publication and
switch test. No Windows runtime or real-window claim.

## R16f — ownership fix round 3/5 (#172), base e6370db

### Commits
- `699e35cf9689f3001ead938fbaddc5df06676bdc` — tests-only: removed-dirty Discard settlement, mixed-root consecutive install, closed-A install, manifest size/blob allowance edges and a fresh complete read.
- `e57d557ecaab119786284b69b8c159f69e0abea8` — fixes: settle discarded removals, carry stale pre-install loads, force one install-2 reload, reading-order status, test-support file-load hold, refreshed indexed hashes.

### Actual RED on tests-only base 699e35c
- `r16f-red-host.log` — 3 behavioral failures, `EXIT=101`:
  `tickets_removed_dirty_design_discard_settles_and_allows_other_saves`,
  `a_consecutive_install_with_a_mixed_root_load_reopens_the_install2_bytes`,
  `a_consecutive_install_after_a_closed_a_load_reopens_install2`.
- `r16f-red-project.log` — `EXIT=0`: the manifest allowance tests pass on current product code; this is a coverage gap only, and **no project production change** was made for it.

### Green on final e57d557, clean
- `r16f-green-host.log`: 13 affected host tests, `EXIT=0`.
- `r16f-green-project.log`: 7 manifest/bounded/recovery tests, `EXIT=0`.
- `r16f-green-locale.log`: `locale_ids` + `web_text_order`, `EXIT=0` (the reproduced `tickets.rs` display-order regression is fixed).
- `r16f-green-wasm.log`: wasm `solidcraft-ui-egui` check, `EXIT=0`; project clippy `-D warnings` also passed.

### Fixes
- **Removed dirty Discard:** `answer_reload` marks a missing-file Discard as a settled removal (clears the automatic-close marker and records an explicit close). The guard releases on the next tick, the unrelated tab/checkout saving path stays usable, and the removed design is not reopened. Failed loads of a present file still keep protection and make one automatic reopen attempt.
- **Stale mixed-root loads:** install admission captures pre-install busy paths in that root (and prior admitted sessions) before any cancel. A stale load’s completion is always reloaded once with install 2 values; unrelated B loads are never cancelled. With no active design, a single pending root can still finish its one automatic reopen; multiple roots wait for an explicit choice.
- **A alone:** global cancel only runs when every active read belongs to that root, and the carried session/stale state makes the closed A tab reopen once with install-2 bytes rather than being lost by an empty session map.
- **Locale:** the reload-failed status uses the reading-order lookup (`trf`), keeping the existing `web_text_order` test unmodified. The instruction is only shown when an automatic reopen is attempted; it is not shown after success.
- `file_load::cancel` clears the test-only busy path; test-support `worker_gate` is available to host tests for a real held B read.

### Verification
- `desktop/SOURCES.tsv` working hashes refreshed for `file_load.rs`, `file_tree.rs`, `tickets.rs`; all indexed working hashes audit with zero mismatches; `git diff --check 699e35c..HEAD` clean.

### Gaps
- `r16f-red-project.log` passed: manifest lookup/size/blob labels and a successful fresh read are covered, but no product defect was found in that area this round.
- The test-support `worker_gate` and hold helper landed with the implementation commit, not the tests-only commit (same-file staging constraint).
- Remaining R16 full suite (project full, MCP, browser, build-check) was not run; controller runs it before scoped review.
- No GUI claim; Windows suspended-job ordering remains code-aligned only.

### Controller evidence notes, e57d557

The tests-only `699e35c` and the tests in `e57d557` are **not identical**.
`r16f-red-host.log` fails on B absent, closed A absent and Discard stuck. The
green mixed test holds B before compute (`file_load.rs:575`), marks A busy with a
test-only string, then removes the string before any subsequent pump. It keeps A
open. No A load with a stale result completes, and only one recovery outcome is
injected. Green verifies the B-read / open-A path, not the prior review's timing.
The Discard fixture switched from a real sibling tab to Save As after closure.

Review questions: Can the second loop consume `entry.stale` while a pre-install
result is still in flight (`tickets.rs:1921` vs the later busy check)? What if an
unrelated path in the same checkout was busy but is absent from `entry.paths`?
Are deliberately closed sessions included in `previous.sessions` while a sibling
still needs the guard? Check status timing (`tickets.rs:1953`), not just lookup
order. `set_status` also appends to message history. No GUI claim.

Controller command (clean e57d557):
`bash ../.dev/work-items-actions-evidence/r16e-controller-checks.sh e57d557ecaab119786284b69b8c159f69e0abea8`.
Full commands captured in `r16e-final-e57d557-*.log` (script prefix retained).

Verified 15 SHA/exit pairs. Project default and test-support each 457 passed
including a doctest (26 ignored); host filter 210 including both new consecutive
install tests and Discard, MCP 4, locale 7+13, browser 18, attribution 14 passed.
Full host 495 passed / same 3 baseline failures (EXIT=101). Clippy, desktop/CLI,
WASM, generated bundle check, 51-path provenance, diff and holds passed.
No other failures. These results do not resolve the coverage questions above.

## R16g — ownership fix round 4/5 (#145 / #172), base e57d557

Branch `feat/work-items-desktop-actions`, worktree clean, local commits only.

### Commits
- `48ad47648d6b803be5f804f146b740310bc781aa` — tests-only RED commit: test-support result gate after compute (one-shot, per app), held pre-install A test, successful automatic-retry test, updated both-failure retry/status assertions. No product behavior change.
- `536362c0c7aaddeaa064a543cf825c676de7687a` — fix: keep a stale pre-install mark until its read is idle, publish the manual reopen only after the automatic retry fails (once), neutral retrying status cleared on success, EN/ZH key, indexed working hashes.

### RED evidence on tests-only 48ad476 (clean)
`r16g-red-host.log` — 3 behavioral failures, `EXIT=101`:
- `a_pre_install_result_held_across_the_next_install_never_unlocks_a_stale_save`:
  A's held install-1 computed result lands after install 2; the pending-reload guard
  is already gone on the always-run path (`A's pre-install model was unguarded`).
- `a_failed_reload_keeps_the_guard_and_does_not_retry_endlessly` and
  `a_successful_automatic_reload_never_asks_for_a_manual_reopen`: the reopen
  instruction is set when the one automatic retry starts, before it runs.

The mixed test uses real changed `Box.sc` bytes on install 1, the real production
reload pump (install 1 closes A's tab automatically), and the per-app result gate
after `compute` before `tx.send`. B is queued through the real file loader with its
own distinct `Box.sc`; both paths are asserted busy. Install 2 writes real 14×8×4
bytes and admits the relative path through injected recovery outcomes (the only
injected boundary). The pump before release proves A really pumped through the
single pending root with no current project. RED is the A stale-save guard, not a
missing B or a harness timeout.

### Green evidence on 536362c (clean)
- `r16g-green-host.log` — 3 changed/failing cases, `EXIT=0`.
- `r16g-green-goal-tests.log` — all `goal_tests::`, 89 passed, `EXIT=0`.
- `r16g-green-record-tests.log` — all `work_items_record_tests::`, 68 passed, `EXIT=0`.
- `r16g-green-reload.log` — all 18 reload-related host tests, `EXIT=0`.
- `r16g-green-locale.log` — `locale_ids` 7 + `web_text_order` 13 passed, `EXIT=0`.
- `r16g-green-wasm.log` — wasm `solidcraft-ui-egui` check, `EXIT=0` (20 pre-existing warnings).
- `r16g-final-hygiene.log` — `DIFFCHECK=0`, `HASH_AUDIT=0 checked=51 stale=0`, clean status, `EXIT=0`.

Commands: `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4
cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft --bin intcad -- <filter>`,
plus `-p solidcraft-ui-egui --test locale_ids --test web_text_order` and
`cargo check ... -p solidcraft-ui-egui --target wasm32-unknown-unknown`.

### Findings disposition
- **P2 mixed-root in-flight A load FIXED.** The second loop now skips any path while
  its real file load is still busy before touching `entry.stale`; the first loop
  later sees the late result with a differing uid while the stale mark is present
  and forces exactly one reload from install 2. `reload_settled_for_root` cannot
  accept that differing uid because `entry.stale` is non-empty. The held test
  proves A serializes install 1 only until the forced reload, no Save As/edit
  window opens on `SolveApp::logic`, A then serializes install 2 exactly, B stays
  open with its own bytes, both files remain unchanged and saves unblock.
- **P2 status timing FIXED.** The automatic retry starts under the neutral
  `ui.work_items_reload_retrying` status; `ui.work_items_reload_failed` (the manual
  reopen instruction) is published once, only when the retry has finished without
  reopening the design. A success replaces/clears the neutral status and keeps no
  reopen instruction in status or messages. The both-failure test asserts the retry
  really starts, exactly one kept reopen message after the second failure, no
  repeated prompt, the guard stays, Save As stays refused, and the explicit reopen
  still clears it. The earlier premature assertion at the old test is replaced;
  guarded writes, no-endless-retry and explicit-reopen coverage are preserved.

### Evidence limits / gaps
- No project production change this round, so no project test log; the manifest
  allowance edge from R16f remains a coverage-only gap. Controller runs the full suite.
- The automatic-retry tests force read failure with Unix mode `000`; Windows
  suspended-job ordering remains code-aligned only.
- The test-support result gate and `worker_gate` are compile-time test instrumentation
  only; no GUI or real-window claim.
- Unrelated-path stale marks outside `entry.paths` and explicit-close-before-install
  session carrying were not changed this round; they remain review questions.
