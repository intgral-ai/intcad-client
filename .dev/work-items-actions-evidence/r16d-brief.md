# R16 ownership fix round 1 — #172

Resume original R16 implementer after R16c hands off `intcad-client-work-items-actions`.
Use the actual clean handoff SHA, not `51686a0`, as test base. Preserve R16c. No delegation,
push, merge, other worktrees, GUI or CI. Read `r16-report.md` and AGENTS.md.

## Independent review at `51686a0` — open findings verbatim

- **P1** `tickets/goal.rs:530-534,554-558` + `tickets.rs:1700-1718,1828-1830` + `tickets/work_items_record.rs:628-637`: an already-admitted delivery/recovery that finishes after A→B switch records/queues A’s reload, but B’s `tick` takes the global `reload_paths` and `reload_after_delivery` filters on the *current* root B, skipping A; recovery with a different current root discards its outcomes/reload before queueing. Returning to A leaves the stale model, with no pending-reload guard, so a later Ctrl+S overwrites the just-published/restored bytes. Fix: key pending reloads by admitted root (or derive each open design’s project from its own path, not the active root), keep unseen-root entries, and extract reload paths from recovery even when its banner is not current.
- **P2** `tickets.rs:508-520`: `work_items_save_blocked` returns immediately on any running owner, so a publication/recovery in another root masks `pending_reload_owns`; a save in the reload-owned project escapes (early return skips the pending check). Fix: test owner-target and pending-reload independently and refuse if either covers the target.
- **P2** `tickets/work_items_record.rs:822-829`: `poll_inspect` computes `same_checkout` but writes `error=None`, `paths` and `inspect` unconditionally; an Inspect finishing after a project switch clobbers B’s banner with A’s rows and clears B’s unresolved error (and B’s deferred scan keeps it). Fix: apply paths/inspect/error only when `same_checkout`; otherwise drop the result (or key it).
- **P2** `tickets/work_items_record.rs:753-760,775-800`: Inspect (and lock/recovery) workers have no deadline and use unbounded `Git` reads; a hung worker leaves `owner_operation_busy` true forever, blocking record/recover dispatch behind “Checking unfinished work…”. Fix: run reads on a bounded handle and clear the slot with a typed incomplete error on expiry.

## Controller trace and required tests

- [ ] In `action.rs:817,2655,3736,3756` the actual path list is **relative to the
  admitted checkout** (`diff-tree --name-only`). `goal_tests.rs:700` injects an absolute
  path. `pending_reload_owns` currently calls `Project::locate` on names like `Box.sc`.
  Do not infer ownership from the working directory or current window root. Audit *every*
  producer of `reload_paths`, including ordinary comparison delivery and automatic recovery.
  Use the immutable root even for a deleted file or changed dependency. Coalesce per root
  without replacing a pending delivery from another root. No automatic focus theft.
- [ ] `file_tree.rs:578` clears the reload queue on a root change. Guard must survive
  the handoff to dirty/removed prompts, project switches, async load and failure, without
  reopening closed tabs. Preserve unsaved edits, allow navigation, explicit decisions and
  safe copies; no silent overwrite or false Recorded. Exercise direct edit/file_tree
  paths as part of proving the P1 invariant. Ensure an unrelated writer in B is not a
  reason to lose protection for A.
- [ ] `work_items_record.rs:691,781` lock recovery maps outcomes to `()` and Inspect
  calls `store.recover()` and discards outcomes. `action.rs:3756` can actually install files.
  Do not treat recovery as read-only. Keep Inspect read-only where possible, or provide
  the same admission/reconciliation guarantees for anything that may write. Protect
  automatic banner scans against concurrent workers. Keep late errors local to the
  admitted root, not just late successes. Never clear proven holds for another root.
- [ ] Bound background read operations including opening the store (60 s / 2048 commands,
  ordinary ≤250). `action.rs:1694` unrecorded_changes silently turns failed status and
  resolution into empty, and Inspect currently erases failed blob/hash reads. Use typed
  read-only failure on exhausted or incomplete scans. An admitted write **cannot**
  be timed out by abandoning a live worker, cancelling publication or freeing ownership
  while it can still mutate files. Separate read deadlines from write reconciliation.
  Preserve uncertainty if the worker stops. No unbounded foreground waits.
- [ ] Tests first: `apps/solidcraft/src/assistant_web/{goal_tests,work_items_record_tests}.rs`,
  project tests as appropriate. Use genuine checked-out publication and recovery fixtures
  with installed paths, not only `test_apply_recovery` or detached refs. Two open projects
  with `Box.sc`: stall A, switch B, complete A via always-run path, tick B, return A,
  attempt toolbar save + Save As during and after reload. Verify state and exact files in
  both; no covert reload of B. Include an A reload with B busy; failure and prompt paths;
  stale Inspect success/error with B's existing error, read limit and retry; continued
  single ownership while any write can still finish. Deterministic gates, no sleeps.
  Fixture pointers at `51686a0`: `goal_tests.rs:338` reattaches main before preview;
  `prepare_delivery` at :887 has a `before` hook; `:1819` uses real design bytes and
  a changed task tree. Ensure the model matches the checked-out file *before* the race.
  `action.rs:5849` demonstrates interrupted installs in test-only child fixtures;
  prefer a narrow deterministic fixture, no production interrupt hooks.
- [ ] Separate clean tests-only RED commits, behavioral RED before each fix. Keep all
  prior tests meaningful. Original process/cache as R16b, SHA first and real EXIT last
  in `r16d-*.log`; focused green, then R16b final suite on clean committed HEAD. Browser
  only via `run-browser.sh`, no editing dist. New EN/ZH pending keys, keep SOURCES.tsv
  consistent. No change to default-off Tickets or generic Assistant/MCP write hold.
  Append `r16-report.md` with commits, covering tests, commands and outputs, any changed
  expectations, unverified behavior and handoff. No real-window claim.
