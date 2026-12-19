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

