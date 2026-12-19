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

