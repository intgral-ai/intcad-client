# Task 6 report — Decisions and waivers

Status: **DONE**

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `3f119d3`

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `68e742cf3755447f4587bc7e2aff3387b14054ac` | Test opening decisions and choosing with a waiver |
| Fix | `974c627c3716bb7cbe0a775d96b30480c903c9e2` | Let an agent open a decision and a person choose, with a waiver for one candidate |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t6-red.log` — the lib test target does not compile because `open_decision` and `choose_decision` are absent; the `work_items_git` binary does not compile because `open_decision`, `choose_decision` and `open_decisions_for` are absent (45 errors).
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t6-green.log` — the store unit tests (6) with `choose_decision_refuses_a_ref_that_moved_after_it_was_read`, the full `work_items_git` binary (107 passed) with every new decision test listed `ok`, the full `cargo test -p intcad-project` summaries, and a fresh clippy run with `-D warnings` (exit 0).

## What was implemented

### store.rs

- `open_decision(actor, title, description, resolves, alternatives)`:
  - refuses an empty `resolves` with `a decision must say what it resolves`;
  - for each id, checks its local `task/<id>` definition: missing or unreadable → `a decision can only resolve an existing Work Item`; kind `decision` → `a decision cannot resolve another decision`; any other kind outside goal/ticket/requirement → `a decision can only resolve a goal, a ticket or a requirement`; allowed kinds become one `{rel: "resolves", id}` link each;
  - requires 1..=16 alternatives (`a decision needs at least one alternative`, `a decision offers at most 16 alternatives`), unique ids that pass `format::safe_id` (`each alternative needs its own id`, `an alternative id must be a safe name`);
  - a `candidate` must be a 40/64-char lowercase-hex commit object (`git cat-file -t`) reachable from a local `refs/heads/task/*` or `refs/heads/work/*` ref, checked with `git merge-base --is-ancestor` against at most 1024 refs; otherwise `an alternative's candidate must be a commit on a task or contribution branch`;
  - builds the typed `alternatives` member with `kinds::set_decision` and creates through the shared creation path, so the store picks the identity, key `D01`, and the default-branch base; commit subject `Work Items: open decision`, blank line, `actor.trailers()`.
