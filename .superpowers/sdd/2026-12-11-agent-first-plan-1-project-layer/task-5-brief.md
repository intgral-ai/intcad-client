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

