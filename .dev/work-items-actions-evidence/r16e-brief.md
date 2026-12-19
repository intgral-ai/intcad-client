# R16 ownership fix round 2/5 — #172

Resume from the **clean handoff** after R16c fix 1, not the original review pin.
The constraints, tests and acceptance in `r16d-brief.md` still apply. Read `r16-report.md`
including the controller note. Keep R16c intact. Local commits only, no other worktrees,
delegation, CI, GUI, merge, push, release or default/write-hold changes.

## Open scoped review findings verbatim, 2aebc4f

- **P2 bounded/typed workers — NOT FULLY ADDRESSED.** `WorkItems::open_bounded` (`store.rs:252-255`) runs unbounded `Self::open`/`Git::open` (`version`, `rev-parse`) before installing the budget; recovery/lock are never abandoned, so a hung pre-open command still holds `owner_operation_busy` forever. `Git::output_stdin` (`git.rs:452-458`) ignores the history budget, so Inspect’s hash reads are unbounded (covered only by its slot deadline). Typed scan propagation is incomplete: `head_manifest_json_designs` (`action.rs:1753-1766`) swallows size/blob/budget failures into “no JSON designs”, so an exhausted scan can still look complete. Fix: bound the open phase itself, route stdin through the budget, and propagate manifest read errors; keep writer ownership until completion.
- **New P1 — per-install Keep/session lifetime is wrong.** `file_tree.rs:1785-1788` stores a kept path forever; `tickets.rs:1833` skips it and `1852-1873` treats it settled for every later install, and `tickets.rs:536-539` coalesces a new install without recording sessions opened since the first. After one Keep (or one coalesced second install), install 2 is never applied/prompted, the guard clears, and a later save can overwrite the new bytes. Fix: when admitting an install, reset `reload_kept` for that root and refresh/extend `entry.sessions` to the current open uids; test two installs with Keep and an intervening tab open.
- **New P2 — repeated reloads while a prompt is outstanding.** `tickets.rs:1818-1846` ignores `entry.sessions` and `tick` calls it every frame (`1998-2002`); with a dirty A prompt pending, a clean B reloaded once is closed/reopened again on every tick after its load finishes. Fix: pass `entry.sessions` and reload only sessions whose uid equals the admitted uid (plus installed paths).

## Controller trace and required coverage

- [ ] Reproduce these separately before fixes in `apps/solidcraft/src/assistant_web/goal_tests.rs`,
  `work_items_record_tests.rs`, project `work_items/{git,action,store}.rs` tests, and where
  needed the existing integration fixtures. Name the failing assertion and true test SHA.
  Commit tests alone first, including narrow test-only instrumentation if necessary.
- [ ] Keep is one person's choice for **one** install and open session, not permission
  for future overwrites. Exercise a second install with identical path and a tab opened
  between installs. If an outstanding request or a load begun before install 2 can
  survive it, don't let an old answer/completion settle install 2. Retain root isolation.
  A clean sibling must reload once and keep the same new uid over multiple ticks while
  the dirty design's prompt remains; handle changed dependencies and removals too.
- [ ] `file_tree::reload_now` closes the old tab before `file_load::begin`; a failed
  `file_load::tick` at :1157 removes the worker but does not restore it. Absence from
  open sessions is not success. Force failure deterministically; show protection through
  failure, no false success or endless retry, and a safe way to retry/reconcile. Preserve
  the distinction from an explicit user close. Test direct changes and Save As, not
  just `test_pending_reload_roots`. `tickets.rs:604` checks running only, and
  `file_tree_panel.rs:316` checks the active design rather than the edited target.
  `file_tree::save_copies` bypasses save_job. Protect actual destinations, don't block
  safe unrelated copies or navigation. Keep the existing identity/closed-tab tests.
- [ ] Port the real changed `Box.sc` construction from `goal_tests.rs:2481` to the
  cross-project test, and verify the serialized model, file bytes and branch before and
  after. Exercise real recovery of an interrupted checkout via a genuine journal with
  a **bounded** handle (not only injected outcomes; see `action.rs:3739–3769` and
  existing recovery fixtures). If split across project and host tests, prove the join
  on actual relative paths and document which edges were injected. No production hooks.
- [ ] The 60 s/2048-command allowance must start before Git version and both rev-parse
  calls, not reset on open. Test exhaustion at open, during hash input and reading a
  present manifest's size/blob. Distinguish an absent manifest (working operation)
  from a failed read (`tree_entry` already distinguishes absent vs failure; `blob`
  alone does not). Preserve `oversized_head_manifest_lists_no_json_designs`. Verify
  retry after a typed error. Do not run unbounded blocking stdin on a reader thread.
  Don't turn mutations into cancellable history scans: preserve index selection, writer
  ownership, journal and uncertainty through any failed or partial install. Check
  `git.rs:1622` history reads use no index, `:452` includes mutating stdin callers.
  Validate bounded startup and scan without sleeping for the deadline.
- [ ] Same incomplete bounds at `tickets.rs:1764–1771`: on the **owner thread**
  `session_update_blocker_error` calls unbounded `Git::open` before `final_probe`.
  This is `version`, two `rev-parse` calls, then one bounded `symbolic-ref`; the
  `version()` path doesn't call `note_spawn()`. Do not spend a 60 s background
  allowance here. Use a previously validated handle tied to this root or an exact
  root-pinned probe: **one command / one second total** for the final check, no
  upward discovery if `.git` goes missing. Test total spawns, refusal on unreadable
  or mismatched checkout, and preserve detached/unrelated handling. Existing tests
  `a_failed_checkout_probe_is_not_proof_the_target_is_unrelated` and
  `a_pending_edit_blocks_updates_and_prompts_before_the_reload` must keep testing
  the real guard. This is not proof of the cause of the Windows fast-edit observation.
- [ ] Prefix logs `r16e-`; first line exact clean SHA, last `EXIT=<actual>`. No
  compilation failures counted as RED. Focused green, then previous R16d final suite
  with new test names included (check counts), browser only via `run-browser.sh`.
  Refresh working hashes in desktop/SOURCES.tsv for all indexed paths changed here.
  Independently compare to actual bytes across `0996a1b..HEAD`; build-check does not
  prove provenance. Preserve source hashes and dispositions per desktop/SOURCES.md.
  Do not overwrite earlier logs. Append `r16-report.md`: tests, commands, output,
  changed assertions, remaining gaps. Report clean committed handoff; no GUI claim.
