# Task 2 report: Typed kind fields

**Status:** DONE

**Worktree:** `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
**Branch:** `feat/work-items-agent-first`, based on Task 1 `c385c0f`

## Commits

| Commit | Subject |
|---|---|
| `cc82dfb` | Test the typed fields of each Work Item kind |
| `ab39bfc` | Give each Work Item kind its own fields |

The RED commit contains only `work_items/kinds.rs` (tests) and `pub mod kinds;` in
`work_items/mod.rs`. The fix commit adds the implementation and widens
`panel_definition::canonical_project_path` to `pub(super)`.

## What was implemented

New `desktop/crates/project/src/work_items/kinds.rs`:

- Public types exactly as briefed: `RequirementState`, `Constraint` (`VolumeLimit`,
  `Envelope`, `Manual`), `SourceKind`, `Source`, `RequirementSpec`, `Alternative`,
  `Waiver`, `Choice`, `DecisionSpec`, `GoalSpec`, `KindError`.
- Readers `requirement(bytes)`, `decision(bytes)`, `goal(bytes)`:
  - `WrongKind` when the item's `kind` is not the matching one.
  - Decode from the original bytes: the item is parsed to `serde_json::Value`, filtered to
    that kind's known on-disk members, and decoded through private
    `#[serde(deny_unknown_fields)]` structs. Errors name the offending member.
  - Explicit `null` for a top-level known member is `Malformed`, not absent.
  - A duplicate key for a known member in the raw object is `Malformed`; a streaming
    `Visitor` scans the raw map because `serde_json` silently keeps the last duplicate.
  - Legacy requirement with no `state` reads as `Confirmed`; no constraint reads as
    `Manual`; a decision with no `alternatives`/`choice` reads as empty/None; a goal with
    no `delivery_target` reads as None.
- Validation:
  - `state` is exactly `pending`/`confirmed`.
  - `volume_limit` keeps the existing `{path, max_mm3}` shape; `max_mm3` finite,
    `0 < v <= MAX_VOLUME_MM3` (1.0e12, reused from `panel_definition`).
  - `envelope` is `{path, max_mm: [x, y, z]}`; each axis finite, `0 < v <= 1.0e6`.
  - Constraint `path` passes `panel_definition::canonical_project_path`.
  - At most one of `volume_limit`/`envelope`.
  - At most 16 alternatives; each `candidate` and a waiver's `candidate_tree` are 40 or
    64 lowercase hex characters.
  - `delivery_target` starts with `refs/heads/` and its first component is not `task` or
    `work`; a bare `refs/heads/` is refused.
- Setters `set_requirement`, `set_decision`, `set_goal` write only non-default members
  into `item.extra` and remove a known member when its value is the default, so a legacy
  file is not rewritten unless something changed. Unknown members (top-level `extra`) are
  never touched.

`work_items/mod.rs` gains `pub mod kinds;`. There is no root re-export: the crate already
re-exports `integrate::Choice`, so downstream tasks use `work_items::kinds::*`.

## Tests

14 tests in `kinds.rs`, including every test named in the brief:

- `a_legacy_volume_requirement_reads_as_confirmed`
- `a_pending_envelope_requirement_round_trips`
- `two_constraints_are_malformed`
- `a_duplicate_state_key_is_refused`
- `a_wrong_shape_is_malformed_not_absent`
- `a_decision_with_a_waiver_round_trips`
- `a_goal_target_under_task_is_malformed`
- `unknown_members_survive_set_requirement`
- `a_reader_refuses_another_kind`
- `set_requirement_removes_default_members`
- `a_decision_is_bounded_to_sixteen_alternatives`
- `measured_bounds_are_finite_positive_and_bounded`
- `candidate_ids_are_exact_lowercase_hex`
- `a_constraint_path_is_a_canonical_project_path`

### Results on final commit `ab39bfc`

