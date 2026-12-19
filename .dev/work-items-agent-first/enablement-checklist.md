# Enablement checklist — fix in one batch in Plan 2 Task 8, before the whole-branch review

Findings from task reviews that break no floor and exist only on the production-disabled
window route (owner's review rule, 2026-12-13). Each must be fixed or explicitly ruled on
before Plan 3 Task 11 turns production dispatch on.

## From Task 6 closing re-review (f7d6ab11)
- [x] `desktop/crates/ui-egui/src/tickets/goal.rs:345` — an account change clears panel
  confirmations but keeps unapproved-request notices; they can reappear when the original
  account returns, and a successful Assistant retry does not clear them. Keep retention
  for created-copy results. **Fixed:** account transitions retain created-copy results; successful scoped writes clear unapproved notices.
- [x] `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:963` — opening the
  contribution tab and rebinding the conversation are one outcome; if the tab opens but
  rebinding fails, the notice wrongly says the design did not open. **Fixed:** an opened copy with a failed rebind has its own typed reply and no “did not open” notice.

## Deferred P3s on the route (from earlier rounds; fix here if small)
- [x] `work_items_session/dispatch.rs:701` — task publication into a checked-out task
  lacks the live-design guard and reload. **Ruled out:** publication already refuses; adding reload support would expand the permitted operation.
- [x] `git_history_process.rs:117–120,255` — deadline just before the stdin writer starts
  returns `Repository` instead of `ReadLimited`. **Ruled out:** keep the existing fail-closed history retry for this narrow diagnostic race.
- [x] `save_job.rs:113` — URDF family scan can refuse on an unresolvable unused candidate.
  **Ruled out:** retaining conservative refusal costs less than duplicating export filename planning.

## From Task 7 (c90aacd2, implementer's own note)
- [x] The shared approval card still shows "Always allow" for the Work Items tools.
  **Fixed:** native and web cards omit it for these tools.

## From Task 7 review (c90aacd2; no floor findings)
- [x] `apps/solidcraft/src/assistant_web/work_items_record_tests.rs:4640` — the matrix
  exercises valid arguments only for the five reads and `comment`; cover valid calls and
  typed outcomes for the other 12 writes, including paid `save` through the original journal.
  **Fixed:** valid calls live in the in-app journey tests; the catalog and refusal matrix stays small.
- [x] `crates/ui-egui/src/agent_chat/mod.rs:2776` — hide "Always allow" for these tools.
  **Fixed:** regression seeds a remembered approval and checks two separate prompts.
- [x] `crates/ui-egui/src/agent_chat/mod.rs:3267` — the approval prompt says "Run this Work
  Items action?" for every write. **Fixed:** each approval names its action in English and Chinese.
- [x] `crates/ui-egui/src/work_items_session/dispatch.rs:148` — the decoder checks field
  names but not the advertised types. **Fixed:** validates against the same field definitions as the catalog before bridge admission.
- [x] Simpler (`dispatch.rs:408`): carry the parsed action and captured lease through the
  existing bridge admission as one continuation. **Fixed:** resume rechecks live authority and pins without decoding the action again.

## From the Plan 2 whole-branch review, boundary seat (8a012b44) — fix before enablement
- [x] Recheck authority at the write boundary: `work_items_session/dispatch.rs:769–783,955–968`
  checks the writer before project operations that take their own lock and reread evidence
  (`project/src/work_items/deliver.rs:464–514`); a sign-out during that preflight can still
  be followed by publication. Bound save starts a separate record worker without rechecking
  the captured writer (`save_job.rs:720–735`). Keep A's attribution, require A's live
  admission before each new write stage. **Fixed:** `a62c960d`, with post-admission error handling in `87e909a6`.
- [x] Scope save status to its owner: `control.rs:2992–3007` shows the result in the
  current window before checking commit authority (a late save from A can show after a
  switch to B). **Fixed:** `a62c960d` reuses the scoped notice slot for recording and completion.
- [x] Preserve the engineering outcome when billing fails: `control.rs:1581–1589` replaces
  a confirmed write result with a billing refusal; return the write result with a separate
  settlement status; #186 events at bridge admission and disposition (`:747–757,1607–1649`). **Fixed:** `a62c960d`.
- Task 11 (Plan 3) must: replace the test-only `ready()` with live native panel readiness,
  wire the bridge's `work_ready: false` to the same authority, bind the human-selected goal
  (`dispatch.rs:342–356`; `agent_chat/host_bridge.rs:371–386,558–568`;
  `work_items_session.rs:547–550`); keep standalone MCP held and per-call approval.

## From the Plan 2 whole-branch review, integration seat (8a012b44; "ready for Plan 3", nothing blocking)
Fix now, in the Plan 2 close-out batch:
- [x] I1 `dispatch.rs:433` — another conversation in the same window could inherit the goal.
  **Fixed:** `a62c960d` binds to the conversation; the existing copy-open path carries that conversation.
- [x] I2 `dispatch.rs:755` — comment, edit, check and Decision creation could name unrelated items.
  **Fixed:** `a62c960d` checks the shared goal scope.
- [x] I3 `dispatch.rs:816` — `open_decisions` checked only the goal id.
  **Fixed:** `a62c960d` uses the same related subjects as the gate and inbox.
- [x] I4 `dispatch.rs:1200` — inspect paired reads from different discoveries.
  **Fixed:** `a62c960d` returns the definition and tip from one load.
- [x] I5 `dispatch.rs:908` — close/deliver repeated gate reads.
  **Fixed:** `a62c960d` returns typed blockers from the gate under the writer lock; `625e046e` budgets both actions at 12/50 goals.
- [x] I6 `tickets/work_items_inbox.rs:558` — an unverified final scan could publish a newly read outcome.
  **Fixed:** `a62c960d` uses the 1 s probe and existing incomplete path. No separate history state.
- [x] Simpler: remove the unused direct-start wrapper and its duplicate phase-destination
  lookup (`dispatch.rs:549`); consolidate the test-only pre-open rebind
  (`work_items_session.rs:409`) onto the live post-open receipt path (`:636`). **Fixed:** `a62c960d`; live-path assertion updated in `b810e900`.
Moved to Plan 3 (the panel task that reshapes the same code):
- I7 `dispatch.rs:984` — a conflicted integration leaves a durable checkpoint whose handle
  lives only in the active lease → Plan 3 Task 9 (native comparison lifecycle).
- [x] I8 `tickets/work_items_inbox.rs:487` — partial confirmation can leave a goal without the
  confirmed definition while its Confirm request disappears → Plan 3 Task 5 (derived retry
  with `carry_requirement`). **Fixed:** `6bc6ca56`; `p3-5-green-handoff.log` verifies the
  exact carry without reconfirmation and reconstruction after restart.
- Notes → Plan 3 Tasks 3/7: keep `Uncovered` separate from unreadable evidence; one
  readiness predicate; "checks passed" vs "eligible for Assistant closure" (`work_items_inbox.rs:87`).

## From the Plan 2 closing confirmation, boundary seat (aa37afbc; "ready for Plan 3") — fix in Plan 3 Task 11, before enablement
- [x] Writer recheck coverage: close, task publication and save adoption recheck the
  original writer, but delivery creates Git objects before its callback, and create / edit
  and the other generic writes still check before the project preflight
  (`project/src/work_items/deliver.rs:384–431`; `work_items_session/dispatch.rs:1070–1078`).
  **Fixed:** `1b42919b` rechecks before the delivery's first object; `1d342770` caches the
  acceptance verdict. Review fix 1 (`a866944b`) moves the whole record-write recheck to the
  shared first-write boundary (`action::commit_on_ref_expecting_held`) with the window's live
  writer predicate, integration included; tests
  `window_record_writes_recheck_the_admitted_writer_at_the_shared_boundary`,
  `window_integration_rechecks_the_admitted_writer_before_it_writes`, plus the delivery test
  `a_revoked_writer_cannot_create_delivery_objects`. Review fix 2 (`2148ffd8`) rechecks every
  durable integration step, adds the guarded cancel writer and fails closed on a stale window
  scope; tests `window_integration_refuses_after_the_candidate_tree_is_written`,
  `window_integration_cancel_removes_the_checkpoint`, and the boundary-counter assertions.
- [x] The settlement-failure exception also returns A's success after an authority change,
  and account teardown leaves the chat turn alive (`control.rs:1585–1612,1638–1673,2813–2818`;
  `lib.rs:1215–1220`); keep that result scoped to A.
  **Fixed:** `91e7364b` ends the turn on account teardown and reports a dedicated write only
  to the turn and account that admitted it; `f29b04c4` ends queued requests' turns with it.
  Tests: `account_teardown_ends_the_working_chat_turn`,
  `a_window_write_completed_after_an_account_switch_is_not_reported_to_the_new_account`.

## From the Plan 2 closing confirmation, integration seat (aa37afbc; "ready for Plan 3")
Fix first in Plan 3 (it changes a non-route caller):
- [x] `project/src/work_items/deliver.rs:538` — non-route delivery changed refusal
  precedence when both the gate and the closure fail; restore the foundation's precedence.
  Restored in `2a750d95`; `937904f6` reproduces the prior regression.
Fix before enablement (Plan 3 Task 11 at the latest; earlier where a task touches the code):
- [x] `project/src/work_items/git.rs:1242` — the single locked gate can ignore an
  unreadable-ref warning that the removed pre-gate rejected; keep strict ref reads.
  Task 7 opts the writer and its gate into strict reads. See `panel_accept_delivery_refuses_a_warning_in_the_locked_task_ref_scan`.
- [x] `ui-egui/src/documents.rs:763` — closing the tab releases only the binding owned
  by that conversation. `p3-4-native-red-final.log` reproduces it; `p3-4-native-green-handoff.log`
  verifies the release at `6b9e1c98`.
- [x] `work_items_session/dispatch.rs:894` — inspect pins definition and version together
  but dropped the typed parse validation.
  **Fixed:** `05526d29` reuses the typed view and refuses a malformed definition with no partial
  item or version. Test: `window_work_inspect_refuses_a_malformed_typed_definition`.
- [x] `tickets/work_items_inbox.rs:257` — the unverified scan is discarded and the old
  terminal outcome is cleared before the page sees it. `e58f9750` reproduces it; `f22caa29` clears it.
- [x] Simpler: reuse the goal-scope inventory for the Decision lookup instead of scanning
  again (`dispatch.rs:908`); measure the combined inbox + dispatch budget (the test at
  `goal_tests.rs:389` measures only the dispatch worker).
  **Fixed:** `a0edea74` answers the Decision lookup from the inventory and widens the write
  scope with the same helper. Test:
  `window_work_decision_lookup_reuses_the_inbox_inventory` (prints inbox, lookup and write
  spawns at 12/50 goals; the lookup cannot cost more than a same-scope write).

## From Task 7 fix-3 re-review (89bb42ef) — held routes, fix before any route enables them (Task 11)
- [x] The held `work_item.deliver_goal` command still lets a human caller deliver a goal without
  acceptance evidence; its policy requires a satisfied gate only for agents
  (`project/src/work_items/deliver.rs:343`, `policy.rs:357`). Either refuse it outside the
  acceptance writer or keep it held; Task 11 must not enable it.
  **Fixed:** `cc2d7aaa` refuses a goal delivery with neither an admitted native writer nor
  acceptance pins, for every caller, before it reads or writes. Review fix 2 (`2148ffd8`) names
  the caller: `deliver_goal_checked` is the Assistant's evidence writer (agent actor + installed
  admission) and `accept_and_deliver_goal` requires the exact stored review. Tests:
  `goal_delivery_outside_the_acceptance_writer_is_refused_for_every_caller`,
  `a_person_cannot_use_the_assistant_evidence_writer`; the admitted window writer and
  acceptance still deliver.

