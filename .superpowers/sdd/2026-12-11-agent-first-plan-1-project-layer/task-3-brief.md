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

