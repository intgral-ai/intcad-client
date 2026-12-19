# Agent-first Work Items — Plan 2: window-bound assistant route Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let one assistant advance a goal in a signed-in IntCAD window, saving attributed versions and stopping for the person's decisions.

**Architecture:** The existing window owner admits an operation, supplies its project, copy, actor and goal, and reconciles the result. Workers use the project layer for persistence and measurement. Built-in and external tools share one typed route, separate from generic engine execution; the page receives the same outstanding requests as chat.

**Tech Stack:** Rust, serde, egui, existing MCP and Assistant bridges, Git CLI ≥2.26, desktop Engine pin.

**Spec:** `2026-12-11-agent-first-work-items-design.md` §§3–8; `../work-items-panel-design/2026-12-12-work-items-panel-design.md` §§4–8; `intcad-doc` PR #69 at `4f87e62`. Read `code-map.md` §§3–6 as historical navigation only.

## Global Constraints

- Start from reviewed `feat/work-items-agent-first` at `e2515a8` in `intcad-client-work-items-t2fix`. Paths below are relative to `desktop/`. Do not edit the actions worktree. No automatic mainline merge or release.
- Tasks 1–2 can run on Plan 1 alone. Before task 3 integrate the reviewed #145 foundation into this feature branch. Do not duplicate the journal, budgets, recording state or publication workers.
- No unattended queue, parallel agents per window, remote publishing, additional geometry checks or automatic acceptance of unsupported models. Keep Tickets off by default.
- The signed-in host identifies the person and agent. Human-only: confirm, choose, weaken/remove requirements, redirect, undo, recover. Preserve app approval prompts, operation accounting and cancellation semantics. Approval to run a tool is never a human waiver.
- Git scans off the UI thread: 60 s / 2048 commands; final exact probe 1 s / 1. At 200 ms/spawn, budget normal operations to ≤250 spawns. Handle typed limits without partial success.
- No direct writes to `.intcad/` by app file tools. Use app-owned operations only. No new dependencies, wire version or billing capability without review. Keep legacy data readable; an old reader must reject an unsupported alternative rather than silently misread it.
- Use `bash`, `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4` at checkout root. Define `t() { cargo test --manifest-path desktop/Cargo.toml --locked --offline "$@"; }`. No native `--target`.
- For **every** task commit only tests first (`git commit -m 'test: <case>' -- <test paths>`), run the command specified, then implement and commit the scoped fix. Log each run under `.dev/work-items-agent-first/evidence/p2-<task>-<phase>.log` in the parent workspace: full tested SHA first, real `EXIT=<n>` last. Distinguish missing API compilation from behavioral failures. Independently review each task and the final branch.

## Review Focus

1. A person switches account, goal or copy while an approval is on screen. The queued write must not follow the selection.
2. The target moves after a person selects an option. Never transfer the waiver to a different result.
3. The user closes chat during a save. Preserve and reconcile admitted work, never attribute it to the next person.
4. A slow history, unreadable decision or legacy requirement is not a green light.
5. An assistant asks a person a question before the person has any way to answer. Do not enable the route in that state.

---

## File ownership and test cycle

`crates/project` owns command semantics, evidence and attribution. `crates/ui-egui` owns session lifetime, approval, saves, live design protection and results. `crates/mcp` owns the shared tool schema. `apps/solidcraft` owns the native connection and end-to-end host fixtures. Keep platform-independent projections separate from native workers. Use existing module declarations beside the new files named below.

### Task 1: Pin the command contract before exposing it

**Files:** Modify `crates/project/src/command/work_items.rs`, `crates/project/src/work_items/{gate,kinds,store,panel_goal,deliver,check,integrate}.rs`. Test `crates/project/tests/{work_items_commands,work_items_closure,work_items_gate}.rs`.

**Interfaces:** Consume `work_item.open_decision`, `choose_decision`, `gate`, `close_goal {goal, review}`, `deliver_goal {goal, review, expectedTarget}`. Produce `GateReport::blocking_reasons(&self) -> Vec<String>` and a command report with named requirements, separate `notes`, `blockers`, `current` and `satisfied`. `Verified` describes record integrity, not a new measurement.

