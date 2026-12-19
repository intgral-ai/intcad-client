# #172 — R16 fix round 3/5, e6370dbea9d6ef28f167dd12739b7d466d0bde3f

Same constraints as r16e-brief.md; no other writers, worktrees, delegation, GUI,
CI, remote actions, merge, default or write-hold changes. Local commits only.

## Round 2 independent re-review findings (verbatim)

- **P2 dirty removed design + Discard — NOT ADDRESSED.** `reload_now` closes the tab, then `queue`/`settle` treat the missing installed file as a failed reload: `tickets.rs:1895-1908` clears the automatic marker and skips `!is_file`, while `reload_settled_for_root` (`1956-1971`) sees no open session and keeps the guard forever. Saves elsewhere in that checkout stay blocked and no explicit reopen is possible. Remedy: settle an absent entry when `!Path::is_file()` and the close was from the missing-file reload (or mark Discard-missing as settled), distinct from a failed load of a present file; add a Discard-removed test.
- **P2 consecutive install during an in-flight load with mixed roots — NOT ADDRESSED.** `admit_reload_install` cancels reads only when all busy paths are in the root (`file_tree.rs:1819-1825`); with an unrelated B read, a pre-install A load survives, is absent from install 2’s `entry.sessions` because `reload_now` already closed the tab, and `reload_after_delivery_entry`/`reload_settled_for_root` treat its later old-byte session as “opened after install” (`tickets.rs:1870-1873,1965-1971`). The guard then clears and A can be saved stale. Remedy: cancel per path or carry pre-install busy paths into the new entry and force one reload when those loads complete; test a stalled A load plus B read.

## Additional reproduced regression and required evidence

- [ ] `r16e-controller-locale-repro.log` EXIT=101 and `r16e-final-e6370db-locale.log`:
  `web_text_order.rs:145` fails because `tickets.rs:1914` newly calls
  `crate::i18n::format` directly. Keep the test unmodified. Respect reading-order
  lookups for web and correct display for native status. Don't show an instruction
  to reopen manually when an automatic retry is still running or already succeeded.
- [ ] Tests first on clean test-only commit, `assistant_web/goal_tests.rs` plus
  test-support as necessary. Use real project-relative paths. For removed dirty
  design Discard, prove pending guard releases on subsequent tick and other saves
  in that checkout work; preserve Keep, explicit close, and failed-load behavior.
  Don't equate arbitrary failed stat or missing session with removal.
- [ ] Mixed loads: `file_load.rs:220-276` has ONE running + queue, not two
  simultaneous workers. Demonstrate deterministically with a real pre-install A
  load (or held completion), B queued and intact. Assert A actually reopens with
  install 2's changed model/bytes, never enables stale save, and B finishes.
  Also cover A alone: global cancel plus replacing sessions with the empty map
  loses the tab there too. Preserve prior failed-load protection across install
  when its tab is absent. Don't cancel unrelated paths, exports, or admitted
  writes. Keep changes narrowly scoped to the root and loads in question.
- [ ] Test gap only: `action.rs:5335` allowance 3 now reaches size rather than
  blob. Cover 3 AND 4 (size & blob) with accurate labels and a successful fresh
  read. No product project changes unless tests show a defect.
- [ ] Keep the P3 broad copy precheck deferred; this round does not change delete
  admission. Preserve prior protected edit/save/owner tests.
- [ ] Log `r16f-{red,green}-*.log` actual clean SHA line 1, command, output,
  `EXIT=<n>` last. Use bash with `/tmp/opencode/work-items-actions-target`,
  CARGO_BUILD_JOBS=4, --manifest-path desktop/Cargo.toml --locked --offline.
  Commit tests only, verify behavioral RED before implementing. Run all affected
  host tests including goal_tests and work_items_record_tests, manifest tests,
  `-p solidcraft-ui-egui --test locale_ids --test web_text_order`, wasm check.
  Refresh indexed working hashes only, run existing audit and diff --check.
  Append r16-report.md with exact SHAs, changes, tests/commands, outputs, gaps.
  Return short handoff clean HEAD. Controller runs full suite, then scoped review.
