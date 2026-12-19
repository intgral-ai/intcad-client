# Task 9 report — Gated goal closure and delivery

Status: **DONE_WITH_CONCERNS** (the two concerns are structural deviations required by the close-then-deliver sequence; both are covered by tests and explained below).

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `b8e2b37` (Task 8 fix 2)

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `8b7ce52d14950216bf89966212762df15f2a9305` | Test gated goal closure and delivery |
| Fix | `623f1e6283bafd39ccd35b2a47f7df514cd7e1c1` | Close and deliver a goal on evidence |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t9-red.log` — `work_items_closure` does not compile on the absent `close_goal`/`deliver_goal`/`set_delivery_target` and the extended `edit_as` result; the lib test target does not compile on the absent `same_check`; the updated carry regression does not compile on `Edited`. The two new gate tests pass at RED because they cover behavior Task 8 had already fixed (they were the two missing regression tests requested by review).
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t9-green.log` — the new closure suite (11), the extents unit test, gate suite (40 default / 41 with `test-support`), the legacy panel regression, the carry regression, full default and `test-support` summaries, and fresh clippy runs with `-D warnings` (default and feature).

## What was implemented

### `work_items/store.rs`

- `pub struct Edited { pub commit: Commit, pub skipped: Vec<(String, String)> }`, re-exported from `work_items`.
  `Edited` derefs to `Commit`, so callers that only need the commit can keep using `.recorded`, `.tree`, etc.; callers can inspect `skipped`.
- `edit_as` now returns `Result<Edited, StoreError>`. After the edit commit succeeds:
  - if the edited item is a requirement that is Confirmed after the edit (`kinds::requirement` on the committed bytes), it calls Task 5's `linked_local_goals` + `carry_on_tip` for every linked local goal;
  - a moved goal becomes `(goal, "the goal changed; carry again")`, other errors become `(goal, error.to_string())`, and listing/read failures become `("*", error)`;
  - once the edit committed, the call is always `Ok`, matching `confirm_requirement`'s partial-success rule.
  - A no-op edit (`recorded: false`) carries nothing: there is no new definition.