- [ ] Add `window_contract_waiver_round_trip` using the existing command fixture, not direct store calls. Assert `assert!(!before["satisfied"].as_bool().unwrap());` then open with `alternatives[].review`, choose as a person, close and deliver. Repeat with a changed target: `assert_eq!(stale["current"], false);` and refuse delivery. Verify no-requirement human closure has an informational note, not a blocker on the completed record.
- [ ] Run `t -p intcad-project --features test-support window_contract` and capture the missing distinction.
- [ ] Use the current review pins and typed verdicts. Align malformed-decision reporting with the gate. For agent proposals require the reviewed alternative for waivers; preserve historical raw alternatives for reading. Test old-schema handling of `review` and retain v1 only with explicit refusal by incompatible readers.
- [ ] Before the corresponding fixes, commit and run `window_contract_provenance` for incomplete local measurement inputs, moved task during delivery, duplicate top-level kind/links, replayed event attribution and protected project metadata including non-regular entries. Preserve valid task integration. Report original proposer identity and never credit a duplicate event to its caller.
- [ ] Rerun the filter and `t -p intcad-project --features test-support`; expect zero failures.
- [ ] Commit `fix: make window evidence and actor reports authoritative`.

### Task 2: Bind one conversation to one window

**Files:** Create `crates/ui-egui/src/work_items_session.rs`, modify `crates/ui-egui/src/{lib,control,agent_chat/host_bridge}.rs`. Test `apps/solidcraft/src/assistant_web/work_items_record_tests.rs` and session unit tests.

**Interfaces:** `WindowWork::bind(&mut self, context: WindowContext, goal: String) -> Result<Binding, BindError>`, `WindowWork::admit(&self, binding: &Binding, live: &WindowContext) -> Result<WorkLease, BindError>`. Private host-built `WindowContext` contains window generation, project root, active copy, account and originating agent. `Binding` adds goal and session generation. `WorkLease` freezes actor and paths.

- [ ] Add `window_work_one_session` and `window_work_changed_before_approval`. Assert `assert!(second.is_err()); assert!(old_admission.is_err());` for account, project, copy and goal changes, including sign-out and restart. History previews do not rebind.
- [ ] Run `t -p solidcraft-ui-egui window_work` and `t -p solidcraft --bin intcad window_work`; verify the new cases are selected.
- [ ] Keep binding state on `SolveApp`, never on a page or in tool parameters. Invalidate waiting requests on context changes, keep admitted work tied to its original lease. Only app-confirmed copy creation can rebind an active conversation.
- [ ] Repeat both filters, including second window independence. Expect PASS.
- [ ] Commit `feat: bind an assistant conversation to the active goal and editing copy`.

### Task 3: Integrate the foundation and bound reads

**Files:** `crates/project/src/work_items/{action,git,store,gate,contribution,panel,panel_definition,panel_history_change,panel_history_snapshot,panel_goal,deliver}.rs`, `crates/project/tests/{work_items_gate,work_items_closure}.rs`.

**Interfaces:** Preserve `Git::operation`, bounded reads, expected-old updates, `RecordedNeedsRecovery`, typed page errors and actor trailers. Use the integrated test-support spawn counter only.

- [ ] Record the exact reviewed #145 SHA. Integrate that revision with both histories retained, resolve against `plan-1-final-findings.md`, and run both branches' existing tests before changing budgets. No integration against a moving WIP checkout.
- [ ] Add `window_budget_12_and_50` for gate, close, delivery, inspect, open decisions and confirmation across linked goals. Assert `assert!(spawns <= 250);` on ordinary fixtures and typed refusal on deliberately over-limit history, never a partial list reported as complete.
- [ ] Run `t -p intcad-project --features test-support window_budget`; capture actual counts, not stopwatch estimates.
- [ ] Batch object reads and reuse immutable facts within an operation only. Clear facts under the writer lock. Preserve line-ending handling and verify journal, installed files and exact destination before success.
- [ ] Repeat the budget tests and project suite, inspect counts at simulated 200 ms per spawn.
- [ ] Commit `perf: bound assistant project reads and preserve publication checks`.

### Task 4: Record assistant saves with their original actor

**Files:** Modify `crates/ui-egui/src/{control,save_job}.rs`, `crates/project/src/work_items/action.rs`, `apps/solidcraft/src/assistant_web/work_items_record_tests.rs`.

