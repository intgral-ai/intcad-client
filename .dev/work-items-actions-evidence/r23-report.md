# R23 — Signed-out Tickets panel is read-only

Base `d881b123`, branch `feat/work-items-r23`, local integration checkout.
The host decides access from the current account. Work Items and legacy
Tickets publish the same `ticketPanelReadOnly` state, and the title-bar
account entry remains the only route that can start sign-in. A refused
page mutation returns “Sign in to make changes,” sets the typed
`sign_in_to_make_changes` refusal, and gives the request a failed answer
before dispatch, checkout verification, or opening a native form.

## What changes for someone who is signed out

- They can read and navigate the legacy list, ticket details, goals,
  history, files already attached, and parts in the model.
- They can no longer add or edit a ticket, add a sub-ticket, change its
  requirements, edit waits or assign parts.
- They can no longer accept or decline a draft, change state, hand a
  particular ticket to the Assistant, take it up themselves, mark it
  done, set it aside, restore it, delete it, or delete it permanently.
  Goal void and restore also require sign-in.
- They can no longer send a legacy comment, take a new picture for it,
  add an attachment to a ticket, or copy in attachments for a draft or
  comment. A file chosen after signing out is not imported.
- The page cannot open the native version-history setup or Git name and
  email form. A form opened from Tickets while signed in cannot confirm
  after sign-out. New Project's own setup entry is independent.
- Legacy automation pauses any follow-up ticket part updates, design
  autosave on ticket closure, and event/round screenshots while there is
  no signed-in writer. The person's normal design save is independent.
- Existing Work Items writes remain unavailable. They now get the same
  page-door refusal, including recovery/record actions. Existing notices,
  branch/checkout conditions and signed-in handler checks still apply.
- The page shows one sign-in line with the existing Sign in action;
  builds without an account entry show the existing unavailable
  explanation. Signing in re-enables controls in place. Signing out with
  a typed comment retains its text and prevents button and keyboard
  submission.
- “Ask for a draft,” “Run all,” and “Next round” on the legacy page are
  Assistant prompts, not direct mutations. With an available Assistant
  they send the same message as before; the Assistant's separate guard
  refuses record writes signed out. With no Assistant available, the
  existing unavailable message remains. “Start this ticket” is
  different: it changes the ticket before sending a prompt, so it is
  a write.
- An already-open comparison or third-result editor can still be
  cancelled. The existing checks limit cancellation to the current
  operation's scratch; altered or unsafe scratch is retained for
  recovery. Cancellation cannot publish, move a ref, or apply a result.

## Page-message classification

All 39 read/navigation and 43 write messages pass through `tickets::receive` and
`page_message_access` before the first handler call. The web view's
transport housekeeping (`ready`, focus, logs, shape and surface messages)
belongs to the native web-view transport and cannot dispatch project
actions; its clipboard action is read-only. The Rust table and the
drift test cover the page IPC, including delegated handlers and the
frontend source literals.

