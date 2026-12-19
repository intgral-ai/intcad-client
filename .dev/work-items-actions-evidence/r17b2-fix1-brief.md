# R17b fix on the integrated branch — an unverified record must not sound safe; no control the host refuses

Checkout and base are named in the dispatch: the integrated #145 branch
(`intcad-client-work-items-actions`), which already contains R17b parts 1 and 2 as
cherry-picks on top of the recovery/notice/root-identity work. You are a different
implementer from the one who wrote R17b; its briefs are `r17b1-brief.md`,
`r17b1-fix1-brief.md` and `r17b2-brief.md`, its reports `r17b1-report.md` and
`r17b2-report.md` (same folder). Local commits only; no other checkouts, subagents,
push, merge, CI, GUI, `intcad-e2e`. Logs `r17b-int-*.log`; report
`r17b-int-report.md`.

Binding rules (unchanged): the person does not know Git; the window says in plain
words what happened and names a next step that exists; no Git terms, identifiers or
raw text outside collapsed copyable "Technical details"; **never wording that makes a
write the app could not verify sound finished, failed or harmless**; **never a control
the host will refuse**; refusals recognised by type, not by text. The typed facts for
"did a write start / may it have written" are the ones the recovery work already
established (`WriteReport`, `RecordOutcome { published, .. }`, the notice outcome
classes) — use them, do not add parallel flags.

## A. Independent review of R17b part 2 at 8366c10 — open findings (verbatim)

- **P1 — uncertain record sounds safe.** `RecordOutcome::published` is discarded at `save_job.rs:765-772`; a ref-advanced unverified write reaches `of_record_status_for(..., NotRecorded, false)` → `SavedNotRecordedNoRetry` "Your change was saved but could not be recorded… Save the design again" (`situation.rs:1089-1092,522-529,679-684`), and the status line says "Saved, but not recorded." (`save_job.rs:633-635`; `work-items-record.json:32`). Old text kept `{reason}`. Carry `published` and render `PageError::incomplete`/Recover instead.
- **P1 — terminal notice Recover stays enabled during recovery.** `WorkItemsNotice.tsx:59-60` enables "Check and recover" whenever signed in; the host refuses a second `ticket_work_items_recovery_run` at `work_items_record.rs:793-802`. The same owner gate refuses Retry (`ErrorNotice.tsx:25`) and Record now (`WorkItemsView.tsx:485`) while recovery/inspect/publication runs. Disable all these write controls while the slot is owned.
- **P1 — negative state has no way forward.** `save_job.rs:447-456` sets `path: None` + `Situation::Incomplete` when the record worker stops; `of_record_status_for` then forces `Action::None` (`situation.rs:1069-1077`) while the copy says "The last operation did not finish." / "Use Recover to finish it." (`situation.rs:165,235`). Previously `Incomplete`/`Interrupted` mapped to Recover. Preserve Recover for those.
- **P2 — shared-fixture handoff understated.** `.dev/work-items-tickets-evidence/browser/check-panel.mjs` waits on old literals at 105, 134, 452, 500-501, 645, 666, 890, 950, 1156, 1308 and 1448-1450; only the first (exclusive access) is named at `r17b2-report.md:203`. Applying that one leaves the shared run red.
- **P2 — A1 not dispatch-proven / another refused Retry.** The new host test never posts the page message; opening another design leaves Retry enabled, and `retry_record` rejects it as CheckoutChanged (`save_job.rs:665-669`).
- **P2 — missed audited keys.** `ui.work_items_goal_reading` ("Checking the pinned goal…" / 正在检查目标的固定版本…), `ui.work_items_goal_blob` ("Exact blob" / 固定的 Git blob), `ui.work_items_goal_tree` ("Goal tree reviewed" / 检查的目标树), `ui.work_items_change_ready` ("pinned evidence" / 选定的依据), `ui.work_items_publish_task` ("local task" / 本地工单分支), `ui.work_items_result_version_delivery` ("Delivery version" / 交付提交).
- **B6** The vocabulary test is an explicit 35-key `PLAIN_FAILURE_KEYS` list (`locale_ids.rs:127-146`), not a prefix or all-in-scope scan; the 25 "already plain" rows are in neither list, so a new failure key containing "branch" is not caught. `git_word` (`:168-181`) also does not match "git", "tree" or "pinned".
- **A2 (repo half)** no repo-side page/route matrix: the new host test only reads `reason["action"]` (`work_items_record_tests.rs:502`), so the route mapping still lives only in the outside fixture.
- **P3 — EN/ZH and vagueness.** `goal_uncertain_plain` says "confirmation" vs 确认回执 (`work-items-goal.json:19,67`); `preview_unavailable_plain` reads "This version … in the chosen version" (`work-items-read-only.json:50`), which is ambiguous.
(Line numbers are at `8366c10` on the R17b branch; re-locate on your base, where
`save_job.rs`, `tickets.rs` and `work_items_record.rs` differ.)

