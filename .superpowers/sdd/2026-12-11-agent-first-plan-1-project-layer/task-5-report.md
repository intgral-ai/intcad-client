# Task 5 report — Confirm a requirement and carry it to its goals

Status: **DONE**

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `a3617f9`

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `87d18c347a1a21429ae1b52c3e583a7f21b2eabc` | Test confirming a requirement and carrying it to its goals |
| Fix | `5b6f45fb2478791262b13c8b22a762c54ec4ef44` | Confirm a requirement and carry it to the goals that need it |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t5-red.log` — `--lib work_items::store` fails because `test_hooks::set_before_carry_commit`, `confirm_requirement` and `carry_requirement` are absent; `--test work_items_git` fails to compile on the missing store methods (`confirm_requirement`, `carry_requirement`, `link_requirement`).
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t5-green.log` — the store unit tests (3), the full `work_items_git` binary (86 passed) with every new test listed `ok`, the full `cargo test -p intcad-project` summaries (lib 272 passed / 22 ignored; binaries 18, 78, 86, 17 passed; doc tests 0), and a fresh clippy run (`Checking intcad-project`) with `-D warnings` clean.

## What was implemented

### store.rs

- Added `pub struct Confirmed { pub requirement: Commit, pub carried: Vec<Commit>, pub skipped: Vec<(String, String)> }` beside `Commit`, re-exported from `work_items::mod`.
- `confirm_requirement(actor, id, seen)`:
  - validates the id, reads the local `task/<requirement>` tip, and refuses a stale `seen` with `StoreError::Conflict` before reading or writing anything;
  - loads the definition at that exact tip, `format::parse_item`, then `kinds::requirement` (a typed-malformed requirement is a typed refusal, not silently absent);
  - refuses an already-confirmed requirement with `this requirement is already confirmed`;
  - calls `policy::authorize(actor, Change::ConfirmRequirement { before })` (an agent gets `only a person can do this`);
  - sets `state: confirmed` and `confirmed_by: actor.account` through `kinds::set_requirement`, re-parses the serialized bytes, and commits with `commit_on_reviewed_tip` against the reviewed tip; subject `Work Items: confirm requirement`, blank line, `actor.trailers()`;
  - after the confirmation commit, discovers local goals with `discover()` (local `refs/heads/task/*` only), reads each linked goal definition at its tip, and carries the confirmation commit's exact `item.json` bytes to each goal with one compare-and-swap commit per goal (subject `Work Items: carry confirmed requirement <id>` + trailers);
  - a goal that moved during the carry is appended to `skipped` as `(goal id, "the goal changed; carry again")`, and the confirmation stays committed; other carry errors propagate.
- `carry_requirement(actor, goal, requirement, seen_goal)` (new public method, either actor may carry):
  - checks the goal tip against `seen_goal`, parses the goal definition and requires a `requires` link to the requirement;
  - reads the requirement branch tip, requires it to be a `Confirmed` requirement, and copies those bytes verbatim;
  - commits through `commit_on_reviewed_tip`; identical bytes make no commit and return the existing tip with `recorded: false`.
- `link_requirement(actor, goal, requirement, seen_goal)`:
  - checks the goal tip against `seen_goal`, parses the goal, refuses a repeated link with `this goal already requires that requirement`;
  - requires the requirement branch to exist and to parse as a requirement;
  - appends the `requires` link and authorizes `Change::Edit { before, after }`, so both actors may add and neither policy change is loosened;
  - when the requirement is already confirmed, the same single commit also writes the exact requirement bytes at `.intcad/work-items/<requirement>/item.json`; subject `Work Items: link requirement` + trailers.
- `linked_local_goals` skips and reports (never silently drops) a recognizably-goal branch whose typed goal members are malformed, with a reason beginning `the goal definition is malformed:`.
- Added the `BEFORE_CARRY_COMMIT` test-only hook (`test_hooks::set_before_carry_commit`) so a unit test can move a goal ref between discovery and the carry's compare-and-swap.

### mod.rs

- Re-exported `Confirmed`.

## Tests

Required integration tests in `desktop/crates/project/tests/work_items_git.rs`:

