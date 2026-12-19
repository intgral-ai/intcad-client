# R16e continuation — still fix round 2/5, before re-review

Base `6c74acfd571feb215a9edfc8dcb3586823090337` clean. Do not switch branches
or change any existing commits. No other writers, worktrees, push, merge, GUI or CI.

1. Controller ran the full `solidcraft --bin intcad` on 6c74acf. See
   `r16e-controller-baseline-host.log`: four **new** failures (closed-tab queue,
   dirty removal, dirty-design sequence, pending edit), plus the three known. All four
   call `test_reload_after_delivery`, which queues the real entry but then dispatches an
   empty `sessions` map (`tickets.rs:1907,1965`). All sessions are skipped. Use the
   same production pending-reload pump in tests and tick. Do not weaken or remove tests.
2. Correct tests **in a tests-only commit first**. Re-run the four existing failures
   alongside new tests before product changes. Preserve all individual logs:
   `r16e-checkpoint-*.log`, exact clean tested SHA first, real exit last.
   - In goal_tests.rs use the new tests with actual project-relative paths from the
     real checkout (e.g. `Box.sc`), not absolute paths when injecting `Recovery`.
     `reload_after_delivery_entry` at :1880 looks up `entry.paths` (relative) in
     `entry.sessions` (absolute) and will never retry the failed load. Assert one
     actual retry, not just “not endless”. Cover surviving guard and **successful
     explicit reopen**. Don't invent a reload for a closed tab. Ensure a fresh install
     cannot erase an outstanding failed load or treat a still-running stale load as
     new. Test a dirty tab plus a clean one: compare sibling's uid BEFORE to after
     the first reload and prove it stays steady on subsequent frames. The test at
     :787 currently drops the original uid. Keep old test names where possible.
   - `action.rs:5316` still exactly matches cf49fed; the manifest case passes earlier
     because a later `.sc` read fails under the same limit. Use **no other dirty
     paths**, count/verify the allowance needed for status + HEAD with a separate
     handle if needed. Exercise `try_unrecorded_changes` on clean fixture with a
     manifest; force limit at lookup vs blob, no later command to mask it. Keep
     this test compatible with cf49fed for my separate historical replay. Do not
     count PASS on already fixed behavior as RED. The controller will replay
     the corrected tests on pre-fix product after handoff.
   - Restore the 1 MiB **before load** limit: `head_manifest_json_designs` now
     reads the whole blob before checking size. Original `oversized_head_manifest…`
     message promises refusal *before* reading the blob. Prove on the real bounded
     handle (its per-command cap is 1 MiB) that a confirmed oversized manifest doesn't
     force a command/output-limit error. Distinguish failed size/blob vs genuine
     absence; guard against unreadable or unparseable size. Do not increase caps.
3. Then implement fixes. Run focused green including the original four failures and
   all R16e tests. Rerun full host and verify only three baseline failures. Do not
   run remaining full suite yet. Update SOURCES.tsv working hashes as appropriate,
   audit indexed paths; append `r16-report.md` with actual commands and exact
   results and test-only SHA. No other ownership or route work. Keep header fixes
   and defaults untouched. Return short checkpoint + concerns; no UX claim.
