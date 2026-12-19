# Deferred findings for the whole-branch final review of PR #145

Collected by the controller from the per-task reviews. Each was left open on purpose as
P3 or as "evidence gap"; the final reviewer decides whether any is in fact P1/P2 once
the branch is seen as a whole. Source rounds are in `review-followups.md`.

## Project layer
- `save_copies` pre-check is broader than needed.
- Bot-comment fixes (cherry-picked `0cd1990..b06959f`): the race test's pause point is
  inside the code under test; the checked-out-branch protection is wider than the case
  it fixes; up to 4 Git calls per update; the 1 s checkout probe can refuse wrongly on a
  slow first start on Windows.
- `git.rs`: any failed `symbolic-ref --short` is reported as "detached HEAD".
- `apply_init_with_identity` runs `git init` before taking the lock (R20 moves the
  version check before it; the lock order remains).
- A formal delivery to a target is allowed while that target has an unresolved
  undo/restore hold (found in the R18 review; R18-fix1 reports which routes consult
  `uncertain_delivery_targets` / `delivery_holds`).
- develop's own stale counts in `SOURCES.md` / `LOCALE-ATTRIBUTION.md` and the
  `schema/project.rs` marking.

## Host: reload and recovery
- R16h: a focus request for an already-open file can leave a stale marker.
- R19 (reload after close/reopen): `retarget_paths` has no host test; `entry.stale`
  in-flight reads, the automatic reopen retry and a second install are covered by code
  reading only.
- R17a (recovery admission): whatever round 4 leaves as P3 (forced/lock recovery
  classification, test gaps).
- Load-sensitive timing: goal/record/read suites in ONE cargo invocation at load ≈11
  gave 15 failures (page state `Null`) and none when run one suite at a time; fixture
  `Drop` cleanup `DirectoryNotEmpty` flake seen once in R18; #174 keychain-lock test.
  Decide whether any of these hides a real race.

## Host: New Project dialog (R17c)
- GitMissing raised by `set_local_identity` after the availability check shows "Check
  again" before the install step (`new_project_baseline.rs` ≈251-261; race untested).
- `assert_dialog_step` did not assert each row's summary (R17b-1 item 3 adds it); plan /
  applied Technical details never opened or copied in tests.
- `history_not_created` / `project_files_not_saved` summaries and the detached
  identity-only Save are untested; `ui.work_items_baseline_no_files` is likely
  unreachable.
- Five tests do not end in the helper; real final-read rows are Unix-gated.
- `206400c` (tests-only commit that also changed locale keys) is disclosed, not rewritten.

## Page
- Raw refs/commits/paths outside collapsed details on seven surfaces (goal review/check,
  goal closure result, Inspect result, contribution/ticket detail, formal delivery
  review, delivery history/snapshot, undo/restore preview) — #162 / plan 3 scope;
  confirm what must be fixed before merge versus with the new panel.
- The page's shared "Recover" wording for a may-have-written setup failure.

## Evidence limits to state in the PR
- No Windows run of any host test; ui-egui `--lib` unit tests cannot compile (#64).
- The three known host failures (`nav_bridge…`, `msaa_tests…`, `viewport_tests…`).
- Linux build's About shows `commit unknown`.

## Added 2026-12-12 (later rounds)
- Client #179: a Work Items read in a partial clone can lazy-fetch on Git that ignores
  `GIT_NO_LAZY_FETCH` (reviewer rated P2 latent for the Assistant route; controller
  treats it as not blocking #145 because the app never creates a partial clone, every
  write refuses one, and no route offers these reads to an assistant yet — the final
  reviewer should confirm or overrule).
- R20: downgrade of Git between the version check and `git init` is unnoticed.
- R19/R18: reload tests settle on `test_reload_pending` + `file_load.idle`.
- Guard: a custom account port could report signed-in while a sign-out is pending
  (shipped desktop port drains lifecycle before the queue).

## Added after R17a closed (5e7cdcc) and later task reviews
- R17a: the publication/recovery/owner booleans are app-wide — a deferred write for an
  unreadable project A makes non-save commands and Work Items actions in project B
  answer "a file operation is in progress" until A is readable or the app restarts
  (`lib.rs:1520-1527,3758-3763`, `tickets.rs:593-596,624-626,2944-2954`, `goal.rs:803-805`).
- R17a: recovery-archive restore records but queues no design reload (pre-existing,
  untested) — check whether an open design can be left stale after an archive restore.
- R17a: the guard test asserts three snippets, not that `sync_open_roots` discovers
  only on a path-set change; status wording while a project "cannot be read" also
  covers a malformed manifest; no replacement test for recovery/contribution workers;
  plain File → Save verifies owners/destination, not project identity (documented).
- R18: an older-account unverified result is folded into the overflow line.
- R21: the "guard must be bound" hygiene check is line-based.
- R22: see its report for the disposal table; #180 (release after sign-out).

## Added after the integrated R17b fix (22b229e) and R23 (c67386a)
- R17b: record-outcome table test pins 8 cells, not every outcome; ownership host
  tests post three of the write controls (fix round 2 extends both — confirm).
- R17b: one app-wide owner slot serves every project; the page flag and reason are
  being aligned in fix round 2, the slot itself stays app-wide (see the R17a item above).
- R23: `take_in`, `record_parts`, `store_view`, `comment_view`, `attach_view`,
  `attach_round_picture` have no signed-in requirement in the store (UI import/capture
  helpers and App bookkeeping; fix round 1 must prove every caller is gated).
- R23: the explicit CLI keeps the Agent actor's legacy ticket edits (creation needs an
  account) — outside the desktop rule; confirm that is the intended boundary.
