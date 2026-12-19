# F1 fix round 2 — four small follow-ups from the seat-A1 re-review at 4098c75

Same checkout, branch (`feat/work-items-f1`) and process as `f1-brief.md`; commits on top
of whatever your test-adaptation step left. Logs `f1-fix2-*.log`; append "Fix round 2" to
`f1-report.md`. Keep each change as small as the sentence that describes it.

## Re-review verdict

A1-2 ADDRESSED (all three readback branches right; no sibling with the same pattern).
Outside-operation half of A1-1 ADDRESSED. C1 project half ADDRESSED. A1-11 ADDRESSED at
both delivery gates. Open (verbatim):

- **P2 — setup retry can strand the person (`store.rs:528–550,558–566`).** A ref-write error leaves setup’s index installed. Save a newer design before retrying: the refreshed plan differs from that index, and both first and existing baseline paths reject the mixed staged/unstaged state. Preserve enough evidence to reset only setup’s own staged entries, then replan; never reset unrelated staging.
- **P2 — an archive action can bypass a newer unresolved write (`action.rs:930–939,3509,3617`).** Leave an older archive, then get an unverified publication with an active journal. Restore or Discard on the older archive can change files or the index while the newer journal remains. Reserve the journal bypass for `recover_tracked`; require normal admission for separate archive actions.
- **P2 — a normal Save can make the new disk hold permanent (`action.rs:2200,3629,4202–4206,4245–4267`).** A publication lands but recovery archives it because an unrelated file prevents clean verification. Remove that file and Save a design before retrying Recover: Save can advance the target, Recover requires the exact archived tip, and Discard refuses a moved target. Add an explicit Keep-current-state action that retains the archive bytes and releases the hold without changing history or files.
- **A1-9 re-raised as P2.** On Linux, Save As `a:b.sc` in a contribution, record it, then deliver it. Undo and single-file Restore now refuse the historical path (`action.rs:1251–1276`, `panel_history_change.rs:436–446,492–517`). Renaming the current file cannot fix the receipt. Use the same platform-aware literal-path policy for delivery and its inverse.

## Rulings

1. **Setup undoes its own staging when the history step fails.** When the ref write
   returns an error (and its readback shows it did not land — use the readback rule you
   just built), setup restores the index entries it installed to what they were before
   returning the error, so the next plan starts from the state the person sees. Only its
   own entries. A crash exactly between the two steps is not in scope (P3). Test: inject
   the ref-write failure, save a newer design, retry → setup completes with the newer
   bytes.
2. **Archive Restore and Discard are ordinary checkout writers.** Only `recover_tracked`
   may pass an unfinished earlier write's journal; the separate archive actions go through
   the normal post-lock admission. Test: older archive + a newer unresolved journal →
   Restore and Discard refused with the existing typed class, nothing changed; after the
   newer write is recovered they work.
3. **A hold can always be released without Git tools.** Test first on a real fixture: an
   archive whose target has since moved (the person saved after the archive was made).
   Today Recover needs the exact archived tip and Discard refuses a moved target, and
   since round 1 the hold also stops formal delivery. Smallest remedy: the existing "keep"
   decision (keep the current state; the archived bytes stay retrievable where they are
   today; history and files unchanged) is accepted for an archive whose target moved and
   releases the hold. No new page action if the existing keep message can carry it; if the
   page cannot reach it in that state, say exactly what the page would need (another task
   owns the page). If the sequence does not reproduce, pin it and say why.
4. **One name rule for what may enter history, on every platform.** The recorder already
   refuses names Windows would alias or reject (trailing dots and spaces, reserved device
   names) on Unix too, "so a project shared with Windows cannot acquire them". Complete
   that rule with the characters Windows cannot hold in a file name (`< > : " | ? *` and
   control characters) and make the history-change path check (undo, single-file restore)
   use the same function, so nothing can be recorded and delivered that cannot be undone
   or restored. The outcome class and wording are the existing "this name cannot be
   recorded" ones; if the sentence shown would be untrue for these characters, report the
   key instead of editing wording (another task owns the overlays). Tests: `a:b.sc` is
   saved but not recorded, with that reason, on Linux; a path already in history under
   the old rule (construct one directly) can still be undone and restored or is refused
   with a true reason — say which and why it is acceptable.

## Checks

As in `f1-brief.md`: per ruling tests-only commit, RED on that clean commit, fix; project
crate both modes; clippy; `record_`, `new_project_`, `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`; `page_error_summary`; whole host once, failures
by name (exactly the three long-known ones expected); SOURCES hashes last and alone.
Return: status, commits, per ruling "fixed / pinned / needs the page", one-line test
summary, concerns.
