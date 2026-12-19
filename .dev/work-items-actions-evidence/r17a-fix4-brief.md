# R17a fix round 4/5 — #93: finish the typed recovery-admission entry point

A prior implementer attempted this task three times; you own it now. Read the "Fix
round 3" section at the end of `r17-report.md` (same folder) for what exists, and the
rulings in `r17a-fix3-brief.md` (they still bind). Do not redesign: round 3's structure
passed review; this round closes the remaining holes in it.

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`. **Base: the clean SHA named in your dispatch** (round
3's `4ff266c` plus a later task, R18, that added a host-owned "result of the last write"
notice at the same call sites — keep it working; its report is `r18-report.md`). Local
commits only; no branch switch, other worktrees, subagents, push, merge, CI, GUI, fixture
edits, no `intcad-e2e`. Tickets default-off, generic Assistant/MCP write hold, bounded
worker ownership and recovery holds unchanged. R17b/R17c out of scope.

Current API (in `desktop/crates/ui-egui/src/tickets/work_items_record.rs`):
`read_again(app)`, `write_finished(app, WriteReport { root, started, account })`,
`project_opened/closed`, `account_changed`. `started` must mean: the write was admitted
and a worker actually began for that root (it may have written).

## Scoped re-review at 4ff266c — open findings (verbatim)

- **P1** `save_job.rs:579-590`: `may_have_written` excludes clean `Recorded { warning: None }` (a landed write; its root's decisions stay) and includes `NotRecorded { situation: Incomplete|Interrupted }` even with `published:false`. Sequence: a record worker `Git::open`/resnapshot read failure (`Incomplete`, published false) → `started:true` → pending root → next scan recovers an unrelated journal; a clean landed record → `started:false` → decisions not invalidated. Remedy: `started = Recorded { .. } || NotRecorded { published:true, .. }`; remove the situation branch; test both.
- **P2** `work_items_recovery_guard.rs:27-55`: fixed-string scan does not catch direct mutation (`.take()`, `pending_recovery = ...`, `project_open.insert`, `restore_confirm = Some(...)`) from `tickets.rs`/`goal.rs`; the fields are reachable. Impact: a future call site bypasses the entry point, the exact failure the guard exists to prevent. Remedy: make the fields private/opaque and extend the guard to all names/forms with a synthetic bypass test.
- **P2** `work_items_record.rs:717-731`: with A's decision pending and B shown, a message carrying A's **root and action** passes because only a differing/missing root plus shown mismatch is refused; it can restore/discard A while B is displayed. Remedy: require both sent and shown root equal the decision root; test the A-root-while-B case.
- **P2** `goal.rs:644,671` + `apply_publication:542-580`: spawn failure passes `job.unavailable()` (`Uncertain`) with `started:false`, so `apply_publication` still records uncertain goal/delivery holds although no worker started; the test checks only the banner/decisions. Remedy: use a not-started failure completion or skip uncertain recording when `started:false`; assert page state.
- **P2/P3** `save_job.rs:429-445`: a record worker that started then disconnected is reported `started:false` with `current_root(app)`; a panic after the ref advanced leaves a journal with no admission and a wrong root. Remedy: capture the record's own root and classify started-then-disconnected as started/unknown.
- **P3** `work_items_record.rs:973` force recovery sets `started:true` before any worker/tick; `:1053` lock recovery only admits on success, so a started lock worker that fails after writing has no `write_finished`; report and test these explicit paths.
- **P3** `account_changed` has no successful-sign-in bump: `LifecycleEvent` contains only SignedOut/AccountSwitched/SignInRefused; the report's “sign-in” claim is not implemented.
- **P3(g) test gaps:** clean `Recorded`, `published:false` Incomplete, disconnected record, decision root A while B shown, spawn-failure hold, guard bypass, lock failure; `a_record_in_root_b…` sets no B decisions.
- `keep` uses the shown root (from review check 4) — it must use the stored decision's root like restore/discard.

## Controller rulings

1. **`started` truth table, per worker kind** — derive it from where the worker's thread
   is spawned and from its typed completion, and write the table into the report:
   - worker never spawned (refusal before spawn, spawn failure) → `started: false`;
   - worker spawned and returned a typed outcome → `started` = "this outcome may have
     written": for record, `Recorded { .. }` (with or without warning) or
     `NotRecorded { published: true, .. }`; never inferred from a `Situation`;
   - worker spawned and then disconnected/panicked without an outcome → `started: true`
     (unknown is treated as may-have-written);
   - `root` is captured when the job is created (the job's own project), never read from
     the window at completion time.
   Apply the same rule to explicit Recover, lock recovery (success **and** failure after
   start), forced recovery (not before its worker starts), archive restore/keep/discard,
   comparison delivery, goal Confirm, delivery/undo/restore publication, and new-project
   initialisation.
2. **A write that never started leaves no trace of a write.** No uncertain hold, no
   "may have been recorded" result and no recovery admission may come from a spawn
   failure or pre-spawn refusal; the person is told it could not start and nothing was
   changed (reuse an existing typed refusal; no new wording sweep).
3. **The entry point is enforced by the compiler, the guard test is the backstop.** Make
   the admission and decision fields private to `work_items_record.rs` (expose read-only
   accessors for what other modules legitimately read; test-support setters stay behind
   `cfg(test)`/`test-support`). Then the guard test asserts, by scanning sources, that no
   file outside that module names those fields or constructs `WriteReport` with a literal
   `started: true`/`false` where a typed source is required — and it must contain a
   self-check that proves the scanner catches a bypass (run the same matcher over an
   in-test sample string containing each bypass form and assert it is flagged).
4. **A decision can be acted on only from its own project's view:** the message's root,
   the stored decision's root and the shown root must all be the same root; anything else
   is refused without touching either project. `keep` follows the same rule.
5. **Account epoch:** writes require a signed-in account, so an admission cannot be
   earned while signed out; bumping on sign-out, switch and refused sign-in is sufficient.
   Do not add a sign-in bump; correct the comment and the report so they state exactly
   this, and add the test that a pending admission earned by account X is gone after
   X → signed out → X signed in again.

## Tests first (tests-only commit, behavioral RED on your base)

Through the real handlers and following frames, on real two-project fixtures, asserting
journal file, design bytes, recorded tip, both projects' pending decisions and the page
state (including R18's notice where one applies):
- record: clean `Recorded` (decisions of its root invalidated, other root untouched);
  `NotRecorded { published: false }` from a real read failure in the worker with an
  unrelated journal present (no recovery on any later frame); `published: true` (admits);
  worker disconnected after start (admits its own root, not the shown one).
- publication spawn failure for goal and for delivery change: no admission, **no
  uncertain hold in page state**, a second attempt is not blocked by a hold.
- decision root A while B is shown, message carrying A's root and action, for restore,
  discard and keep: refused, nothing changes in A or B; `a_record_in_root_b…` gets real
  B decisions.
- explicit paths: forced recovery before its worker starts admits nothing; lock recovery
  that fails after starting reports `started: true`.
- account: X earns an admission → sign out → sign in as X → no recovery until a new
  open or explicit Recover.
- the guard test with its bypass self-check.
State for each whether it was RED or coverage.

## Process and handoff

Bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target CARGO_BUILD_JOBS=4`, cargo
`--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`. Logs
`../.dev/work-items-actions-evidence/r17-a-fix4-*.log` (clean SHA first, command, output,
real `EXIT=<n>` last; never overwrite earlier logs). After the fix: all
`work_items_record_tests`, `goal_tests`, `work_items_read_tests`, project default and
`--features test-support`, `-p solidcraft-ui-egui --test locale_ids --test web_text_order
--test work_items_recovery_guard`, wasm check, clippy `-p intcad-project --tests -D
warnings`; bundle `--check` and `bash ../.dev/work-items-actions-evidence/run-browser.sh "$PWD"`
if the page changed. Working hashes of changed indexed files in `desktop/SOURCES.tsv`;
`python3 ../.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`); `python3 tests/test_product_attribution.py`;
`git diff --check <base>..HEAD`. Append "Fix round 4" to `r17-report.md`: the truth
table per worker kind with path:line, the field-privacy change, per-finding disposition,
tests (RED vs coverage), commands/results, gaps. Commit in milestones. Clean committed
handoff; return status, commits, one-line test summary, concerns. If something cannot be
done inside R17a's scope, stop and report the exact obstacle.