**Interfaces:** `save_job::start_for_work(app: &mut SolveApp, lease: WorkLease) -> Result<(), BindError>` consumes the lease. Carry `Actor` on the save capture and `RecordTask`; build the attributed record message before calling `record_saved`. Preserve Ctrl+S behavior.

- [ ] Test `window_work_save_is_recorded`, `window_work_save_after_chat_close`, `window_work_saved_not_recorded`. Assert `assert_eq!(recorded_actor, admitted_actor);` and no completion claim on disk-only success, concurrent edit or worker loss.
- [ ] Run `t -p solidcraft --bin intcad window_work_save`; demonstrate that the existing control save bypasses the recording worker.
- [ ] Route the bound active-design save through `save_job::start` and `after_save`. No arbitrary Save As destination. Refuse external edits to project records and protected metadata destinations in the common app file-write path. Do not let another account retry an old capture. Settle the operation once after the worker result, even with chat hidden.
- [ ] Repeat the filter and existing `record_` tests. Verify the actual design blob, attribution and recovery state.
- [ ] Commit `fix: record assistant saves through the native save worker`.

### Task 5: Provide a shared human response and progress contract

**Files:** Create `crates/ui-egui/src/tickets/work_items_inbox.rs`, modify `crates/ui-egui/src/{tickets,tickets/goal,work_items_session}.rs`. Test `apps/solidcraft/src/assistant_web/{goal_tests,work_items_record_tests}.rs`.

**Interfaces:** `InboxSnapshot { generation: u64, goals: Vec<GoalProgress>, requests: Vec<HumanRequest> }`; `GoalProgress` carries goal, active session, current ticket, recorded outcome and actor/time. `HumanRequest` carries stable item identity, expected revision, goal, kind and reviewed evidence. `apply_human(app: &mut SolveApp, request: HumanResponse) -> Result<(), ResponseError>` is native person-only.

- [ ] Test `window_work_inbox_shared_revision` and `window_work_requires_human`. Assert `assert_eq!(chat.requests, sidebar.requests);` then resolve once and reject the stale second action. Include partial confirmation, person choice, target change and sign-out.
- [ ] Run `t -p solidcraft --bin intcad window_work_inbox` and `t -p solidcraft --bin intcad window_work_requires_human`; expect missing shared state.
- [ ] Derive requests from current project records and live session. Expose confirm, choose, set-target and open-item actions to the trusted panel only. Keep all measurements, waivers and outstanding questions separate. Schedule reads off-thread; attach a generation to results. No second persisted status.
- [ ] Repeat both filters; ensure an assistant cannot invoke human responses and completed requests disappear on both surfaces.
- [ ] Commit `feat: project one goal inbox for the sidebar and assistant`.

### Task 6: Run project actions in the bound window

**Files:** Create `crates/ui-egui/src/work_items_session/dispatch.rs`; modify `crates/ui-egui/src/{control,agent_chat/gate,tickets/contribution,tickets/goal}.rs`, `crates/project/src/command/work_items.rs`. Test `apps/solidcraft/src/assistant_web/work_items_contribution_tests.rs` and `goal_tests.rs`.

**Interfaces:** `dispatch::start(app: &mut SolveApp, lease: WorkLease, action: WorkAction) -> Result<(), WorkFailure>`. Define `WorkAction` as one typed variant per task 7 operation. `WorkFailure` has a typed reason and outstanding request IDs. Retain native `Delivery.checked_out` and `paths` for guarded reload; do not send filesystem paths to chat.

- [ ] Test `window_work_contribution_rebind`, `window_work_delivery_reconciles`, `window_work_stops_for_decision`. Assert `assert_eq!(active_copy, created_copy);` and that a miss yields a Decision, not delivery. Confirm a dirty target or stale review refuses without losing edits.
- [ ] Run `t -p solidcraft --bin intcad window_work`; verify the above tests fail before wiring.
- [ ] Derive the host and project from the lease. Use the existing contribution plan and `start_contribution`, then bind only after successful open. Derive integration source and destination from the goal and task relationship. Phase goals inherit the enclosing goal's recorded destination from the host, never a tool field. Allow only the current review for close/deliver. Run through native admission, worker and hidden-result reconciliation; cancellation before admission has no effect, after admission does not interrupt publication.
- [ ] Repeat the filter. Verify exact destination and recorded evidence after reopening, and no stale-session update to a different window.
- [ ] Commit `feat: advance a bound goal through native project workers`.

