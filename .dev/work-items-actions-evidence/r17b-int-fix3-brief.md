# R17b on the integrated branch — fix round 3: a live writer is "busy", not "interrupted"

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`, clean at `b3020467d328d31ed9655f745ab9cbe4840899d0`.
Same implementer; fence and process as in `r17b2-fix1-brief.md`. Logs
`r17b-int3-*.log`; append "Fix round 3" to `r17b-int-report.md`. Keep it small.

## Scoped re-review at b302046 — what stands

All four round-2 findings ADDRESSED: both record forms check before capture/write
(eight-marker test); `CheckoutChanged` keeps Refresh in EN/ZH; the signed-out notice
offers the shared sign-in action with the warning unchanged; one owner fact feeds the
page and the dispatch, with typed reasons and the 25-control owner table. Controller
full suite at b302046 passes (host group 331; whole host 678 + the three known).

## Open findings (verbatim)

- **P2 — another account can recover the uncertain result.** `NoticeEntry.order` carries the account epoch (`work_items_record.rs:520`) but `notice_page` never compares it; `show_primary` (`:786-799`) offers `recover` to any signed-in account, and `01f0d742` explicitly keeps it for the account gate. Sequence: uncertain result under Alice → sign out → sign in Bob → terminal card still shows Recover → Bob starts recovery. This contradicts “a stale account’s completion cannot admit recovery under the new session.” Compare the notice’s account/identity to the current one before emitting `primaryAction: recover`, and test Alice→Bob.
- **P2 — a live writer's journal is treated as interrupted.** The new pre-lock/capture check (`action.rs:901-913`, `snapshot_saved:1421,1492`, `record_adoption:2142`) reads any journal, including the journal of a Work Items writer that still holds `Lock`; a save or Record now then reports “The app could not check…” with Recover (`save_job.rs:644-658`, `situation.rs:1131`), while Recover is refused by the live lock. Distinguish `Lock::presence` live from stale; return the busy/wait reason, not unverified.
- **P3 — capture read failure has no control.** `capture_failure` maps `CheckoutRead`/`ReadLimited` to `retryable:false` (`save_job.rs:644-658`); `of_record_status_for` for a saved design falls to `Action::None` (`situation.rs:1162-1170`), so the page says “Try again” with only the header Refresh. Map those read failures to `RetryRead`/Refresh.
- **P3 — unreadable deferred owner speaks the wrong reason.** `slot_owner`/`owner_reason` (`work_items_record.rs:2045-2058`) emit “Wait for the recording…” while `recheck_deferred` (`:1009`) cannot settle an unreadable checkout; the existing `ui.work_items_owner_operation_unreadable` text (`tickets.rs:766`) is never used for the page owner reason. Use the unreadable reason and keep a clear recovery path.
- Evidence gaps: no account-switch terminal-notice test; no live-writer journal test; no capture `CheckoutRead`/`ReadLimited` page test; no account-switch Retry test.

## Rulings

1. **First finding: not accepted as a defect — pin the intended behaviour instead.**
   The #93 rule is about *admission*: a completion earned under an old account never
   admits **automatic** recovery (`pending_recovery`) under a new one. That stays, and
   `apply_write_report` already says why the notice itself is kept: "the bytes are a
   fact about the project, not an admission to act under the new account". An explicit
   "Check and recover" pressed by the person who is signed in **now** is a new human
   decision that goes through the write door like any other write; recovery repairs
   the project, it does not act in the old account's name; and without it the new
   person would face a warning with no way forward (the same project, closed and
   reopened, earns project-open recovery whoever is signed in). So: do not hide
   Recover from the new account. Add the test the reviewer asked for, asserting the
   intended outcome on Alice → sign out → Bob: the unverified notice is still shown;
   no automatic recovery is admitted (`pending_recovery` empty, nothing runs across
   frames, project byte-identical); the explicit Recover is offered and, when Bob
   presses it, runs under the current writer rule. If, reading the code, an explicit
   recovery by Bob could attribute anything to Alice or use Alice's captured intent,
   credentials or billing admission, stop and report that — that would be a defect.
2. **A live writer is busy.** Where the pre-lock / capture-time check sees a journal,
   it distinguishes a writer that still holds the lock (live) from a stale one. Live
   → the existing busy/wait outcome (retryable, plain "another change is being
   recorded; try again when it finishes", no Recover); stale or no lock → the
   interrupted class with Recover, as now. Both `snapshot_saved` call sites and both
   record forms. Do not weaken the post-lock check. Tests with a real held lock and
   journal from another `Git` handle: save-triggered record and Record now → busy,
   nothing written, no Recover offered; lock released with the journal left →
   interrupted with Recover.
3. Capture `CheckoutRead` / `ReadLimited` → the read-again action (Refresh / RetryRead)
   with plain wording; pin both cells in the table test.
4. Unreadable deferred owner: the page's owner reason uses the existing
   "cannot be read" wording for that case, not "wait for the recording"; test.
5. Account-switch Retry test (the remaining evidence gap).

## Tests first, checks, handoff

Tests-only commit, RED on that clean commit (first line of every recorded log = SHA of
a clean committed tree), then the fix; regenerated bundle in its own commit only if a
page source changes; inventory hashes last and alone. Check list as in
`r17b2-fix1-brief.md`, ending with the whole host binary once, failures named. Update
the private fixture copies and both patches only if a notice assertion changes. Clean
committed handoff; return status, commits, one-line test summary, concerns.