# Plan 3 panel checklist (non-blocking review findings; clear in Task 10 before the Plan 3 final review)

## From Task 1's closing re-review (0a901a79)
- [x] `ui-egui/src/save_job.rs:680` / `:1569` — a failed Save As from an untitled design
  into a project stores the attempted destination but shows no panel banner (the untitled
  session has no matching path); the person sees only the sanitized native text. The test
  at `work_items_record_tests.rs:1165` does not assert the banner. Controller ruling: not
  blocking (no false statement, no raw error, nothing hidden) — decided in Task 10 that the
  native status is the right place (`d69cdaf6`): the untitled session has no project file to
  own a banner, so the panel stays empty and the test asserts no banner, no path and the
  failed Save As named in the native status.

## From Task 3's review (a92eebd9) — moved here; the pages are replaced by later tasks
- [x] Old goal review page shows raw refs, hashes, paths and gate reasons in normal text
  (`assistant-web/src/tickets/WorkItemsGoalView.tsx:143–146,170–178`). Task 7 uses the shared review; older reviews fold technical details.
- [x] Delivery dropdown exposes branch names (`WorkItemsView.tsx:764`). Task 7 labels the main and alternate designs without branch names in the options.
- [x] Browser fixture `check-panel.mjs:35–42` establishes clicks only; wheel / Tab / Enter
  reach of the primary action → Task 10: `noTechnicalTextOutsideDisclosure`,
  `oneVisiblePrimaryAt1024x720` and `goalJourneyByWheelTabEnter` (`a06e9fe5`, green
  `63be1003`).