### Task 7: Share an exact tool list without opening generic writes

**Files:** Create `crates/mcp/src/work_items_tools.rs`; modify `crates/mcp/src/{lib,tools,backend,server,document_guard}.rs`, `crates/ui-egui/src/{agent_chat/host_bridge,agent_chat/gate,control}.rs`, `apps/solidcraft/src/control_server.rs`. Test `crates/mcp/tests/ticket_write_hold.rs` and native control tests.

**Interfaces:** `work_items_tools::classify(name: &str) -> Option<WorkEffect>` returns `Read`, `ProjectWrite`, `Save` or `StartCopy`. Only these `work_item.` suffixes are offered: reads `list`, `inspect`, `history`, `gate`, `open_decisions`; writes `create`, `comment`, `edit`, `link_requirement`, `open_decision`, `check`, `integrate`, `integrate_publish`, `integrate_cancel`, `close_goal`, `deliver_goal`; dedicated `save` and `start_contribution` use tasks 4 and 6. Envelope measurement occurs inside the app gate. Decision creation uses `open_decision`, not generic choice fields.

- [ ] Add `window_work_tool_matrix` with every offered method, existing held methods, unknown operation, batch, headless, direct-control and signed-out cases. Assert `assert_eq!(generic_write_count, 0);` and that both supported clients receive the same typed outcomes.
- [ ] Run `t -p solidcraft-mcp --test ticket_write_hold` and `t -p solidcraft-ui-egui window_work`; retain existing negative cases.
- [ ] Route only the dedicated typed calls from a window-approved session. External MCP requires explicit window attachment and native identity; a plain control connection, client-supplied name or billing context is insufficient. Never accept caller-selected project, account, copy, source ref or destination. Preserve tool approval prompts and billing exactly once. Reject generic execute/batch writes, raw commits, manual recovery, migration, undo, direct delivery and human choices. Keep `held_ticket_write` effective on generic routes.
- [ ] Repeat both suites with the real route disabled and a test-only ready window. Confirm no assistant writes when the person cannot act on requests. Do not enable production dispatch until Plan 3 supplies the actual controls and independent review passes.
- [ ] Commit `feat: share bounded Work Items tools across signed-in window bridges`.

### Task 8: Verify the session journey and hand off to Plan 3

**Files:** Extend `apps/solidcraft/src/assistant_web/{work_items_record_tests,work_items_contribution_tests,goal_tests}.rs`, `crates/mcp/tests/ticket_write_hold.rs`. Record results in the local SDD ledger.

**Interfaces:** Use tasks 1–7 through the real admission and completion handlers. One test fixture represents a ready panel; it is not a product or real-window pass.

- [ ] Add `window_work_end_to_end` with both transports and the seven approved agent cases, including pending extractions, refusal of protected changes, a human waiver, a changed tree and failure to record. Assert `assert_eq!(delivered_tree, reviewed_tree);` after removing only the receipt. Include restart after a pending Decision, absent human controls and a repeated request ID.
- [ ] Run `t -p solidcraft --bin intcad window_work_end_to_end`. If already green, record as integration verification, never manufacture a RED result.
- [ ] Close any uncovered adapter gaps with separate failing behavioral tests. Preserve all human approval and measurement checks.
- [ ] Run `t -p intcad-project`, `t -p intcad-project --features test-support`, `t -p solidcraft-mcp`, `t -p solidcraft --bin intcad window_work`, `t -p solidcraft`, desktop/CLI and wasm checks, clippy `-D warnings`, and `git diff --check`. Compare the three known desktop failures by name. Record which tests were ignored.
- [ ] Commit `test: verify signed-in goal handoff through both window routes`. Request independent final review of the entire branch. Carry the tested inbox, human response and readiness contract into Plan 3. Plan 4 owns real Windows and Linux results and the independent UX decision.

## Controller notes after approval (interface alignment only; no change of scope, behaviour or safety floor)

Added 2026-12-12 from the v0.1.4 preparation team's handoff
(`docs-014-readiness/.superpowers/sdd/2026-12-12-preparation-plan/handoff-work-items.md`)
and the foundation rehearsal. They bind the tasks named.

