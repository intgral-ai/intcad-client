# Task 8 report — Evidence gate

Status: **DONE_WITH_CONCERNS** (the only concern is the soft size threshold: `gate.rs` is 592 lines total, 513 non-comment/non-blank lines; everything is implemented and verified).

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `6d238ab` (Task 7)
Fix commit: `3a5bb34208ef4671bdf393fdfe5a6586ea3b8896`

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `6249ac1de308b0bfe8fec3db94a95baf75ed912b` | Test the evidence gate for goal closure and delivery |
| Fix | `3a5bb34208ef4671bdf393fdfe5a6586ea3b8896` | Evaluate the evidence for closing and delivering a goal |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t8-red.log` — `work_items_gate` does not compile because `work_items::gate` is absent; the two changed Task 7 tests fail: `a_manual_requirement_is_uncovered` (`intcad.engine.single_box_envelope` != `intcad.manual`) and `a_sketch_design_is_not_checked` (volume refusal text != envelope refusal text).
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t8-green.log` — 26 gate tests pass, 20 check tests pass, full `cargo test -p intcad-project` summary lines, and a fresh clippy `-D warnings` run with exit 0.

## What was implemented

### `work_items/gate.rs` (new)

Public interface exactly as the brief: `RequirementVerdict`, `GateReport` (same fields and order), `evaluate(git, goal, candidate)`, `GateReport::{summary, reasons}`. Added `Serialize`/`Deserialize` to the verdict and report for Task 9's event payloads.

`evaluate`:

1. Validates `goal`, then **reopens the caller's location through `check::open_local_evidence`**. Every read and measurement uses that fresh exact-local handle; a partial clone is an error. `candidate` must be an exact commit (`check::exact_commit`), never a ref or abbreviation.
2. Reads the goal definition at the candidate (regular file, `parse_item`, matching id, kind `goal`). It also reads the goal at local `refs/heads/task/<goal>` and requires the candidate to descend from that tip. That makes the superset check below meaningful even for a hand-built candidate.
3. Compares `requires` sets: every requirement id at the goal task tip must still be linked at the candidate. Each dropped id gets `Malformed("the candidate drops a requirement of the goal")`.
4. For each candidate `requires` id, in link order:
   - absent at the candidate → `NotInCandidate`;
   - non-regular, unparseable, different id/kind, or typed-malformed → `Malformed(reason)` (always `parse_item` before `kinds::requirement`);
   - no local `task/<requirement>` → `NotInCandidate`;
   - walks the first-parent history of the requirement branch (1024 commits, then `Malformed("requirement history too long to verify")`) comparing the **blob id** of `.intcad/work-items/<id>/item.json` with the candidate's blob. No match → `Malformed("the candidate definition does not match the requirement branch")`;
   - pending state → `Pending` (a pending definition is not a constraint, even when an agent proposed it);
   - otherwise the commit that introduced that blob (via the factored Task 5 guard) must not be agent-attributed, else `Malformed`;
   - `measure_constraint` maps `Pass` → `Pass`, `Miss` → `Miss`, `NotChecked` → `Uncovered(first uncovered or "not checked")`, `Manual` → `Uncovered("no measurable constraint")`. `CheckError::Format`/`Missing` from one measurement becomes `Uncovered(text)`; Git/handle failures remain `Err`. The `Check` is kept whenever one exists.
5. A `Miss` or `Uncovered` becomes `Waived { decision }` only when a local `refs/heads/task/*` decision parses, its typed members are not malformed, it has a choice with a waiver whose `candidate_tree` equals the report's tree exactly, the waiver names the requirement, its links `resolves` that requirement, and the commit that **introduced the current choice** (bounded first-parent walk) is not agent-attributed. Pending, NotInCandidate and Malformed are never waivable.
6. Child tickets: local task refs whose definition is a ticket with `{rel: "parent", id: goal}`. Integrated means `git merge-base --is-ancestor <ticket tip> <candidate>`. A ref whose definition cannot be read but whose raw bytes mention the goal is listed as unintegrated.
7. Open decisions: `WorkItems::open_decisions_for` with the goal, child ticket ids, candidate requirement ids and goal-tip requirement ids. Additionally, any local task ref whose item bytes fail `parse_item`, or whose item names a different id than the ref, and whose raw bytes mention one of those ids is listed, so a wholly unreadable or mismatched decision ref cannot disappear (Task 6 review gap, hardened by one test). Ids are listed once, sorted.
8. `confirmed_requirements` counts `Pass`, `Waived`, `Miss`, `Uncovered`; `satisfied` keeps every non-Pending verdict at Pass/Waived and both lists empty. `reasons()` emits the specified lowercase fragments, including `the goal has no confirmed requirement` when the count is 0.

