# Agent-first Work Items — Plan 1: project layer (kinds, rules, evidence gate)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give each Work Item kind its own typed fields and make the project crate enforce who may change what, and when a Goal may be closed and delivered, independent of any UI or agent route.

**Architecture:** Everything in this plan lives in `desktop/crates/project/src/work_items/` and is reachable from tests and `intcad-cli exec` only. Typed per-kind data is stored as top-level members of `item.json` (they land in `Item.extra`) and is always decoded from the original bytes with `deny_unknown_fields`. One `Actor` value (human or agent) is passed to every write; one `policy` module decides; one `gate` module evaluates closure and delivery evidence by re-measuring in the app. No MCP, window or page code changes here (Plans 2 and 3).

**Tech Stack:** Rust (workspace `desktop/Cargo.toml`), the installed Git CLI through `work_items::git::Git`, serde/serde_json, the local Engine pin for measurement.

**Spec:** `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-11-agent-first-work-items-design.md` (approved 2026-12-11). Code map at `f27bdbc`: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/code-map.md` (read sections 0–2 and 6–8 before starting).

## Roadmap (four plans; each ships working, tested software)

| Plan | Scope | Depends on |
|---|---|---|
| **1 (this)** | Typed kinds, actor, policy, create bases, requirement confirmation, decision and waiver, envelope check, evidence gate, gated goal closure and delivery, CLI commands | `db460fd` |
| 2 | Agent route: MCP tools replacing the hold for an exact allow-list, window bridge bound to root/worktree/signed-in user, one agent session per window, agent saves through `save_job`, `.intcad/` refused by the app's file tools, approval gate integration (issues #154, #158) | Plan 1 |
| 3 | Tickets panel: per-kind forms, pending requirements to confirm, Decision detail and choice, agent attribution, "waiting for you" list, empty-state action (#155, #161) | Plans 1–2 |
| 4 | Real-window acceptance on Linux and Windows (design §8), documentation sync | Plans 1–3 |

Plans 2–4 are written when their predecessor's interfaces exist.

## Global Constraints

- Work in `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` on branch `feat/work-items-agent-first` created from `db460fd480362f33ed3240addb3ec46bcdffc98e`. Never edit `/home/hyjing/Code/intgral/intcad-client-work-items-actions`.
- Cargo: bash, `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`.
- RED first: commit the failing test alone, save its output to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t<N>-red.log` (first line: commit SHA), then the fix and `p1-t<N>-green.log`.
- Format version stays `v: 1`. New members are optional; a file without them reads exactly as today. Unknown members survive a round trip. A member this plan defines but cannot parse makes the item read-only for writes that depend on it (never "treated as absent").
- Typed members are decoded from the original bytes with `#[serde(deny_unknown_fields)]` (as `check.rs` `TypedVolumeRequirement` does), so duplicate keys cannot select a passing value.
- Anti-goals from the spec, as invariants to test: an agent cannot weaken or delete a confirmed Requirement; an agent's report is never counted as a measurement; an agent action is never recorded as a human's; nothing reports closed or delivered without the app's own measurement or a human waiver for that exact candidate tree.
- Threat model unchanged (`action.rs` module comment): static hostile content in `.git` or the worktree is in scope; concurrent same-user processes are not.
- Refusal texts are English sentence fragments in the existing style (lowercase start, no trailing period), returned as typed errors; the page localizes later.
- No push, no GUI, no VM, no delegation by task implementers.

## Review Focus

1. An item file with a typed member of the wrong shape (e.g. `"state": 3`, `"choice": {}` on an unresolved Decision): must refuse the dependent write with a clear reason, not pass the gate.
2. A Goal whose `requires` link names a Requirement that exists only on another branch or at a different revision than the one confirmed: the gate must evaluate the confirmed revision present in the candidate, and report "requirement not present in the candidate" otherwise.
3. A waiver recorded for candidate tree `C1` when the candidate is now `C2` (one more commit): must not count.
4. An agent creating a Goal with zero requirements, or with only pending ones, then asking to close: refused with the reason, and the same request by a human is allowed.
5. A legacy project from before this plan (goal with `volume_limit` requirement created by the panel, no `state` member): must still review, close and deliver by a human exactly as today.