- **Task 3.** The foundation test
  `goal_review_budget_covers_windows_command_startup_and_reports_history`
  (`crates/project/src/work_items/panel_goal.rs`, from foundation `4188876`) builds a
  `panel_goal::Request` without the agent branch's `trailers` field (`326c21a`); the
  merged library tests do not compile until it gets
  `trailers: Actor::human("alice").unwrap().trailers()` (the rehearsal already does
  this). Acceptance: `cargo test --locked -p intcad-project --features test-support --lib`
  and the default-feature `cargo test --locked -p intcad-project` both compile and pass.
  `desktop/SOURCES.tsv` is merged as the union of rows with every working hash
  recomputed from the merged bytes (`resolve-sources-conflict.py`); a `verbatim` row
  whose file changed becomes `derived`; no row is added that neither parent has.
  Acceptance: inventory audit `stale=0 verbatim_changed=0`,
  `tests/test_product_attribution.py`, `.github/scripts` contract tests,
  `verify_vendor_notices.py --check`.
- **Tasks 6–7 (the desktop route that runs `intcad_project::command::execute`, #154).**
  Today no desktop code calls it: the window's `engine.execute`/`command` route
  (`crates/ui-egui/src/control.rs`) reaches only the Engine registry. If draft PR #176's
  command guard (`crates/ui-egui/src/execution_guard.rs`, `check_application`/`admit`;
  an Assistant chat-turn write to tickets, goals or Work Items is `AUTH_REQUIRED`
  unless someone is signed in — rule approved by the user on 2026-12-12) has landed on
  the foundation by then, the new route goes through it and never around it. Either
  way the route must: (1) refuse a signed-out assistant write with the project's item
  files and refs byte-identical afterwards, and write when signed in — an end-to-end
  host test, not a guard-decision test; (2) classify every command it exposes as read
  or write from the command's own definition (prefer a read-only marker on
  `CommandSpec` over a hand-kept list such as `RECORD_READS`); an unclassified
  `ticket.*`, `goal.*` or `work_item.*` id is a write; `work_item.gate` and
  `work_item.open_decisions` are reads; `work_item.fetch` is a write (it moves refs);
  (3) keep the MCP hold list (`crates/mcp/src/document_guard.rs`) in step with the
  commands that exist, including wrappers.
- **Global constraint "Keep Tickets off by default" is superseded** (user decision
  2026-12-12): the Tickets entry is shown by default on a fresh profile (entry only; the
  panel is not opened; an explicit saved choice, including off, is kept). Everything
  else in that constraint line stands. Consequence for tasks 6–8 and plans 3–4: fixtures
  and acceptance start from "entry visible, signed out → panel read-only, assistant
  writes refused, project files unchanged"; a test that relied on the entry being
  hidden by default must set the preference explicitly.