- R23: the snapshot helper used for "project unchanged" excludes loose Git objects and
  reflogs.
- R23 ruling: signed out, automatic recovery waits for a writer (controller decision in
  line with completion condition 2; told to the owner). The final reviewer should check
  that a signed-out person is never left unable to read or to save their design.
- R17b ruling to confirm: an unverified result left under account A still offers an
  explicit "Check and recover" to account B after a switch (no automatic recovery is
  admitted). Controller ruled this intended; the re-reviewer had rated it P2.
- R17b: the window between the post-lock idle check and the commit (an outside tool
  starting a merge in between) is the pre-existing check-then-act window.

## Added after R17b closed (a3dc964) and the R23 re-review (fe82481)
- R17b P3: live-writer summary says "another program" for a same-app writer
  (`situation.rs:128-130,558-561`); a guardless/corrupt lock marker is `Presence::Live`
  with no bound — Busy, no Recover (`lock.rs:158-190`, `action.rs:905-925`); a
  cross-project unreadable owner is worded as "this project"
  (`work_items_record.rs:2076-2082`).
- R23 rulings to confirm (the security reviewer rated both P2): (1) a closure autosave
  whose worker has passed `may_start()` completes after a sign-out — treated as an
  already-begun write; (2) stored picture/part bookkeeping "retired" while signed out is
  picked up by a later signed-in writer after a project switch — same as after restart.
- R23: no successful IPC row for third-result open/import (needs the native editor);
  covered only in the real-window run.
- R23 P3 (f339230): the stale-session toast for a dropped edit has no mounted toaster when
  the destination is a Work Items project or an empty panel (`steps.tsx:104-109`,
  `View.tsx:115-148`); receipt-cache lookup/pruning is not scoped by operation family
  (`panel.rs:1890-1893`, `tickets.rs:2608-2615,3059-3065`); a replacement folder that
  preserves the manifest id still verifies as the same checkout
  (`work_items_record.rs:37-45,74-79`); the native "Check again" identity retry is outside
  the new Confirm check.

## Owner decisions 2026-12-13 (not open questions for the final review)
The owner approved these four rulings; the final reviewer checks that the code matches
them, not whether they are right: signed out, no automatic recovery (runs once after
sign-in); explicit Recover by the currently signed-in person after an account switch;
a closure save past its writer check finishes after a sign-out; stored picture/part
bookkeeping is completed by a later signed-in writer. Owner's standing instruction:
prefer the simpler implementation where it gives the same behaviour — findings that only
add machinery without a user-visible or safety effect are P3 at most.
- R23 P3 (22c3dc0): a save record made while signed out installs a write-earned recovery
  admission that a later sign-in in the same epoch can spend (`save_job.rs:744-747`,
  `work_items_record.rs:647-676`); a resumed legacy part follow-up compares the old start
  snapshot with the current model, so edits made while signed out can be attributed to an
  earlier ticket transition and trigger its closure autosave (`tickets.rs:1943-1982`).
