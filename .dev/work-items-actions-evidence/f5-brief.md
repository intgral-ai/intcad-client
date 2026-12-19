# F5 — final-review joins that span the project layer, the host and the page

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-f5`, clean at `56cb454f` = the four final-review fix packages integrated
onto 635513fa (F1 project layer aa5174f, F2 host 71ea8fc, F3 dialog + wording 7225652,
F4 page c5055b2, plus integration commits). Do not move `feat/work-items-desktop-actions`
(still 635513fa). Target `/tmp/opencode/work-items-actions-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`. You are the only writer; no
other task is running. At this base: full host 772 passed + the three long-known
failures; shared page fixtures green with `f3-fixture.patch` and `f2-fixture.patch`
applied (private copy `browser-trial11/` in the evidence folder — use it as your fixture
base); `r23-browser.mjs`, `f2-browser-activation.mjs`, `f4-browser.mjs` pass. Each item below is something one of the four fix packages
finished on its own side and reported as needing the other side. Owner's standing
instruction: keep the engineering simple. New sentences go in a pending Work Items
overlay (EN and ZH), no Git terms (`locale_ids.rs` scans by rule; "branch", "push",
"repository" and the like are refused).

## Items

1. **Keep for a result whose place has moved on (from F1 fix round 2, ruling 3).** The
   project layer now accepts the existing "keep" decision for a publication archive whose
   target moved since it was made (the person saved afterwards): the archive is moved to
   `recovery/resolved/…` intact, history and files are unchanged, the disk hold lifts.
   The window cannot reach it: `WorkItemsView.tsx` offers only Discard for
   `kind: "publication"`, the host payload carries no eligibility fact, and after an
   accepted Keep the host only rescans — it does not settle that target's warning and
   in-memory hold. Do: the host says for each listed archive which decisions the project
   layer will accept now (ask the project layer; do not re-derive on the page); the page
   offers exactly those; after an accepted Keep the warning and the hold for that target
   are settled through the existing `write_finished` route (no new entry point; the
   recovery guard test stays strict). Tell the person, in the existing or one new
   sentence, that the kept-aside version is still on this computer and where
   (Technical details may carry the folder). Host test on a real fixture end to end;
   page scenario.
2. **A design name that cannot enter version history (from F1 fix round 2, ruling 4).**
   Saving `a:b.sc` (or another name the shared rule refuses) saves the file and is
   correctly "saved, not recorded", but the status still says "Use Retry to record it"
   (`ActionError::Path` at capture → `RefusalReason::SavedNotRecorded` in `save_job.rs`).
   Retry can never work. Do: a typed, non-retryable outcome with one new sentence pair —
   the design was saved; its name cannot be kept in version history (it would not open on
   every computer); save it under another name — and no Retry / Record now for that file.
   `page_error_summary`'s exhaustive mapping covers the new variant. Host test in EN/ZH.
3. **Publishing a comparison result to the task that is open in this window (C3).** The
   page now disables Publish there but has no sentence saying why, and when the request
   does reach the host the pre-write refusal is presented with Recover. Do: the host maps
   that refusal (nothing was written) to one new sentence pair with no action — this task
   is the one open in this window; publish after opening a different task / copy here
   (find the wording that is true for how the person actually gets out of this state in
   the app, without the word "branch") — and the page shows the same sentence beside the
   disabled Publish. Then the page follows the host's action again: remove F4's blanket
   Recover suppression in `WorkItemsComparisonView.tsx` so a formal-delivery failure that
   really left an unfinished change still offers Recover. In the unverified-publish state
   offer the one read action (refresh) regardless of sign-in; no "sign in to record" line
   there.
   Note from the page fix round: the definition form in its uncertain state currently has
   no exit at all (header control withheld, Cancel disabled — the pre-fix behaviour was
   restored on purpose so a second submission cannot follow an unverified first one).
   Item 4 is what gives it its exit.
4. **Forms settle on a verified re-read (C5).** The page cannot tell a fresh read from an
   unrelated state push, so the requirement form re-enables Submit on any later state,
   and the definition form in its uncertain state unlocks only on a matching receipt (a
   plain Refresh never settles it). Do: the host sends a counter that advances only when
   the Work Items data was actually read again; the forms unlock on a matching terminal
   receipt or on a read newer than the submission — and after such a read the person can
   close the form or submit again knowingly (the re-read list shows whether the item or
   requirement exists). The shared page fixtures pin the old Cancel-disabled behaviour:
   hand back a fixture patch with the new expectation.

5. **The writer check sits at the first mutation inside the project-layer jobs (seat B
   re-review of F2: B2 not complete).** Verbatim: "**P1 — Ungated preparation and early
   publication admission.** `desktop/crates/project/src/work_items/panel_goal.rs:723,777`
   and `panel_history_change.rs:658,729`: confirm closure, undo or restore, then sign out
   during preflight. The preparation worker can still take the lock and write candidate
   objects; discarding its reply cannot undo that. The later check also precedes
   multi-command reads (`panel_goal.rs:850–860`, `panel_history_change.rs:991–996`), so
   sign-out there can precede a new lock and a ref or design-file change. This is a read
   phase before writing, not just the final handoff. Pass the captured writer check into
   both jobs at their first mutation boundary." Ruling: taken, in the smallest form the
   code already uses elsewhere — a callback handed to the job and called once, under the
   lock, immediately before its first write (as `recover_tracked` and Record now's final
   callback do). Goal closure, delivery undo and single-file restore: both the preparation
   job (if it writes anything, including candidate objects) and the publication job. A
   false answer returns the typed sign-in refusal with nothing written; a job past the
   call finishes. The project crate learns nothing about accounts — it gets a
   `FnOnce() -> bool` (or the existing callback shape). Extend the F2 parked tests so the
   park point is after the host handoff and before the lock.
6. **A stale-session refusal settles the form that is waiting for it (seat B re-review:
   P2).** Verbatim: "**Stale comment can strand the panel.**
   `desktop/crates/ui-egui/src/tickets.rs:3143` and
   `desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx:199,387`: submit from the
   old render during a same-project tab switch. The host correctly refuses, but sends no
   comment receipt; context and sign-in stay unchanged, so “Recording…” persists and
   Refresh stays disabled. Return a matching stale receipt and keep the draft." Ruling:
   the door's stale-activation refusal answers a Work Items comment / create / edit /
   requirement submission the same way its sign-in refusal already does (a refusal receipt
   correlated by kind, request and context; never for an id whose outcome the host already
   holds), the form shows the existing "no longer belongs to the active Tickets session"
   line, keeps the draft, and can be submitted again from the current render.

7. **Quit keeps every Save that was already made (seat A2 re-review of F2: P2).**
   Verbatim: "**Final queued Save is dropped on normal Quit.** `src/lib.rs:1185–1196`,
   `src/save_job.rs:445,1006`: Save A, then save B while A is still recording, and quit
   after B’s file save completes. Exit clears B’s queued snapshot before the new drain can
   see it; B is saved on disk but absent from history. Preserve already-admitted
   local-Save snapshots through exit teardown. The new test calls the drain directly and
   misses that teardown." Ruling: taken — order the exit teardown so the drain sees the
   queued snapshot (running record, then the queued one, inside the same 10 s bound); the
   test goes through the real exit path. At the bound, nothing is cancelled and nothing
   claims the record happened.
8. **"Check and recover" always ends (seat A2 re-review of F2: P2).** Verbatim: "**A
   transient readback failure strands the record warning.** `src/save_job.rs:838–866`:
   Recovery verifies the landed adoption and removes its journal, but a slow or
   temporarily unreadable checkout can fail the separate two-second status read. Every
   later Recover returns no `Cleaned` outcome, so “Check and recover” loops. Retain the
   verified adoption’s commit and paths for retry; generic `Cleaned` plus current history
   also cannot prove it was this design’s record." Ruling: taken, simplest evidence — when
   the person asks to check an unverified record and recovery finds nothing left to
   recover, the status is settled from a direct comparison for that design: the saved
   file's bytes against what version history holds for that path at the current tip
   (equal → recorded; different → saved, not recorded, with its normal action); a read
   that fails leaves the warning and says the check could not be made (retryable), never
   loops silently. Writes on Windows are slow (#178): do not hang this on a two-second
   deadline that a healthy machine can miss.

## Process and checks

Per item: tests-only commit (host and/or project), RED on that clean commit, then the
fix; page scenarios in a private single-file test modelled on `f4-browser.mjs`;
regenerated bundle in its own commit; `desktop/SOURCES.tsv` hashes last and alone. First
line of every recorded log = SHA of a clean committed tree, last line `EXIT=<n>`; logs
`f5-*.log`, report `f5-report.md` (final EN/ZH table of the new sentences). One host
suite per cargo invocation: `tickets_`, `record_`, `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`, `assistant_web::work_items_read_tests`;
`cargo test -p intcad-project` both modes; ui-egui `locale_ids`, `notice_words`,
`web_text_order`, `work_items_recovery_guard`; wasm check; bundle `--check`; shared page
fixtures via `run-browser.sh` (with your fixture patch applied to a private copy);
`r23-browser.mjs`, `f2-browser-activation.mjs`, `f4-browser.mjs`; the 50-run stress loop;
whole host binary once, failures by name (exactly the three long-known ones expected).
No subagents, other checkouts, push, merge, CI, GUI or intcad-e2e; no edits to the shared
fixtures; never hand-edit `dist/`.