```
$ CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4 \
  cargo test --manifest-path desktop/Cargo.toml -p intcad-project --lib \
  work_items::kinds --locked --offline
test result: ok. 14 passed; 0 failed; 0 ignored; 257 filtered out
EXIT: 0

$ ... cargo test --manifest-path desktop/Cargo.toml -p intcad-project --lib --locked --offline
test result: ok. 249 passed; 0 failed; 22 ignored; 0 measured; 0 filtered out
EXIT: 0

$ ... cargo clippy --manifest-path desktop/Cargo.toml -p intcad-project --tests \
  --locked --offline -- -D warnings
    Finished `dev` profile ... 
EXIT: 0
```

## TDD evidence

- RED: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t2-red.log`
  - first line `cc82dfbb6b0a9c79500d81fe3f59b3923e366054`
  - same focused command on the tests-only commit
  - result: `error: could not compile intcad-project (lib test) due to 61 previous
    errors`, `EXIT: 101` (missing types and functions).
- GREEN: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t2-green.log`
  - first line `ab39bfc52d4fe2abd332a31990c6ce0478b9354f`
  - focused test 14 passed, full lib 249 passed/22 ignored, clippy `-D warnings` clean;
    all `EXIT: 0`.

The first fix attempt failed `a_duplicate_state_key_is_refused` because the duplicate
scanner returned early and left the deserializer mid-map; the scanner now consumes the
whole object and reports the first duplicate found. No test was changed after the RED
commit.

## Files changed

- `desktop/crates/project/src/work_items/kinds.rs` — new module (implementation + tests).
- `desktop/crates/project/src/work_items/mod.rs` — `pub mod kinds;`.
- `desktop/crates/project/src/work_items/panel_definition.rs` — `canonical_project_path`
  visibility only, `fn` → `pub(super) fn`; no behavior change.

No changes to `check.rs` or how existing code reads `volume_limit`; no push, GUI or VM work.

## Self-review

- Every type, field name/type and function signature matches the brief verbatim.
- `volume_limit` is decoded from its unchanged `{path, max_mm3}` shape; existing readers
  (`check.rs`, `panel_definition.rs`, `panel_goal.rs`) are untouched.
- Malformed membership is never treated as absent: wrong JSON shape, explicit null for a
  top-level known member, duplicate known key, and invalid nested fields all return
  `KindError::Malformed` with the responsible member.
- Unknown top-level members survive `set_*` + `item_bytes`; the round-trip test covers it.
- Default-removal behavior is explicit: confirmed state, `Manual`, no source, no people,
  no alternatives, no choice, no target each remove their member.
- Readers are pure over bytes (no Git), so later policy/store/gate tasks can reuse them.
- Clippy with `-D warnings` and the full crate lib suite pass on the final commit.

## Concerns

- When both constraints are present the error names `volume_limit` (the first member);
  the reason mentions both. Downstream code should surface the reason, not only the member.
- Nested typed objects (`source`, each alternative, `choice`, `waiver`) also use
  `deny_unknown_fields`. A future writer adding a nested member makes this build report
  `Malformed` (deliberate per the brief; top-level unknown members remain preserved).
- `set_*` accept an already-built spec and do not re-validate (they return `()`); callers
  are expected to validate or construct from a reader. A non-finite `max_mm3`/`max_mm`
  passed directly to a setter serializes as JSON `null`, which the readers then refuse.
- Not specified by the brief and therefore not enforced: unique alternative ids,
  `choice.alternative` naming a listed alternative, non-empty `id`/`title`/`note`, and
  distinct waiver requirement ids. Task 3/6 can add policy-level checks.
- `MAX_ENVELOPE_MM` (1.0e6) and `MAX_ALTERNATIVES` (16) are private; later tasks that need
  the numbers should use the readers, or the constants can be exported when required.
- Root re-export of `kinds` names is intentionally omitted to avoid colliding with the
  already re-exported `integrate::Choice`.

## Report path

`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix/.superpowers/sdd/2026-12-11-agent-first-plan-1-project-layer/task-2-report.md`

---

# Fix round 1: nested duplicate keys and two path minors

**Status:** DONE (review finding fixed)

