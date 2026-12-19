# PR #101 bot review: three remaining findings fixed

Status: **DONE**

- Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-botfix`
- Branch: `feat/work-items-botfix`
- Base: `0ade012a833e78298f1f65d7f713c9fc0455d0e5`
- Head: `a1199d0f5070d9d6857eef8ed20101a507f0ef23`
- Working tree: clean; local commits only (no push, merge, CI, GUI or subagents).
- Target: `CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target`, `CARGO_BUILD_JOBS=4`, `--locked --offline`, no native `--target`.

## Commits

| Finding | Tests-only | Fix |
|---|---|---|
| 8 remote-only inspect | `11c4471` Test inspect against an item that exists only on a fetched tip | `8f08639` Read inspect events from the tip load chose |
| 10 seen-tip race | `1ef732e` Test the edit seen-tip check racing the writer lock | `e31bd10` Check an edit's seen tip under the writer lock |
| 12 checked-out task branch | `3f7252f` Test task mutations against a checked-out task branch | `a1199d0` Refuse tree-only task updates while the branch is checked out |

## Finding 8 — inspect cannot read a remote-only item

**Reproduced: yes, behavioural RED.** At `11c4471` the test failed with
`BadParams { cmd: "work_item.inspect", msg: "`<id>` does not exist as a Work Item definition" }`
(`botfix-8-red.log`, `EXIT=101`). This is the production `StoreError::Missing` from
`events(id)`, not a compile failure or an already-passing test.

**Sequence the test drives** (`tests/work_items_commands.rs`,
`remote_only_item_inspect_reads_events_from_the_fetched_tip`): create an item and record a
comment; `update-ref refs/remotes/origin/task/<id> <tip>`; delete
`refs/heads/task/<id>`; call `work_item.inspect`; assert the item and the comment event come
from the fetched tip. `work_item.list`/`load` already found the item.

**Fix:** `desktop/crates/project/src/command/work_items.rs:143` now calls
`store.events_at(id, &found.tip)` instead of `store.events(id)`. `events_at` reads the exact
tip `load` validated, so divergent tips still fail in `load` before any event is read.

**Other callers audited:** `git grep -n '\.events(' -- desktop/crates/project/src` returns
one production caller, the `inspect` command above. `panel.rs:2580` already uses
`events_at(&discovery.id, &found.tip)`. `store.rs:744` remains the local-task-ref helper used
by writes/tests; write paths still require a local `refs/heads/task/<id>` as before. No other
command-layer read path has this sequence.

**Green:** `botfix-8-green.log`, `EXIT=0` at `8f08639`.

## Finding 10 — seen-tip check races the writer lock

**Reproduced: yes, behavioural RED.** At `1ef732e` the test failed because the stale edit
returned `Ok(Commit { recorded: true, ... })` instead of `StoreError::Conflict`
(`botfix-10-red.log`, `EXIT=101`). The competing edit's commit was silently overwritten by a
commit built on the newer tip.

**Sequence the test drives** (`tests/work_items_git.rs`,
`an_edit_rechecks_the_seen_tip_under_the_writer_lock`): create one item; load the same
`seen` tip into two `WorkItems` handles; arm the one-shot test pause; while the first edit is
paused before the lock, the competing handle calls `edit` with that `seen` and commits; the
first edit then runs with the now-stale `seen`. It must return `StoreError::Conflict` and
leave the competing commit as the tip and the item title "Competing writer".

The deterministic pause is a `cfg(any(test, feature = "test-support"))` thread-local hook
(`set_test_before_edit_commit`, `store.rs`) in the style of the existing `set_test_*` hooks in
`work_items/git.rs`, and a gated call in `WorkItems::edit`. It has no production behaviour;
it is present in the tests-only commit because a compile error is not behavioural RED. The
test itself is `#[cfg(feature = "test-support")]` because integration tests compile the crate
without `cfg(test)`.

**Fix:** `desktop/crates/project/src/work_items/store.rs:833` makes `edit` take the writer
lock before rereading the tip (`:834`), compare it with `seen` under that lock, and return
`StoreError::Conflict { ref_name, expected, found }` on mismatch. It then calls the new
`action::commit_on_ref_held` (`store.rs:856`) with the same lock, so the base read by the
commit is the tip just validated and cannot move. `desktop/crates/project/src/work_items/action.rs:1198`
adds `commit_on_ref_held`; the public `commit_on_ref` (`action.rs:1175`) acquires the lock and
delegates to it, preserving every existing caller's signature and behaviour.

**Other `commit_on_ref` callers audited:**

- `store.rs:605` (`create`): validates the new ref is absent, but passes
  `expect_absent = true`, which is rechecked under the lock. No caller-observed tip.
- `store.rs:805` (`comment`): reads the tip for the duplicate-action probe only; the event is
  append-only and does not depend on a seen tip, so it may build on the current tip.
- `store.rs:852` (`edit`): fixed as above.
- `check.rs:181` (`record_report`): reads the tip for the duplicate-action probe only; the
  event is append-only and does not depend on a seen tip.
- `check.rs:278` (`measure_volume`): creates an expected-absent `refs/intcad/checks/<id>` from
  an exact candidate commit; no caller-observed tip.

**Green:** `botfix-10-green.log`, `EXIT=0` at `e31bd10`. The existing sequential stale-seen
test still passes, and the whole `work_items_git` target passes (68 tests with the feature).

## Finding 12 — tree-only updates advance a checked-out task branch