### `work_items/check.rs`

- `Manual` checks now use `MANUAL_METHOD = "intcad.manual"` with empty units.
- The envelope path uses `the local envelope method only covers a design with one box feature`; the volume path keeps its old text. The shared shape admission was factored into `single_box_shape`.
- `open_local_evidence`, `read_object` and `read_definition_at` are now `pub(super)` for the gate.

### `work_items/store.rs`

- Factored `latest_definition_commit` and `commit_is_agent_authored`; both `require_person_authored_latest_definition` (Task 5) and the gate use the same functions.
- Added `WorkItems::from_git` so the gate can call `open_decisions_for` on its already-verified exact-local handle without reopening a project manifest.

### `work_items/mod.rs`

- `pub mod gate;` and re-exports `evaluate`, `GateReport`, `RequirementVerdict`.

## Tests

New real-Git integration file `desktop/crates/project/tests/work_items_gate.rs` (26 tests). The brief's eight:

- `all_confirmed_requirements_pass` — volume + envelope pass, integrated ticket, empty reasons, summary.
- `a_miss_is_unsatisfied_until_waived_for_this_tree` — miss blocks, then a person's waiver for that tree passes while the measured miss stays in the report.
- `a_waiver_for_another_tree_does_not_count` — waiver for tree A is a pass on A and a miss on B.
- `a_pending_requirement_is_listed_and_not_counted` — agent-proposed pending definition stays Pending, count 0, satisfied true, informational reason.
- `an_unintegrated_ticket_blocks`.
- `an_open_decision_blocks`.
- `a_requirement_missing_from_the_candidate_is_reported`.
- `a_requirement_edited_only_on_the_goal_branch_is_refused`.

Required extras:

- `a_waiver_chosen_by_an_agent_does_not_count`.
- `a_waiver_for_a_requirement_the_decision_does_not_resolve_does_not_count`.
- `a_candidate_whose_goal_definition_dropped_a_requirement_is_unsatisfied` (exact dropped-reason verdict).
- `an_agent_check_report_does_not_turn_a_miss_into_a_pass` (a forged `pass` event in the candidate with a measured miss).
- `an_envelope_requirement_passes_and_misses_through_the_gate`.
- `a_non_primitive_design_is_uncovered_not_an_error` (also asserts the new envelope text).
- `an_unparseable_decision_mentioning_the_goal_blocks`.
- `a_goal_with_no_requirements_is_satisfied_but_has_no_confirmed_requirement` (satisfied true, count 0, informational reason, policy summary).

Additional anti-goal/edge tests:

- `an_agent_written_requirement_definition_is_refused` — an agent weakens a confirmed requirement; the candidate carrying it is Malformed.
- `a_malformed_requirement_makes_the_gate_unsatisfied`, `an_unreadable_requirement_makes_the_gate_unsatisfied`.
- `a_manual_requirement_blocks_until_a_person_waives_it` — Manual is uncovered; a person's waiver passes; the manual method is neutral.
- `an_agent_choice_stays_agent_written_after_a_person_edits_the_decision` — later human edits do not launder an agent choice.
- `a_waiver_on_a_remote_ref_does_not_count`, `a_malformed_decision_blocks`, `a_decision_with_a_mismatched_id_mentioning_the_goal_blocks`.
- `a_partial_clone_is_refused`, `a_candidate_not_on_the_goal_branch_is_refused`.

Two existing tests in `check.rs` were updated for the Task 7 review fixes (manual method/units, envelope refusal text).

## Verification

