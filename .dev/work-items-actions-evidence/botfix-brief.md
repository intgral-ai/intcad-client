# PR #101 bot review: three findings still present (project crate)

The repository owner allows PR #101 (and its stacked PR #145) to merge once the bot
review comments are handled. An independent check of all 12 open Codex threads found 9
fixed and **3 still present** at the current heads. Fix those three.

- Your checkout: `/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch
  `feat/work-items-botfix`, clean at `0ade012a833e78298f1f65d7f713c9fc0455d0e5`.
  Local commits only. No push, merge, CI, GUI, subagents, other checkouts. Two other
  writers work in other checkouts at the same time; your commits are cherry-picked
  later, so keep each fix in its own small commit pair (tests-only, then fix) and touch
  only: `desktop/crates/project/src/work_items/{store,action,check}.rs`,
  `desktop/crates/project/src/command/work_items.rs`,
  `desktop/crates/project/tests/{work_items_git,work_items_commands}.rs`,
  `desktop/SOURCES.tsv`. In `action.rs` and `store.rs` change only the functions named
  below and add tests at the END of the existing test modules/files (another writer is
  editing other functions in those files). Do not touch `panel*.rs`, `git.rs`,
  `crates/ui-egui`, `apps/solidcraft`, locales or `packages/assistant-web`. If a fix
  truly needs one of those, stop and report.
- Paths below are relative to `desktop/`, line numbers at `0ade012`. Read the repo
  `AGENTS.md`. Full thread texts: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/pr101-bot-threads-2026-12-12.md`
  (threads 8, 10, 12); verdicts: `…/pr101-bot-threads-verdicts.md`.

## Findings (verdict text, verbatim)

**8. inspect cannot read events of a remote-only item (P2)**
- Claim/sequence: an item exists only under `refs/remotes/<remote>/task/<id>`; `work_item.list` and `load` find it, but `work_item.inspect` calls `events(id)`, which requires a local `refs/heads/task/<id>` and returns `StoreError::Missing`.
- B 0ade012: STILL PRESENT — `store.rs:736-744`, `command/work_items.rs:142-144`; panel still uses `events_at(found.tip)` at `panel.rs:2580`.
- Smallest remedy: `work_item.inspect` should call `store.events_at(id, &found.tip)` instead of `events(id)`.
- Test to pin it: `remote_only_item_inspect_reads_events_from_the_fetched_tip` — create/comment, delete the local task ref, leave `refs/remotes/origin/task/<id>`, then assert inspect succeeds and returns the event.

**10. seen-tip check races the writer lock (P2)**
- Claim/sequence: `edit` reads the tip and compares `seen`, then `commit_on_ref` takes the lock and rereads the tip as both parent and expected-old. If another writer commits in that gap, the stale edit is built on the newer tip and its full definition silently replaces the concurrent edit; no conflict is reported.
- B 0ade012: STILL PRESENT — `store.rs:830-841`, `action.rs:1193` and `action.rs:1226`; test at `tests/work_items_git.rs:494` only covers a sequential stale `seen`.
- Smallest remedy: pass `seen` into `commit_on_ref`, compare it with `base` after acquiring the lock, and use `seen` as the expected-old value; return `Conflict` on mismatch.
- Test to pin it: two `Store` handles/processes with a deterministic pause between the seen check and lock acquisition; the second `edit` must return `StoreError::Conflict` and leave the first commit as the tip.

**12. tree-only updates advance a checked-out task branch (P2)**
- Claim/sequence: user checks out `task/<id>`; a comment, edit or check calls `commit_on_ref`, which advances that branch without touching the index/worktree. The new event appears as a staged deletion, `Writer::begin` then rejects project actions as dirty, and an ordinary commit can drop the event again.
- B 0ade012: STILL PRESENT — `action.rs:1175-1226` (update at `action.rs:1226`); callers `store.rs:805`, `store.rs:852`, `check.rs:181` (also `store.rs:605`, `check.rs:278`).
- Smallest remedy: refuse `commit_on_ref` when `current_ref(git, ref_name)`, or route checked-out task branches through the checked-out publication path that updates index/worktree under the dirty check.
- Test to pin it: check out `task/<id>`, call `work_item.comment`/`edit`/`check`, then assert the index/worktree match the new tip, `git status` is clean, `Writer::begin` succeeds, and the event survives an ordinary commit (or the mutation is refused with an actionable error).