## B. Re-review of R17b part 1 at 44012d9 — P3s to close here (verbatim)

P3 journal state: an active Work Items action journal makes `try_unrecorded_changes` empty (`action.rs:1798-1799`) → `OtherProjectChanges` (“changes IntCAD did not make or cannot record”) with no action and “finish or put back” next, although the journal needs Recover; the recovery banner exists but the notice does not name it (`action.rs:148-154`, `situation.rs:136-143/206-213/740`, `panel_goal.rs:918-938`). Impact: wrong cause/next, no offered control; remedy classify a journal as unfinished/interrupted with Recover.
P3 classification robustness/budget: swallowed marker/predicate errors (`action.rs:143-150`) can hide an unfinished operation; a false Recordable could offer Record now, and `record_current` does not recheck `checkout_operation_active`; unbounded `Writer`/delivery/undo classification is unmeasured. Remedy: propagate marker errors and recheck the active operation in the record route.
P3 test coverage: no per-shape tests for tracked non-design, new design, staged-only, `MM`, deleted, renamed, clean merge/rebase markers, journal, or mix; add table-driven classification/action tests.

## C. Known failures on the integrated branch (from the controller's trial integration)

The controller cherry-picked R17b parts 1 and 2 onto the branch head in a side worktree
(`integration/trial-2`, logs `trial2-3405d4b-*.log` in this folder). It compiles;
`new_project_` 55, goal 139, read 10, locale/web-order/notice-words/guard, clippy and
wasm pass; the private actions fixture set passes. Three things fail and are yours:

1. `crates/project/tests/page_error_summary.rs::every_of_mapping_is_driven_over_every_source_variant`
   — "git: details lost "git -c core.hooksPath=/tmp/hooks add -- Box.sc": Work Items
   needs Git 2.26.0 or later; this computer has Git 2.25.9". Part 2 made `assert_closed`
   assert the injected marker unconditionally; the typed `GitError::TooOld` /
   `VersionUnknown` variants (from the "Git too old" task) build their details from
   their own fields. Decide per variant what "details keep the raw cause" means and
   assert that exactly (do not loosen the unconditional check for variants that do
   carry injected text).
2. `assistant_web::work_items_record_tests::record_status_controls_match_the_route_that_can_succeed`
   — `left: Null, right: "retry"` at `work_items_record_tests.rs:569`: on the
   integrated branch the record status/action the test expects is not in the page
   state. Find out why (the root-identity work hides record status until the root is
   readable; the test may need a frame, or the integration lost a mapping) and fix the
   cause, not the expectation.
3. The other shared fixture set
   (`/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/browser/check-panel.mjs`)
   times out on stale literals in all three runs — covered by ruling 7.

## Rulings

1. **Record outcomes keep their truth to the screen.** For every record outcome the
   page shows a state from one table (state → summary → next → control), computed in
   typed host code from the typed outcome, and the table has exactly these classes
   for a failed or unfinished record: *nothing was written* (retry or save again, as
   eligible); *may have been written, could not be verified* (`published: true`
   without a verified read, worker lost after start, `Incomplete`/`Interrupted`) →
   says so, never "not recorded"/"save again", and offers the check/recover route;
   *recorded but the project's files may be incomplete* → recover. The status line
   follows the same table ("Saved, but not recorded." only for the first class). A
   Rust test pins every (outcome × eligibility) cell in EN and ZH and fails if an
   unverified outcome gets not-recorded or success wording.
2. **One "the project is owned" fact gates every write control on the page.** The host
   sends one boolean (or reuses the one it sends) that is true while a recovery,
   inspect, publication, record or an unsettled started write owns the shown project
   — the same predicate the save guard uses (see "Deferred results" in
   `r17-report.md`). While true: Recover (banner, `ErrorNotice`, the terminal notice's
   "Check and recover"), Retry, Record now and the other write controls are disabled
   and the running state stays visible. Host tests post each control's real message
   while owned and assert the refusal the page would otherwise have hit; page-state
   tests assert the flag in each owning state.
