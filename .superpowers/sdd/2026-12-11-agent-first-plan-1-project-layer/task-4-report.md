# Task 4 report — Create bases and attributed writes in the store

Status: **DONE**

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `e0f3f33`

## Commits

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `61db354fdab2dda220b16cfe40c684a80c97075c` | Test create bases and attributed writes in the store |
| Fix | `5d15446d1a496fb2f7753864f486543122127fee` | Create Work Items on the right base, attributed to their actor |

Evidence (first line is the commit SHA the log was taken at):

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t4-red.log` — actor/policy tests fail, `work_items_git` does not compile because `create_as`/`edit_as` are absent.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t4-green.log` — all six required integration tests and the four new unit tests pass, full `cargo test -p intcad-project` summaries, and clippy `-D warnings`.

## What was implemented

### store.rs

- Added `StoreError::Refused(String)` and `From<policy::Refusal>`; policy refusal text is carried unchanged.
- Extracted `prepare_create` from `create` (same validation, key allocation, bytes, branch collision check). `create` keeps basing on `Some("HEAD")` and keeps its exact message; `edit` is untouched.
- Added `create_as(actor, draft)`:
  - builds the definition bytes first, parses them with `format::parse_item` before any kinds reader;
  - refuses bytes whose id is not the id prepared for the new branch;
  - calls `policy::authorize(actor, &Change::Create { kind: prepared.kind, after })` before any write;
  - reads a goal's delivery target through `kinds::goal`;
  - chooses the base itself and commits with `Some(base)`;
  - commit message is the existing create subject, a blank line, then `actor.trailers()`.
- Added `edit_as(actor, item, seen, why)`:
  - checks `seen` against the task tip, then loads the original bytes from the tip for `item.id`;
  - refuses a definition naming another item (`... does not match ...`);
  - refuses a kind change with `a Work Item's kind cannot change` for both actors, before policy;
  - serializes and re-parses the caller's item, checking its id and kind, so policy never receives bytes of a different item;
  - calls `policy::authorize(..., Change::Edit { before, after })` before any write;
  - appends `actor.trailers()` to the existing edit subject (and after `why` when present).
- Added `base_for(kind, links)` plus private `base_for_target(kind, links, delivery_target)`:
  - goal with a typed target → `git.resolve(target)`;
  - goal without → default branch tip;
  - ticket with a `parent` link whose local `refs/heads/task/<id>` definition is a goal → that tip;
  - everything else → default branch tip.
- `default_branch_tip` reads the first `git worktree list --porcelain` entry (the main worktree) and resolves the branch it has checked out. A detached/bare first entry refuses with `the project has no default branch checked out`.

### policy.rs (Task 1–3 review fixes, each tested)

- Kind change now refuses with `a Work Item's kind cannot change` for both agents and people, instead of “malformed kind”.
- `authorize_create` parses the bytes and verifies the bytes' kind matches the caller's before reading typed members.
- `ChooseDecision` on a decision with malformed typed members is refused for a person too: `this decision has a malformed <member> member; repair it first` (invalid JSON → `item` member; wrong kind → `kind` member), instead of being treated as unresolved.

### actor.rs (Task 1 review fixes, each tested)

- `actor_of_commit` returns `None` for a final trailer paragraph with a duplicated `Work-Items-Actor` or `Work-Items-Agent` line, an agent line before the actor line, or an agent line before a later duplicate actor.
- `clean_name` refuses whitespace-only account and agent names (used by both `Actor::human` and `Actor::agent`).

## Tests

New required integration tests in `desktop/crates/project/tests/work_items_git.rs`:

- `a_ticket_under_a_goal_starts_from_the_goal_branch` — parent of the ticket commit equals the goal's task tip.
- `a_goal_starts_from_its_target` — parent equals the target branch tip, not `main`.
- `a_goal_without_a_target_starts_from_the_main_worktrees_branch` — a linked worktree on `side` bases a new item on the main worktree's `main` tip.
- `a_detached_main_worktree_has_no_default_branch` — exact refusal text.
- `an_agent_created_requirement_is_pending_and_attributed` — commit message round-trips to the agent actor; `kinds::requirement` reads `Pending`.
- `an_agent_cannot_edit_a_confirmed_requirement` — refusal text; task ref unchanged.
- `an_agent_cannot_remove_a_requires_link` — refusal text; task ref unchanged.
- `an_edit_as_refuses_a_kind_change_for_both_actors`.
- `an_edit_as_never_policies_a_definition_for_another_item`.
- `existing_create_still_bases_on_head_for_the_panel` — legacy create still parents on `HEAD` and has no actor trailers.

New unit tests:

- `work_items::actor`: `repeated_or_misordered_trailers_have_no_actor`, `whitespace_only_names_are_refused`.
- `work_items::policy`: `a_kind_change_is_refused_for_both_actors`, `choosing_in_a_malformed_decision_is_refused_for_a_person`.