| Messages | Access | Why | Evidence |
|---|---|---|---|
| `copy`, `ticket_work_items_sign_in`, `ticket_work_items_notice_dismiss` | Read/navigation | Clipboard, show the account panel, local dismissal of a terminal notice | Drift, browser Sign in, existing notice tests |
| `ticket_open`, `ticket_goal_open`, `ticket_close`, `ticket_expand`, `ticket_collapse`, `ticket_filter_clear`, `ticket_attachment`, `ticket_show_parts` | Read/navigation | Select existing content or open an existing file | Drift; signed-out legacy open; browser legacy list/detail |
| `ticket_goal_round`, `ticket_run_all`, `ticket_ask_draft` | Read/navigation | Start a chat only; Assistant writes are held separately | Drift and call-chain inspection; existing Assistant tests |
| `ticket_work_items_open`, `ticket_work_items_close`, `ticket_work_items_refresh`, `ticket_work_items_read_retry`, `ticket_work_items_history_targets`, `ticket_work_items_history_read`, `ticket_work_items_history_close` | Read/navigation | Select existing Work Items, refresh and inspect history | Drift; signed-out Work Items open; read/history suites |
| `ticket_work_items_snapshot_open`, `ticket_work_items_snapshot_model`, `ticket_work_items_snapshot_close`, `ticket_work_items_result_open`, `ticket_work_items_result_model`, `ticket_work_items_result_close` | Read/navigation | Pinned snapshot or delivery result reading and rendering | Drift and host snapshot/result tests |
| `ticket_work_items_compare_preview`, `ticket_work_items_compare_choose` | Read/navigation | Read the pinned model or change the in-memory conflict choice; no file or ref write | Drift, existing comparisons; choosing still requires the existing review account |
| `ticket_work_items_compare_cancel`, `ticket_work_items_third_cancel` | Read/navigation | Only clean up the current comparison/editor's owned scratch, subject to existing preservation checks | Drift and cancellation call-chain inspection |
| `ticket_work_items_contribution_plan`, `ticket_work_items_contribution_open` | Read/navigation | Inspect a proposed copy or open an existing contribution; creation is a separate start action | Drift and contribution suite; planning still requires its existing actor |
| `ticket_work_items_goal_review`, `ticket_work_items_goal_history`, `ticket_work_items_goal_close`, `ticket_work_items_delivery_change_preview`, `ticket_work_items_delivery_change_close` | Read/navigation | Measure/read immutable evidence or close a review; previews do not update checkout files or refs | Drift and goal/history suites; existing account rules on review/preview stay in force |
| `ticket_work_items_record_inspect` | Read/navigation | Lists saved changes without admitting recovery; its existing account check remains | Drift and `inspect_is_a_read_even_when_unsigned_or_stale` |
| `ticket_confirm`, `ticket_decline`, `ticket_start`, `ticket_work_myself`, `ticket_done`, `ticket_set_state`, `ticket_delete`, `ticket_purge`, `ticket_void`, `ticket_restore`, `ticket_goal_void`, `ticket_goal_restore` | Write | Changes ticket/goal state, records, assignments or files | Both-fixture refusal matrix, legacy store tests |
| `ticket_create`, `ticket_edit`, `ticket_waits`, `ticket_assign_parts`, `ticket_attach`, `ticket_comment`, `ticket_comment_attach` | Write | Creates or changes records or imports attachment files; screenshot attachment writes immediately | Both-fixture refusal matrix, signed-in comment, delayed picker, store tests |
| `ticket_work_items_setup`, `ticket_work_items_identity` | Write | Opens a form whose confirmation can create history or write repository-local configuration | Both-fixture refusal matrix and native form tests |
| `ticket_work_items_create`, `ticket_work_items_edit`, `ticket_work_items_comment`, `ticket_work_items_requirement_add` | Write | Updates versioned definitions, requirements or events | Both-fixture refusal matrix, signed-in comment and requirement suites |
| `ticket_work_items_compare`, `ticket_work_items_delivery_open`, `ticket_work_items_compare_prepare`, `ticket_work_items_third_open`, `ticket_work_items_third_import` | Write | Creates or updates review scratch, may start an editor whose model can be saved, or imports the saved result | Both-fixture refusal matrix and existing review tests |
| `ticket_work_items_compare_publish`, `ticket_work_items_delivery_confirm`, `ticket_work_items_contribution_start`, `ticket_work_items_goal_confirm`, `ticket_work_items_delivery_change_confirm` | Write | Publishes reviewed contents, opens a new checkout, or updates the goal/delivery | Both-fixture refusal matrix and existing publication suites |
| `ticket_work_items_record_retry`, `ticket_work_items_record_now`, `ticket_work_items_recovery_run`, `ticket_work_items_lock_recover`, `ticket_work_items_recovery_force`, `ticket_work_items_recovery_restore`, `ticket_work_items_recovery_keep`, `ticket_work_items_recovery_discard` | Write | Can write a record, perform publication recovery, or update recovery metadata/files | Both-fixture refusal matrix and record/recovery suites |
| Unlisted message, including future `ticket_*`/`goal_*` | Write by default when signed out | No action gets unsigned access just by being added to the dispatch | Refusal with two hypothetical names and drift check |

The both-fixture matrix uses the real page IPC against a legacy Git
checkout and a versioned Work Items checkout. It checks the exact refusal
and receipt and compares project evidence after every attempt: ordinary
and `.intcad` bytes, refs, symbolic `HEAD`, porcelain status, and hashes
of the index, configuration and Work Items Git-private files. Some
messages cannot succeed with the other fixture type, or require a live
native review, current pin, external selection or existing recovery
state. The matrix proves refusal before these preconditions; signed-in
comment/attachment coverage and the existing focused suites exercise
eligible handlers rather than treating invalid input as signed-in success.

## Legacy store and existing fixtures

Creation (`draft`, `create`, `create_goal`) retains its signed-in author
rule and treats a blank account as absent. Person-authored changes now
require an account for `confirm`, `decline`, `delete`, `purge`, `restore`,
`void`, `start`, `work_myself`, `set_state`, `agent_set_state`, `done`,
`edit`, `finished`, `block`, `unblock`, `comment`, `attach_file`,
`goal_state`, `restore_goal`, `edit_goal`, `close_goal` and `new_round`.
This includes paths that can write before an event, such as attachment
copying and permanent deletion. Store-level reads, app-owned bookkeeping
and the CLI's explicit Assistant host retain their existing rules. At the
host, the account check runs again when a deferred picker completes.

Previously anonymous native form tests now explicitly install a
signed-in fixture at the Tickets page entry:

- `a_failed_baseline_keeps_the_setup_banner_and_disables_new_work_item`
- `new_project_set_identity_action_opens_the_same_form`
- `new_project_identity_existing_baseline_child`
- `new_project_fresh_setup_can_finish_history_started_before_restart`,
  `new_project_check_again_git_missing_child`, and
  `new_project_outdated_git_child` via `finish_reopened_history`
- `new_project_not_now_keeps_the_project_and_the_view_can_start_history_later`
- `new_project_repository_without_a_baseline_offers_setup_in_the_view`
- `new_project_identity_mode_child` (both page identity requests)
- `tickets_identity_child`

