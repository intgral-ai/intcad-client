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