- `set_delivery_target(actor, goal, seen, target_ref)`:
  - person only through the existing `policy::Change::SetDeliveryTarget` (an agent gets the policy's `only a person can do this`);
  - validates `target_ref` with `kinds::valid_delivery_target` (now `pub(super)`), then requires it to be an existing local `refs/heads/` branch;
  - writes one `commit_on_reviewed_tip` CAS commit, subject `Work Items: set delivery target`, blank line, `actor.trailers()`.
- Factored the reviewed-tip CAS into `pub(super) fn commit_reviewed(git, …)`; `commit_on_reviewed_tip` delegates to it. This lets `panel_goal::close_goal` use the same CAS without opening a `WorkItems` project or duplicating the error mapping.

### `work_items/panel_goal.rs`

- `pub struct GoalClosed { pub commit: String, pub report: GateReport }` and `pub fn close_goal(root, actor, goal, review) -> Result<GoalClosed, WorkItemsError>`.
- `close_goal`:
  - reads the frozen review with the strict bounded reader (candidate ref, commit, tree, parents, item identity);
  - refuses a review whose `source_ref` is not `refs/heads/task/<goal>`;
  - checks a second closure first: any `goal_closure` at the current goal tip whose `candidate_tree` equals the review tree is `this goal is already closed for this candidate`;
  - reads the goal's current person-set target and refuses `this goal has no delivery target; a person sets it` or `this review is for another target`;
  - requires the current goal tip to equal the review source and the current target tip to equal the review target, else `the goal or its target changed; review it again`;
  - evaluates `gate::evaluate_at` under the writer lock, then `policy::authorize(CloseGoal)`; an agent's refusal is the policy text followed by `: ` and `report.reasons().join("; ")`;
  - writes one `check_measurement` event per measured requirement (`actor: "intcad.engine"`, `candidate`, `candidate_tree`, and the full `Check` including `extents_mm`), plus one `goal_closure` event (`actor = actor.label()`, `actor_provenance = actor.provenance()`, `goal_ref`, `candidate`, `candidate_tree`, `review`, `gate`);
  - commits those additions on `refs/heads/task/<goal>` through `store::commit_reviewed` with subject `Work Items: close goal` + trailers.
- `gate` payload shape: `{ "satisfied": bool, "requirements": [{ "id", "verdict": "pass" | "waived" | "miss" | "uncovered" | "pending" | "not_in_candidate" | "malformed", "decision"?: <waiving decision id> }] }`.
- `pub(super) fn has_goal_closure(git, item, tip, candidate_tree)` and `pub(super) fn closure_advance(...)`. `closure_advance` accepts only one single-parent commit on top of the reviewed source whose whole delta is added event files for the item and which contains a closure for the exact candidate tree.
- Fixed the closure check equality at the `~1022` comparison: `verify_closure_claim_at` now uses `same_check`, which compares `result`, `measured`, `extents_mm` and `uncovered`. `read_closure`'s own JSON equality already included `extents_mm`; the missing comparison was this recomputation comparison. Unit test `read_closure_distinguishes_two_checks_that_differ_only_in_extents_mm`.

### `work_items/deliver.rs`

- `pub fn deliver_goal(root, actor, goal, review, expected_target) -> Result<Delivery, DeliveryError>`:
  - under the writer lock: reads the frozen review, requires its source ref to be the goal's task ref and its target ref to be the goal's current `delivery_target` (absent → `this goal has no delivery target; a person sets it`; other target → `this review is for another target`);
  - re-checks the expected/current target tip and the reviewed source; a source advanced by exactly the verified closure commit is accepted, anything else is `the goal or its target changed; review it again`;
  - re-evaluates `gate::evaluate_at` on the frozen candidate and `policy::authorize(Deliver)`; an agent refusal is followed by `: ` + reasons;
  - an agent additionally needs `has_goal_closure` for this exact `candidate_tree`, else `close the goal for this candidate before delivering`; a person does not;
  - drops the evaluation lock and calls the existing `deliver_with_review`, so the receipt bytes, checked-out-target installation and recovery journal are the existing machinery. Receipt `actor = actor.label()`; `decision = "approved"` for a person and `"evidence"` for an agent.
- `deliver_with_review` gained one private optional `source_tip` argument. `deliver`, `deliver_panel` and the crash-child test pass `None` (unchanged frozen source pin); only `deliver_goal` passes the verified closure tip. The publication's expected-out guard uses that pin, so a later move still fails the existing CAS.
- The accepted decision set is now `"approved" | "evidence"`. This was the only place matching on the receipt decision; `history`, undo and the panel receipt reader already carry the field opaquely and display both.
- Extracted `pub(super) fn read_frozen_review(git, item, review)` from the old `read_review`: it validates the bounded review file, candidate ref, commit tree, parents and item definition independently of a `Confirm`. `read_review` adds the legacy confirmation pins exactly as before.

### `work_items/gate.rs`

- Added `pub(super) fn evaluate_at(git, goal, candidate, reviewed_source)`. `evaluate` is unchanged and still requires the current goal tip to be an ancestor. `evaluate_at` additionally verifies the reviewed source is still on the goal branch and anchors the candidate ancestry on it. This is needed because closing a goal records event-only commits on the goal branch after the review froze; the merged candidate (and its tree) stays the frozen one.

### Exports

- `work_items::{close_goal, GoalClosed, deliver_goal, Edited}`; `work_items::panel` re-exports `close_goal` and `GoalClosed`.

## Tests

New real-Git integration file `desktop/crates/project/tests/work_items_closure.rs` (11 tests):

- `an_agent_closes_and_delivers_when_everything_passes` — passing volume and envelope plus an integrated ticket; asserts the closure/report, both measurement events (envelope `extents_mm`), closure gate verdicts, the delivery parents `[target, reviewed source]`, receipt actor/decision/target, trailers on the closure commit, and the target ref.
- `an_agent_is_refused_on_a_miss_and_succeeds_after_a_waiver` — exact policy-plus-reasons text; a person's decision waiver for the exact tree then closes/delivers.
- `an_agent_is_refused_with_no_confirmed_requirement_and_a_person_is_not` — agent refusal; person closure with a `pending` verdict and human provenance.
- `delivery_goes_only_to_the_goals_target` — agent cannot set the target, invalid/missing targets are refused, a person's target commit is CAS/trailer correct, a review into another target is refused by both new entry points, delivery lands on `refs/heads/release` and leaves `main` untouched.
- `a_moved_target_invalidates_the_review` — both a moved goal and a moved target refuse with the exact text; also proves the legacy `Confirm`/`deliver` path still returns `DeliveryError::Stale`.
- `an_agent_delivery_without_a_closure_is_refused`, `a_person_delivers_without_a_closure_and_says_approved`.
- `a_second_closure_for_the_same_candidate_is_refused`.
- `a_goal_with_no_target_is_refused_for_both_actors`.
- `the_receipt_says_evidence_and_names_the_agent`.
- `a_persons_edit_of_a_confirmed_requirement_is_carried_to_the_goal` — the edit returns empty `skipped`, the goal holds the edited confirmed bytes, and the old review is refused afterwards.

Before the brief's seven (all present), the closure file also covers both actors and both receipt decisions.

Required extras elsewhere:

- `work_items_gate.rs`: `an_unreadable_goal_ref_makes_the_gate_report_it`, `a_requirement_introduced_by_an_agent_side_commit_merged_by_a_person_is_refused`.
- `work_items_goal.rs`: `a_legacy_volume_goal_still_closes_through_the_panel_path` (legacy standalone volume goal, no typed `state`, native panel review + confirmation + history readback).
- `work_items_git.rs`: updated `a_persons_edit_of_a_confirmed_requirement_is_the_definition_carried` to assert the automatic carry and its trailer.
- `panel_goal.rs` unit test: `read_closure_distinguishes_two_checks_that_differ_only_in_extents_mm`.

## Verification

Environment: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`.

At `623f1e6` (`p1-t9-green.log`):

- `cargo test -p intcad-project --test work_items_closure`: 11 passed.
- `cargo test -p intcad-project --lib work_items::panel_goal::tests::read_closure`: 1 passed.
- `cargo test -p intcad-project --test work_items_gate`: 40 passed (41 with `--features test-support`).
- `cargo test -p intcad-project --test work_items_goal a_legacy_volume_goal`: 1 passed.
- `cargo test -p intcad-project --test work_items_git a_persons_edit`: 1 passed.
- Full default `cargo test -p intcad-project`: lib 289 passed / 22 ignored; `ticket_store` 18; `work_items_closure` 11; `work_items_commands` 78 passed / 3 ignored; `work_items_gate` 40; `work_items_git` 107; `work_items_goal` 18; doc tests 0.
- Full `cargo test -p intcad-project --features test-support`: same counts with `work_items_gate` 41.
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0, with and without `--features test-support`.

## Decisions and deviations

1. **`edit_as` return type.** I chose `Result<Edited, StoreError>` with `pub commit` and `pub skipped`, and a `Deref<Target = Commit>` for callers that only used the old commit fields. A separate `edit_requirement_as` that `edit_as` calls and hides the list was explicitly rejected; this shape makes `skipped` visible on the existing method.
2. **Close then deliver needs one controlled source advance.** `close_goal` must commit closure events on `refs/heads/task/<goal>`, so the goal tip is no longer the frozen review's source when `deliver_goal` runs. `deliver_goal` accepts the current goal tip only when it is exactly one single-parent, event-only commit on top of the review source that contains a closure for the review's exact `candidate_tree`. The delivery machinery still commits the frozen candidate with the frozen parents; the closure commit is used only as the source-ref pin for publication. Any other goal advance is `the goal or its target changed; review it again`.
3. **`gate::evaluate_at`.** The same source advance would make `gate::evaluate` fail its "candidate on the goal branch" ancestry check. `evaluate_at` anchors ancestry on the verified reviewed source while requiring that source to still be in the goal branch history. The public `evaluate` and all Task 8 semantics are unchanged. The brief's signature for `deliver_goal` and the refusal texts are unchanged.
4. **Set-target refusal text.** `Change::SetDeliveryTarget` is the existing policy variant and returns the existing `only a person can do this`; the more specific `only a person sets a goal's delivery target` remains the create/edit refusal. The task only requires person-only.
5. **Closure gate shape.** No exact JSON shape was pinned beyond the strings and waiver decision id. I used an explicit `{satisfied, requirements:[{id, verdict, decision?}]}` object; the verdict strings are the lowercase `snake_case` names of `RequirementVerdict`.
6. **Legacy `read_goal_history`.** It still reads only the legacy single-volume closure shape (`review` as `check::Review`, `max_mm3`); the new closure deliberately uses the review id and a per-requirement `gate`, which the legacy reader cannot interpret. The task required the extents equality fix in that reader, not a generalized history view for the new shape.

## Concerns

1. The source-advance exception in `deliver_goal` is the only way the specified agent flow (close, then deliver the same frozen candidate) can work; it is deliberately narrow (single parent, added item events only, matching closure tree) and covered by the moved-goal/target tests. A reviewer should confirm this is the intended interpretation.
2. `close_goal`/`deliver_goal` evaluate under the writer lock but then release it for the CAS commit (the commit helper takes the lock itself). The goal ref CAS closes the moved-goal race; a writer that changes only another ref (for example adds an open decision) in that small gap could make the recorded gate no longer current. This matches the existing `confirm_requirement` pattern, but it is a residual window worth knowing.
3. New closures are not displayed by the legacy `read_goal_history`; that reader remains legacy-only as noted above.
4. `deliver_with_review` gained one optional private source-pin argument rather than being restructured; the receipt, checked-out-target installation and recovery journal are untouched. No journal changes were needed.

No push, GUI, VM, remote server, or subagent was used.