`record_missing_identity_child` retains its signed-out fixture and now
asserts that page-originated identity cannot open or retry a pending save
record. Its two signed-in cases still prove the successful retry. The
existing direct handler tests still assert their original typed refusals;
page-origin tests now assert the shared page-door refusal.

## Copy and verification notes

New locale overlay: `desktop/assets/locales/pending/work-items-signed-out.json`.
`ui.tickets_sign_in_to_change`: EN “Sign in to make changes”; ZH “登录后才能修改”.
The action reuses `account.prompt_sign_in` (“Sign in” / “登录”), and the
existing unavailable wording is reused. The complete-catalog check also
requires Arabic, Hebrew, Japanese and Vietnamese, supplied in the same
new overlay. No existing locale overlay was edited.

`243bca04` is the tests-only commit. `r23-host-red.log` records the missing
classification, absent read-only state and actual legacy mutations;
`r23-store-red.log` records anonymous Person events and other mutations.
`r23-browser-red.log` uses the old checked-in bundle and fails because
“New ticket” is enabled. The private `r23-browser.mjs` runs against the
bundled UI and simulates native state pushes without changing shared
fixtures. It covers signed-out legacy and Work Items list/detail,
account-entry IPC, missing account entry, sign-in in place, and draft
retention on sign-out. The delayed picker and signed-in Work Items comment
tests were added as coverage after the first RED/GREEN cycle.

No native window or Windows run. Browser evidence uses headless Chromium
with synthetic native IPC.

The shared browser wrapper was left unchanged. Its checkout,
contribution, and requirement fixtures pass. Both shared versions of
`check-panel.mjs` still expect the old “exclusive editing access” copy,
and `check-record.mjs` still expects the old recorded-status DOM. All
three fail at the same assertions against the exact `d881b123` bundle
and catalogs (`r23-browser-base.log`). The private signed-out browser
test passes independently; no fixture assertion was rewritten to hide
the baseline failures.

## Verification

All Cargo runs used the private target (four build jobs) and the locked,
offline desktop manifest. The focused host runs use one suite per
invocation. Final code and the generated bundle were present at `48207f26`.

| Evidence log (`r23-…`) | Result |
|---|---|
| `r23-regressions-latest` | All 5 R23 host tests passed, including the drift, transition, picker, and exact project snapshots |
| `tickets-latest`, `prefs-latest` | 102 and 13 passed. An older preference assertion for the pre-gate route-specific message was updated to assert the shared typed refusal; direct handler assertions remain. |
| `final-assistant`, `final-goal`, `final-reads` | 44, 143, and 10 passed |
| `final-contribution`, `final-requirement`, `final-new-project` | 15, 2, and 53 passed; the latter exercises the new-project/native form harness |
| `final-records`, `final-record` | 99 and 113 passed; both include the one known base failure and one ignored test |
| `final-project`, `final-project-support` | 492 and 493 passed, respectively, with 26 ignored each. Both include the legacy ticket store; each reports the one known `page_error_summary` failure. |
| `final-mcp` | 1 unit test and 10 integration tests passed |
| `final-cli`, `final-clippy` | 7 CLI tests passed; project test-target Clippy passed with `-D warnings` |
| `ui-latest` | 8 locale-ID, 4 web-text-order and 14 notice-word tests passed; the original locale run found the four missing complete-catalog translations, added in `f4b094ce` |
| `final-check`, `final-wasm` | Desktop/CLI check and UI wasm check passed at `f4b094ce` |
| `browser-green-latest`, `bundle-check-latest` | Private sign-out browser coverage and deterministic generated bundle passed |
| `browser-wrapper-latest`, `browser-base` | Shared wrapper: 9 passes, 9 baseline failures; all three distinct failures were reproduced on base |
| `final-attribution`, `final-inventory`, `final-diff` | At clean `c67386a5`: 14 attribution tests passed, `rows=1323 checked=1320 stale=0 verbatim_changed=0`, and `git diff --check d881b123..HEAD` passed |

Whole host, run once (`r23-whole-host.log`): 722 passed, 1 ignored,
4 failed; there were no unexpected host failures. The exact failures were:

- `assistant_web::work_items_record_tests::record_status_controls_match_the_route_that_can_succeed`
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The other base failure is a project integration test, not a host test:
`crates/project/tests/page_error_summary.rs::every_of_mapping_is_driven_over_every_source_variant`.

### Handoff

| Commit | Milestone |
|---|---|
| `243bca04` | Tests-only RED |
| `ff95366b` | Host classification, refusal, and deferred guards |
| `a3feee01` | Legacy store signed-in Person requirement |
| `26e64fcd` | Page state, initial locale and signed-in fixtures |
| `ba8a0121` | Live comment and deferred-picker coverage; setup and refusal UI follow-up |
| `15ad5208` | Generated bundle only |
| `d19ce526` | Latest-request refusal and matching preference assertion |
| `29f9011f` | Reuse the generic Sign in label |
| `48207f26` | Final generated bundle only; whole-host run |
| `f4b094ce` | Locale-only completion for complete catalogs |
| `c67386a5` | SOURCES inventory only, last |