- `choose_decision(actor, id, seen, alternative, reason, waive)`:
  - validates the id, reads the local task tip, refuses a stale `seen` with `StoreError::Conflict` before reading or writing;
  - loads the definition at that exact tip → `format::parse_item` → `kinds::decision` → `policy::authorize(Change::ChooseDecision { before })` (agent gets `only a person can do this`; a resolved decision gets `this decision is resolved; open a new one`);
  - requires `reason` to be one or more non-empty lines of at most 2000 bytes (`a reason is one or more non-empty lines of at most 2000 bytes`), and `alternative` to be one of the offered ids (`that alternative is not in this decision`);
  - with a waiver: the chosen alternative must have a candidate (`a waiver needs an alternative with a candidate`), `waiver.candidate_tree` must equal that commit's tree (`the waiver must name the chosen candidate's tree`), the requirement list must be non-empty and unique (`a waiver needs at least one requirement`, `a waiver names each requirement once`), and every waived id must be in the decision's `resolves` links and locally be a requirement (`a waiver can only name a requirement this decision resolves`);
  - writes `Choice { alternative, by: actor.account, reason, waiver }` through `kinds::set_decision`, re-parses the serialized bytes, commits with `commit_on_reviewed_tip` against the reviewed tip, subject `Work Items: choose in decision`, blank line, `actor.trailers()`.
  - reuses the Task 4 `cfg(test)` pause hook (`test_hooks::before_checked_commit`) immediately before the compare-and-swap, so the concurrent-move test can move the decision ref after load.
- `open_decisions_for(ids)`:
  - reads local task refs only (`discover()` filtered to `Source::Local`);
  - returns a decision only when it is a `decision` with a `resolves` link to any requested id and `kinds::decision` reports `choice == None`;
  - a typed-malformed decision that links one of the ids is returned with `Found.error` set (it blocks until a person repairs it); a decision whose `item.json` cannot be parsed at all has no readable links and is therefore not returned;
  - returns an empty list for an empty id list.
- Added private `local_item_kind(id)` (local task ref → parsed item → kind) and `candidate_on_task_or_work(candidate)`.
- Refactored `create_as` into a thin wrapper over private `create_as_subject(actor, draft, subject)`, so `open_decision` shares the exact creation path but uses its brief-mandated subject rather than `Work Items: create decision ...`. Base selection, policy, identity/key generation and `commit_on_ref` are unchanged for every existing caller.

No other module changed; `format` stays `v: 1`, `set_decision` only touches `alternatives`/`choice`, and unknown members survive.

## Tests

Required integration tests in `desktop/crates/project/tests/work_items_git.rs`:

- `an_agent_opens_a_decision_with_two_alternatives` — agent attribution, exact subject, default-branch parent, both `resolves` links, key `D01`, candidate round trip, no choice.
- `a_person_chooses_and_the_decision_becomes_read_only` — human choice and attribution, exact subject, choice fields, human and agent edits refused, choosing twice refused, branch unchanged.
- `an_agent_cannot_choose` — `only a person can do this`; branch unchanged, still unresolved.
- `a_waiver_must_name_the_chosen_candidates_tree` — wrong tree and candidate-less alternative refusals; branch unchanged.
- `a_waiver_cannot_name_a_requirement_the_decision_does_not_resolve` — an unresolved requirement and a resolved goal both refused with the exact text.
- `open_decisions_for_lists_only_unresolved` — open decisions found per id, resolved decision excluded, remote ref excluded, a typed-malformed decision returned with `error` set, empty ids empty.

Additional integration tests (one per refusal text beyond the six):

- `a_waiver_is_recorded_for_the_chosen_candidates_tree` (positive waiver round trip).
- `opening_a_decision_refuses_resolves_it_cannot_use` (empty, missing, decision target, unknown kind, unsafe id; refused opens create no branch).
- `opening_a_decision_needs_one_to_sixteen_unique_alternatives` (empty, 17, duplicate, unsafe id).
- `a_candidate_must_be_a_commit_on_a_task_or_contribution_branch` (missing object, main-only commit, then a `work/*` branch accepts it).
- `choosing_refuses_an_unknown_alternative`.
- `a_choice_reason_is_bounded_non_empty_lines` (empty, blank lines, blank middle line, 2001 bytes, positive multi-line).
- `a_waiver_needs_requirements_it_resolves_once` (empty and duplicate lists).
- `choosing_outside_a_decision_is_refused`.
- `a_stale_choice_is_refused` (conflict fields, branch unchanged).

Unit test in `store.rs` (real Git):

- `choose_decision_refuses_a_ref_that_moved_after_it_was_read` — the hook moves the decision branch after load and before the compare-and-swap; `StoreError::Conflict` names the reviewed tip and the moved tip, and the moved tip still has no choice.

Verification (env: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`):

- Targeted `--lib work_items::store`: 6 passed.
- Targeted `--test work_items_git`: 107 passed.
- Full `cargo test -p intcad-project` at `974c627`: lib 275 passed / 22 ignored; `ticket_store` 18 passed; `work_items_commands` 78 passed / 3 ignored; `work_items_git` 107 passed; `work_items_goal` 17 passed; doc tests 0.
- Fresh `cargo clippy -p intcad-project --tests -- -D warnings`: clean (exit 0).

## Concerns / notes

1. **Literal `create_as` delegation.** `open_decision` calls private `create_as_subject`, which is the body of `create_as`; `create_as` delegates to it with no override. Calling the public `create_as` literally would have produced the generic `Work Items: create decision ...` subject, contradicting the required `Work Items: open decision`. The base/policy/creation semantics are identical.
2. **Texts the brief does not pin.** These are new lowercase fragments, each tested: `a decision cannot resolve another decision`, `a decision can only resolve a goal, a ticket or a requirement`, `a decision needs at least one alternative`, `a decision offers at most 16 alternatives`, `an alternative id must be a safe name`, `a reason is one or more non-empty lines of at most 2000 bytes`, `a waiver needs at least one requirement`, `a waiver names each requirement once`, `this Work Item is not a decision`.
3. **Candidate scan bound.** The reachability scan truncates at 1024 local task/work refs (the existing `direct_history_branches` picker limit). A candidate reachable only from a ref beyond that bound is refused; this bounds the per-ref `merge-base` work on a hostile repository.
4. **Unparseable decisions.** `open_decisions_for` can report a typed-malformed decision (its `links` are readable), but a decision whose whole `item.json` does not parse has no readable `resolves` links, so it cannot be attributed to an id and is not listed. Unrelated broken refs are never listed.
5. **Waiver target requirement is local.** A waived id must exist as a local `task/<id>` requirement, matching `open_decision`'s local-only `resolves` rule.
6. `choose_decision` does not re-check candidate reachability when a waiver is recorded; it checks the exact tree of the chosen candidate as the brief requires.

No push, GUI, VM, or subagent was used.
