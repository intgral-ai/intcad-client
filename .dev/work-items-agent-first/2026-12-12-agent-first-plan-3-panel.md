# Agent-first Work Items — Plan 3: Work Items panel Implementation Plan
> **Status: APPROVED by the product owner on 2026-12-12.** Work starts only when the Global Constraints preconditions hold (Plan 2 whole-branch review passed with the reviewed #145 foundation integrated). Reconciling names and signatures with the reviewed Plan 2 interfaces is allowed; a change to scope, behavior or the safety floor needs a new approval.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a person give the assistant a goal, handle its requests from either surface, and understand, accept and undo its delivery in the window.

**Architecture:** Native window state owns the shared inbox, generation, review and publication; the React Tickets view renders a goal workflow, and Assistant renders cards from the same inbox. Use the existing native workers and checked-out design guards. Replace the legacy goal/requirement writer for the new flow; retain legacy reads and the existing manual operations.

**Tech Stack:** Rust, serde, egui, existing embedded React/TypeScript Assistant web view, Playwright headless fixtures, Git CLI ≥2.26, existing Mastra and desktop Engine pins.

**Spec:** `../work-items-panel-design/2026-12-12-work-items-panel-design.md` §§4–10 controls panel behavior; `2026-12-11-agent-first-work-items-design.md` §§3–8 controls permissions and evidence. Read `2026-12-12-agent-first-plan-2-window-route.md` tasks 2–8 and `plan-1-final-findings.md` 5–7, 17, 21. Text audit: `../work-items-ux-audit/{fff94d3-terms.tsv,technical-text-inventory.md}` (#162).

## Global Constraints

- Start only on `feat/work-items-agent-first` in `intcad-client-work-items-t2fix` at `<Plan 2 reviewed head>`: whole-branch review passed, Task 2 binding retained, reviewed #145 revision recorded and integrated with the three foundation repairs (typed human errors, #168 wheel, Windows blocking), and Tasks 5–8 inbox, human responses, dispatch, exact tool matrix and readiness handoff verified. Confirm #167 does not block the embedded keyboard flow. `f405cce` and `24aaa8f` are inspection baselines, not the start revision. One writer per worktree; do not edit the actions worktree. No automatic merge or release.
- Agent cannot weaken/remove an in-force requirement, choose for the person, or close/deliver without app-measured passes or human waivers for the exact candidate tree. No confirmed requirements means no agent close/deliver. Human-only: confirm, choose, weaken/remove, redirect, undo, recover. Preserve open-Decision and unintegrated-Ticket blockers, native actor admission and save/reload guards. `Verified` describes record integrity, not a fresh measurement. If a write cannot be verified, never say “nothing changed”.
- Production writes through the dedicated window route open only after the human handling entry works and is independently reviewed (Plan 2 Review Focus 5); generic Assistant/MCP holds stay. `part_tickets` stays default-off through Plan 4 acceptance. Signed-out windows are read-only. Do not extend the exact Plan 2 tool list.
- Group by goal; pending human actions first, completed collapsed. One primary action per state, the same request in chat and the sidebar, one-way detail, main-area reviews with fixed bottom-right primary, no Kind picker, one-step accept and deliver; rare actions under “⋯ / Do it myself”. §6a supersedes §6 for paused/stopped/cancelled/undone states. The panel design supersedes the earlier Kind-picker proposal.
- No Git terms, raw errors, identifiers, internal paths or modes in normal text, tooltips, accessible names or status. Show versions as who · when · what. Put diagnostics in collapsed, explicitly copyable details. Use names or T01-style keys, user units and text verdicts; source documents and design labels are project content. The missing/old version-control dependency can be named in details and linked setup help.
- Add new EN/ZH keys only in `assets/locales/pending/work-items-*.json`; update `SOURCES.tsv` working hashes for affected inventory entries, marking changed imported files `derived`, never `verbatim`. Never hand-edit `dist/`. At checkout root set `M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`; run `node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"` then the same command with `--check`. Mastra pin is `aa406eaae60717422a1dba07da5b97fb26a0b998`.
- Paths in tasks are relative to `desktop/`. At checkout root use `bash`, `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `t() { cargo test --manifest-path desktop/Cargo.toml --locked --offline "$@"; }`. No native `--target`. Git scans off owner thread: 60 s / 2048 commands; final probe 1 s / 1 command; normal operations ≤250 spawns at 200 ms per spawn.
- For every task commit only tests first (use its `test:` message below), observe the named behavioral RED before product edits, then implement, commit and rerun on the committed SHA. A missing API is not behavioral RED; use the existing entry or fixture. Log full tested SHA on line 1 and real `EXIT=<n>` last in `.dev/work-items-agent-first/evidence/`, e.g. `p3-1-red.log` and `p3-1-green.log`. Archive exact fixture/locale inputs for browser replay. Distinguish draft, headless, real-window and release evidence. Independent review per task plus final whole-branch review.
- No unattended pickup (#157), checks beyond volume/envelope (#156), non-single-primitive designs (#160), or Files-panel add/delete recording (#159). Plan 4 owns real Linux/Windows tests and independent UX verdict; Plan 3 headless evidence cannot stand in for either.

## Review Focus

1. A person responds in chat after resolving the same card in the sidebar; a stale response must not confirm, choose or start another turn (Task 5).
2. The design or destination moves after someone ticks the review boxes; renewed review is mandatory and the old ticks cannot cover the new version (Task 7).
3. The design file was saved but recording failed, or the worker disappeared. Say what is known about the file and teach the next action without claiming rollback (Task 1).
4. An older goal has an embedded requirement, a missing destination or an old delivery with no measured evidence. Keep the facts visible without inferring approval or redirection (Tasks 2 and 8).
5. A preview opens while a person has unsaved work; rotating it and returning must preserve the edited copy and original review (Task 6).
6. At 1024×720 in either language, someone can tab past long evidence, reach the single primary action and back out without changing anything (Task 10).
7. An assistant asks a question while the human UI is unavailable or the account has changed. Do not admit a write that can leave the person unable to respond (Task 11).

---

## File ownership and test cycle

`crates/project/src/work_items` owns authoritative migration, evidence and writes. `crates/ui-egui/src/tickets.rs` owns window placement and routing; `tickets/{goal,snapshot,work_items_record,contribution}.rs` own their existing worker families; Plan 2's `tickets/work_items_inbox.rs` owns shared requests. `packages/assistant-web/src/host.ts` owns the page contract, `src/tickets/` the Work Items UI, and `src/App.tsx` the chat cards. Native fixtures stay in `apps/solidcraft/src/assistant_web/`. New interfaces and test names below are Plan 3 deliverables unless explicitly identified as Plan 2 inputs.

Unqualified host test files below are under `apps/solidcraft/src/assistant_web/`; unqualified `work_items_commands.rs` and `work_items_closure.rs` are under `crates/project/tests/`. Browser test files are under `packages/assistant-web/tools/work-items-browser/`. Port the audit E1 fixtures into committed tests in the owning tasks, including the older panel fixture as `check-legacy-panel.mjs` for legacy-path coverage. Keep read-only IPC-shape assertions; replace old presentation assertions with behavior and disclosure checks.

Run browser fixtures only via `b() { bash desktop/packages/assistant-web/tools/work-items-browser/run-browser.sh "$PWD" "$@"; }`. The wrapper takes the checkout and optional fixture basenames, runs the fixtures three times each as in `.dev/work-items-actions-evidence/run-browser.sh`, and runs all present fixtures when only the checkout is given. Resolve Playwright through `.dev/work-items-actions-evidence/browser/node_modules` and keep the existing wrapper's Chromium path; no new dependency or install. In Task 10 require all six fixture basenames. Browser RED runs the tests-only commit against the unchanged bundle; it must reach the named assertion.

### Task 1: Say what happened and keep recovery reachable

**Files:** Modify `crates/project/src/work_items/situation.rs`, `crates/ui-egui/src/{tickets,save_job,new_project,new_project_baseline}.rs`, `crates/ui-egui/src/tickets/work_items_record.rs`, `packages/assistant-web/src/{host.ts,tickets/ErrorNotice.tsx,tickets/WorkItemsView.tsx}`, `assets/locales/pending/{work-items-errors,work-items-project,work-items-record}.json`. Test `apps/solidcraft/src/assistant_web/{new_project_tests,work_items_record_tests}.rs`; create browser `run-browser.sh`, `check-record.mjs`.

**Interfaces:** Consume `PageError`, `Situation`, `RefusalReason`, `WorkItemsError`, `work_items_record::page/receive`, `ticket_work_items_record_retry`, `ticket_work_items_recovery_run`, `{ type: 'copy', text }`. Preserve typed causes; project the file outcome separately from whether its version was recorded.

- [ ] Add `panel_save_failure_explains_and_recovers` using the existing failed-record hook: assert saved bytes remain, no recorded version is claimed, Retry reaches the original native worker and the resulting version is recorded once. Include true disk failure and unverifiable worker loss; assert neither implies verified rollback. In `check-record.mjs` add `saveFailureOffersOneAction` for both locales, with unexpanded and copied diagnostics. Commit `test: pin save failure and recovery behavior`.
- [ ] Run `t -p solidcraft --bin intcad panel_save_failure` and `b check-record.mjs`; expect the current recovery presentation/wording to fail the behavioral assertions.
- [ ] Route audit B4's nine situations through native typing; never parse raw messages in React. Put goal failures on cards and project failures in the top banner. For an unknown outcome use “We couldn't verify what changed” with Refresh/recovery as appropriate; use unchanged wording only after proof. Apply the same treatment to native setup, status and identity dialogs. Keep drafts, archived bytes and existing recovery safety checks.
- [ ] Repeat both filters and `t -p solidcraft --bin intcad baseline_dialog_at_1024x720`; rebuild/check the bundle.
- [ ] Commit `fix: explain Work Items failures and preserve recovery actions`.

### Task 2: Repair legacy goals before replacing their writer

**Files:** Modify `crates/project/src/work_items/{store,kinds,policy,panel_definition}.rs`, `crates/ui-egui/src/{tickets.rs,tickets/work_items_inbox.rs}`. Test `crates/project/tests/{work_items_gate,work_items_closure}.rs`, `apps/solidcraft/src/assistant_web/goal_tests.rs`.

**Interfaces:** Consume `RequirementVerdict::MissingTaskBranch`, `kinds::requirement`, `WorkItems::set_delivery_target`, `WorkItems::edit_as`. Produce native-only `WorkItems::migrate_embedded_requirement(&self, actor: &Actor, goal: &str, seen: &str, requirement: &str) -> Result<Commit, StoreError>` and `ticket_work_items_migrate_requirement` (context, request, goal, seen, requirement); target selection uses the shared human response route.

- [ ] Add `panel_legacy_requirement_migration_keeps_effect`, `panel_legacy_destination_requires_person`, `panel_legacy_repairs_are_human_only`. Use a real embedded requirement with a missing task ref; assert migration keeps the id, origin and exact constraint, and the gate advances from `MissingTaskBranch` to the actual verdict. Cover repeat, source move, conflicting copies, deleted/explicit destination, and interruption before/after publication. Commit `test: pin legacy goal repair behavior`.
- [ ] Run `t -p intcad-project --features test-support panel_legacy` and `t -p solidcraft --bin intcad panel_legacy`; first exercise the existing gate/legacy panel entry and capture blocked repair or unsafe legacy write.
- [ ] Migrate only after explicit human review: under the writer lock validate goal tip, regular definition, local provenance and absent task ref; create the standalone task record with the exact embedded bytes so the goal link remains intact. Do not reconfirm, rewrite history or silently choose between differing definitions. Make verified replay a no-op; refuse collisions with differing bytes. For missing destinations show the authoritative project default as a suggestion; persist only the person's selection with CAS. A deleted destination requires explicit redirection; leave valid explicit targets alone.
- [ ] Repeat both filters and `t -p intcad-project --features test-support a_legacy_embedded_requirement`; record the legacy handoff including unresolved repairs.
- [ ] Commit `fix: migrate embedded requirements and explicitly repair old destinations`.

### Task 3: Render the goal home and one-way detail

**Files:** Modify `crates/ui-egui/src/{tickets.rs,tickets/work_items_inbox.rs}`, `packages/assistant-web/src/{host.ts,assistant.css,tickets/View.tsx,tickets/WorkItemsView.tsx,tickets/parts.tsx}`. Create `packages/assistant-web/src/tickets/WorkItemsGoalFlow.tsx`. Locale `assets/locales/pending/{work-items-shell,work-items-copy,work-items-goal}.json`. Test `goal_tests.rs`, browser `check-panel.mjs`, `check-checkout.mjs`.

**Interfaces:** Consume `InboxSnapshot`, `GoalProgress`, `HumanRequest`, `ticket_work_items_open`, `ticket_work_items_comment`, `Checkout`, `new_project::open/open_beside`. Add `ticket_work_items_create_project` and `ticket_work_items_return_to_main`; native derives paths and uses the existing project/window open guards.

- [ ] Add `panel_goal_projection_is_derived` and browser `goalHomeAndFlow`, `editingCopyReturnsToMain`: pending goals first; no duplicate card; no session on restart means Stopped; delivered, undone and cancelled are distinct; show current ticket and x/y met, active-copy banner and “You are here”. Include no project and no goals. Commit `test: pin the goal home and detail flow`.
- [ ] Run `t -p solidcraft --bin intcad panel_goal_projection` and `b check-panel.mjs check-checkout.mjs`; expect the current flat list or technical copy header.
- [ ] Render Requirements → Tasks → Checks → Delivery; collapse completed steps, expand the current step, preview later steps in one sentence. Waiting for confirmation → Confirm requirements; working → View progress; waiting for choice → Decide; review ready with no automatic requirement → Review work; delivered → View result; problem → Retry or Resolve; stopped/undone → Let assistant continue; cancelled → no primary. Use secondary styling for progress/results. Derive readiness from evidence, not assistant prose. Count only in-force requirements; credit measured passes, label waivers separately, and show task completion separately. Include New goal and Do it myself, chronological activity and comment entry, project setup CTA, return-to-main guard and repair entry backed by Task 2. Preserve saves on the editing copy.
- [ ] Repeat the filters and bundle check; confirm that incomplete reads cannot project a terminal success.
- [ ] Commit `feat: group Work Items by goal and show the next step`.

### Task 4: Record a goal and hand it to the assistant

**Files:** Modify `crates/project/src/work_items/{kinds,store,panel_definition}.rs`, `crates/project/src/command/work_items.rs`, `crates/ui-egui/src/{tickets.rs,agent_chat/mod.rs,work_items_session.rs}`, `packages/assistant-web/src/{host.ts,tickets/WorkItemDefinitionForm.tsx,tickets/WorkItemRequirementForm.tsx,tickets/WorkItemsView.tsx}`, `assets/locales/pending/{work-items-definition,work-items-requirement}.json`. Test `work_items_commands.rs`, `goal_tests.rs`, browser `check-requirement.mjs`.

**Interfaces:** Consume `WorkItems::create_as`, `link_requirement`, `GoalSpec.delivery_target`, `work_items_session::bind`, `agent_chat::send`. Add optional `GoalSpec.design_path: Option<String>` (`design_path` on disk), and trusted `ticket_work_items_delegate_goal` (context, request, description, design, requirements), `ticket_work_items_resume_goal` (context, request, goal).

- [ ] Add `panel_delegate_records_two_requirements_before_chat`, `panel_delegate_retry_does_not_duplicate_goal`, and browser `newGoalHasNoKindPicker`; test two person-entered requirements, reused request, changed account and session-start failure after recording. Commit `test: pin goal delegation and retries`.
- [ ] Run `t -p intcad-project --features test-support panel_delegate`, `t -p solidcraft --bin intcad panel_delegate` and `b check-requirement.mjs`; demonstrate the legacy creation path neither records the typed linkage nor starts a bound turn.
- [ ] Ask only for intent, project design and optional requirements or document extraction. Validate the design against project inventory and use its optional goal path on cards and in previews; keep old data readable. Record prevalidated confirmed person requirements and create the goal with their exact links; verify carries before starting chat. Preserve the native request's admitted actor and per-step receipts; retry only missing writes, reconcile uncertainty before allowing another submit, and never recreate a recorded goal on chat failure. Open chat, bind, then send one localized preset including extraction intent; never prompt into an unrelated active session. Replace the new panel's embedded requirement writer with standalone typed create/edit and carry; keep the legacy path for unmigrated legacy views only.
- [ ] Repeat filters and bundle check. Verify default destination is recorded on creation, phase goals inherit it through Plan 2, and a subsequent checkout does not redirect either.
- [ ] Commit `feat: delegate a goal with recorded design and requirements`.

### Task 5: Confirm requirements and synchronize human requests

**Files:** Modify `crates/ui-egui/src/{tickets.rs,tickets/work_items_inbox.rs,agent_chat/web.rs}`, `crates/project/src/work_items/store.rs`, `packages/assistant-web/src/{App.tsx,host.ts,tickets/WorkItemsGoalFlow.tsx,tickets/WorkItemRequirementForm.tsx}`, `assets/locales/pending/work-items-requirement.json`. Create `packages/assistant-web/src/tickets/WorkItemsRequestCard.tsx`. Test `goal_tests.rs`, browser `check-requirement.mjs`.

**Interfaces:** Consume `InboxSnapshot`, `HumanResponse`, `apply_human`, `WorkItems::confirm_requirement`, `WorkItems::edit_as`; serialize inbox as `workItemsInbox` to both pages. Add `ticket_work_items_request_open` (generation, item, seen) to both trusted page handlers; submit responses through native `apply_human`.

- [ ] Add `panel_partial_confirmation_and_stale_card` and browser `partialConfirmationUpdatesBothSurfaces`: confirm one of two, leave the other pending, change text/type/value/unit/design without mutating the source quote, and reject a duplicate response or a response after sign-out. Include a skipped carry, showing the goal still needs attention. Commit `test: pin partial confirmation across both surfaces`.
- [ ] Run `t -p solidcraft --bin intcad panel_partial_confirmation` and `b check-requirement.mjs`; capture the missing shared interaction.
- [ ] Render source and auto/manual labels, allow pending edits without confirming, and show “Edited” after a change. Confirm only selected exact revisions; recheck each row on the owner and publish the refreshed shared snapshot after native result. Show partial success honestly and let the person retry the skipped carry without reconfirming. Editing an in-force requirement uses the native human writer and automatically carries the exact new version. Chat renders the same request card/action and navigates to the same entry; transcript text cannot create a request.
- [ ] Repeat both filters and `t -p solidcraft --bin intcad window_work_inbox`; verify a restart reconstructs outstanding work.
- [ ] Commit `feat: answer requirement requests from a shared goal inbox`.

### Task 6: Review alternatives in the main area

**Files:** Modify `crates/ui-egui/src/{tickets.rs,tickets/work_items_inbox.rs,tickets/snapshot.rs,agent_chat/web.rs,viewport.rs}`, `packages/assistant-web/src/{host.ts,assistant.css,tickets/WorkItemsView.tsx}`. Create `packages/assistant-web/src/tickets/{WorkItemsReview.tsx,WorkItemsDecisionView.tsx}`. Locale `assets/locales/pending/work-items-goal.json`. Test `goal_tests.rs`, `work_items_read_tests.rs`, browser `check-panel.mjs`.

**Interfaces:** Consume `Alternative.review`, `GateReport`, `HumanRequest`, `apply_human`, `tickets::open_large/placement`, `snapshot::receive`. Produce `ticket_work_items_preview_open` (context, review, option) with native preview ownership; `WorkItemsReview` takes a titled body, one primary and a back/decline callback.

- [ ] Add `panel_decision_returns_to_goal_and_resumes_once`, `panel_preview_keeps_dirty_document_and_binding`, and browser `decisionFromEitherSurface`: same request opened from either card, side-by-side evidence, reject stale/missing review, no write on Later/None, and one continuation after a verified choice. Commit `test: pin decision review and preview isolation`.
- [ ] Run `t -p solidcraft --bin intcad panel_decision`, `t -p solidcraft --bin intcad panel_preview` and `b check-panel.mjs`; expect no actionable comparison.
- [ ] Pin options to native reviewed inputs; render fixed pictures and per-requirement results. Open a rotatable, camera-only native preview of the pinned bytes in an isolated scene; never swap or save the live document or rebind the session. Choose with reason and only the disclosed tree-bound waiver through `apply_human`; missing/unsupported pictures get explicit text, never a fabricated check. Closing or resolving restores origin and focus; signal the bound turn only after the recorded result.
- [ ] Repeat filters and bundle check; validate unchanged editing path, dirty state and binding after preview.
- [ ] Commit `feat: review and choose assistant alternatives in the window`.

### Task 7: Accept and deliver with one confirmation

**Files:** Modify `crates/project/src/work_items/{deliver,gate,panel_goal}.rs`, `crates/ui-egui/src/{tickets.rs,tickets/goal.rs,tickets/work_items_inbox.rs}`, `packages/assistant-web/src/{host.ts,tickets/WorkItemsGoalView.tsx}`, `assets/locales/pending/work-items-goal.json`. Test `work_items_closure.rs`, `goal_tests.rs`, browser `check-panel.mjs`.

**Interfaces:** Consume `deliver_goal`, `GateReport`, `Delivery.checked_out/paths`, Task 6 `WorkItemsReview`. Add native-only `ticket_work_items_accept_deliver` (context, request, review, checked requirement IDs) and `deliver::accept_and_deliver_goal(root: &Path, actor: &Actor, goal: &str, review: &str, expected_target: &str, checked: &[String]) -> Result<Delivery, DeliveryError>`.

- [ ] Add `panel_accept_delivery_binds_checks_to_review`, `panel_accept_delivery_reconciles_interruption`, browser `acceptAndDeliverOnce`: every manual row must be ticked; stale tree or target, missing row, open Decision, dirty target or unknown result must not claim success. Verify recipient tree after removing only the receipt and verify reviewer, checked rows and measured evidence on readback. Commit `test: pin one-step acceptance to the exact review`.
- [ ] Run `t -p intcad-project --features test-support panel_accept_delivery`, `t -p solidcraft --bin intcad panel_accept_delivery` and `b check-panel.mjs`; show current human delivery does not record those checkboxes and the two-step UI cannot meet the acceptance.
- [ ] Show model left, app results and manual checks right; explain the main design will update (name the actual alternate destination if redirected). Under the existing writer lock, validate the current review and the exact required check set, remeasure, and record reviewer, review, checked rows and verdicts in the existing delivery event's `extra`. Manual acceptance is an explicit tree-bound human waiver for the checked rows; a miss or unsupported automatic check needs a separately reviewed waiver. Keep parents, journal, exact receipt verification and reload; verified publication records completion and delivery together. Retain “Accept now, deliver later” with the same review discipline and no delivery claim. “Not yet” records a reason and hands it to the bound assistant; if no session starts, render Stopped.
- [ ] Repeat filters and bundle check; verify exact recovery/readback before enabling Retry.
- [ ] Commit `feat: accept and deliver an exact goal version in one action`.

### Task 8: Explain delivery and verify undo

**Files:** Modify `crates/project/src/work_items/{panel,panel_goal,panel_history_snapshot,panel_history_change}.rs`, `crates/ui-egui/src/{tickets.rs,tickets/goal.rs,tickets/snapshot.rs}`, `packages/assistant-web/src/{host.ts,tickets/WorkItemsGoalFlow.tsx,tickets/WorkItemsDeliveryChangeView.tsx,tickets/WorkItemsHistoryView.tsx,tickets/WorkItemsSnapshotView.tsx}`, `assets/locales/pending/{work-items-history,work-items-snapshot,work-items-goal}.json`. Test `goal_tests.rs`, `work_items_read_tests.rs`, browser `check-panel.mjs`.

**Interfaces:** Consume `read_closure_evidence(root: &Path, item: &str, tip: &str)`, `ClosureEvidenceStatus`, `read_goal_history`, `HistoryReceipt`, `DeliverySnapshotActivity`, `ticket_work_items_snapshot_open`, `ticket_work_items_delivery_change_preview`, `ticket_work_items_delivery_change_confirm` and Task 6 review shell. Extend the delivered result projection for Task 3 with matched evidence and actual undo state.

- [ ] Add `panel_delivery_result_reads_evidence_and_undoes` and browser `deliveryWhyAndUndo`; cover measured/waived/unchecked, legacy/malformed/stale evidence, unsafe/stale undo, and reopened verified undo. Commit `test: pin delivery readback and undo`.
- [ ] Run `t -p solidcraft --bin intcad panel_delivery_result` and `b check-panel.mjs`; expect missing evidence or technical version descriptions.
- [ ] Read evidence at the delivered version, joining only the matching receipt and evidence, with attribution and time from bounded history of the exact records. Project human activity descriptions, not raw subjects containing refs/IDs. Report missing evidence as unavailable and preserve legacy readback; do not remeasure to explain old results. Put “View delivered model” and “Undo this delivery” beside the result and reuse the pinned undo worker in the main-area shell. Only verified undo projects “Delivery undone” and “Let assistant continue”.
- [ ] Repeat filters, `t -p solidcraft --bin intcad tickets_delivery_and_undo` and bundle check.
- [ ] Commit `feat: explain delivered results and review undo in the window`.

### Task 9: Preserve manual workflows under the goal menu

**Files:** Modify `crates/project/src/work_items/{panel_compare,store,policy}.rs`, `crates/ui-egui/src/{tickets.rs,tickets/contribution.rs,tickets/work_items_inbox.rs,tickets/work_items_record.rs,work_items_session/dispatch.rs}`, `packages/assistant-web/src/{host.ts,tickets/WorkItemsView.tsx,tickets/WorkItemsGoalFlow.tsx,tickets/WorkItemsComparisonView.tsx,tickets/WorkItemsDeliveryChangeView.tsx}`, `assets/locales/pending/{work-items-history,work-items-contribution,work-items-goal,work-items-record}.json`. Test `goal_tests.rs`, `work_items_contribution_tests.rs`, `work_items_read_tests.rs`, browser `check-panel.mjs`, `check-contribution.mjs`, `check-legacy-panel.mjs`.

**Interfaces:** Consume `ticket_work_items_compare`, `ticket_work_items_delivery_open`, `ticket_work_items_third_open`, `ticket_work_items_contribution_plan`, `ticket_work_items_recovery_restore`, and Task 6 review shell. Add native-only `ticket_work_items_cancel_goal` (context, goal, seen, request), recording an attributed `goal_cancelled` event.

- [ ] Add `panel_cancel_and_undo_remain_distinct` and browser `manualActionsRemainAvailable`; include retained third-result edit and changed current file during restore. Commit `test: pin manual goal actions and cancellation`.
- [ ] Run `t -p solidcraft --bin intcad panel_cancel` and `b check-panel.mjs check-contribution.mjs check-legacy-panel.mjs`; expect the old manual layout and absent cancellation.
- [ ] Reuse pinned restore, compare, delivery, third-result and recovery workers in the main-area shell. Keep description, add/edit requirement, own copy, integration, history, file restore, redirect and cancel under the menu. Cancel is a person event, distinct from stopping and undo; prevent further admissions for the cancelled goal and reconcile admitted work before reporting cancellation. Keep older read-only views and guard checks.
- [ ] Repeat filters, `t -p solidcraft --bin intcad work_items_contribution_tests` and bundle check; verify all manual IPC still uses native guards.
- [ ] Commit `feat: place manual work and cancellation under the goal menu`.

### Task 10: Verify text and keyboard behavior across the panel

**Files:** Modify `packages/assistant-web/src/{assistant.css,host.ts,App.tsx}`, `packages/assistant-web/src/tickets/{WorkItemsView,WorkItemsGoalFlow,WorkItemsReview,WorkItemsRequestCard,ErrorNotice,parts}.tsx`, `crates/ui-egui/src/{tickets,new_project_baseline}.rs`, relevant Work Items overlays named above. Test `crates/ui-egui/tests/web_text_order.rs`, `goal_tests.rs`, browser `check-panel.mjs`.

**Interfaces:** Consume all six audited fixture flows, §5 banned terms, audit A01–A60/B4 and TSV, and `{ type: 'copy', text }`. Preserve the native message payloads; inspect rendered and accessible UI separately.

- [ ] Add browser `noTechnicalTextOutsideDisclosure`, `oneVisiblePrimaryAt1024x720`, `goalJourneyByWheelTabEnter`. With EN/ZH and hostile diagnostic fixture values, scan visible text, title and accessibility labels. Check actionable keyboard order, focus return, non-color verdicts and bottom-right alignment while wheel-scrolling the long review. Commit `test: pin readable accessible Work Items reviews`.
- [ ] Run `b check-panel.mjs` with behavioral RED against the existing layout/copy; update `the_work_items_page_gets_its_words_in_reading_order` and `tickets_page_strings_cover_every_key_the_page_declares_in_english_and_chinese` to cover new keys.
- [ ] Finish the #162 sweep across both surfaces, all manual and unavailable paths and native dialogs. Keep columns side by side when readable; stack at narrow width inside the scrolling body with fixed footer outside it. Allow access to diagnostics using keyboard, keep the main action in range and use existing locale formatting for units/dates. Leave user-authored quotations intact; exclude them explicitly from the application-copy audit.
- [ ] Rebuild/check and run `b`, `t -p solidcraft-ui-egui --test web_text_order`, `t -p solidcraft --bin intcad tickets_page_strings`, and `t -p solidcraft --bin intcad tickets_work_items_words`; expect all six browser fixtures green.
- [ ] Commit `fix: keep Work Items text clear and review actions reachable`.

### Task 11: Admit writes only through a usable human panel

**Files:** Modify `crates/ui-egui/src/{tickets.rs,tickets/work_items_inbox.rs,control.rs,agent_chat/host_bridge.rs}`, `apps/solidcraft/src/control_server.rs`. Test `apps/solidcraft/src/assistant_web/{goal_tests,work_items_record_tests}.rs` and `crates/mcp/tests/ticket_write_hold.rs`.

**Interfaces:** Use the Plan 2 readiness contract and both tool transports; `held_ticket_write` stays for generic routes and `part_tickets` stays false by default.

- [ ] Add `panel_readiness_requires_real_human_controls`: through both native bridges, prove a signed-in opted-in window with usable controls can respond, but no page, stale generation, sign-out, disabled preference, generic execute/batch and headless cannot admit writes. Exercise pending confirmation, choice and recovery with real handlers rather than the Plan 2 ready stub. Commit `test: pin readiness to the real human entry`.
- [ ] Run `t -p solidcraft --bin intcad panel_readiness` and `t -p solidcraft-mcp --test ticket_write_hold`; observe the missing production handoff before wiring.
- [ ] After prior independent review of the actual human controls, wire native readiness into admission for new writes; keep admitted work tied to its original lease and reconcile if the panel closes. Do not equate a loaded bundle or Assistant transcript with human readiness.
- [ ] Run `b`, bundle `--check`, `t -p intcad-project`, `t -p intcad-project --features test-support`, `t -p solidcraft-ui-egui --test window_work --test locale_ids --test web_text_order`, `t -p solidcraft --bin intcad panel_`, `t -p solidcraft --bin intcad window_work`, `t -p solidcraft-mcp`, `t -p solidcraft`, and `git diff --check`. Compare desktop failures by name to the Plan 2 handoff and record ignored tests.
- [ ] With `args=(--manifest-path desktop/Cargo.toml --locked --offline)`, run `cargo check "${args[@]}" -p solidcraft -p solidcraft-cli`, `cargo check "${args[@]}" -p solidcraft-ui-egui --target wasm32-unknown-unknown`, and `cargo clippy "${args[@]}" -p intcad-project --tests -- -D warnings`; retain any additional Plan 2 recorded gates.
- [ ] Commit `feat: gate window task writes on usable Work Items controls`. Request independent whole-branch review. Hand Plan 4 the exact tested revision, browser matrix, known limitations and fixture paths; no real-window or release claim.

## Panel design §8 acceptance handoff

| §8 | Task | Automated evidence |
| --- | --- | --- |
| 1. Give the assistant a goal with two requirements | 4 | `panel_delegate_records_two_requirements_before_chat`, `newGoalHasNoKindPicker` |
| 2. Confirm only some proposed requirements | 5 | `panel_partial_confirmation_and_stale_card`, `partialConfirmationUpdatesBothSurfaces` |
| 3. Find a decision in either surface, choose, resume | 6 | `panel_decision_returns_to_goal_and_resumes_once`, `decisionFromEitherSurface` |
| 4. Explain delivery and undo it | 7–8 | `acceptAndDeliverOnce`, `panel_delivery_result_reads_evidence_and_undoes`, `deliveryWhyAndUndo` |
| 5. Identify save failure, whether the file survived, and recover | 1 | `panel_save_failure_explains_and_recovers`, `saveFailureOffersOneAction` |
| 6. No technical text outside details | 1, 8–10 | `noTechnicalTextOutsideDisclosure` |
| 7. Find one primary action; bottom-right in review | 3, 6, 10 | `goalHomeAndFlow`, `oneVisiblePrimaryAt1024x720` |
| 8. Wheel, Tab and Enter; text verdicts | 10 | `goalJourneyByWheelTabEnter` |

## Decisions needed from the product owner

- Approved with the plan on 2026-12-12 as the working direction; the final strings are still shown to the product owner in the Plan 4 auditor pack. Final EN/ZH wording (§9), especially the difference between file saved, version recorded, obtained a human exception, and app-measured pass. Recommend “Saved, but this version wasn't recorded” only on confirmed disk success, “We couldn't verify what changed” on unknown outcomes, and explicit “Accepted by [name]” next to the affected check. The other §9 choices are specified in the tasks.

## Assumptions about Plan 2 tasks 3–8

- Task 3: the reviewed #145 typed `PageError`/`Situation`/`RefusalReason`, bounded `Git::operation`, expected-old updates, recovery outcomes and publication lifecycle survive integration. Reconcile against the recorded foundation revision, not text inferred from worker logs.
- Task 4: `save_job::start_for_work(&mut SolveApp, WorkLease) -> Result<(), BindError>` carries the original actor through recording and distinguishes file save from record, even with chat hidden.
- Task 5: `tickets/work_items_inbox.rs` provides `InboxSnapshot { generation, goals, requests }`, `GoalProgress` (goal, session, current ticket, outcome, actor/time), `HumanRequest` (identity, revision, goal, kind, reviewed evidence), and native `apply_human(&mut SolveApp, HumanResponse) -> Result<(), ResponseError>` for confirm, choose, set-target and open-item. The page serialization, edited confirmation and other Plan 3 actions are specified here; align them with the reviewed native types.
- Task 6: `work_items_session::dispatch::start(&mut SolveApp, WorkLease, WorkAction) -> Result<(), WorkFailure>` provides typed refusal/request IDs, reviewed candidate and target handling, inherited phase destination, copy rebind and hidden completion with guarded reload. It does not supply the one-click human acceptance operation or read-only viewport.
- Task 7: `work_items_tools::classify(&str) -> Option<WorkEffect>` exposes reads `list`, `inspect`, `history`, `gate`, `open_decisions`; writes `create`, `comment`, `edit`, `link_requirement`, `open_decision`, `check`, `integrate`, `integrate_publish`, `integrate_cancel`, `close_goal`, `deliver_goal`; dedicated `save` and `start_contribution`. It shares native admission across built-in Assistant and attached MCP, keeps generic holds, and checks readiness before admitting; reconcile the readiness predicate's final signature at handoff.
- Task 8: `window_work_end_to_end` supplies the verified headless journey and absent-human-controls case on both transports; carry its inbox, response and readiness assertions forward. If the reviewed handoff lacks any of these interfaces, reconcile this plan before implementation.

## Controller notes after approval (user decision 2026-12-12)

- **Tickets entry is shown by default.** This supersedes "`part_tickets` stays
  default-off through Plan 4 acceptance" in the global constraints: a fresh profile
  shows the right-rail entry (the panel is not opened; an explicit saved choice,
  including off, is kept). The new panel is therefore what a new person sees first;
  its empty, signed-out and no-project states are first-run states and get tests as
  such. Unchanged: production writes through the window route open only after the human
  handling entry works and is independently reviewed; generic Assistant/MCP holds stay;
  signed-out windows are read-only.

## Controller note added 2026-12-13 from the final review of the foundation (acceptance only; no change of scope)

The foundation (#145) merges with a printed allow-list of about 45 current-panel labels
that still carry technical vocabulary (`DEFERRED_KEYS` in
`desktop/crates/ui-egui/tests/locale_ids.rs`: the goal, history, change and "open copy"
views — references, tips, commits, "Detached … read-only", "Committed blob"), and with
raw review reasons shown in the goal review (`WorkItemsGoalView.tsx`, reasons from
`panel_goal.rs`) and full references and ids in the definition result
(`WorkItemsView.tsx`). The final reviewer rated these P2 against the floor "no Git terms
and no raw errors in what the person reads"; they were left for this plan because the new
panel replaces those views.

Acceptance for this plan therefore includes: `DEFERRED_KEYS` is empty (or the constant is
gone) and the vocabulary scan passes by rule over every key the panel can show; no raw
reason or identifier is rendered outside Technical details in any view the new panel
keeps; one composed next step per state when several blockers apply at once (signed out,
another write running, an unverified result, a change waiting for sign-in) on the main,
history and comparison views.

## Product owner decisions 2026-12-13 (simplification; these change scope and supersede the task text)

Standing instruction: keep the engineering simple; propose obviously simpler
implementations instead of building around a requirement.

- **S1 (approved) — in-app Assistant only.** Task 11 "through both native bridges" becomes
  the in-app route only; external MCP stays held and is tested as a refusal.
- **S2 (approved) — no migration of old-format goals (Task 2).** Do not build
  `migrate_embedded_requirement`, its IPC, or the repeat / collision / interruption cases.
  An old-format goal (embedded requirement, or no recorded destination) stays readable and
  is shown **read-only** with one plain sentence and one action: it was made with an
  earlier version — create a new goal (prefilled with its title and description if that
  is cheap). No inferred approval or destination (Review Focus 4 still holds: facts stay
  visible). Keep `panel_legacy_repairs_are_human_only`-style protection trivially: there is
  no repair.
- **S3 (REJECTED — keep the function).** The read-only, rotatable preview of an option
  (Task 6) stays, with Review Focus 5. **Form decided by the owner on 2026-12-13 after the
  Task 6 review: "A+"** — the preview lives inside the review page on the detached
  read-only scene with live drag rotation, wheel zoom, pan and Reset view; rendering in the
  main 3D view is deferred (issue filed). No "open this option as my own copy" entry: a
  person who wants something else chooses "None of these" / "Later" and tells the assistant
  why.
- **S4 (approved) — no "cancel goal" this cycle (Task 9).** No `goal_cancelled` event, no
  `ticket_work_items_cancel_goal`, no admission block or reconciliation for it, no
  "已取消" state; the menu has no pause/cancel entry. A person stops the assistant; the
  goal shows "stopped" with "Let the assistant continue" (panel design §6a otherwise
  unchanged). Issue filed for later.
- **S5 (WITHDRAWN by the product owner 2026-12-13 — keep the plan).** The manual pages
  go into the main-area review shell as Task 9 says (minus cancel, S4).

## Carried in from the Plan 2 whole-branch review (2026-12-13; fix in the named task)

- **Task 5:** partial confirmation can leave a goal without the confirmed definition while
  its Confirm request disappears (`tickets/work_items_inbox.rs:487`); the panel needs a
  derived retry using `carry_requirement` (`link_requirement` refuses an existing link,
  `store.rs:2087`).
- **Task 9:** a conflicted integration started by the assistant leaves a durable checkpoint
  whose handle lives only in the active lease (`work_items_session/dispatch.rs:984`);
  reconcile it through the native comparison lifecycle so a goal switch or restart can
  resume or cancel it.
- **Tasks 3 / 7:** keep `Uncovered` separate from unreadable evidence; give the panel one
  readiness predicate; distinguish "checks passed" from "eligible for Assistant closure"
  (`satisfied` alone omits the confirmed-requirement minimum; `work_items_inbox.rs:87`).
- **Task 11:** replace the test-only `ready()` with live native panel readiness, wire the
  in-app bridge's `work_ready: false` to the same authority, bind the human-selected goal
  (`dispatch.rs:342–356`; `agent_chat/host_bridge.rs:371–386,558–568`;
  `work_items_session.rs:547–550`). Enablement requires
  `work-items-agent-first/enablement-checklist.md` to have no unchecked item (two are open
  from the Plan 2 closing confirmation: writer recheck before delivery's object creation and
  before generic writes' preflight; A's result after an authority change stays scoped to A
  and account teardown ends the chat turn). In-app route
  only; standalone MCP stays held; per-call approval stays mandatory.