Clean local checkout at `c67386a5`. The private Cargo target and evidence
are retained. No shared browser fixtures or hand-edited generated files.

## Fix round 1

### Recovery and writer ownership

- The saved-changes observer still uses the single recovery entry point. A signed-out
  scan reads the journal and lock state, but consumes no project-open admission and
  starts no recovery. An interrupted checkout shows an explanation and a Sign in
  action; reads and the save-destination guard remain active. A scan paused for a
  writer retries at sign-in, without reopening the project. A completed explicit
  recovery failure still pins its error rather than triggering another automatic scan.
- `recovery_on_open_waits_for_a_writer_without_spending_the_open_admission` covers
  both an adoption journal and a stale lock created by a crashed child. It compares
  project bytes, index, refs, config and private state across repeated signed-out
  frames, verifies the save refusal, then signs in with a different account and
  verifies exactly one automatic recovery. Project-open admission belongs to the
  checkout; write-earned admission belongs to the original account epoch. The
  existing same-account-relogin test still exercises that distinction for writes.
- Closure saves capture a revocable writer session. The worker checks it immediately
  before entering the save transaction, including the synchronous fallback. The
  deterministic test parks the real worker, revokes the writer, and checks the
  typed refusal, byte-identical project and dirty design. A replacement writer
  with the same account label cannot complete the old attachment picker. Work Items
  transactions already in progress keep their existing completion owners.
- Legacy messages and the two native-form open routes carry the host's activation.
  Pickers and page-originated native confirmations check the activation again.
  The two-project test uses the same ticket ID and revision in both checkouts,
  refuses the queued comment and setup open, and compares both project snapshots
  after the old picker drains. File → New Project still uses its independent route.

### Six legacy store callers

| Store writer | UI caller and boundary | Signed-out evidence |
|---|---|---|
| `take_in` | `attach` picker completion checks writer session and activation before copying. | Picker sign-out, same-label replacement, and cross-project tests. |
| `store_view` | `comment_view_now` checks the writer before capture and again before storing the rendered bytes. | Immediate `ticket_comment_attach` screenshot refusal in the seeded bookkeeping test. |
| `record_parts` | `follow_moves` is called by the legacy tick with its writer; it checks again before updating a finished ticket. | The seeded bookkeeping test observes an in-progress Assistant ticket, revokes the writer, marks the ticket finished and checks that a replacement writer does not record its parts or save the design. |
| `attach_view` | `attach_wanted_view` is called by the legacy tick with its writer; it rechecks after capture. | The same bookkeeping test seeds a draft with `view: true`. |
| `comment_view` | `attach_comment_views` is called by the legacy tick with its writer; it rechecks after capture. | The same test seeds a finished event requesting a view. |
| `attach_round_picture` | `attach_round_pictures` is called by the legacy tick with its writer; it rechecks after capture. | The same test seeds a closed goal round with a missing picture. |

These six helpers have no CLI, Assistant, or MCP route. The headless test checks
the armed automatic work and project state; it does not render a real viewport.

### Page behavior and coverage

- The error notice treats Git identity as a write. The read-only line and recovery
  wording render in the main view, history, and comparison. The private browser
  test covers read-only controls, draft retention, history, comparison, and
  immediate create, edit and requirement refusals. The door emits refusal receipts
  correlated by kind, operation ID and Work Items context for create, edit and
  requirement add, even when the page posted from stale signed-in UI.
- Unknown kinds cannot reach dispatch under either account state. The drift test
  reads literal match arms including continuations, the delegated goal and
  contribution dispatch, and snapshot/result Serde tags. It checks the page's
  message vocabulary separately, including `goal_*` literals.
- Signed-in acceptance now includes a valid-payload row for every legacy write
  kind, exact Work Items create/edit receipts, and a comparison opened, prepared
  and published through IPC with the displayed candidate. Existing native
  suites exercise the Work Items comment, requirement, setup/identity, delivery,
  contribution, goal, record and recovery routes. `ticket_work_items_third_open`
  and `ticket_work_items_third_import` have signed-out doorway coverage and
  existing lower-level editor coverage; there is no successful end-to-end IPC
  launch/import row under the no-GUI fence.

### RED and follow-up evidence

All `r23-fix1-*.log` files start with the clean checkout SHA used for that
invocation. The recovery test was red at `5ea06a45`; the observer removed the
adoption journal. The worker, replacement picker, cross-project activation and
correlated door-refusal tests were red at `74db6008` (separate tests-only commits
`e9fac576`, `168904eb`, and `74db6008`). The seeded bookkeeping test was red at
`8ce56cfe`; signing in again allowed an automatic write. The private browser test
also failed on the previous checked-in bundle because its identity control was
enabled. The host's original stale-Inspect test now settles the intentionally
retained open admission before creating the journal that must survive a stale
read request.

