# R17b part 2 — controls that match what the host will accept, and plain failure wording (#162)

Pre-merge task for PR #145. Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c`
only, branch `feat/work-items-r17b`, starting from the clean SHA named in your dispatch
(part 1's handoff). Fence, cherry-pick constraints (stay out of
`tickets/work_items_record.rs`, `tickets/goal.rs`, `save_job.rs`, `WorkItemsNotice.tsx`
admission/notice logic unless an item forces a small local edit; regenerated bundle in
its own commit; `SOURCES.tsv` hashes in their own last commit), locale rules and process
exactly as in `r17b1-brief.md`. Unchanged: the Assistant/MCP write hold, the
recovery-admission entry point and its guard test, holds, bounded workers, preferences.

The person does not know Git. This part is about two promises the Work Items panel makes
in every failure or waiting state: **(A) every button it shows is one the host will
accept right now**, and **(B) what it says is plain, truthful and names the next step**.

## A. Visible controls = native eligibility

1. For each failure/record state the panel can show, the control offered must match what
   the host will actually do:
   - a failed record of a **saved design** offers a retry of that record; a failed
     **Record now** (`status.path == None`) is a different thing and must not be offered
     as a retry of a saved design; a superseded untracked design requires saving again
     and says so;
   - a non-retryable `NotRecorded` and an inventory-level snapshot failure offer **no**
     retry (and say what to do instead);
   - every Recover control (including the one in
     `desktop/packages/assistant-web/src/tickets/ErrorNotice.tsx`) is disabled while a
     recovery is running, and the running state stays visible;
   - identity/sign-in: when the host would refuse for missing sign-in or identity, the
     panel offers the sign-in/identity route (as fixed in part 1 item 4) and not the
     write control; a stale request refusal tells the person to refresh and offers that.
   Test each through both the real message dispatch (host test: the message the button
   posts is accepted or the button is absent/disabled) and the visible buttons.
2. Every `Action::ALL` outcome against the real routes. The browser fixture
   `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/check-record.mjs`
   already has a positive matrix (around lines 235–282). **Do not edit the shared
   fixtures** (other checkouts run them). Work on a private copy:
   `cp -r /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser-r17b2`
   and run it with
   `WI_BROWSER_FIXTURES=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser-r17b2 bash /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/run-browser.sh "$PWD"`
   (also run once without the variable to show the shared fixtures still pass, or list
   exactly which shared assertions your change legitimately breaks and why). In the
   copy, expand the matrix: per row compare the **entire** delta of posted action
   messages, including expected context/payload and no extra post; `none` has no control
   and posts nothing; only `retry` posts the record retry; include the sign-in case,
   keyboard activation, collapsed details and copy. Keep reproducible mapping/route
   assertions in the repo as well (Rust or page-level tests), since the fixture lives
   outside it.
3. `desktop/crates/project/tests/page_error_summary.rs`: `assert_closed` must
   unconditionally assert the original injected markers in details for the cases that
   carry them (no `if … contains("git -c")`); keep the existing negative summary/next
   assertions in both languages.

## B. Failure, next-step and record-status vocabulary, EN and ZH

4. Source list: `/home/hyjing/Code/intgral/.dev/work-items-ux-audit/fff94d3-terms.tsv`
   (106 key/EN/ZH rows flagged by the UX audit at an older commit — re-locate each key
   at your base; some are already gone or fixed) plus `situation.rs` (every summary and
   next step, including the commit instruction) and
   `desktop/assets/locales/pending/work-items-record.json`. In scope: every string that
   is a **failure, refusal, uncertainty, waiting or next-step** message or a record
   status — the `def_*`, `goal_*`, `comment_*`, `history_*`, `change_*`, `snapshot_*`
   and record hints among them. Rules: no Git terms (branch, commit, ref, tip, pin,
   checkout, worktree, detached, HEAD, repository, hash…) and no identifiers or raw text
   outside collapsed Technical details; say what happened, whether anything was changed
   (never "nothing changed" after a write the app could not verify), and one next step
   that exists; EN and ZH say the same thing. A string that tells the person to use a
   control ("Use Refresh…") must name a control that is on screen in that state.
5. Out of scope, by an earlier decision — **list them, do not rewrite them**: static
   labels and evidence fields of the normal (non-failure) views that show version/copy
   identifiers (e.g. "Editing branch {branch} (not a Work Item)", pinned-tip evidence
   rows, receipt fields). Those change with the new panel. Put every such key you leave
   alone into the report as "deferred to the new panel", with the reason it is not a
   failure/next-step message. When unsure which side a key is on, treat it as in scope.
6. Changed wording = new keys in the pending overlays; remove keys nothing uses
   (`git grep` proof); regenerate the bundle with the repo tool; `locale_ids`,
   `web_text_order` and `notice_words` must pass; add a test that scans the in-scope
   keys (EN and ZH) for the forbidden vocabulary so it cannot drift back, with the
   deferred keys as an explicit allow-list that the test prints.

## Tests first, checks, handoff

Per group (A1, A2, A3, B): tests-only commit with behavioral RED on your then-current
HEAD (a compile error or an already-passing test is not RED — say which), then the fix.
Checks, logs (`r17b2-*.log`) and report (`r17b2-report.md`) as in `r17b1-brief.md`,
plus: the control/eligibility table (state → control shown → message posted → host
outcome → test), the full key table (key → old EN/ZH → new EN/ZH, or "deferred" with
reason, or "gone"), and the private fixture's diff against the shared one saved as
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17b2-fixture.patch` so the
controller can apply it to the shared fixtures at integration. Commit in milestones;
clean committed handoff. Return only: status, commits, a one-line test summary,
concerns. If a group cannot be done inside this scope, stop that group, report the
exact obstacle, and finish the others.