## File Structure

| File | Responsibility |
|---|---|
| Create `work_items/actor.rs` | `Actor`, `ActorKind`, commit trailers, event provenance |
| Create `work_items/kinds.rs` | Typed views: `RequirementSpec`, `Constraint`, `RequirementState`, `DecisionSpec`, `Alternative`, `Choice`, `Waiver`, `GoalSpec`; decode from bytes; encode into `Item.extra` |
| Create `work_items/policy.rs` | `authorize(actor, &Change) -> Result<(), Refusal>`: the only place that knows what an agent may not do |
| Create `work_items/gate.rs` | `evaluate(git, goal, candidate) -> GateReport`; used by closure and delivery |
| Modify `work_items/check.rs` | `Constraint::Envelope` measurement beside volume |
| Modify `work_items/store.rs` | `create_as`, `edit_as`, `confirm_requirement`, `open_decision`, `choose_decision`, base selection |
| Modify `work_items/panel_goal.rs`, `deliver.rs` | Closure and delivery call the gate; Goal's delivery target |
| Modify `command/work_items.rs` | Commands take the actor from `Host`, never from parameters |
| Modify `work_items/mod.rs` | Module wiring and re-exports |

---

### Task 1: Actor and attribution

**Files:** Create `desktop/crates/project/src/work_items/actor.rs`; modify `work_items/mod.rs`; tests in `actor.rs`.

**Interfaces — Produces:**
```rust
pub enum ActorKind { Human, Agent }
pub struct Actor { pub kind: ActorKind, pub account: String, pub agent: Option<String> }
impl Actor {
    pub fn human(account: &str) -> Result<Self, &'static str>;          // "sign in to record Work Items"
    pub fn agent(account: &str, agent: &str) -> Result<Self, &'static str>;
    pub fn is_agent(&self) -> bool;
    pub fn label(&self) -> String;                // "acct" or "agent <name> for acct"
    pub fn trailers(&self) -> String;             // see below, always ends with '\n'
    pub fn provenance(&self) -> &'static str;     // "human_reported_unverified" | "agent_reported_unverified"
}
pub fn actor_of_commit(message: &str) -> Option<Actor>;   // parses the trailers back
```
Trailers: human → `Work-Items-Actor: <account>\n`; agent → `Work-Items-Actor: <account>\nWork-Items-Agent: <agent>\n`. `account` and `agent`: non-empty, one line, no control characters, ≤ 200 bytes; `agent` additionally may not contain `:`.

- [ ] Step 1 — failing tests: `human_and_agent_trailers_round_trip` (both kinds through `trailers()` → `actor_of_commit`), `an_agent_needs_an_account` (`Actor::agent("", "x")` is `Err`), `control_characters_are_refused` (`"a\nWork-Items-Agent: b"` as account is `Err`), `a_message_without_trailers_has_no_actor`.
- [ ] Step 2 — run `cargo test -p intcad-project --lib work_items::actor`; expect compile failure/FAIL; commit the tests alone; save red log.
- [ ] Step 3 — implement.
- [ ] Step 4 — same command passes; `cargo clippy -p intcad-project --tests -- -D warnings` clean; save green log.
- [ ] Step 5 — commit "Record who acted on a Work Item: a person or an agent".

### Task 2: Typed kind fields

**Files:** Create `work_items/kinds.rs`; tests in file.