Environment: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`.

At `3a5bb34` (`p1-t8-green.log`):

- `cargo test -p intcad-project --test work_items_gate`: 26 passed.
- `cargo test -p intcad-project --lib work_items::check`: 20 passed.
- Full `cargo test -p intcad-project`: lib 285 passed / 22 ignored; `ticket_store` 18; `work_items_commands` 78 passed / 3 ignored; `work_items_gate` 26; `work_items_git` 107; `work_items_goal` 17; doc tests 0.
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0.

## Decisions and deviations to note

- **No history match is `Malformed`, not `Pending`.** The brief's parenthetical `(else Pending)` is read as applying to a matching definition that is not yet confirmed. Treating a shadow edit as Pending would let an agent edit a requirement only on the goal side and pass, directly violating the anti-goal; the required `a_requirement_edited_only_on_the_goal_branch_is_refused` test expects refusal.
- **Pending is checked before the agent-attributed guard.** Agents legitimately propose pending requirements, and a pending definition is not a constraint; marking agent-proposed pending definitions Malformed would wrongly block or contradict "does not affect satisfied".
- **Goal-tip ancestry is required.** The candidate must descend from the current local goal tip. This makes the superset check cover the branch being delivered and rejects a hand-built candidate that merely copies the goal item. Normal close/deliver candidates (goal tip or a merged review candidate with the goal tip as a parent/ancestor) satisfy it.
- `CheckError::Git`/`Action` from a single measurement remains a gate `Err`; `Format`/`Missing` (unsupported design, missing input path) becomes `Uncovered`, per binding decision 4. Missing Git objects are therefore never a pass.
- `GateReport` and `RequirementVerdict` derive `Serialize`/`Deserialize` for Task 9; the format version and event schema are unchanged.
- Four tests (`an_agent_choice_stays_agent_written_after_a_person_edits_the_decision`, `a_waiver_on_a_remote_ref_does_not_count`, `a_malformed_decision_blocks`, `a_decision_with_a_mismatched_id_mentioning_the_goal_blocks`) were added after the initial RED run and therefore land in the fix commit. They exercise the same pre-implementation failure (missing `gate`) but were not part of the RED commit.

## Concerns

1. `gate.rs` is 592 lines total / 513 non-comment lines, just past the task's soft ~500-line threshold. It is one focused module (evaluate + report + read helpers) and no other production file was restructured to compensate.
2. The 1024-commit requirement-history bound and the 1024 path-change choice bound are implemented but not covered by a dedicated large-history test; a faithful fixture would create >1024 commits and is disproportionate here.
3. The goal-tip ancestry rule is slightly stricter than a literal reading of decision 8's "merge-base" wording; see the rationale above.

No push, GUI, VM, remote server, or subagent was used.

---

# Fix 1 — adversarial review findings

Status: **DONE_WITH_CONCERNS** (all seven rulings are fixed and verified; the only concern is that `gate.rs` is now 765 lines total / ~667 non-comment lines, including its test module, above the task's soft ~500-line threshold).

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Base: `3a5bb34` (Task 8 first fix)
RED: `29fae4fcae65af334b7eee030233be67f8793914` — "Test the evidence gate review findings" (tests alone)
Fix: `abde42b0b2d20abbb92bdd680b909e7efa739da3` — "Close the evidence gate review findings"

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t8-fix1-red.log` — the integration test does not compile (`unreadable_items`, the spawn counter), the lib test target does not compile (the injected-limit test passes a sixth argument), and the policy detach test cannot run until the lib compiles.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t8-fix1-green.log` — 34 gate tests with the measured spawn count, the policy detach test, the waiver-bound unit test, the full `cargo test -p intcad-project` summary lines, and a fresh clippy with `-D warnings` (exit 0).

## Rulings

### R1 — every Miss/Uncovered goes through the waiver lookup

The `CheckError::Missing`/`Format` measurement path in `requirement_verdict` now returns `waive_or(waivers.get(requirement), Uncovered(text))` instead of returning the bare `Uncovered` before the lookup. `NotChecked`, `Manual` and `Miss` already shared `waive_or`. `CheckError::Git`/`Action` still return `Err` (fail closed), per the ruling.

New tests: `an_uncovered_measurement_error_is_waivable_by_a_person` (a missing envelope path produces a measurement error; a person's waiver for that exact tree makes it `Waived`) and `a_non_primitive_design_is_waivable_by_a_person` (the requested sketch-design case).

### R2 — only the requirement branch tip counts

`requirement_verdict` now compares the candidate blob with the tip blob from the one local-ref enumeration. The tip definition must be `Confirmed` and its introducing commit (via the shared `latest_definition_commit`) must not be agent-attributed. A different blob is checked against the path-limited first-parent history:

- older blob found → `Malformed("the candidate carries an older definition of this requirement; carry it again")`;
- never on the branch → `Malformed("the candidate's definition of this requirement is not from its own branch")`;
- path history beyond 1024 entries without a match → `Malformed("requirement history too long to verify")`.

A candidate carrying an older blob is not measured at all. A tip whose own state is Pending is still reported `Pending` (not a constraint, not counted), preserving the original design §3.3 and the required `a_pending_requirement_is_listed_and_not_counted` test. A tip that is Confirmed but agent-introduced remains `Malformed`.

New tests: `an_older_confirmed_requirement_does_not_count_until_carried_again` (older definition refused; the tightened tip passes after it is carried) and `a_requirement_definition_never_on_its_branch_is_refused`. `the_requirement_branch_tip_is_the_measured_limit` proves the tightened tip limit is the measured one (the older limit would have passed); this strengthening assertion was added with the fix commit, after the RED suite.

### R3 — goal-tip ancestry

Unchanged: the candidate must descend from the current local goal tip; `a_candidate_not_on_the_goal_branch_is_refused` still covers it.

### R4 — unreadable local item definitions

`GateReport` gains `pub unreadable_items: Vec<String>`. The single local-ref enumeration records a ref as unreadable when its item.json is missing or has a non-regular mode (symlink, tree, gitlink). The list is non-empty → `satisfied == false`, with reason `work item <id> cannot be read`. `reasons()` reports each id once (the refs are enumerated once and in ref-name order).

New tests: `a_deleted_item_definition_blocks` and `a_symlinked_item_definition_blocks` (the symlink is built with a temporary index and mode `120000`, no checkout). The store's `open_decisions_for` skip path was left untouched: the gate no longer needs that method (R6's single enumeration) and its own scan covers the unreadable case.

### R5 — agents cannot detach a ticket

`authorize_agent_edit` now compares the `parent` link ids of the parsed `before` and `after` items for any kind. An agent removing any `parent` link is refused with `only a person can detach a ticket from its goal`. The human path is unchanged.

New policy test: `an_agent_cannot_detach_a_ticket_from_its_goal` covers a single parent, removing one of two parents, a person detaching, and an agent retitling while keeping the parent.

### R6 — cost

- One `git for-each-ref` per `evaluate` (`local_tasks`), reused for the goal tip, tickets, decisions, waivers, unreadable items and requirement tips. The gate no longer calls `open_decisions_for`; the local decision scan is done in `open_decisions` over the same list (same semantics, including typed-malformed decisions, and the unparseable/mismatched-id mention fallback).
- The requirement success path is: candidate blob, tip blob (from the enumeration), one `latest_definition_commit` (`git log --no-show-signature --max-count=1 <tip> -- <path>`), then measurement. There is no `rev-list` and no per-commit walk.
- Older/foreign detection uses `git log --no-show-signature --first-parent --format=%H --max-count=1025 <tip> -- <path>`; only those path-changing commits are checked with `ls-tree` for the blob id (no `cat-file`).
- The waiver chooser uses the same path-limited log, newest to oldest, until the choice differs; more than 1024 path-changing entries → no waiver.
- `store::latest_definition_commit` now spells `--max-count=1` and disables signature display.
- A thread-local `#[cfg(debug_assertions)]` spawn counter in `git.rs` counts `git version` plus every `run_git_with` spawn; `git_spawn_count`/`reset_git_spawn_count` are visible to integration tests in debug builds. Release builds compile no counter and pay no per-spawn work. This is the minimal test hook; there was no existing goal-budget counter in this branch.
- **Measured spawn count: 58 Git commands** for the fixture with 2 requirements, 2 integrated tickets and 1 waiving decision, against the 80-command budget (`a_small_goal_evaluation_stays_within_the_command_budget`, `--nocapture` prints `gate Git spawns: 58`). The count is platform-independent; Windows only makes each spawn expensive.

