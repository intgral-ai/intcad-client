# #145 / #172 — R16 scoped fix round 4/5

Base: clean `e57d557ecaab119786284b69b8c159f69e0abea8` in
`/home/hyjing/Code/intgral/intcad-client-work-items-actions` only. Local commits,
no switching branches, rewriting commits, other worktrees, delegation, CI, GUI,
push, merge or release. No default, permission, write-hold or unrelated work.
Read AGENTS.md, the R16f section at end of `r16-report.md`, and the review below.
Use tests first and a **test-only commit** including all test-support instrumentation.

## Open round 3 findings verbatim

- **P2 mixed-root in-flight A load — NOT ADDRESSED.** Install admission captures `stale` and prior sessions correctly (`tickets.rs:567-587`), but on a pump before the held A result arrives the second loop consumes `entry.stale` and inserts a sentinel/old uid at `1912-1929` before its busy check at `1944`. When A’s old-byte result lands, the first loop sees uid ≠ admitted and skips (`1891-1899`); `reload_settled_for_root` then accepts the differing uid (`2009-2011`) and removes the guard, allowing a stale save over install 2. Even with B active, later `settle` drops A because `entry.stale` is empty. Remedy: do not consume/retire a stale path while its read is still busy; only after the read finishes should the first loop force one reload, or make the sentinel force reload rather than count as settlement. Add a real held-A (B queued) test; the green test holds B and fakes A via `test_busy_path` then clears it before any pump, so no pre-install A result ever arrives (`goal_tests.rs:2354-2364`).
- **Status timing — NOT ADDRESSED.** `tickets.rs:1952-1954` emits “The installed change could not be reloaded. Reopen the design…” *before* starting the one automatic retry, and `set_status` also appends it to persistent message history. A successful retry therefore leaves a false manual-reopen instruction; the test only exercises failure. Remedy: show a neutral reloading state during the automatic attempt and publish the reopen instruction only after that attempt fails (and clear on success).

## Test requirements

- [ ] `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`: actual changed
  Box.sc bytes on install 1, queue its reload with the real production pump so
  A's tab closes automatically. Hold A's successful **computed** result before
  the window receives it. `file_load.rs:575` is too early: it gates **before**
  reading. Use a per-app one-shot test-support signal after `compute` before
  `tx.send(result)` (:605–607), or an equivalent deterministic handshake. No
  sleeps or test_busy_path substitute. Queue B with its own distinct Box.sc
  through the actual file loader while A is held. Verify both paths busy.
  Then write/install 2 in A (real bytes; relative installed paths, injected
  recovery outcomes OK here, name this boundary), pump **before releasing A**,
  ensure it really pumped A (if needed take advantage of the single pending
  root and no current project). Release the held result. Check A's Save As /
  edits remain guarded even while B is shown, no window of stale save in the
  always-run logic or hidden-page path. Pump A to completion, prove serialized
  A is install 2 exactly, B opens intact, both files unchanged and saves unblock.
  Keep earlier tests. RED must be the **A stale save or old bytes**, not B missing
  or harness timeouts. Check changed dependency vs actual busy path and not
  re-admitting an explicitly closed tab while a sibling is pending.
- [ ] Test first failure then successful automatic retry (e.g. fix permissions
  after first failure on Unix). No manual reopen instruction in status OR history
  at any point in this path (`lib.rs:2833`, `messages.rs`). For both failures,
  assert the actual one retry starts and only **after** second failure is the
  actionable message shown once. Update the old premature assertion at
  `goal_tests.rs:862` in the test commit, preserve its other coverage including
  successful explicit reopen, guarded writes, no endless retry. Keep locale IDs
  and reading-order test intact; if needed add EN/ZH pending work-items keys only.
- [ ] Core invariant: a new uid alone is insufficient evidence. A result from
  before install must stay guarded through reconciliation; no unrelated loads or
  exports may be lost and no admitted writes cancelled. Preserve explicit
  close/Keep, Discard removed, retry bounds and failed-load ownership. Only
  adjust the narrow reload boundary; no new UI or broad rewrite.
- [ ] Bash, CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target,
  CARGO_BUILD_JOBS=4, cargo test --manifest-path desktop/Cargo.toml --locked
  --offline -p solidcraft --bin intcad -- <filters>. Save `r16g-*.log` in
  `../.dev/work-items-actions-evidence` with clean full SHA line 1, command,
  actual output, `EXIT=<n>` last. Validate RED before implementing. If RED
  misses the defect, correct the test in a separate tests-only commit, not
  the fix. Run goal_tests and work_items_record_tests, locale_ids and
  web_text_order, wasm check, diff --check. Update only indexed working hashes
  in desktop/SOURCES.tsv, preserve source hashes and dispositions; check
  `python3 ../.dev/work-items-actions-evidence/r16c-fix1b-hash-audit.py`.
  Controller does full suite after handoff. Append `r16-report.md` with exact
  SHAs, commands, results, evidence limits. Return status, commits, test
  summary, gaps. If truly blocked return precise checkpoint rather than
  weakening a test. No GUI claims.