Verification (env: `CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no `--target`):

- RED at `61db354`:
  - `work_items::actor`: 5 passed, 2 failed.
  - `work_items::policy`: 12 passed, 2 failed.
  - `--test work_items_git`: compile failure, `create_as`/`edit_as` not found.
- GREEN at `5d15446`:
  - Full `cargo test -p intcad-project`: all binaries passed (lib 268 passed / 22 ignored; integration binaries 18, 78, 77, 17 passed; doc tests 0).
  - New tests are listed as `ok` in the saved log.
  - `cargo clippy -p intcad-project --tests -- -D warnings`: clean.

## Concerns / notes

1. The brief fixes `base_for(&self, kind: &str, links: &[Link])`, which has no delivery target. The public method therefore selects the default branch for a goal; `create_as` passes the goal's typed `delivery_target` through the private `base_for_target`. Both paths are covered by tests, but the public signature cannot express the target case.
2. `create_as`/`edit_as` parse the definition bytes before the policy and re-check the parsed id/kind against the prepared/caller item. This is deliberate defense for the “policy never receives bytes of a different item” invariant, including a `CreateDraft.extra`/`Item.extra` member that collides with a core member.
3. `create` was refactored through `prepare_create`; `edit` was not changed. The existing store suite and the new panel-path test cover the legacy behavior.
4. `default_branch_tip` relies on Git's `worktree list --porcelain` ordering (main worktree first) and on the first entry naming a `branch`; detached and bare worktrees get the specified refusal.
5. `StoreError` gained a variant; existing wildcard matches (`is_identity`) and the build were checked by the full test run and clippy.

No push, GUI, VM, or subagent was used.

## Fix round 1 — reviewed-tip CAS, core extra members, id mismatch text

Status: **DONE**

| Role | Commit | Subject |
|---|---|---|
| RED (tests alone) | `0bf2930e013b9982badf9a0733761f87fab6cd34` | Test stale tips and core extra members in Work Items |
| Fix | `a3617f958d5fec8039243d98377a691f75ebc162` | Refuse Work Item writes when the reviewed tip moved |

Evidence:

- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t4-fix1-red.log` — lib test target fails to compile (`test_hooks` absent), and `a_draft_extra_cannot_set_a_core_member` fails.
- `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t4-fix1-green.log` — the new tests pass, full `cargo test -p intcad-project` summaries pass, and clippy is a fresh check (`Checking intcad-project`, not a cached no-op).

### Important finding: TOCTOU between `edit_as` authorization and the ref update

- Added `action::commit_on_ref_expecting(..., expected: Option<&str>, ...)`. It takes the writer lock, then compares the current ref target with `expected` before building a tree, creating a commit, or updating the ref. A mismatch returns `ActionError::RefMoved { ref_name, expected, found }` and writes nothing.
- `action::commit_on_ref` is now a thin wrapper passing `expected = None`, so every existing caller observes the same behavior.
- Added the private store helper **`WorkItems::commit_on_reviewed_tip`** in `store.rs`. It passes the reviewed tip as `expected` and maps `ActionError::RefMoved` to the existing `StoreError::Conflict { ref_name, expected, found }`. Tasks 5 and 6 should reuse this helper for their attributed writes.
- `edit_as` now commits through `commit_on_reviewed_tip(&ref_name, &tip, ...)`, where `tip` is exactly the revision whose bytes were loaded and authorized. The `seen` check remains as an early error, but the ref update is now compare-and-swap against the reviewed tip.
- Test: `work_items::store::tests::edit_as_refuses_a_ref_that_moved_after_authorization` (real Git). A test-only thread-local hook (`store::test_hooks::set_before_checked_commit`) simulates a person confirming the pending requirement after `edit_as` loaded and authorized the old tip, by committing the confirmed bytes with `action::commit_on_ref`. The edit is refused with `StoreError::Conflict` (expected = reviewed tip, found = confirm commit); the ref still points at the confirm commit and `kinds::requirement` still reads `Confirmed`.

### Spec tests and behavior

- `work_items::policy::tests::a_create_whose_kind_differs_from_its_bytes_is_refused_for_both_actors` covers `Change::Create { kind, after }` with a kind that disagrees with the bytes; both actors get `a Work Item's kind cannot change`.
- `a_draft_extra_cannot_set_a_core_member` (integration, real Git) covers every core member name (`v`, `id`, `kind`, `title`, `key`, `description`, `links`) in `CreateDraft.extra`. `create_as` refuses each with `extra cannot set <member>` before building bytes or creating a task branch. `create` (the legacy panel path) is unchanged.

### Minors

- Id mismatches no longer use `FormatError::Missing`; `edit_as`, `create_as`, and `load_at` return `StoreError::Mismatch("this definition is for another Work Item")`. The existing hostile-branch test now asserts that exact text.
- `KIND_CHANGE` lives only in `policy.rs` (`pub(crate)`) and is imported by `store.rs`; the duplicate constant was removed from the store.

### Verification

- Full `cargo test -p intcad-project` at `a3617f9`: lib 270 passed / 22 ignored; integration binaries 18, 78, 78, 17 passed; doc tests 0. All new tests are listed as `ok` in the green log.
- Fresh `cargo clippy -p intcad-project --tests -- -D warnings`: clean after touching `store.rs`.
- No push, GUI, VM, or subagent was used.

### Concern

- The pause point for the race test is compiled only for `cfg(test)` unit tests. It has no production effect, and the real compare happens in `commit_on_ref_expecting` under the writer lock.