**Base:** Task 3 `8304927`, which added `work_items/policy.rs`; that file was not changed.
Only `desktop/crates/project/src/work_items/kinds.rs` changed.

## Commits

| Commit | Subject |
|---|---|
| `e04b271` | Test nested duplicates and stricter kind paths |
| `e0f3f33` | Refuse nested duplicate keys in typed kind fields |

## Finding fixed

Review finding: duplicate-key refusal was top-level only. `known_members` decoded nested
members from an already-collapsed `Value`, so a raw file with a duplicate constraint
`path`, `max_mm`, alternative `candidate` or waiver `candidate_tree` was accepted with the
last (possibly passing) value.

Fix: the reader now parses the definition into `BTreeMap<String, Box<RawValue>>`
(`parse_object`) and decodes every known member from its own raw JSON slice
(`decode`). Serde's derived `deny_unknown_fields` structs detect duplicate fields inside
the typed values before any map can collapse them. The existing top-level
`scan_duplicate_members` visitor remains for the kind's top-level members. The redundant
`RequirementMembers`/`DecisionMembers`/`GoalMembers` structs and `known_members` were
removed; explicit top-level `null` is still `Malformed`, not absent.

## Minors fixed

- `valid_delivery_target` now refuses an empty branch name (`refs/heads/`), empty path
  components (`refs/heads//main`, `refs/heads/main/`) and any `.` or `..` component, in
  addition to branches whose first component is `task` or `work`. `refs/heads/main` and
  `refs/heads/release/1.0` remain valid.
- `Source.path`, when present, must pass
  `panel_definition::canonical_project_path`; a failure is
  `KindError::Malformed { member: "source", .. }`. An absent path is still fine.

## Covering tests

- `a_nested_duplicate_key_is_refused` — duplicate `path` in `volume_limit`, duplicate
  `max_mm` in `envelope`, duplicate `candidate` in an alternative, and duplicate
  `candidate_tree` in a waiver. Each asserts the member named in `KindError`.
- `a_delivery_target_with_an_empty_or_dot_component_is_malformed` — empty target, `//`,
  trailing `/`, `./`, `/..`, `task`, `work` refused; `main` and `release/1.0` accepted.
- `a_source_path_must_be_canonical` — empty, absolute, `..`, `//`, drive-letter and `./`
  source paths refused; `docs/requirements.md` accepted; no path accepted.

No existing test was changed; the three new tests failed on the tests-only commit.

## Commands and output

RED `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t2-fix1-red.log`
(first line `e04b2715ca1aa5e6275675e5050fdd697077b9da`):

```
$ ... cargo test ... -p intcad-project --lib work_items::kinds --locked --offline
test result: FAILED. 14 passed; 3 failed; 0 ignored; 269 filtered out
EXIT: 101
```

GREEN `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t2-fix1-green.log`
(first line `e0f3f333ccad6b66f3b40b38e02bd3802a3729ef`):

```
$ ... cargo test ... work_items::kinds --locked --offline
test result: ok. 17 passed; 0 failed; 0 ignored; 269 filtered out
EXIT: 0

$ ... cargo test ... work_items::policy --locked --offline
test result: ok. 12 passed; 0 failed; 0 ignored; 274 filtered out
EXIT: 0

$ ... cargo clippy ... --tests --locked --offline -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.04s
EXIT: 0
```

Full crate lib suite on the fix commit: `264 passed; 0 failed; 22 ignored`, `EXIT: 0`.

## Remaining concerns

- Duplicate refusal applies to this task's typed members and the objects inside them.
  Duplicates of unrelated top-level members (including `kind` itself) still follow
  `serde_json`'s last-value behavior; they are outside Task 2's member list.
- `valid_delivery_target` implements the rules reviewed here, not full
  `git check-ref-format` (for example, it does not reject control characters or a
  `.lock` suffix). A branch that later reaches Git will be validated there.
- A duplicate nested member is reported as `Malformed` under the enclosing top-level
  member (`volume_limit`, `envelope`, `alternatives`, `choice` or `source`), which is the
  same member attribution callers already use for other nested errors.