| Commit | Milestone |
|---|---|
| `9aeb2c6e` | Defer the recovery observer's open admission |
| `1e557cb0` | Revoke writes waiting on the closure worker or picker |
| `dd0e0d11` | Bind page work to its activation and acknowledge pre-write refusals |
| `d4e35e91` | Read-only subviews and immediate refusal UI |
| `3f662f27`, `b4be12c0` | Retire legacy automation with its writer; fail closed on unknown dispatch |
| `9febc9ed` | Generated bundle and frontend inventory only |
| `bb76b9c1`, `794224f8` | Valid signed-in payload and candidate tests |
| `4a873514`, `67684986` | Paused-marker lifetime and scan resumption; preserve explicit recovery failures |
| `fe82481e` | Nine `desktop/SOURCES.tsv` hashes, last and alone |

### Verification

| Log (`r23-fix1-*.log`) | Result |
|---|---|
| `tickets-latest` | 110 passed, including the signed-in legacy/definition matrix, comparison publication and the cross-project regression |
| `record-host-latest`, `record` | 100 and 114 passed respectively; one ignored and only the known record-status failure in each |
| `prefs`, `assistant`, `goal`, `read`, `contribution`, `requirement`, `new-project` | 13, 49, 143, 11, 15, 3 and 53 passed, respectively |
| `ui` | 8 locale-ID, 4 web-text-order, 14 notice-word and 3 recovery-guard tests passed |
| `project`, `project-support` | 492 and 493 passed, 26 ignored each. Both ran the legacy ticket-store suite; each reproduced only `page_error_summary`. |
| `mcp`, `cli`, `clippy` | 11 MCP tests and 7 CLI tests passed; project test-target Clippy passed with `-D warnings`. |
| `check`, `wasm` | Desktop/CLI and UI wasm checks passed at `fe82481e`. The wasm build reports unused/dead-code warnings for native-only writer, save and form state. |
| `browser-green-latest`, `bundle-check` | Private browser scenarios and deterministic bundle check passed |
| `browser-wrapper` | 9 passed; the same 9 baseline timeouts: both `check-panel.mjs` variants wait for old exclusive-editing copy, and `check-record.mjs` waits for the old record DOM |
| `attribution`, `inventory`, `diff` | At final `fe82481e`: 14 attribution tests passed, inventory `rows=1323 checked=1320 stale=0 verbatim_changed=0`, and `git diff --check d881b123..HEAD` passed |

The whole host ran once at `67684986` (`whole-host`): 731 passed, 1 ignored,
and exactly the four expected host failures:

- `assistant_web::work_items_record_tests::record_status_controls_match_the_route_that_can_succeed`
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The fifth named baseline failure belongs to the project integration binary:
`crates/project/tests/page_error_summary.rs::every_of_mapping_is_driven_over_every_source_variant`.

Clean handoff: local `feat/work-items-r23` at `fe82481e`. The private target and
logs are retained. No native-window or Windows run.

## Fix round 2

1. **Delayed page work.** `withinTicketActivation` captures the host activation before work is queued or a retained action is made. A stale callback runs no ticket lookup and sends no IPC. Dropped edits clear their optimistic display and show the existing stale-session wording without reopening the old draft in the new project. The private test delivers A's first answer in B while both have `T-1`, and verifies B can still submit its own edit. It also clicks a stale decline Undo across a new context and verifies no restore request.
2. **Known operation IDs.** The signed-out door checks the Panel's existing definition and requirement receipt caches. For a known ID, it sends the neutral sign-in refusal and no “nothing written” receipt. It also stops publishing an earlier door refusal once that ID has a cached outcome. The host test records one operation, replaces its visible receipt with a second recorded operation, and replays the first signed out against byte-identical project evidence.
3. **Recovery wording.** An unreadable journal folder retains the conservative save hold and its read-error wording, but does not establish a confirmed interruption. The recovery sign-in line disappears as soon as the writer exists, even while a save still defers recovery. Separate host tests cover both cases. The existing entry-point guard and open/epoch admission rules are unchanged.
4. **Checkout identity.** The page activation now includes the cached, verified `RootKey`. A legacy write, picker completion or Tickets-originated native confirmation also verifies the checkout at admission, before resolving a ticket ID or writing the form. Frames still use the existing bounded identity probe. The host test replaces a checkout at the same path with a different manifest ID and proves the old `T-1` request leaves the replacement byte-identical.
5. **Save boundary.** The test parks after `may_start`, signs out, and resumes. The session reports Saved and becomes clean; the design changes and its ordinary `.bak` holds the old bytes. The other worktree files, refs, index, config and private state are identical; there is no record. At the pinned engine revision, the worker executes on `Session::scratch()`, which disables the command crash journal. `file.save` checks its one destination and serializes the design (including any in-memory thumbnail). The first bytes written are the design data in its atomic temporary file; the backup and rename are later steps of that same save. The synchronous fallback uses the normal command path on the owner thread, where sign-out cannot interleave with the save. The production boundary did not change; the pre-check refusal test still covers the other side.
6. **Automatic bookkeeping.** Picture requests and part follow-up belong to the project. While signed out, IntCAD leaves them alone. With a signed-in writer, the App can pick up stored picture requests when the project is shown again, after a tab switch just as after reopening the app. Part follow-up uses a transition the App actually observes; reopening alone does not recreate a prior model observation. The resulting picture and part entries are attributed to the App, never to the person whose account allowed the work. The test and comments describe the continuously shown checkout rather than permanent retirement.