**Reproduced: yes, behavioural RED.** At `3f7252f` the first `work_item.comment` returned
`Ok(Object { "recorded": true, ... })` while `task/<id>` was checked out
(`botfix-12-red.log`, `EXIT=101`). The ref advanced without touching the index/work tree.

**Sequence the test drives** (`tests/work_items_commands.rs`,
`task_mutations_refuse_a_checked_out_task_branch`): create an item, `git checkout task/<id>`,
then call `work_item.comment`, `work_item.edit` (with the checked-out tip as `seen`) and
`work_item.check`. Each must be refused with an actionable error; the ref, `HEAD`, index
tree and worktree tree stay at the original tip, `git status` stays clean, and
`action::Writer::begin` succeeds. No event is recorded. Finally the test checks out `main`,
adds a linked worktree at `task/<id>`, and asserts a command comment is refused as owned by
another worktree without moving the ref or dirtying that checkout.

**Choice: refuse, do not synchronize.** Evidence from the code and tests:

- `panel_definition.rs` already refuses editing a checked-out definition
  (`edit_target` returns `None` when `current_ref`, `publish_prepared` refuses with
  "switch off the task branch before editing its definition").
- The Tickets panel's own comment path (`panel.rs::record_comment`) already publishes through
  `action::publish_target`, the journaled checked-out publication path that installs the
  index and work tree under the dirty check; the linked-worktree test
  `panel_comment_requires_native_actor_and_the_seen_local_tip` shows an owning-checkout
  comment is recorded and another worktree is refused.
- Integration/delivery already publish task branches through
  `publish_target`/`publish_unchecked_out_target` (`integrate.rs:229`, `deliver.rs:266`,
  `deliver.rs:772`, `deliver.rs:830`), not `commit_on_ref`.
- No existing test or flow writes a comment/edit/check through `Store`/`commit_on_ref` to a
  task branch that is checked out. Refusing therefore does not remove a supported flow: the
  supported checked-out flow stays on the panel/publication path, and the command/assistant
  path now refuses instead of corrupting the checkout.

Synchronizing inside `commit_on_ref` would have meant duplicating the journaled
checked-out publication path (`publish_checkout`) for tree-only callers and would have to
invent a recovery/refusal contract for `check.rs` and `create`, outside the allowed function
fence; refusal is the smaller safe change.

**Fix:** `desktop/crates/project/src/work_items/action.rs:1220-1225` in
`commit_on_ref_held`: for local (`refs/heads/`) refs it refuses when `current_ref(git,
ref_name)` is true with "``<ref>`` is checked out; switch off the task branch before recording
Work Items changes", and calls `ensure_target_checkout` so a branch owned by a linked worktree
is refused with the existing "checked out in another worktree; finish the operation in that
checkout" message. `current_ref` covers only this checkout's HEAD; `ensure_target_checkout`
covers registered linked worktrees and in-progress rebase/bisect markers. Non-head refs
(`refs/intcad/checks/...`) keep their previous tree-only behaviour. All three callers
(`Store::comment`, `Store::edit` via `commit_on_ref_held`, and `check::record_report`) are
covered by the same guard; `Store::create` writes a new ref and is unaffected.

**Green:** `botfix-12-green.log`, `EXIT=0` at `a1199d0`.

## Final checks on `a1199d0` (clean)

- `cargo test --manifest-path desktop/Cargo.toml --locked --offline -p intcad-project`:
  all green (`botfix-final-test.log`, `EXIT=0`): 270 lib tests (23 ignored), 11
  page-error-summary, 18 ticket-store, 80 command (3 ignored), 67 git, 17 goal, 1 doc-test.
- Same with `--features test-support`: all green
  (`botfix-final-test-test-support.log`, `EXIT=0`); the git target runs 68 tests including
  the race test.
- `cargo clippy ... -p intcad-project --tests -- -D warnings`: clean
  (`botfix-final-clippy.log`, `EXIT=0`); also clean with `--features test-support`
  (`botfix-final-clippy-test-support.log`, `EXIT=0`), which compiles the gated race test.
- `python3 .dev/work-items-actions-evidence/inventory-audit.py "$PWD"`:
  `INVENTORY rows=1319 checked=1316 stale=0 verbatim_changed=0` (`EXIT=0`).
  No changed file is a `desktop/SOURCES.tsv` row (the Work Items store/action/check, command
  and test files are not indexed there), so no column-3 hash changed and `SOURCES.tsv` is
  unchanged. The audit is still clean.
- `python3 tests/test_product_attribution.py`: 14 tests OK (`EXIT=0`).
- `git diff --check 0ade012..HEAD`: clean (`EXIT=0`).

All RED/green/final logs are in
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/` and each has the tested full
SHA on line 1, the command, the output and a real `EXIT=<n>` last.

## Gaps

- Finding 12 is an explicit refusal on the command/assistant path, not synchronization. A
  caller that checks out `task/<id>` before `work_item.comment`/`edit`/`check` must finish
  or switch off that checkout first; the message says so. The panel's checked-out comment
  path and the integration/delivery publication path are unchanged.
- The finding-10 test pause is test-only (`cfg(any(test, feature = "test-support"))`) and is
  not part of a normal build. It is introduced in the tests-only commit so the RED run is
  behavioural rather than a compile error; the fix commit keeps it only for future tests.
- No GUI, desktop app, push, merge or CI was run, per the brief. Only `-p intcad-project`
  was built/tested.