The >1024 waiver bound is tested with an **injected limit of 3** (`a_choice_beyond_the_path_history_limit_does_not_count`) rather than a 1025-commit fixture: four real path-changing commits exercise the same bound and the same newest-to-oldest walk.

### R7 — one `mentions`

The gate's copy was removed; the only helper is `store::mentions`, now `pub(super)`.

## Verification at `abde42b`

Environment: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`.

- `cargo test -p intcad-project --test work_items_gate`: 34 passed (spawn count 58 printed).
- `cargo test -p intcad-project --lib work_items::policy::tests::an_agent_cannot_detach`: 1 passed.
- `cargo test -p intcad-project --lib work_items::gate::tests`: 1 passed (injected limit 3).
- Full `cargo test -p intcad-project`: lib 287 passed / 22 ignored; `ticket_store` 18; `work_items_commands` 78 passed / 3 ignored; `work_items_gate` 34; `work_items_git` 107; `work_items_goal` 17; doc tests 0.
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0.

## Concerns

1. `gate.rs` is 765 lines total / ~667 non-comment lines (including its ~100-line test module). The non-test code is ~560 lines, over the soft 500. The module is still one cohesive evaluator; no other production file was restructured to compensate.
2. A tip whose state is Pending remains `Pending` rather than `Malformed`, because the original required pending test and design §3.3 say pending is not a constraint. It is never measured or counted.
3. The spawn counter is `#[cfg(debug_assertions)]` rather than `#[cfg(test)]` so the integration test can see it; release builds have no counter or per-spawn atomic.
4. The waiver bound is tested with an injected limit of 3, not a 1025-commit fixture.
5. The gate no longer calls `WorkItems::open_decisions_for`; the same local-ref decision semantics are implemented over the single enumeration, so `open_decisions_for`'s own missing/non-regular skip path remains unchanged.
6. `the_requirement_branch_tip_is_the_measured_limit` was added in the fix commit (not the RED commit) as a strengthening assertion; every ruling-specific test was in the RED commit.

