# Task 7 report — Envelope measurement

Status: **DONE**

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `974c627`
Fix commit: `6d238ab236b9d6ecfc36ad7ce9c81146b00bb9d4`

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `5482566aa8971960a1f671058459a0f3ef507f0f` | Test envelope measurement and the constraint dispatcher |
| Fix | `6d238ab236b9d6ecfc36ad7ce9c81146b00bb9d4` | Measure an outer envelope requirement |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t7-red.log` — the lib test target does not compile: `ENVELOPE_METHOD`, `measure_constraint`, `extents_from_bbox` and `Check.extents_mm` are absent (15 errors). No production code was changed in the RED commit.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t7-green.log` — the 20 `work_items::check` tests with every new test listed `ok`, the full `cargo test -p intcad-project` summary lines, and a fresh clippy run with `-D warnings` (exit 0).

## What was implemented

### `check.rs`

- `pub const ENVELOPE_METHOD: &str = "intcad.engine.single_box_envelope";`
- `Check` gains `extents_mm: Option<[f64; 3]>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`, so a check without extents serializes exactly as before.
- `pub fn measure_constraint(git: &Git, candidate: &str, goal: &str, requirement: &str) -> Result<Check, CheckError>`:
  - resolves `candidate` through the existing `exact_commit` entry check (as `measure_volume` does before `compute_volume`);
  - validates both ids, reads the goal and requirement definitions at the candidate through the shared `read_definition_at` (regular file, `format::parse_item`, id match);
  - requires the goal to link `requires` to the requirement (same `Missing` refusal as the volume path);
  - requires the requirement kind, then runs `kinds::requirement` on the original bytes before dispatching;
  - `VolumeLimit` delegates to the unchanged `compute_volume(..., single_box_volume)` and returns that check;
  - `Envelope` pins the constraint path and the requirement at the candidate, builds `Inputs` with `ENVELOPE_METHOD`, `units: "mm"`, `VOLUME_ENGINE`, `selection: "whole_design"`, executes `inspect.measure` once and reads the single body's `bbox` from the same reply, stores `max - min` per axis in `extents_mm`, leaves `measured: None`, and returns `Pass`/`Miss` by `extent <= limit + 1e-6` on X, Y, Z in order (no sorting);
  - `Manual` pins the requirement, leaves `paths` empty, and returns `CheckResult::Manual` with `uncovered: ["no measurable constraint"]`;
  - writes nothing (no evidence commit, no refs).
- `measure_box` now delegates to `measure_box_reply`, which returns the volume and the raw `bbox` from the same `inspect.measure` reply; the volume-only callers and their errors are unchanged. `single_box_envelope` reuses `require_single_box` and reads extents through `extents_from_bbox`; a missing/malformed/non-positive/non-finite bbox yields the uncovered fragment `bounding box unavailable`.
- `verify_volume_at` also compares `extents_mm` when matching a stored claim against the local recomputation.

### Other files

- `command/work_items.rs`: the reported-check constructor sets `extents_mm: None`; a caller's report can never supply a measured extent.
- `panel_history_snapshot.rs` and `tests/work_items_git.rs`: test struct literals include the new field.

## Engine reply shape

Confirmed at the pin by the passing tests: each measured body in `inspect.measure` carries
`{"bbox": {"min": [x, y, z], "max": [x, y, z]}}` (the same shape the MCP `Expect::compare`
and `measure_summary` read). For the 20×30×40 box the measured extents are `[20, 30, 40]`
within 1e-6. The bbox-absent path is implemented and unit-tested at the parser boundary; it
was not needed for this fixture, so the task is not reported with that concern.

## Tests

New tests in `check.rs`'s test module (each uses a 20×30×40 `solid.box` fixture unless noted):

- `an_envelope_that_fits_passes` — limits `[20,30,40]`, `Pass`, extents, method/units/version, path and requirement pins.
- `an_envelope_miss_on_one_axis_misses` — `[20,29,40]`, `Miss`, extents preserved.
- `axes_are_not_reordered` — `[40,30,20]`, `Miss` (sorting would wrongly pass).
- `a_limit_exactly_equal_to_the_extent_passes` — X limit exactly equals the X extent, others slack.
- `a_manual_requirement_is_uncovered` — `Manual`, `["no measurable constraint"]`, no extents, requirement pinned.
- `a_sketch_design_is_not_checked` — `NotChecked`; uncovered equals the volume path's `single_box_volume` refusal.
- `a_goal_that_does_not_require_it_is_refused` — `CheckError::Missing`.
- `the_volume_path_is_unchanged_through_measure_constraint` — the dispatcher returns a `Check` exactly equal to `recompute_volume`, measured `24000`, no extents.
- `a_check_without_extents_serializes_as_before` — a legacy JSON check round-trips byte for byte and has no `extents_mm`; a check with extents round-trips.
- `a_missing_or_invalid_bounding_box_has_no_extents` — absent, short, extra-element, non-numeric and non-finite bboxes all yield no extents.

The project crate's existing volume fixture is 2×3×4 mm; the brief's 20×30×40 fixture did
not exist, so this task adds one at the brief's values instead of rescaling.

Verification (env: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target
CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`):

- Targeted `--lib work_items::check`: 20 passed.
- Full `cargo test -p intcad-project` at `6d238ab`: lib 285 passed / 22 ignored; `ticket_store` 18 passed; `work_items_commands` 78 passed / 3 ignored; `work_items_git` 107 passed; `work_items_goal` 17 passed; doc tests 0.
- Fresh `cargo clippy -p intcad-project --tests -- -D warnings`: clean (exit 0).

## Concerns / notes

1. `VolumeVerification` now needs `#[allow(clippy::large_enum_variant)]`: `Option<[f64; 3]>` has no niche and grows `Check` past clippy's threshold. Boxing the check would change the public evidence API and the pinned `Check` shape, so the enum keeps the value and documents the suppression.
2. `measure_constraint` rejects a non-exact candidate via `exact_commit`, matching the public `measure_volume` entry. The brief did not spell this out; without it a caller could pass a ref that moves between reads.
3. `Manual` reuses `ENVELOPE_METHOD` / `"mm"` and pins only the requirement; the brief pinned the envelope inputs but not the manual ones. This keeps the dispatcher's method family and applicability stable if the requirement revision changes.
4. `VolumeLimit` is decoded through `kinds::requirement` before delegating, so the Task 2 bound (`max_mm3 <= 1e12`) applies. `compute_volume` itself only checked finite/nonnegative; every requirement the Task 2 setter can write is identical, and the equality test proves the resulting check matches the legacy path.

No push, GUI, VM, or subagent was used.