## Controller notes (binding)

- Verify each finding against the code yourself before fixing; if one is not
  reproducible by a test on the unmodified product, report that with the evidence
  instead of changing code.
- **8:** other callers of `events(id)` on an item obtained through `load`/`discover`
  have the same hazard — list them in the report (`git grep -n '\.events(' -- desktop/crates/project/src`);
  fix only command-layer read paths with the same sequence; do not change write paths'
  requirement for a local task ref.
- **10:** the same check-then-lock gap exists for every `commit_on_ref` caller that
  validates a tip before calling it (`store.rs:605`, `:805`, `:852`, `check.rs:181`,
  `:278`). Decide per caller whether it carries a caller-observed tip; where it does,
  the comparison must happen under the lock with that tip as expected-old. Keep the
  typed `StoreError::Conflict` (ref, expected, found) the callers return today; an
  append-only event (comment) that does not depend on a seen tip may keep building on
  the current tip. For the deterministic pause use a `cfg(test)`/`test-support` hook in
  the style already present in this crate (see the existing `set_test_*` hooks in
  `work_items/git.rs`); no sleeps, no production behaviour change.
- **12:** a task branch can be checked out in the main checkout **or in a linked
  worktree** (this product creates linked worktrees for editing copies; see
  `git grep -n 'worktree' -- desktop/crates/project/src/work_items/contribution.rs`).
  `current_ref` at `action.rs:600` — read what it covers. Choose between refusing with
  a typed, actionable error and synchronizing index+worktree under the existing dirty
  check, by reading which existing flows legitimately write a comment/edit/check to a
  task branch that is checked out somewhere (search the existing tests and
  `contribution.rs`/`integrate.rs`). Refusing must not break an existing supported
  flow; synchronizing must never overwrite uncommitted work and must go through the
  existing journal/recovery discipline. State the choice and the evidence in the
  report. If neither is safe within the allowed files, stop and report.
- Preserve: writer lock, `require_no_unfinished_action`, unsafe-configuration and
  identity checks, expected-old ref updates, post-update blob verification, actor
  trailers, bounded reads.

## Process

Bash. `export CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target CARGO_BUILD_JOBS=4`
(your own target; the first build is cold). Cargo `--manifest-path desktop/Cargo.toml
--locked --offline`, no native `--target`. Only build/test `-p intcad-project` (with
and without `--features test-support`); do not build the desktop app.
Per finding: tests-only commit → run → save behavioral RED
(`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/botfix-<n>-red.log`) →
fix commit → green log (`botfix-<n>-green.log`). Every log: full tested clean SHA on
line 1, the command, output, real `EXIT=<n>` last. A compile error or an
already-passing test is not RED — say which it is.
Final on the clean head: `cargo test … -p intcad-project`, the same with
`--features test-support`, `cargo clippy … -p intcad-project --tests -- -D warnings`
(logs `botfix-final-*.log`). Update working hashes (column 3 only) of changed indexed
files in `desktop/SOURCES.tsv`; check with
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`) and `python3 tests/test_product_attribution.py`;
`git diff --check 0ade012..HEAD`.
Report `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/botfix-report.md`:
per finding — reproduced or not, the sequence the test drives, the fix with path:line,
other callers audited, commands and results; then gaps. Clean committed handoff.
Return status (DONE / DONE_WITH_CONCERNS / NEEDS_CONTEXT / BLOCKED), commits, one-line
test summary, concerns.