### Delayed-post audit

| Source | Deferred work |
|---|---|
| `tickets/steps.tsx` | Title, description, requirements, assigned parts and waits share the queued `save` helper. Delete and decline share the Undo callback. Both are activation-bound. |
| `tickets/WorkItemsComparisonView.tsx` | The retained Escape listener is activation-bound and is installed again for the current view. Comparison ID and context still go to the host. |
| `tickets/WorkItemsHistoryView.tsx` | Initial History targets load directly on mount using the mounted view's context and item. Its acknowledgement effects only update local state. |
| `tickets/WorkItemsDeliveryChangeView.tsx`, `WorkItemsGoalView.tsx` | The layout effects send the mounted delivery's read-only Undo preview or close the exact open goal review on sign-out. These requests carry the view's native context and receipt/review pins; no callback is retained for a later activation. |
| `tickets/WorkItemsView.tsx`, `WorkItemDefinitionForm.tsx`, `WorkItemRequirementForm.tsx`, `TicketView.tsx`, `View.tsx` | Acknowledgements and timeout effects clear waiting state, update drafts or show a plain toast. They send no chained IPC. User-clicked controls, including the mounted dialogs, send directly; project/context changes unmount the old views. |

### Regression evidence

- `door-red` at `2b6fa8cc` reproduced both the displaced-receipt replay and the same-path write. `recovery-red` at the same tests-only SHA reproduced both false prompts, alongside the existing record-status failure.
- The private `browser-edit-red` and `browser-undo-red` runs against the old bundle captured A's late `ticket_edit` and `ticket_restore` posting with B's activation. Their GREEN runs prove no such post. The private fixture lives with the evidence; no shared browser fixture was changed.
- `door-green` passed all 15 tests, including the post-check save. That save test pins intended behavior and was expected to pass with the test-only hook. `recovery-green` passed 102 tests, with one ignored and only the existing record-status failure.

### Verification and handoff

| Logs (`r23-fix2-*.log`) | Result |
|---|---|
| `tickets`, `prefs`, `assistant`, `goal`, `read`, `contribution`, `requirement`, `new-project` | 113, 13, 54, 143, 11, 15, 3 and 53 passed respectively |
| `record-host`, `record` | 102 and 116 passed respectively; one ignored and only the known record-status failure in each |
| `ui` | 8 locale-ID, 4 web-text-order, 14 notice-word and 3 unchanged recovery-guard tests passed |
| `browser-edit-final`, `browser-undo-final`, `browser-all-final`, `bundle-check-final` | Private browser cases and deterministic bundle check passed at `e706ee0`; the stale-session line also has its own RED log |
| `browser-wrapper-final` | 9 passed, 9 known timeouts: both `check-panel.mjs` fixtures wait for the old exclusive-editing copy and `check-record.mjs` waits for the old record DOM |
| `project`, `project-support` | 492 and 493 passed, 26 ignored in each; both reproduced only `page_error_summary::every_of_mapping_is_driven_over_every_source_variant` |
| `mcp`, `cli`, `clippy`, `check`, `wasm` | 11 MCP and 7 CLI tests passed; project test-target Clippy (`-D warnings`), desktop/CLI and UI wasm checks passed at `f339230c` |
| `attribution`, `inventory`, `diff` | At final `f339230c`: 14 attribution tests passed, `rows=1323 checked=1320 stale=0 verbatim_changed=0`, and `git diff --check d881b123..HEAD` passed |

Tests-only commits `e5ffab53`, `a0b6c1b2`, and `2b6fa8cc` precede the host
fixes. The parked-save test and test-only seam are in `579fa442`. The delayed
callback fix is `eeeb09fb`, with stale-session feedback in `0258944f`. The
generated bundle commits (`6d7a1e45`, final `e706ee0`) contain only generated
outputs. `f339230c` updates five working hashes in `desktop/SOURCES.tsv` only, last.

The whole host ran once at `e706ee0`: **735 passed, 1 ignored, 5 failed**.
Four host failures match the expected baseline:

- `assistant_web::work_items_record_tests::record_status_controls_match_the_route_that_can_succeed`
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The fifth expected baseline is in the project binary,
`crates/project/tests/page_error_summary.rs::every_of_mapping_is_driven_over_every_source_variant`.
The whole-host run also failed `assistant_web::goal_tests::a_publication_keeps_its_admitted_root_across_a_project_switch`
at the assertion that Save As must refuse to start while A's publication owns
the checkout. That assertion did not establish that the target file changed.
The test passed in the focused goal suite and in the exact rerun at final
`f339230c` (`admitted-root-rerun`). The unchanged test worker gate is global
across review and publication workers, so a concurrent test can take another
fixture's stall gate. The whole-host log does not establish whether that
interleaving occurred. The full host was not rerun.

Clean local handoff at `f339230c` on `feat/work-items-r23`; the private target
and evidence are retained.

## Whole-host failure: cause and fix