3. **Retry is offered only when the retry it posts can be accepted**: same checkout,
   same saved design still open, account unchanged, not owned. Otherwise the state
   says what to do instead (open that design again / save again). Prove through the
   real message dispatch, including "another design opened since".
4. **Classification of a dirty project (part 1) is complete and cannot guess.** An
   active Work Items journal or interrupted action is its own class → the summary says
   an earlier IntCAD change did not finish and the next step is the existing Recover
   route. A failure to read the markers/status is a typed read failure (plain "could
   not check the project folder, try again"), never a silent fall-through to
   "recordable"; the record route re-checks that no operation is active before it
   records. A table-driven test covers every status shape (tracked design modified;
   tracked non-design modified; untracked file; new design; staged only; staged +
   unstaged; deleted; renamed; each conflict code; merge / rebase / cherry-pick /
   revert / bisect markers without conflicts; active journal; mixes) → class →
   control. State how many Git calls the classification adds on each route and that
   they run under the route's existing budget, or bound them.
5. **Vocabulary.** The six missed audited keys are reworded or, where they are static
   evidence labels of a normal view, moved to the deferred list with the reason. The
   vocabulary test scans by rule, not by a hand-kept list: every key in the pending
   Work Items overlays and every `situation.rs` summary/next is in scope unless it is
   on the printed deferred allow-list, so a new key is caught by default; the word
   list adds "git" (except as the name of the program to install, allow-listed by
   key), "tree", "pinned", "blob" and their ZH forms. Fix the two EN/ZH drifts.
6. **Repo-side route matrix.** A host test, per `Action`, renders the page state for a
   state that offers it, posts exactly the message the page's control posts (take the
   message shape from `host.ts`/the view source, and assert in the test that the
   source still contains that shape), and asserts the host's reply — so the mapping
   is proven inside the repository and the outside fixture is a second line.
7. **Shared browser fixtures.** Produce one patch that makes BOTH shared fixture sets
   pass against the integrated bundle: start from
   `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17b2-fixture.patch`
   and the private copy `browser-r17b2/`, extend it to every stale literal in
   `/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/browser/check-panel.mjs`
   (the review lists the lines), and add checks for the result notice variants
   (recorded / needs checking / overflow; EN and ZH; one primary action; disabled
   while owned) using the page-state JSON in `r18-report.md` and the kept script
   `r18-fix2-notice-dom.mjs`. Do not edit the shared fixtures: work on private copies
   (`browser-int/` and `tickets-browser-int/` next to them; `run-browser.sh` honours
   `WI_BROWSER_FIXTURES` for the first set — say how you ran the second) and hand over
   patches `r17b-int-fixture-actions.patch` and `r17b-int-fixture-tickets.patch`; no
   existing assertion may be weakened, only updated to the new wording or extended.

## Tests first, checks, handoff

Per ruling: tests-only commit, RED on that clean commit (first line of every recorded
log = SHA of a clean committed tree), then the fix; regenerated bundle in its own
commit; inventory hashes last and alone. One host suite per cargo invocation; private
Cargo target as named in the dispatch; never `cargo clean`. Checks: all nine host
groups (`assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`, `new_project_`, `tickets_`, `record_`,
`contribution_`, `requirement_`, `prefs_`), `-p intcad-project` default and
`--features test-support`, `crates/project/tests/page_error_summary.rs`, ui-egui
`--test locale_ids --test web_text_order --test notice_words --test
work_items_recovery_guard`, clippy `-p intcad-project --tests -- -D warnings`,
`cargo check -p solidcraft -p solidcraft-cli`, wasm, bundle `--check`, both private
fixture sets through the browser wrapper, attribution, inventory audit, `git diff
--check <base>..HEAD`, and the whole host binary once with failures listed by name
against the three known ones (`nav_bridge::…passes_the_preferences_on`,
`msaa_tests::a_fresh_install_starts_in_black…`, `viewport_tests::fullscreen_bar_clears…`).
Report: the record-outcome table, the ownership gate (states → flag → controls), the
classification table with Git-call counts, the key table for the six keys and the
scan rule, the route matrix, fixture patches, tests RED vs coverage, gaps (no Windows,
no real window). Clean committed handoff; return status, commits, one-line test
summary, concerns.