- `confirming_carries_the_definition_to_the_linked_goal` — one confirmation commit and one carry commit on the goal tip; exact subjects/trailers; carried bytes equal the confirmation commit bytes; `state` removed, `confirmed_by = alice`; the goal's own definition is unchanged.
- `an_agent_cannot_confirm` — `only a person can do this`; requirement branch unchanged and still pending.
- `a_stale_seen_tip_is_refused` — `StoreError::Conflict` fields; nothing written.
- `linking_a_confirmed_requirement_carries_it_at_once` — one commit on top of the goal tip containing both the link and the requirement bytes; agent attribution; requirement branch not moved.
- `a_pending_requirement_is_linked_but_not_carried` — link present, no requirement file on the goal commit, requirement still pending.

Additional integration tests:

- `confirming_an_already_confirmed_requirement_is_refused` — `this requirement is already confirmed`; branch unchanged.
- `carrying_identical_bytes_records_nothing` — `recorded: false`, same commit and tree.
- `linking_the_same_requirement_twice_is_refused` — `this goal already requires that requirement`; branch unchanged.

Unit tests in `store.rs` (real Git):

- `a_goal_that_moves_during_the_carry_is_skipped_and_can_be_carried_again` — the hook moves the goal after its tip was read; the confirmation succeeds with `carried` empty and the goal in `skipped` with the exact retry reason, then `carry_requirement` against the moved tip succeeds and copies the confirmation bytes.
- `a_goal_with_a_malformed_typed_definition_is_reported_as_skipped` — a goal whose `delivery_target` is malformed lands in `skipped` with a malformed reason; the branch is unchanged.