- R24 P3 not taken (870af82): the window tests cover 8 of 12 explanations (no too-long,
  reserved-name, failed-beside rows); no test for the new-step / fresh-failure
  scroll-to-first-line paths; a project inside a larger folder with version history
  reports the project first (second try needed for the enclosing folder), untested;
  `project_refusals.rs` arrived with the change, not RED-first.
- R26 P3: with a nested `.intcad/project.toml` under a reserved tree the save guard checks
  only the nearer project root (`tickets.rs:805-812`, `project/mod.rs:369-379`; the recorder
  still refuses adoption); a design file already inside a reserved tree from before the fix
  is neither listed as unrecorded nor recordable and can hold up an unrelated automatic
  record as "another change" (`action.rs:1952-1969,2172-2178`).
- R24 P3 (5e9c219): `new_project.rs:138` groups `NameRule::Empty` with the reserved-name
  sentence (no product path: `refusal()` maps Empty to Other and Create is disabled for an
  empty name); a pasted NUL in the name is refused with the "/ or \ or only dots" sentence.

## After the final review's fix packages (2026-12-13) — ruled P3 by the controller
- A1 second re-review at aa5174f (reviewer rated P2): an older-build journal under a
  now-refused name blocks recovery (`action.rs:3085,3105-3118`); a same-tip publication
  archive plus a newer saved version of an affected design has no applicable decision
  (`action.rs:3590,3661-3665,4273-4279`) — issue + real-window check; setup staging not
  rolled back when the freshly written index cannot be read back (`store.rs:556-569`); an
  older contribution with a now-refused name can be published to its task
  (`integrate.rs:263`, `action.rs:862`, `deliver.rs:273,857-864`).
- Seat C re-reviews (F3 9e25cda, F4 a2c8c6e), P3: the identity-retry handoff in the
  version-history step does not look at ownership first (`new_project_baseline.rs:509-527`,
  `save_job.rs:459-468`); four unused catalog exports (`tickets.rs:4088,4107,4133,4411`);
  a failed third-result import leaves its editor attached while the comparison offers
  close-and-refresh (`WorkItemsComparisonView.tsx:38-49`, `tickets.rs:1177-1193`).
- Seat B re-review of F2 (71ea8fc), P3: a worker parked across a sign-out returns its typed
  refusal after the generation/epoch advanced, so the refusal can be dropped (slot clears,
  nothing written) (`save_job.rs:598`, `work_items_record.rs:1822`).
- Seat A2 re-review of F2 (71ea8fc), P3: a recovery worker refused before writing is still
  deferred as an owner when the manifest becomes unreadable before its reply is reaped
  (`work_items_record.rs:1779-1785`).
