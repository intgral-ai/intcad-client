# R19 — a design that was closed and reopened must still reload after a write (#172, P1)

Pre-merge fix for PR #145 (Work Items desktop actions). You work ONLY in
`/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch `feat/work-items-r19`, clean at
`4ff266ca1b1a9c8953ef24dafed019a28ece87a5` (`<base>`). Local commits only; no branch
switch, other checkouts, subagents, push, merge, CI, GUI, fixture edits, no `intcad-e2e`.
Another task is changing `tickets.rs`, `tickets/goal.rs`, `tickets/work_items_record.rs`
and the page on the main branch right now and your commits will be cherry-picked onto
it: keep the diff small and local, do not reformat or move code, do not touch the page
or locale files unless a requirement below forces it, and put the `desktop/SOURCES.tsv`
hash update in its own last commit.

## Observed (real Windows 11 window, build b06959f; not exercised on Linux)

Two projects A and B, each with `Box.sc` open in a tab of one window. Earlier in the
session the person had **closed A's `Box.sc` tab and reopened it through the File → Open
dialog**. Later, in A, they confirmed a one-file restore from delivery history (a write
into A's checked-out `main`), and switched to B's tab while it was recording. A's write
landed: new commit, only `Box.sc` changed, journal empty, published action written, disk
bytes are the restored design (20×25×45). Back on A's tab: no reload, no question, no
banner, and Edit Box shows the old in-memory model (20×30×45). A save now would write the
stale model over the restored file. Evidence: `…/windows/runs/intcad-win-intcad-client-work-items-actions-40dfc7017864-w99/20261212T213421Z-993171/REPORT.md`
(section "#172 two projects with the same design name"; line 68 is the close-and-reopen).

## Root cause found by reading (line numbers at b06959f; re-locate at your base and CONFIRM with the RED test — if the test does not fail for this reason, stop and report)

- Every tab close calls `file_tree::forget_reload` (`documents.rs:736,755`), which inserts
  the design's path into `file_tree.reload_closed` ("the person explicitly closed it")
  and removes it from `reload_automatic` (`file_tree.rs:1859-1867`).
- Only `file_tree::open_path` (opening from the Files tree, `file_tree.rs:1678-1682`) and
  `reload_now` clear that marker. Reopening through the file dialog, recent files, the
  start page, the control command or a drop leaves it set for the rest of the session.
- `admit_reload_install` deliberately keeps explicit-close markers across a new install
  (`file_tree.rs:1805-1816`).
- `reload_settled_for_root` (`tickets.rs:2063-2100`) skips an admitted session whenever
  `reload_was_closed(path) && !reload_was_automatic(path)` — **before** it looks at whether
  that design is open with the admitted (pre-install) session. So the pending reload of a
  design that is open and stale is declared settled.
- `settle_pending_reloads` runs on the always-run frame path (`poll_record_background`,
  `lib.rs:3270`), earlier in the frame than the pump (`tickets::tick` →
  `pump_current_pending_reload`, `lib.rs:3578`), and the pump only handles the shown
  project. So with B shown the entry for A is removed on the next frame: no reload ever
  runs and the save guard (`work_items_save_blocked`) is gone. With A shown the same may
  happen when the completion is applied before `lib.rs:3270` in that frame — establish by
  test whether it does.

## Required behaviour

1. A design that is open with the session that predates the install is never settled by
   anything except its reload (a new session) or the person's explicit Keep. A "closed by
   the person" marker can only excuse a tab that is **absent**.
2. The marker does not outlive the design being opened again, by any route (Files tree,
   file dialog, recent/start page, control `doc.open`, drop, the automatic reopen). It is
   state about one pending reload, not about the path for the whole session.
3. The pending reload of a project that is not the shown one survives every frame until
   the person returns to it; then a clean design reloads and shows the installed bytes, a
   design with unsaved edits gets the existing question, and until then Save and Save As
   into that project stay refused with the existing wording. The other project is never
   touched. The result must not depend on whether settle or pump runs first in a frame.
4. Check, by reading and by test, that the pump for the shown project runs on every frame
   in which that project's design is shown, whichever right-rail panel is open (Tickets,
   Files, Assistant, none). If it only runs while the Tickets panel is the open panel, a
   person returning to A with another panel open would see the stale model: fix it on the
   always-run path without making the pump touch a project that is not shown.
5. Keep what works: a tab the person closes while its reload is pending is not reopened
   behind their back; an explicit Keep ends the guard; a removed design closes; the one
   automatic reopen and its retry wording; a clean sibling that already reloaded is not
   closed again on every tick; `set_root` does not drop pending questions.

## Tests first (tests-only commit, behavioral RED on `<base>`)

Host tests through the real handlers and frames in
`desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`, next to
`a_checked_out_publication_reloads_only_its_own_root_after_a_switch`,
`a_cross_project_reload_applies_the_changed_box_bytes` and
`a_pending_reload_in_one_project_is_not_masked_by_an_owner_in_another`. Use the real
frame order (`logic`/the always-run path, then the Tickets tick) rather than calling the
pump directly, and reopen the design the way the file dialog does (not through
`file_tree::open_path`):
- A's design closed and reopened by the dialog route; delivery-change publication in A
  (undo or one-file restore) completes while B is the shown tab; several frames on B
  (A's pending reload still there; Save and Save As into A refused; B's bytes, session
  and refs unchanged); switch back to A → A's session uid changed and the model is the
  installed bytes.
- The same with A shown the whole time (settle-before-pump order).
- The same with A holding unsaved edits → the existing question, nothing discarded.
- Returning to A with a right-rail panel other than Tickets open (requirement 4).
- A tab closed by the person while its reload is pending stays closed; reopening it by
  any route gives the installed bytes and leaves no guard and no marker.
- A direct test of the settle rule: admitted session still open + closed marker → not
  settled.
State for each test whether it was RED on `<base>` or coverage. A compile error or an
already-passing test is not RED.

## Process and handoff

Bash, `CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target
CARGO_BUILD_JOBS=4`, cargo `--manifest-path desktop/Cargo.toml --locked --offline`, no
native `--target`. Logs `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r19-*.log`
(first line the clean SHA, then the command, output, last line the real `EXIT=<n>`;
compile lines must show your checkout). After the fix: all `goal_tests`,
`work_items_record_tests`, `work_items_read_tests`, the ui-egui unit tests that touch
`file_tree`/`documents`, `-p solidcraft-ui-egui --test work_items_recovery_guard`, wasm
check, `git diff --check <base>..HEAD`. Then, as the last commit, working hashes of
changed indexed files in `desktop/SOURCES.tsv` and
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`). Report
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r19-report.md`: confirmed
cause (which test proved it, and whether the A-shown order also failed), the rule now
enforced, the lifetime of the closed marker (event → set/cleared), requirement 4 finding,
tests (RED vs coverage), commands/results, gaps (no Windows run, no real window). Commit
in milestones (tests-only; fix; inventory). Clean committed handoff. Return only: status
(DONE / DONE_WITH_CONCERNS / NEEDS_CONTEXT / BLOCKED), commits, a one-line test summary,
concerns.
