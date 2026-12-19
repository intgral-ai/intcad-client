# Task 3 report: Policy

**Status:** DONE

**Worktree:** `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
**Branch:** `feat/work-items-agent-first`, based on Task 2 `ab39bfc`

## Commits

| Commit | Subject |
|---|---|
| `28a228c` | Test what an agent may change in Work Items |
| `8304927` | Decide what an agent may change in Work Items |

The RED commit contains only `work_items/policy.rs` (tests) and `pub mod policy;` in
`work_items/mod.rs`. The fix commit adds the implementation; no test was changed after RED.

## What was implemented

New `desktop/crates/project/src/work_items/policy.rs`, pure over item bytes:

- Public API exactly as briefed: `Change<'a>` (all ten variants), `GateSummary { satisfied,
  confirmed_requirements }`, `Refusal(pub String)`, and
  `authorize(&Actor, &Change<'_>) -> Result<(), Refusal>`.
- `Refusal` also implements `Display` and `std::error::Error`; `Change` and `GateSummary` derive
  `Clone`/`Copy`/`Debug` (and `PartialEq`/`Eq` for `GateSummary`/`Refusal`) so later tasks can
  store and compare them.
- Human path: today's powers are kept. A person may create a confirmed requirement, create or
  add a choice to an open decision, set/change a goal target, remove a `requires` link, confirm,
  choose, undo delivery, restore a file, resolve recovery, and close or deliver regardless of the
  evidence gate. A person may also edit from a malformed `before` to repair it.
- Agent path:
  - `Create` reads the matching `kinds::requirement`/`decision`/`goal` reader; tickets and kinds
    this build does not interpret have no typed restrictions. A requirement must be Pending with
    `confirmed_by == None`; a decision must have no `choice`; a goal must have no
    `delivery_target`.
  - `Edit` parses both sides with `format::parse_item`, determines the kind from `before`, reads
    the matching typed members on both sides, and refuses:
    - a Confirmed `before` requirement;
    - a pending requirement that the edit would confirm (`state: confirmed` or `confirmed_by`);
    - a goal whose `delivery_target` changed (including set or removed);
    - a goal that drops any `requires` link id (set comparison; duplicates dedupe); adding links
      is allowed;
    - a decision whose `before` already has a choice, for any actor;
    - an agent adding a `choice`;
    - any malformed typed member on either side.
  - Person-only: `ConfirmRequirement`, `ChooseDecision`, `SetDeliveryTarget`, `UndoDelivery`,
    `RestoreFile`, `ResolveRecovery`.
  - `CloseGoal`/`Deliver` require `gate.satisfied && gate.confirmed_requirements >= 1`.
- Refusal texts are the brief's strings verbatim, lowercase and without a trailing period.
  Malformed texts interpolate the member:
  - agent: `this item has a malformed <member> member; a person must repair it`
  - person's leaving edit: `the edit would leave a malformed <member> member`
  `format::FormatError` and `KindError::WrongKind` map to member `item`/`kind`; a kind change is
  refused as malformed `kind`.

## Tests

12 tests in `policy.rs`; the focused run is green on the fix commit:

```
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 271 filtered out
```

- `an_agent_can_only_propose_a_requirement`
- `an_agent_cannot_confirm_a_pending_requirement_by_editing_it`
- `only_a_person_sets_a_goals_delivery_target`
- `only_a_person_chooses_in_a_decision`
- `an_agent_cannot_change_a_confirmed_requirement`
- `only_a_person_can_remove_a_goals_requirement`
- `a_resolved_decision_is_refused`
- `only_a_person_can_do_this` (all six person-only changes, both actors)
- `an_agent_cannot_close_or_deliver_without_evidence`
- `an_agent_must_not_touch_a_malformed_item`
- `an_edit_must_not_leave_a_malformed_member`
- `a_ticket_has_no_typed_restrictions`

Allowed paths are asserted in the same tests: pending proposal, open-decision create/edit,
adding goal links, editing a pending requirement, the human create/choose/target/remove/gate/
repair paths, and ticket create/edit.

### Results on final commit `8304927`

```
focused: test result: ok. 12 passed; 0 failed; ... 271 filtered out
full lib: test result: ok. 261 passed; 0 failed; 22 ignored; 0 measured
clippy -p intcad-project --tests -- -D warnings: Finished, EXIT: 0
```

## TDD evidence

- RED: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t3-red.log`
  - first line `28a228c777ef1bc3342ab395244860207bae243e`
  - focused `cargo test ... work_items::policy`: `error: could not compile intcad-project (lib
    test) due to 105 previous errors`, `EXIT: 101` (missing types and `authorize`).
- GREEN: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t3-green.log`
  - first line `8304927168c8385d3b01c2bee1ac2cff33d29d3e`
  - focused 12 passed, full lib 261 passed/22 ignored, clippy `-D warnings` clean; all `EXIT: 0`.

## Files changed

- `desktop/crates/project/src/work_items/policy.rs` — new module (implementation + tests).
- `desktop/crates/project/src/work_items/mod.rs` — `pub mod policy;`.

No changes to `actor.rs`, `kinds.rs`, `format.rs`, the store, or existing callers. No push, GUI or
VM work.

## Self-review

- Every type, field name and signature matches the brief verbatim.
- The module is pure: only byte readers and `Actor`; no Git, filesystem or clock.
- `Create` uses the matching Task 2 reader, so it shares the readers' duplicate-key, null and
  value validation; it never re-implements kind parsing.
- `Edit` reads `before` for the kind and links and reads the same kind from `after`; a kind change
  cannot smuggle a confirmed requirement or a chosen decision past the rules.
- Goal `requires` removal is a set difference over `(rel == "requires", id)`, per the ambiguity
  resolution; duplicate links and reordering do not count as removal.
- Malformed handling follows the resolution: agents are always refused with the member; a person
  may repair a malformed `before` but no edit may leave a malformed `after`.
- Full lib suite and clippy with `-D warnings` pass on `8304927`.

## Deliberate decisions beyond the literal rule list

1. **Agent cannot confirm by editing.** The brief only names an agent `Edit` of a *Confirmed*
   requirement, but an agent could otherwise set `state: confirmed` or `confirmed_by` on a
   pending requirement through `Edit`, bypassing both the `Create` rule and
   `ConfirmRequirement`. This is refused with the same
   `an agent can only propose a requirement; a person confirms it` text; test
   `an_agent_cannot_confirm_a_pending_requirement_by_editing_it`.
2. **A resolved decision cannot be chosen again.** `ChooseDecision` carries `before`, so a
   person choosing an already-resolved decision is refused with `this decision is resolved;
   open a new one` after the person-only check. This uses the brief's text and keeps decisions
   immutable; test `a_resolved_decision_is_refused`.
3. **Kind and format mismatches.** `KindError::WrongKind` and `format::FormatError` have no
   briefed text; they map to malformed member `kind`/`item`, and an item-kind change is refused.
   This is unreachable through the planned `create_as`/`edit_as` path, which builds both sides
   from `Item`, but keeps direct callers safe.
4. **Person-only wins over malformed.** For an agent calling a person-only change with malformed
   `before` bytes, the refusal is `only a person can do this`, not the repair text; the action is
   denied regardless.

## Concerns

- `ConfirmRequirement { before }` is not inspected beyond the person-only check; the store must
  still verify that the requirement exists, is Pending, and carries the seen tip (Task 5).
- A ticket (or a kind this build does not interpret) is not format-validated by policy because
  it has no typed members; `WorkItems::create`/`edit` still call `Item::validate`/`parse_item`
  for JSON, title, version, and link-id safety.
- `Change::CloseGoal`/`Deliver` trust the caller's `GateSummary`; the app-side gate evaluation
  (Task 8) is what produces it from measurements, not agent input.
- `Refusal` is a struct rather than an enum; adding reasons later means new constructors or
  call sites, not new variants.

## Report path

`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix/.superpowers/sdd/2026-12-11-agent-first-plan-1-project-layer/task-3-report.md`