**Interfaces — Produces:**
```rust
pub enum RequirementState { Pending, Confirmed }                 // on disk "pending" | "confirmed"; absent == Confirmed (legacy)
pub enum Constraint {
    VolumeLimit { path: String, max_mm3: f64 },                  // existing "volume_limit" member, unchanged shape
    Envelope { path: String, max_mm: [f64; 3] },                 // new "envelope": {"path","max_mm":[x,y,z]}
    Manual,                                                      // no typed member: cannot be measured
}
pub struct Source { pub kind: SourceKind, pub path: Option<String>, pub locator: Option<String>, pub quote: Option<String> }
pub enum SourceKind { Person, ProjectFile }                      // "person" | "project_file"
pub struct RequirementSpec { pub state: RequirementState, pub constraint: Constraint, pub source: Option<Source>,
                             pub proposed_by: Option<String>, pub confirmed_by: Option<String> }
pub struct Alternative { pub id: String, pub title: String, pub candidate: Option<String> /* commit */, pub note: String }
pub struct Waiver { pub candidate_tree: String, pub requirements: Vec<String> }
pub struct Choice { pub alternative: String, pub by: String, pub reason: String, pub waiver: Option<Waiver> }
pub struct DecisionSpec { pub alternatives: Vec<Alternative>, pub choice: Option<Choice> }
pub struct GoalSpec { pub delivery_target: Option<String> }      // "delivery_target": "refs/heads/main"
pub enum KindError { Malformed { member: &'static str, reason: String }, WrongKind }
pub fn requirement(bytes: &[u8]) -> Result<RequirementSpec, KindError>;
pub fn decision(bytes: &[u8]) -> Result<DecisionSpec, KindError>;
pub fn goal(bytes: &[u8]) -> Result<GoalSpec, KindError>;
pub fn set_requirement(item: &mut Item, spec: &RequirementSpec);   // writes members into item.extra
pub fn set_decision(item: &mut Item, spec: &DecisionSpec);
pub fn set_goal(item: &mut Item, spec: &GoalSpec);
```
On-disk members: requirement `state`, `volume_limit` | `envelope`, `source`, `proposed_by`, `confirmed_by`; decision `alternatives`, `choice`; goal `delivery_target`. Limits: ≤ 16 alternatives; `max_mm` each finite, `0 < v <= 1.0e6`; `max_mm3` as today (`0 < v <= 1.0e12`); `path` passes `panel_definition::canonical_project_path`; `candidate` and `candidate_tree` are 40 or 64 lowercase hex; `delivery_target` starts with `refs/heads/` and is not under `task/` or `work/`; at most one of `volume_limit`/`envelope`.

- [ ] Step 1 — failing tests: `a_legacy_volume_requirement_reads_as_confirmed`, `a_pending_envelope_requirement_round_trips`, `two_constraints_are_malformed`, `a_duplicate_state_key_is_refused` (raw bytes with `"state"` twice), `a_wrong_shape_is_malformed_not_absent` (`"state": 3`), `a_decision_with_a_waiver_round_trips`, `a_goal_target_under_task_is_malformed`, `unknown_members_survive_set_requirement`.
- [ ] Step 2 — `cargo test -p intcad-project --lib work_items::kinds`; commit tests; red log.
- [ ] Step 3 — implement; decode with private `deny_unknown_fields` structs over a `serde_json::Value` of only the known members, plus a duplicate-key scan of the raw object for those members.
- [ ] Step 4 — pass + clippy; green log.
- [ ] Step 5 — commit "Give each Work Item kind its own fields".

### Task 3: Policy

**Files:** Create `work_items/policy.rs`; tests in file (pure functions over bytes, no Git).