Verification (env: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`):

- Full `cargo test -p intcad-project` at `5b6f45f`: lib 272 passed / 22 ignored; integration binaries 18, 78, 86, 17 passed; doc tests 0.
- Fresh `cargo clippy -p intcad-project --tests -- -D warnings`: clean.

## Concerns / notes

1. `carry_requirement` copies the definition at the requirement branch **tip** (which must read Confirmed). Right after a failed carry that is the confirmation commit. If a person later edits a confirmed requirement, a retry carries the edited tip commit; the Task 8 gate accepts any commit of `task/<requirement>`, so the invariant still holds. The brief's "confirmation commit" bytes are used exactly by `confirm_requirement`.
2. `confirm_requirement` only reports goals it can recognise as goals: a local branch whose bytes do not parse as an item at all cannot be identified as a goal, so it is not listed in `skipped`.
3. A successful no-op carry (goal already holds identical bytes) is not added to `Confirmed.carried`, because that field is documented as one entry per goal branch updated. A direct `carry_requirement` call still returns the existing tip with `recorded: false`.
4. If discovering or carrying after the confirmation commit fails for a reason other than a moved goal (for example a Git error), `confirm_requirement` returns the error; the confirmation commit stays in place, as the decision requires for the moved-ref case.
5. New refusal texts are lowercase fragments without trailing periods: `this Work Item is not a requirement`, `this Work Item is not a goal`, `this requirement is already confirmed`, `this requirement is not confirmed`, `this goal already requires that requirement`, `this goal does not require that requirement`.

No push, GUI, VM, or subagent was used.

## Fix round 1 — carry guard and post-confirmation reporting

Status: **DONE**

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `ff20c2d09c0f6b35e0dc885c6f7c27da66f70a97` | Test carry guards and post-confirmation reporting |
| Fix | `3f119d3a74adc7675c7f0bb48b49b2c0dee7bf1c` | Guard carries and report post-confirmation failures |

Evidence:

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t5-fix1-red.log` — the lib test target does not compile because `test_hooks::set_after_confirmation_commit` is absent; the integration binary fails `an_agent_authored_latest_definition_is_refused` and `confirming_reports_unreadable_refs_that_mention_the_requirement`.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t5-fix1-green.log` — the store unit tests (5) and the new integration tests pass, the full `cargo test -p intcad-project` summaries pass (lib 274 / 22 ignored; binaries 18, 78, 92, 17), and a fresh clippy run with `-D warnings` is clean.

### Controller ruling: the branch tip binds, guarded by who wrote it

`carried_requirement_bytes` now resolves the requirement branch tip, reads and parses that definition, requires it to be `Confirmed`, and then `require_person_authored_latest_definition` runs `git log -1 --format=%H <tip> -- .intcad/work-items/<id>/item.json`, reads that commit's message, and applies `actor_of_commit`. An agent-attributed latest change is refused with `this requirement's latest definition was written by an agent; a person must confirm it`. The guard runs before every carry path: `confirm_requirement` (through `carried_requirement_bytes`), `carry_requirement` (same helper), and `link_requirement` (against the requirement tip it is about to copy). A person's later edit of a confirmed requirement is therefore the definition carried. `carry_requirement`'s doc comment now states that carrying needs no policy authorization of its own.

### Finding 1: partial success is always reported

Once `commit_on_reviewed_tip` returns the confirmation commit, `confirm_requirement` always returns `Ok(Confirmed)`. The read-back/guard (`carried_requirement_bytes`), goal listing (`linked_local_goals`), and every carry failure become `skipped` entries: the goal id for a single goal, `"*"` when the failure applies to no single goal (read-back or listing), with `error.to_string()` as the reason. A moved goal keeps the previous exact reason `the goal changed; carry again`. The caller always receives `Confirmed.requirement`, so a retry no longer loses the confirmation commit.

### Finding 2: unreadable local refs that mention the requirement

`linked_local_goals` now reads each local task ref's bytes. A ref whose definition `format::parse_item` cannot read (or whose id mismatches) is reported as `(<ref's id component>, "its definition cannot be read")` only when its raw bytes contain the requirement id (`mentions`, a byte-window search). Unrelated broken refs stay out of `skipped`. The `Confirmed` and `linked_local_goals` doc comments state exactly this and no longer claim that every goal is accounted for.

### Tests added

- `carry_requirement_refuses_a_pending_requirement` — exact `this requirement is not confirmed`; goal unchanged.
- `carry_requirement_refuses_a_malformed_requirement` — a requirement with `"state": 3` committed directly; refusal mentions the malformed member; goal unchanged.
- `an_agent_carry_is_attributed_to_the_agent` — agent trailers on the carry commit and `actor_of_commit` round-trips the agent.
- `a_persons_edit_of_a_confirmed_requirement_is_the_definition_carried` — a human `edit_as` after confirmation lands on the goal, not the original confirmation bytes.
- `an_agent_authored_latest_definition_is_refused` — a direct agent-attributed rewrite of the confirmed requirement makes both `carry_requirement` and `link_requirement` refuse with the exact text and leaves both goals unchanged.
- `confirming_reports_unreadable_refs_that_mention_the_requirement` — a broken ref containing the id is reported with `its definition cannot be read`; an unrelated broken ref is not.
- Unit: `a_non_conflict_carry_failure_is_reported_after_the_confirmation` — an unsafe Git configuration makes the carry fail after the confirmation; `Ok(Confirmed)` carries the confirmation and the goal in `skipped`.
- Unit: `an_agent_rewrite_after_the_confirmation_is_reported_after_the_confirmation` — the new `AFTER_CONFIRMATION_COMMIT` test hook rewrites the requirement as an agent between the confirmation and the carry; `Ok(Confirmed)` reports `("*", <guard text>)` and the goal is unchanged.

### Verification

- Full `cargo test -p intcad-project` at `3f119d3`: lib 274 passed / 22 ignored; integration binaries 18, 78, 92, 17 passed; doc tests 0.
- Fresh `cargo clippy -p intcad-project --tests -- -D warnings`: clean.

### Concerns

- The agent-authorship guard reads the latest commit whose `item.json` changed on `task/<requirement>`. An unattributed legacy commit (no trailers) is treated as not agent-attributed, matching `actor_of_commit`.
- `mentions` is deliberately a raw byte search; a broken non-goal ref that happens to contain the id will be listed as unreadable, per the controller's rule to keep the list bounded by the id rather than by ref kind.
- A failure after the confirmation no longer fails the call, so callers must inspect `Confirmed.skipped` (not just `carried`) to learn that a goal still needs a carry.

No push, GUI, VM, or subagent was used.