- **Tasks 6–7, from the security review of the Assistant sign-in guard (2026-12-12).**
  (a) Reads offered to an assistant must not be able to start a transport: on Git
  versions that ignore `GIT_NO_LAZY_FETCH`, `work_item.list/inspect/history/init_preview`
  in a partial clone can lazy-fetch (Client #179). Close #179 before the route offers
  them, or refuse those reads in a partial clone. (b) The project executor the route
  adds must itself require the window authority (the lease from task 2); the desktop's
  generic command door holds every record write regardless of origin and must keep
  doing so. (c) A refused or cancelled admitted operation is released through the
  durable release intent bound to its original account — the route reuses that, never a
  release under whoever is signed in at the time.

### Added 2026-12-13 from the updated handoff and its attachments (Task 3 only; interface alignment)

Attachments: `docs-014-readiness/.superpowers/sdd/2026-12-12-preparation-plan/handoff-attachments/`.
A read-only comparison against the foundation main line (`7f6bb71`) and the rehearsal
(`rehearsal/p2t3-foundation`, `709f3df`) found nothing missing on the foundation; the
items below are work for the Assistant-branch merge.

- **Merge direction.** The rehearsal merged with the Assistant branch as the first
  parent (`37e1bbfc`: parents `f405cce` then the foundation; base `db460fd`) and has no
  duplicated tests. The other team merged the other way onto a snapshot that did not
  have the Assistant branch as an ancestor and got ~1370 duplicated lines in
  `crates/project/tests/work_items_git.rs` and a duplicated test in
  `work_items/panel_goal.rs`. Whichever direction Task 3 uses, acceptance adds: **no
  test function name is defined twice** in `tests/work_items_git.rs`,
  `tests/work_items_commands.rs` and `src/work_items/panel_goal.rs` (list `fn` names,
  fail on duplicates), in addition to compiling.
- **Owned test folders (their attachment 1, `joint-e1a-adaptation.diff`).** The
  foundation now owns every scratch folder through a guard (no `.keep()`; the shim is
  retired). The Assistant branch `f35365d` still has 20 `.keep()` sites and fixtures
  returning `PathBuf` (`tests/work_items_commands.rs`, `src/work_items/check.rs`,
  `store.rs`, `gate.rs`, `deliver.rs`, and the whole of `tests/work_items_closure.rs`
  and `tests/work_items_gate.rs`). After the merge they will not compile against the
  retired shim. Use the attachment as the reference for those sites; bind every guard
  to a named variable that outlives the folder's last use (never `_`). Acceptance: no
  `.keep()`, `into_path()` or `mem::forget` on a scratch folder under `desktop/`; the
  foundation's "guard must be bound" check passes.
- **Their attachment 4 (`joint-165-merge-resolution.diff`).** Keep the Assistant
  branch's `signed_in("fixture")` hosts and the foundation's rollback assertions
  (`write-tree == commit_tree(HEAD)`, file bytes equal the old bytes, clean status);
  do not fall back to the older unsigned `Host { enabled: true, .. }` versions where
  the Assistant branch has a signed-in one.
- **Read/write classification.** The foundation replaced the other team's
  `RECORD_READS` with `command::RECORD_COMMANDS` and the test
  `every_record_command_is_classified` (an unlisted `ticket.*` / `goal.*` /
  `work_item.*` id is a write; `work_item.gate` and `work_item.open_decisions` are
  pre-listed as reads). After the merge every command the Assistant branch registers
  must be classified there; the test fails until it is. Their
  `every_listed_read_passes_a_signed_out_chat_turn` does not exist under that name;
  re-run `assistant_ticket_writes_tests` and the MCP hold tests instead.
- **Guard on delete failure.** The foundation's guard retries five times, panics off
  Windows and only logs on Windows, so the handoff's warning (silent Windows leftovers
  turning into failures) does not apply; keep that behaviour when adapting the
  Assistant branch's fixtures.

### Added 2026-12-13 from the final review of the foundation (Tasks 6–7)

- The live chat pump (`agent_chat/mod.rs`, `gate::request`) refuses an unregistered
  command id as "not a command" **before** `hand_over` applies the record rule
  (`control::hold_record_write`, `execution_guard::admit`). Today that is harmless — no
  desktop route runs record commands — but the foundation's guard tests enter downstream
  of the pump. When Tasks 6–7 register the record commands for the window, the
  end-to-end refusal test must **enter at the live chat pump** (a chat-turn tool request),
  signed out and signed in, and the person-visible answer must be the sign-in sentence,
  not "not a command".

### Product owner decisions 2026-12-13 (simplification; these change scope and supersede the task text)

Standing instruction: keep the engineering simple; a requirement is not sacred — where an
obviously simpler implementation exists, propose it.

- **S1 — in-app Assistant only this cycle (approved).** The Work Items tools are offered
  only to the Assistant inside the window. External agents connected through MCP stay as
  they are today: reads only, every record write held (`held_ticket_write`, the MCP hold
  list). Consequences:
  - **Task 7:** no external-MCP window attachment, no native identity for an external
    connection, no `apps/solidcraft/src/control_server.rs` route changes, no second
    transport's billing settlement. Keep one classification table shared with the MCP hold
    (already done in Task 6) and the `window_work_tool_matrix` negative cases for MCP,
    generic execute/batch, headless and signed-out (all refused). The "both supported
    clients receive the same typed outcomes" assertion becomes: the in-app route gives the
    typed outcomes; MCP gives the hold refusal.
  - **Task 8:** `window_work_end_to_end` runs through the in-app route only ("both
    transports" dropped); the MCP side is a refusal check.
  - Design §5's "外部 agent 用同一组工具" is deferred (issue filed).
- **Review loop:** one fresh task review + one scoped re-review after fixes. Later
  findings that do not break a floor and exist only on the production-disabled route go to
  `enablement-checklist.md`, fixed in one batch in Task 8 before the whole-branch review.