`tickets/goal.rs` used `TEST_WORKER_GATES`, a process-global `Mutex<Vec<Receiver<()>>>` with no fixture or checkout identity. `test_stall_next_tickets_worker` pushed a receiver; both `spawn` (review, preparation, and history) and `spawn_publication` popped the next receiver on the owner thread. Every test that drives one of those routes can consume the gate, even when it never armed one. The fixture helper `Goal::start_publication` itself runs unstalled review and confirmation preparation before it arms the publication stall. Other unstalled consumers include `tickets_requirement_host_adds_the_closure_shape_and_a_goal_review_measures_it` and `tickets_delivery_host_records_only_in_the_visible_post_layout_frame`.

The R23 signed-in comparison candidate test uses `Panel::publish_comparison_outcome` directly in the Tickets receiver. The successful definition/requirement/comment saves and legacy step rows go through their own handlers, and `tickets_signed_out_tests.rs` sends the goal write kinds only to the signed-out door, which refuses them before dispatch. Its attachment, closure-save, Work Items read, and recovery helpers do not take the goal worker gate. These tests can run alongside the affected fixtures; they are not consumers of this gate.

**Ordered reproduction.** `r23-gate-ordered-red.log` at `3f9b49fd` arms A's stall, dispatches B's real review, then admits A's publication. Before releasing the stall, A's publication reports completion and B's review does not. Reconciliation on the project switch releases A's finished ownership. The unchanged Save As assertion then fails with the exact whole-host message. The startup return value that assertion checks means a save worker was admitted; it does not prove which bytes the worker wrote.

**Product guard.** In `save_job::start_with_writer`, the ownership check runs before starting the save worker. `work_items_save_block_reason` resolves the actual Save As destination, tests it against the captured `RootKey` in `unsettled_writes`, and refuses before execution even when B is active. Goal ownership comes from the protected worker's captured root and remains through deferred settlement. Page activation reads cached identity for the panel; its synchronous verifier is used only for the page door, attachment callback and native Tickets form. None substitutes B for the worker's root, and the regular Save As entry supplies no closure writer token. Round 2's paused-recovery branch can only add a save refusal. The reproduced admission happened after A had already settled because the test failed to park it.

**Tests-only fix.** `ffbe0ea0` puts the gate in the owning Tickets goal fixture (`State::test_worker_gate`), under `test-support`. Both spawn paths take only their own state's gate. The 15 gate callers now name their fixture; no production path, test-thread count, retry policy, or sleep was changed.

`r23-gate-stress.sh` builds once and invokes the same eight exact native tests with eight test threads for 50 runs. At `f339230c`, 5/50 runs failed (20, 30, 34, 42, 43), all in `tickets_goal_publication_runs_off_the_owner_after_admission_and_survives_closing_the_view`: “leaving the view lost the admitted publication”. The timing loop did not hit the Save As victim; the ordered test reproduced that exact failure separately.

At `ffbe0ea0`, the identical stress command reported **0/50 failures**, and the ordered test reported `A publication completed=false; other review completed=true` before release. The actual Save As attempt remained blocked and the original design bytes matched. The goal suite passed 144 tests after the gate and bookkeeping changes.

### Owner-approved legacy bookkeeping

`9f0859e6` removes the legacy writer-retirement field and the sign-out reset of the move baseline, model snapshots, and pending-picture attempts. The remaining entry gate returns before any automatic work if no writer exists. Pictures check the captured writer both before capture and immediately afterward. A revoked capture is discarded before either the store write or the attempt mark, so a later writer can capture the still-pending request. Completed attempts still use the existing sets and stored completion markers; `followed` and `last_states` still prevent repeated part follow-up. None of these automatic paths sends a chat prompt.

The production simplification commit changes only `tickets.rs` (27 added, 31 removed). The preceding `1f8f94da` adds the headless picture injection path in that file (22 added, 6 removed) and the assertions below (48 added, 6 removed in `tickets_signed_out_tests.rs`). Both changed expectations were RED before the simplification.

| Property | Proof |
|---|---|
| (a) No live writer, no automatic write | `legacy_bookkeeping_pauses_while_signed_out_and_completes_once_as_the_app` seeds a pending draft picture, comment picture, round picture and part follow-up, then asserts no capture and byte-identical project evidence while signed out. |
| (b) A revoked writer cannot use a capture | `a_picture_captured_by_a_revoked_writer_is_discarded_and_can_be_recaptured` revokes the writer inside capture before returning bytes, asserts the typed refusal and byte-identical project, then checks that only the new writer's fresh rendering was attached. The pre-check closure-worker regression also remains in the native suite. |
| (c) One completion per stored request | The seeded bookkeeping test signs in, asserts one event of each kind attributed to `Actor::App` with no person's account, then runs three more frames and requires byte-identical evidence and no recapture. |

### Host verification

At `9f0859e6`, `r23-gate-goal.log` passed 144 tests and `r23-gate-tickets.log` passed 114. `r23-gate-whole-host.log` finished with 738 passed, one ignored, and exactly these four expected failures:

- `assistant_web::work_items_record_tests::record_status_controls_match_the_route_that_can_succeed`
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

That run predates the baseline regression below.

### Baseline closure save: record after sign-out

