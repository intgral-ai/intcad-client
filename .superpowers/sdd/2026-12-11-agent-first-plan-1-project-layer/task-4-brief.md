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