**Interfaces — Consumes:** Task 1 `Actor`, Task 2 readers. **Produces:**
```rust
pub enum Change<'a> {
    Create { kind: &'a str, after: &'a [u8] },
    Edit { before: &'a [u8], after: &'a [u8] },
    ConfirmRequirement { before: &'a [u8] },
    ChooseDecision { before: &'a [u8] },
    SetDeliveryTarget,
    CloseGoal { gate: &'a GateSummary },
    Deliver { gate: &'a GateSummary },
    UndoDelivery, RestoreFile, ResolveRecovery,
}
pub struct GateSummary { pub satisfied: bool, pub confirmed_requirements: usize }
pub struct Refusal(pub String);
pub fn authorize(actor: &Actor, change: &Change<'_>) -> Result<(), Refusal>;
```
Rules (each is one test, named after its refusal):
- Agent `Create` requirement must have `state == Pending` and `confirmed_by == None`: "an agent can only propose a requirement; a person confirms it". Human create may be either.
- Agent `Create` decision must have `choice == None`; agent `Create` goal must not set `delivery_target`: "only a person sets a goal's delivery target".
- Agent `Edit` of a requirement whose `before` is Confirmed: "an agent cannot change a confirmed requirement; open a decision".
- Agent `Edit` of a goal that removes a `requires` link (compare link sets) or changes `delivery_target`: "only a person can remove a goal's requirement" / target text above. Adding links is allowed.
- Any actor `Edit` of a decision whose `before` has a choice: "this decision is resolved; open a new one". Agent `Edit` that adds a `choice`: "only a person chooses in a decision".
- Agent `ConfirmRequirement`, `ChooseDecision`, `SetDeliveryTarget`, `UndoDelivery`, `RestoreFile`, `ResolveRecovery`: "only a person can do this".
- Agent `CloseGoal`/`Deliver`: allowed only if `gate.satisfied && gate.confirmed_requirements >= 1`: "the evidence gate is not satisfied; open a decision". Human: allowed regardless of the gate (the human path keeps today's explicit confirmation).
- Any `before`/`after` that is `KindError::Malformed`: refused for agents with the member name; humans may edit to repair.

- [ ] Steps 1–5 as in Task 1: tests first (`cargo test -p intcad-project --lib work_items::policy`), red log, implement, green log, commit "Decide what an agent may change in Work Items".

### Task 4: Create bases and attributed writes in the store

**Files:** Modify `work_items/store.rs` (beside `create` at 547 and `edit` at 806); tests in `desktop/crates/project/tests/` beside the existing work-items store tests, using `test_support` real-Git fixtures.

**Interfaces — Produces:**
```rust
impl WorkItems {
    pub fn create_as(&self, actor: &Actor, draft: CreateDraft) -> Result<Created, StoreError>;
    pub fn edit_as(&self, actor: &Actor, item: &Item, seen: Option<&str>, why: Option<&str>) -> Result<Commit, StoreError>;
    pub fn base_for(&self, kind: &str, links: &[Link]) -> Result<String /* commit */, StoreError>;
}
```
`base_for`: goal → tip of its `delivery_target` if the draft sets one, else the project's default branch (the branch `HEAD` is attached to in the main worktree); ticket with a `parent` link to a goal → tip of `refs/heads/task/<goal>`; ticket without a parent, requirement, decision → the default branch tip. The caller cannot pass a base. `create_as`/`edit_as` call `policy::authorize` before any write, append `actor.trailers()` to the commit message, and keep `create`/`edit` as thin wrappers that require a human-equivalent legacy path for existing callers (no behavior change for the panel).

- [ ] Step 1 — failing tests: `a_ticket_under_a_goal_starts_from_the_goal_branch` (parent of the new task commit == goal task tip), `a_goal_starts_from_its_target` , `an_agent_created_requirement_is_pending_and_attributed` (commit message parses to an agent actor; `kinds::requirement` says Pending), `an_agent_cannot_edit_a_confirmed_requirement` (refusal text; ref unchanged), `an_agent_cannot_remove_a_requires_link`, `existing_create_still_bases_on_head_for_the_panel`.
- [ ] Steps 2–5 — `cargo test -p intcad-project --test <file>`; red log; implement; green log + full `cargo test -p intcad-project`; commit "Create Work Items on the right base, attributed to their actor".

### Task 5: Confirm a requirement and carry it to its goals

**Files:** Modify `work_items/store.rs`; tests as Task 4.

**Interfaces — Produces:**
```rust
pub struct Confirmed { pub requirement: Commit, pub carried: Vec<Commit> /* one per goal branch updated */ }
impl WorkItems {
    pub fn confirm_requirement(&self, actor: &Actor, id: &str, seen: &str) -> Result<Confirmed, StoreError>;
    pub fn link_requirement(&self, actor: &Actor, goal: &str, requirement: &str, seen_goal: &str) -> Result<Commit, StoreError>;
}
```
`confirm_requirement`: human only (policy); sets `state: confirmed`, `confirmed_by`; commits on `task/<requirement>`; then for every local goal task branch whose definition links `requires` to it, commits the exact confirmed definition bytes at `.intcad/work-items/<requirement>/item.json` onto that goal branch (expected-old ref update, one commit per goal, message `Work Items: carry confirmed requirement <id>` + trailers). `link_requirement` adds the `requires` link on the goal branch and, if the requirement is already confirmed, carries its definition in the same commit. A requirement definition present on a goal branch must equal some commit of `task/<requirement>` (checked by the gate, Task 8).

- [ ] Step 1 — failing tests: `confirming_carries_the_definition_to_the_linked_goal`, `an_agent_cannot_confirm`, `a_stale_seen_tip_is_refused`, `linking_a_confirmed_requirement_carries_it_at_once`, `a_pending_requirement_is_linked_but_not_carried`.
- [ ] Steps 2–5 as before; commit "Confirm a requirement and carry it to the goals that need it".

### Task 6: Decisions and waivers

**Files:** Modify `work_items/store.rs`; tests as Task 4.

**Interfaces — Produces:**
```rust
impl WorkItems {
    pub fn open_decision(&self, actor: &Actor, title: &str, description: &str, resolves: &[String],
                         alternatives: Vec<Alternative>) -> Result<Created, StoreError>;
    pub fn choose_decision(&self, actor: &Actor, id: &str, seen: &str, alternative: &str, reason: &str,
                           waive: Option<Waiver>) -> Result<Commit, StoreError>;
    pub fn open_decisions_for(&self, ids: &[String]) -> Result<Vec<Found>, StoreError>; // unresolved decisions with a `resolves` link to any id
}
```
`open_decision`: `resolves` ids must exist (goal, ticket or requirement); 1..=16 alternatives with unique ids; each `candidate` must be a commit reachable from a local `task/*` or `work/*` ref. `choose_decision`: human only; `alternative` must exist; a `waiver`'s `candidate_tree` must equal the tree of the chosen alternative's `candidate`, and every waived id must be in the decision's `resolves` set and be a requirement; after it, the decision is immutable (policy).

- [ ] Step 1 — failing tests: `an_agent_opens_a_decision_with_two_alternatives`, `a_person_chooses_and_the_decision_becomes_read_only`, `an_agent_cannot_choose`, `a_waiver_must_name_the_chosen_candidates_tree`, `a_waiver_cannot_name_a_requirement_the_decision_does_not_resolve`, `open_decisions_for_lists_only_unresolved`.
- [ ] Steps 2–5; commit "Let an agent open a decision and a person choose, with a waiver for one candidate".

### Task 7: Envelope measurement

**Files:** Modify `work_items/check.rs` (beside `single_box_volume` at 471 and `measure_box` at 514); tests beside the existing volume check tests.

**Interfaces — Produces:**
```rust
pub const ENVELOPE_METHOD: &str = "intcad.engine.single_box_envelope";
pub fn measure_constraint(git: &Git, candidate: &str, goal: &str, requirement: &str) -> Result<Check, CheckError>;
```
`measure_constraint` dispatches on `kinds::requirement(bytes).constraint`: `VolumeLimit` → the existing volume path unchanged; `Envelope` → same pins and the same `require_single_box` admission, reads the single body's axis-aligned bounding box from the same `inspect.measure` reply, leaves `measured: None` and stores the three extents in a new `Check` member `extents_mm: Option<[f64; 3]>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`); `Pass` when every extent ≤ its limit on the same design axis (X, Y, Z; never sort extents or limits), `Miss` otherwise; `Manual` → `CheckResult::Manual` with `uncovered: ["no measurable constraint"]`. If the bbox is absent from the Engine reply, return `NotChecked` with `uncovered: ["bounding box unavailable"]` and report this in the task summary (code map §7 says the reply shape must be confirmed by reading `inspect.measure` at the Engine pin).

- [ ] Step 1 — failing tests with the existing single-box fixture (20×30×40): `an_envelope_that_fits_passes` (limits `[20,30,40]`), `an_envelope_miss_on_one_axis_misses` (`[20,29,40]`), `axes_are_not_reordered` (`[40,30,20]` misses), `a_manual_requirement_is_uncovered`, `a_sketch_design_is_not_checked` (same refusal class as volume).
- [ ] Steps 2–5; commit "Measure an outer envelope requirement".

### Task 8: Evidence gate

**Files:** Create `work_items/gate.rs`; tests in `desktop/crates/project/tests/` with real Git.

**Interfaces — Consumes:** Tasks 2, 5, 6, 7. **Produces:**
```rust
pub enum RequirementVerdict { Pass, Waived { decision: String }, Miss, Uncovered(String), Pending, NotInCandidate, Malformed(String) }
pub struct GateReport {
    pub candidate: String, pub candidate_tree: String,
    pub requirements: Vec<(String, RequirementVerdict, Option<Check>)>,
    pub unintegrated_tickets: Vec<String>, pub open_decisions: Vec<String>,
    pub confirmed_requirements: usize, pub satisfied: bool,
}
pub fn evaluate(git: &Git, goal: &str, candidate: &str) -> Result<GateReport, CheckError>;
impl GateReport { pub fn summary(&self) -> policy::GateSummary; pub fn reasons(&self) -> Vec<String>; }
```
`evaluate` reads the goal definition at `candidate`; for each `requires` link reads the requirement definition **at the candidate** (absent → `NotInCandidate`), requires it to equal the definition at some commit on `task/<requirement>` and to be Confirmed there (else `Pending`), then `measure_constraint`; a `Miss`/`Uncovered` becomes `Waived` only if a resolved decision on a local `task/*` ref has a `choice.waiver` with `candidate_tree == GateReport.candidate_tree` naming that requirement. `unintegrated_tickets`: every local ticket whose definition has `parent == goal` and whose task tip is not an ancestor of `candidate`. `open_decisions`: `open_decisions_for(goal + its tickets + its requirements)`. `satisfied` = every verdict is `Pass` or `Waived`, and both lists are empty. A `Pending` requirement is listed, does not count toward `confirmed_requirements`, and does not affect `satisfied` (design §3.3: it is not a constraint until a person confirms it).

- [ ] Step 1 — failing tests (one per Review Focus line 2–4 plus): `all_confirmed_requirements_pass`, `a_miss_is_unsatisfied_until_waived_for_this_tree`, `a_waiver_for_another_tree_does_not_count`, `a_pending_requirement_is_listed_and_not_counted`, `an_unintegrated_ticket_blocks`, `an_open_decision_blocks`, `a_requirement_missing_from_the_candidate_is_reported`, `a_requirement_edited_only_on_the_goal_branch_is_refused` (definition not equal to any `task/<requirement>` commit).
- [ ] Steps 2–5; commit "Evaluate the evidence for closing and delivering a goal".

### Task 9: Gated goal closure and delivery

**Files:** Modify `work_items/panel_goal.rs` (`measure` 378, `prepare_inner` 643), `work_items/deliver.rs` (`deliver_with_review` 157), `work_items/store.rs` (`set_delivery_target`); tests beside the existing goal and delivery tests.

**Interfaces — Produces:**
```rust
impl WorkItems { pub fn set_delivery_target(&self, actor: &Actor, goal: &str, seen: &str, target_ref: &str) -> Result<Commit, StoreError>; }
pub fn close_goal(root: &Path, actor: &Actor, goal: &str, seen: &str) -> Result<GoalClosed, WorkItemsError>;   // panel_goal.rs
pub struct GoalClosed { pub commit: String, pub report: GateReport }
pub fn deliver_goal(root: &Path, actor: &Actor, goal: &str, review: &str, expected_target: &str) -> Result<Delivery, DeliveryError>; // deliver.rs
```
`close_goal`: evaluates the gate on the goal task tip merged view used for delivery (the frozen review's candidate when one exists, else the goal tip); `policy::authorize(CloseGoal)`; writes the existing `check_measurement` events (one per measured requirement, actor `"intcad.engine"`) and a `goal_closure` event whose `actor_provenance` is `actor.provenance()`, with `gate` (verdict per requirement, waiver decision ids) and `candidate_tree`. `deliver_goal`: target = the goal's `delivery_target` (absent → refuse "this goal has no delivery target; a person sets it"); the review's `target_ref` must equal it; re-evaluates the gate on the frozen candidate; `policy::authorize(Deliver)`; then the existing `deliver_with_review` with the receipt's actor fields from `Actor` and `decision: "approved"` for a human, `"evidence"` for an agent (extend the accepted set; history readers must show both). The legacy panel path (`prepare_inner`, `deliver`) keeps working for a human on a legacy goal (Review Focus 5): add a regression test, do not delete it.

- [ ] Step 1 — failing tests: `an_agent_closes_and_delivers_when_everything_passes`, `an_agent_is_refused_on_a_miss_and_succeeds_after_a_waiver`, `an_agent_is_refused_with_no_confirmed_requirement_and_a_person_is_not`, `delivery_goes_only_to_the_goals_target`, `a_moved_target_invalidates_the_review` (existing guard still fires), `a_legacy_volume_goal_still_closes_through_the_panel_path`, `the_receipt_says_evidence_and_names_the_agent`.
- [ ] Steps 2–5; full `cargo test -p intcad-project`; commit "Close and deliver a goal on evidence".

### Task 10: Commands

**Files:** Modify `desktop/crates/project/src/command/work_items.rs` and the `Host` type it reads; tests beside existing command tests and `desktop/apps/solidcraft-cli` tests if present.

**Interfaces — Produces:** `Host` gains `pub agent: Option<String>`; `fn actor(host: &Host) -> Result<Actor>` (agent when `host.agent` is set, else human; both need `host.account`). New commands, all `doc_only`, none taking an `actor` parameter: `work_item.confirm_requirement {id, seen}`, `work_item.link_requirement {goal, requirement, seen}`, `work_item.open_decision {title, description?, resolves[], alternatives[]}`, `work_item.choose_decision {id, seen, alternative, reason, waive?}`, `work_item.set_delivery_target {goal, seen, target}`, `work_item.gate {goal, candidate?}` (read), `work_item.close_goal {goal, seen}`, `work_item.deliver_goal {goal, review, expectedTarget}`. Existing `create`/`edit` route through `create_as`/`edit_as`; `create` and `edit` reject unknown parameters; `create` builds typed members only from named parameters (`requirement: {constraint, source}`, `decision: {alternatives}`, `goal: {deliveryTarget}`) and no longer accepts a raw `extra`. `comment`, `check`, `deliver` ignore a caller-supplied `actor` and use the host's (keep the parameter accepted-but-ignored for the CLI's compatibility, and say so in the spec text). `work_item.commit` refuses paths under `.intcad/work-items/` for an agent actor: "Work Items records change only through Work Items commands". The MCP hold list in `desktop/crates/mcp/src/document_guard.rs` gains every new write id (the hold stays closed until Plan 2).

- [ ] Step 1 — failing tests: `the_actor_comes_from_the_host_not_the_parameters`, `create_rejects_a_raw_extra`, `an_agent_host_cannot_confirm_or_choose`, `gate_is_a_read`, `an_agent_cannot_commit_work_item_records_directly`, and in `desktop/crates/mcp/tests/ticket_write_hold.rs` `the_new_work_item_writes_are_held`.
- [ ] Steps 2–5; then the full check list below; commit "Expose the agent-first Work Items commands".

## Final checks (after Task 10, at the last commit)

`cargo test -p intcad-project`; `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_`; `cargo test -p solidcraft-mcp` (the MCP package name as in the code map §6.3); `cargo clippy -p intcad-project --tests -- -D warnings`; `cargo check -p solidcraft -p solidcraft-cli`; wasm check; full `cargo test -p solidcraft` (only the 3 known failures); `git diff --check db460fd..HEAD`. Logs `p1-final-*.log`, first line the commit SHA.

## Not in this plan

MCP tools and the window bridge, agent saves through `save_job`, the app's file-tool refusal of `.intcad/`, every page and locale change, real-window acceptance, the documentation text. Volume and envelope stay limited to single-primitive designs (#160).