## From Task 5's review (c6693bff) — Plan 3 panel checklist
- [x] The standalone requirement-edit fallback reaches the native human writer without
  `apply_human` (`ui-egui/src/tickets/work_items_delegation.rs:160`): confirmed in Task 10
  that it is reachable only from the trusted native page (`receive`, signed in and page
  activated) and records as `Actor::human` with the account's own record writer; no second
  entry is needed, so it was not routed through `apply_human`.
- [x] The shared destination picker shows raw branch names (`tickets/work_items_inbox.rs:516`).
  Task 7 uses the same localized destination labels as the delivery picker.
- [x] (Task 7 review, 2026-12-13) History still says "selected tip" / "所选提交" in normal
  text (`assets/locales/pending/work-items-goal.json:119`). Fixed in `63be1003` ("match
  this version" / "与此版本一致").
- [x] (Task 7 review) The old goal review page's technical disclosure is not copyable
  (`WorkItemsGoalView.tsx:169`). Fixed in `63be1003`: the disclosure carries the same Copy
  control as the shared one.
- [x] (Task 7 review) The acceptance submit uses its own native handler rather than
  `apply_human` (`ui-egui/src/tickets.rs:3373`, `tickets/goal.rs:1240`); it checks page
  activation, account and the current review. Stated reason in Task 10: the acceptance
  writer needs the frozen review's pins and the exact ticked row set, which `apply_human`'s
  request model does not carry; the handler already enforces the same activation, account
  and current-review gates, so no second entry was added.
- [x] (Task 7 review) The acceptance interruption test disconnects before publication only
  (`goal_tests.rs:126`); acknowledgement loss after the write is covered by the
  foundation's read-back tests — added in Task 11's matrix:
  `panel_accept_delivery_reconciles_a_lost_acknowledgement_after_the_write` (enabling commit):
  the write is made, its answer is lost, the reply reads recorded/uncertain and the receipt
  is present; never a refusal or "nothing changed".
- [x] (Windows retest 43241f4d, #162) The editing-copy banner reads "Editing branch <name>
  (not a Work Item)" in normal text. Task 10's sweep: the active-copy banner already says
  "You're editing a copy for “{goal}”." / "You're viewing a separate copy." with the values in
  details, and the unused branch wording is removed (`18773691`).
- [x] (P3 → #202, controller ruling 2026-12-14) (Task 7 re-review, 2026-12-13; P3 by controller) "Accept now, deliver later" checks
  the invoking checkout's cleanliness, not the destination's when it is open in another
  project copy (`project/src/work_items/panel_goal.rs:1132,1397`, `ui-egui/src/tickets.rs:2293`).
  Closure does not touch the destination and a later delivery refuses a dirty target.
- [x] (Task 8 re-review, 2026-12-14) A manual-requirement waiver recorded through a decision
  shows its author and reason as unavailable: delivery readback rejects `Waived` +
  `CheckResult::Manual` before reading the pinned decision
  (`project/src/work_items/panel_history_snapshot.rs:985`, `gate.rs:1016`, `panel_goal.rs:390`).
  Fixed in `63be1003`; `panel_delivery_result_reads_a_manual_waiver_from_its_decision`.
- [x] (Task 8 re-review) "View delivered model" when only another model exists says "No model
  files were identified in this delivery" next to "This is the model as delivered"
  (`WorkItemsSnapshotView.tsx:94–97,136`). One true sentence. Fixed in `63be1003` ("has no
  model file that can be shown here" beside "Show a model from this delivered version").
- [x] (Task 8 re-review, P3) The unpinned closure fallback searches current goal history and
  orders by timestamp, so it cannot prove which closure a legacy receipt used
  (`panel_goal.rs:321–340`): say "unavailable" for unpinned legacy receipts instead. Fixed in
  `63be1003`; `panel_delivery_result_does_not_guess_an_unpinned_legacy_closure`.
- [x] (Task 7 fix-2 re-review, held route) Re-parenting via the held human edit command and
  delivering a top-level goal through the held `work_item.deliver` command bypass the panel
  review (`command/work_items.rs:738`, `deliver.rs:329`). Closed in the writer by Task 7 fix 3
  (`bf73f18e`): a goal definition in the write set, or a goal item with no acceptance pins, is
  refused before publication; see `p3-7-report.md` "Review fix 3".
- [x] (P3 → #202, controller ruling 2026-12-14) (Task 9 closing re-review, 2026-12-14) After reopening a saved comparison, a file whose
  imported result was already resolved disappears from the comparison, so the person cannot
  choose another side for it (`project/src/work_items/panel_compare.rs:378,516`). Returned in
  the Task 10 report under "Rulings needed": it needs the imported paths kept in the saved
  comparison; the simpler alternative is one `third` list in the existing checkpoint file.


## After enablement — real-window acceptance on the rehearsal packages (12-15, `develop` 9d647860)
The route was enabled by Plan 3 Task 11 (merged in #209). The first real-window run (Plan 4 A01) found that the
installed built-in Assistant (packaged direct-ACP lane) never received the Work Items tools. This is a P1 because the
route did not work at all; no floor was breached and nothing was written outside the goal/requirement records. Fixed
before any further acceptance:
- [x] Packaged lane offers the mapped Work Items tools, only with Tickets + provable scope; per-session offered list;
  exact spelling; the hand-off uses or starts a session that has them (#256, `714d1ea8`).
- [x] Not-ready / unbound / account-mismatched calls refused at the bridge before capture or billing; live readiness
  rechecked at approval (#256).
- [x] Calls judged on the design revision the agent worked on (packaged: turn revision at arrival; inherited lane: the
  revision given at turn start) (#256).
- [x] Hand-off lifecycle: typed messages held while it waits; every pre-turn stop releases the goal; 60 s first-turn
  wait (#256).
- [x] A goal whose hand-off did not start offers Open Assistant again; a hand-off-recorded goal opens from Goal Home;
  refusals in plain words (#252).
- [x] Plain titles on Work Items approval and progress cards; bridge refusals in the window's language (#256).
- [ ] Re-check all of the above in real windows on the next rehearsal package (Plan 4 R2 v2 / A01, both platforms).
Tracked as issues (P3, not blocking): read boundary #253; generic tool titles, session-open raw errors, permission
memory key, reconnect during replacement #255; manifest-only design list #251; setup dialog path/line name #250.