No push, GUI, VM, remote server, or subagent was used.

---

# Fix 2 — second adversarial review

Status: **DONE_WITH_CONCERNS** (all four open findings are fixed and verified; `gate.rs` is now 880 lines total / ~766 non-comment lines including its test module, well above the task's soft ~500-line threshold).

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Base: `abde42b` (Fix 1)
RED: `913a6a8b2c785d3622c850c3522777b934230f38` — "Test the evidence gate re-review findings" (tests alone)
Fix: `b8e2b37254e783a12ce71aff8ec673d983188c75` — "Close the evidence gate re-review findings"

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t8-fix2-red.log` — six integration failures (pending flip, agent side merge, deleted/symlink reason, non-commit tip, nested ref) and the lib compile failure for the missing `choice_is_person_made`.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t8-fix2-green.log` — 39 gate tests with the feature and both spawn counts, the policy/gate unit tests, full default and `test-support` summaries, and both clippy runs.

## Findings

### 1. Pending tip

- Gate: when the candidate matches the requirement tip and the tip is Pending, `prior_confirmation` walks the same bounded path-limited history. If any earlier version parses as a Confirmed requirement, the verdict is `Malformed("this requirement was confirmed and is now pending; a person must confirm it again")` (blocking, never waivable). A requirement that was never Confirmed stays `Pending`. More than 1024 path changes without a confirmed version is `Malformed("requirement history too long to verify")`.
- Policy: `authorize_edit` now runs `refuse_confirmed_to_pending` before the actor-specific rules. A Confirmed `before` with a Pending `after` is refused for people and agents with `a confirmed requirement cannot become pending; remove it from the goal instead`.
- Tests: `a_confirmed_requirement_flipped_to_pending_blocks` (a raw/legacy flip commit with no trailers; candidate carries the pending tip) and `policy::tests::a_confirmed_requirement_cannot_become_pending` (both actors; a person may still edit the title while keeping it Confirmed). The existing never-confirmed pending test still reports `Pending`.

### 2. `unreadable_items` scope

- `local_tasks` now considers only single-component `refs/heads/task/<id>` refs whose id passes `format::safe_id`; nested refs such as `refs/heads/task/a/b` are ignored entirely (not read, not listed).
- For a Work Item ref, `git cat-file -t` must say `commit`; a non-commit tip, a missing item.json or a non-regular item mode (symlink/tree/gitlink) is pushed to `unreadable_items`, never an `Err` and never skipped. The reason is now `work item <id> cannot be read; repair or remove the branch task/<id>`.
- An unreadable goal ref is reported in `unreadable_items` and leaves the report unsatisfied instead of turning the whole evaluation into an error; its tip requires are unknown, so the drop check is skipped and the report cannot pass.
- Tests: `a_non_commit_task_tip_blocks_without_an_error` (blob tip), `a_nested_task_ref_is_not_a_work_item`, plus the updated deleted/symlink reason assertions.

### 3. Merge laundering

- `path_versions` uses a plain path-limited `git log` (no `--first-parent`), with `--raw -m --no-abbrev --no-renames`. A side commit that changed the file stays visible even when a person merges it.
- `choice_is_person_made` reads every path-changing commit whose decision choice equals the current choice; if any of them is agent-attributed, the waiver does not count. The tip is included, so at least one matching commit is required.
- The requirement introducer stays `store::latest_definition_commit`, which is already plain `git log` (no first-parent) and is bounded with `--max-count=1`.
- Tests: `an_agent_side_choice_does_not_count_after_a_person_merges_it` (agent-attributed side commit, person merge → Miss) and `a_person_side_choice_counts_after_a_person_merges_it` (person side and person merge → Waived).

### 4. Cost on the mismatch path

- The older/foreign path now uses `path_versions`: one path-limited `git log --raw -m` returns each changed commit's resulting blob id, so there is no per-commit `ls-tree` or `cat-file` on that path. The pending-history and choice checks read blobs from those entries only, still bounded by 1024 commits.
- The spawn-budget test now has two cases against the same goal with 2 requirements, 2 integrated tickets and 1 waiving decision:
  - all requirements at their confirmed tips: **63 Git commands**;
  - one requirement carried at its older definition: **53 Git commands**.
  Both are below the 80-command budget.
- The >1024 waiver bound remains tested with the injected limit of 3 (four path-changing commits), now through `choice_is_person_made`.

### 5. Spawn counter

- The counter moved from `#[cfg(debug_assertions)]` to `#[cfg(any(test, feature = "test-support"))]` in `git.rs`. Nothing public exists in an ordinary debug build; release builds have no counter and no per-spawn work either.
- The integration test is gated with `#[cfg(feature = "test-support")]` and is run with:
  `cargo test -p intcad-project --features test-support --test work_items_gate -- --nocapture`
  (the project crate has no self dev-dependency; the feature is passed explicitly). The default `cargo test -p intcad-project` skips only this test (38 gate tests); the feature run executes all 39.

## Verification at `b8e2b37`

Environment: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`.

- Feature-targeted gate suite: 39 passed; printed spawn counts 63 (all confirmed) and 53 (older definition).
- Default full `cargo test -p intcad-project`: lib 288 passed / 22 ignored; `ticket_store` 18; `work_items_commands` 78 passed / 3 ignored; `work_items_gate` 38; `work_items_git` 107; `work_items_goal` 17; doc tests 0.
- Full `cargo test -p intcad-project --features test-support`: same counts with `work_items_gate` 39.
- `cargo clippy -p intcad-project --tests -- -D warnings`: exit 0, with and without `--features test-support`.

## Concerns

1. `gate.rs` is 880 lines total / ~766 non-comment (including its ~115-line test module), well above the soft 500. It remains one focused evaluator; no other production file was restructured to compensate.
2. The pending-history and choice checks read one blob per path-changing commit (bounded 1024). This is only on the pending/waiver paths; the ordinary confirmed requirement path remains one tip blob plus one introducing-commit log.
3. The merge tests exercise a person-attributed merge of a side branch; the no-first-parent log and the all-matching-choice rule are the security fix, not commit-date ordering.
4. The policy confirmed→pending test could not execute in the RED run because the lib test target also contained the deliberately failing `choice_is_person_made` compile test; it is verified green at the fix commit.
5. `unreadable_items` for a broken goal ref is implemented fail-closed but only non-goal broken refs are covered by the new tests.

No push, GUI, VM, remote server, or subagent was used.
