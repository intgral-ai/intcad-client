# F2 — final-review fixes in the desktop host

From the whole-branch final review at `635513fa`. Findings verbatim:
`final-review-findings.md` (IDs below); rulings: `final-review-rulings.md`. Owner's
standing instruction: keep the engineering simple.

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` only (clean on
`integration/trial-9` = `635513fa`). Create `feat/work-items-f2` there at
`635513fa833e1b7ece626d32aaa297a82e843667`. Target
`/home/hyjing/Code/intgral/.dev/work-items-r22-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`.

Fence: three other tasks run elsewhere. Yours: `desktop/crates/ui-egui/src/tickets.rs`,
`tickets/work_items_record.rs`, `save_job.rs`, `tests/work_items_recovery_guard.rs`,
`desktop/apps/solidcraft/src/main.rs`, host tests, and in the page only
`desktop/packages/assistant-web/src/host.ts` (`post`). Not yours: the project crate,
`new_project*.rs`, the `.tsx` views, locale overlays (if you need a sentence, reuse one;
otherwise report).

## Items

1. **B1 (P1) — every write message from the page carries its activation.** Verified:
   `tickets.rs` ~3107 requires the activation only for legacy `ticket_*` kinds and
   setup/identity, and `host.ts` `post` stamps only those; `ticket_work_items_comment`,
   `_create`, `_edit`, `_requirement_add` and the other Work Items writes check the
   Work Items context but not who the writer was when the message was made. Simplest
   form: the page stamps every Tickets message; the door requires a verified activation
   for every kind the table classifies as a write (and keeps the lighter equality check
   for the reads that need one today). The table stays the single source. Tests: for
   every write kind in the table, a message stamped under writer A and delivered after B
   replaced A on the same checkout with the same item and tip → refused, project
   byte-identical; the same message with the current activation → accepted (reuse the
   valid-payload rows).
2. **B2 (P1 as rated; same rule you built for the closure save) — a deferred page write
   checks its writer immediately before its first mutation.** `work_items_record.rs`
   `start_recovery` (~1659–1700): the door admits it, the worker may spend seconds opening
   the store, then recovers without looking at the writer again. Carry the writer session
   and check `may_start()` right before `recover_tracked`; a refusal reports the typed
   sign-in refusal and changes nothing. Then list every other worker a page message can
   start (publication / delivery / undo / restore, contribution, record now, retry, lock
   recovery, forced recovery, archive decisions) and apply the same one check wherever a
   read phase sits between the door and the first mutation; a transaction past its check
   finishes (owner decision). Record made by a person's own Save is not a page write and
   needs no writer (current behaviour). Tests through the existing fixture-local gates:
   recovery parked before its first mutation, sign-out, resume → nothing changed, typed
   refusal; one sibling.
3. **B3 host half (P2) — Inspect is a read.** `tickets/work_items_record.rs` `receive`
   (~1464) refuses `ticket_work_items_record_inspect` without a writer although the door
   table calls it a read. Let it through signed out (checkout and busy checks stay). The
   page half (showing the control signed out) is another task's. Test signed out: Inspect
   answers, project byte-identical.
4. **A2-3 last sentence / C6 last sentence (P2) and C16 — a successful recovery settles
   what it recovered.** The reviewers say that after a record ended "unverified" and the
   person's recovery succeeded, the record status still shows "unverified"
   (`work_items_record.rs` ~1759–1784); and that the same return clears checkout-wide
   holds even when recovery reports a manual archive. Test first. Intended: after a
   recovery that verified the checkout, the record status for that checkout is replaced by
   the re-checked truth (recorded, or the saved-not-recorded state with its normal
   action), never left as a stale warning and never cleared without a re-check; holds are
   cleared only for what was actually reconciled. If the code already does this, keep the
   tests as pins and say so.
5. **A2-5 (P2) — restoring an archived file reloads the open design.** After
   `ticket_work_items_recovery_restore` writes the archived bytes over a clean open design
   the tab keeps the old model. Queue the same reload that delivery / undo / single-file
   restore use (the R19 path, including a design reopened through the file dialog and a
   tab that is not shown; a design with unsaved edits follows the existing keep/discard
   rule). Test model bytes, not only disk and history.
6. **A2-6 (P2) — quitting after Save does not drop that Save's record.**
   `main.rs` `on_exit` waits for the save (`save_job::tick(.., true)`) but not for the
   record that save starts. Wait for the record of the final Save (and a record already
   running) with a sensible bound; do not add waits for publication, contribution or
   recovery — an interrupted one is what recovery on next open is for. Test: save, exit
   path, reopen → history has the save; no unrecorded-changes state.
7. **A2-8 (P2, Windows) — the recovery guard test compares paths by components**, not
   native display strings against slash strings, and its protected-field list includes
   `paused_recovery`. Keep it meaningful: it must still fail when another module touches a
   protected field (show that with a temporary working-tree edit in a RED log that says so).

Not yours (ruled, see the rulings file): A2-1 (by design), A2-2, the first half of A2-3,
A2-4, A2-7, A2-9, B4.

## Process and checks

Per item: tests-only commit, RED on that clean commit, then the fix. First line of every
recorded log = SHA of a clean committed tree, last line `EXIT=<n>`; logs `f2-*.log`,
report `f2-report.md` in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`.
One host suite per cargo invocation: `tickets_`, `record_`, `assistant_ticket_writes`,
`assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`, `new_project_`; ui-egui tests
`work_items_recovery_guard`, `locale_ids`, `notice_words`; wasm check; the eight-test
stress loop from R23 (50 runs, 0 failures); bundle regenerated in its own commit
(`host.ts` changes it) and `--check`; `node r23-browser.mjs` with `CHROMIUM` exported as
`run-browser.sh` does; whole host binary once, failures by name (expected exactly the
three long-known ones; #174's keyring flake named separately). `desktop/SOURCES.tsv`
hashes last and alone. No subagents, other checkouts, push, merge, CI, GUI or
intcad-e2e; no edits to the shared browser fixtures; never hand-edit `dist/`. Return:
status, commits, one-line test summary, per item "fixed / pinned / could not reproduce",
the list of deferred page workers and where each checks its writer, concerns.
