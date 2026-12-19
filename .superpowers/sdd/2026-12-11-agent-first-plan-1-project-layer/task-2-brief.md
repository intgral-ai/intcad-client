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