- Seat B closing (7ce7bf6): for a checked-out undo/restore the writer check runs under the
  lock, before `publish_checkout_tracked`'s read-only preflight of the changed files
  (`action.rs:983-1024`); a sign-out during that preflight lets the confirmed undo/restore
  finish. Controller: same boundary as the owner-approved closure save (check after the
  lock, the transaction's own preflight follows). P3: the persistent lock guard file can be
  created before a denied admission (`lock.rs:198-230`).
- Seat C closing (7ce7bf6), P3: Restore/Discard shown for an archive whose design has
  unsaved edits — the host refuses with "save or discard your changes"
  (`WorkItemsView.tsx:471-498`, `work_items_record.rs:1587-1598`); a requirement form can
  resubmit after a stale receipt or after the goal already gained a requirement — the host
  refuses ("one requirement per goal") (`WorkItemRequirementForm.tsx:33-44`,
  `panel_definition.rs:703-719`); comparison Refresh after a failed third-result import with
  the editor still attached; the kept-aside folder path is shown in the body rather than
  under Technical details.

## Owner decisions 2026-12-13, second set (not open questions for any review)
Approved by the owner: the undo / single-file restore writer check after the lock and
before the transaction's own preflight read; the same-tip archive dead end as P3 with an
issue; project-open automatic recovery belongs to the checkout across an account switch;
the ~45 deferred current-panel labels go with plan 3; a signed-out person's own Save is
recorded with the project's local identity.
- Seat A2 F7 (43c57e2), P3: a redundant Retry refusal arm for the settled pathless state (`save_job.rs:961,978`).
- Test hardening (43c57e2): `tools/check-definition-pending.mjs` asserts Submit enabled synchronously after `back.waitFor()`; failed once at load ~21, 5/5 after. Use a polling assertion.

## Resolved elsewhere (2026-12-13)
- #180 (held credits not released after sign-out / bridge exit race): **closed** by the
  account/billing owners — the server releases held credits automatically within 15
  minutes with no charge; billing steps are now logged (#186). Remaining account hardening
  is tracked in #185.
- #164 (Windows saved sign-in restore loop): fixed by #181 on develop; reaches #145 with
  the develop sync.

## Agent-first branch P3s (2026-12-13)
- Plan 2 Task 3 fix 1 (`91887bb5`): if the deadline expires just before the stdin writer
  starts, bounded capture returns `GitError::Repository` instead of `ReadLimited`
  (`desktop/crates/project/src/work_items/git_history_process.rs:117–120,255`). Cleanup
  still runs. File as an issue when the agent branch is pushed, or fix in a later task.
- #193 (filed): host test compares the whole capabilities reply including the
  process-wide `partTickets` switch; flaky in parallel runs.
- Plan 2 Task 4 (`6d8df481`): the URDF mesh-family scan can refuse an export when an
  unused candidate name cannot be resolved (`desktop/crates/ui-egui/src/save_job.rs:113`);
  the message truthfully says the destination could not be checked.
- Plan 2 Task 4: the unbound-save refusal test enters the control handler directly; the
  live chat route showing the localized refusal is covered by Tasks 6–8's end-to-end
  tests (B4: enter at the live chat pump).
- Windows retest 11d9d68: R17b variant whose checked-out target was renamed with Git tools
  (`undo-target` vs the receipt's `w11d-target`) gets the generic "Something went wrong"
  with detail "the candidate does not contain the work item being reviewed" instead of the
  plain undo explanation. Needs Git tools → P3; file with the agent-first/Plan 3 wording work.
- Windows retest 11d9d68: inline technical labels (goal review "Local goal ref"/"Goal
  commit reviewed", history, Inspect "Committed blob", New Work Item "Draft base",
  signed-in reviewer account id) are the `DEFERRED_KEYS` old-panel words → Plan 3
  acceptance (`DEFERRED_KEYS` empty).
- Plan 2 Task 5 review (fix 6): malformed `Work-Items-Reverts:` trailer with an invalid
  object id is skipped silently (`desktop/crates/project/src/work_items/deliver.rs:894–902`,
  foundation); a malformed `Work-Items-Agent:` trailer next to a valid actor line parses as
  a human actor (`actor.rs:129–156`). Both need hand-crafted commit messages → P3.
- Plan 2 Task 6: task publication into a checked-out task (`work_items_session/dispatch.rs:701`)
  lacks the live-design guard and reload; the reviewer found no app-only way to reach such
  a checkout → P3, revisit when Plan 3 exposes task checkouts.
- W12 review notes (A2, 2026-12-13): Quit waits without a deadline for a publication worker
  stuck in an unbounded Git call (`desktop/crates/ui-egui/src/documents.rs:853–858`,
  `panel_history_change.rs:1005–1031`); `update-index --refresh` cost on a large checkout
  not measured; an undo on a branch that is not checked out names no designs in its notice.
- Windows retest fb34ac24: Tickets pane is white while a native popover (account menu)
  overlaps it and during the Quit wait — display only.
- Linux harness build shows "commit unknown" in About (Windows shows the commit).
- Windows retest 43241f4d (#170): the name-and-email step accepts any non-empty email without
  control characters (`desktop/crates/ui-egui/src/new_project_baseline.rs:225–229`); `invalid`
  was written as the author email of the first version and to the project's own settings.
  Nothing is lost and the statement shown is true → P3 (format hint / check).
- Windows retest 43241f4d (#162): while `.git\HEAD` was held open exclusively by another
  process, the panel showed the plain read-failure text and, in addition, the heading "Saved
  changes not recorded" although nothing had been saved; Refresh after release cleared both.
  Needs an external file lock; over-cautious, transient → P3.
- Windows retest 43241f4d: during a confirmed recording the window keeps the design shown —
  a tab switch (Ctrl+Shift+Tab) is held with "Wait for the delivery recording to finish", so
  the "#172 with another design active during the write" variant cannot be produced on
  Windows' long writes; the design reloaded by itself after the result (the #172 condition).