`closure_autosave_past_the_writer_check_does_not_record_in_a_work_items_checkout` fails on the clean baseline at `27b37699` (`r23-gate-baseline-clean.log`, exit 101; both legacy closure tests passed). The Work Items page refuses legacy actions, and its tick skips legacy automation. The baseline case therefore enters at the real closure save worker through a test-support wrapper; it does not demonstrate a Work Items page action that launches a closure save. The legacy case still drives the full Tickets action.

The closure worker passed `may_start()`, parked, and resumed after sign-out. The design and backup were saved as expected. `snapshot_after_save` then called `snapshot_saved`, which wrote the new design blob; `after_save` started the record job, and `run_snapshot` called `record_saved`. The shared project snapshot differed, both `git rev-parse HEAD` and the captured branch tip advanced, Git gained a blob, tree and commit, and the status was `Recorded { commit: "685cc2bdcebe916fbb2f95e81ad7f0f09037e511", warning: None }`. A prior fixture with unrelated changes already showed the blob being written after sign-out, but returned `NotRecorded` because of those unrelated changes, not because the writer had departed (`r23-gate-baseline-result.log`).

Stopped with the failing test committed and no product fix for this defect. The final commit `f35cca6f` only updates the three indexed hashes in `desktop/SOURCES.tsv`; the worktree is clean.

### Save recording ruling

A signed-out person’s own saves are still recorded in the project’s history with its local Git name and email. The panel and the Assistant cannot write while signed out. A closure save that has already passed its writer check finishes and is recorded just like an ordinary save. This is existing save behavior and is not an R23 defect; whether to change ordinary signed-out save recording is a separate product decision.

The closure-worker case and the ordinary signed-out `file.save` case both pass against the same clean Work Items fixture. Each produces exactly one commit with the local author and one changed path, advances only the checked-out branch, leaves a matching index, and reports `Recorded` for the actual commit. The object inventory adds exactly the saved blob, its tree and its commit. The save and its backup account for all worktree byte differences; ticket events, Git config and private state are unchanged. The legacy case still verifies that an admitted save finishes, and explains why there is no record without a Work Items baseline.

At `28a33412`, `r23-gate-save-ruling-focused-v2.log` passed all 18 signed-out tests, `r23-gate-save-ruling-goal.log` passed all 144 goal tests, and `r23-gate-save-ruling-tickets.log` passed all 116 `tickets_` tests. `r23-gate-stress-save-ruling.log` reports 0 failures in 50 runs of the original eight-test stress selection.

The one whole-host run at `28a33412` (`r23-gate-save-ruling-whole-host.log`) finished with 739 passed, one ignored and five failures. It reproduced the four expected failures listed under Host verification, plus `keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`, which got `None` when it tried to reacquire the namespace after dropping the first lock (`keyring_store.rs:96`). The publication-ownership test and both save-recording tests passed. The additional keyring failure was not diagnosed or rerun under this handoff.

The final clean commit is `22c3dc0a`, a `desktop/SOURCES.tsv`-only hash refresh.

## R26

A project's work-record folders are reserved for its own records. Save and Save As refuse those destinations before the save worker starts, in plain English and Chinese. The recorder also excludes these paths from save snapshots, supplied snapshots and Record now. The shared predicate uses the store's own directory constants for Work Items (including event and import data), legacy tickets and round artifacts. It compares case and trailing dots/spaces consistently across platforms. Ordinary design destinations, including the project's normal folders, remain recordable. Event reading is unchanged.

On tests-only commit `489b06ed`, `r26-red-host.log` showed Save As admitting a worker for the item event directory. `r26-red-project.log` showed the snapshot being taken there, an explicitly supplied snapshot recording there, and Record now adopting a pre-existing tracked design alongside the item definition. The green tests check unchanged repository evidence and readable events, both file formats and locales, reserved-name aliases, and a successful ordinary Save As on the same task branch.

The engine also allows an explicit `path` on Save. Tests-only commit `7d481fdd` reproduced that route getting past the first guard (`r26-red-explicit-save.log`). The final guard uses the explicit destination for either save command, falling back to the active design for ordinary Save.

On `8f149e5e`, the new host regression passed, `tickets_` passed 116 tests, and the goal suite passed 144. The `record_` selection (117 passed, one ignored) and host record suite (103 passed, one ignored) each reproduced only `record_status_controls_match_the_route_that_can_succeed`. Both project feature configurations passed 284 unit tests with 23 ignored, including all three R26 recorder regressions. Both also reproduced the known integration test failure `page_error_summary::every_of_mapping_is_driven_over_every_source_variant`.

The locale and wording checks passed: `locale_ids` (8), `notice_words` (4) and `web_text_order` (14).

Clippy on `intcad-project --tests` and the UI library wasm check passed. The one whole-host run (`r26-final-whole-host.log`) finished with 741 passed, one ignored, and exactly the four expected failures listed under Host verification. The #174 keyring flake did not appear. Review range: `22c3dc0a..f49b2348`; `f49b2348` contains only the two refreshed `desktop/SOURCES.tsv` hashes. The handoff is clean.
