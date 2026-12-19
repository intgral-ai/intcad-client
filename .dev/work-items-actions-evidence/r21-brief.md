# R21 — Work Items tests clean up their temporary folders (port of PR #173, issue #165)

Tests-only task for PR #145. You work ONLY in
`/home/hyjing/Code/intgral/intcad-client-wi-botfix`, on a new branch
`feat/work-items-r21` created for you at `377ff580` (`<base>`: a local integration of
the current #145 head with two reviewed fixes). Local commits only; no other checkouts,
subagents, push, merge, CI, GUI, `intcad-e2e`. Your commits will be cherry-picked onto
the final branch, where other tasks are still adding tests to some of the same files:
keep each commit small and mechanical, one concern per commit, do not reformat or move
code, and put `desktop/SOURCES.tsv` hash updates in their own last commit.

## Why

Work Items tests create scratch Git repositories under the system temp directory and
leave them behind (`.keep()` on a `tempfile` directory, or a path leaked on purpose),
so repeated runs fill a tmpfs `/tmp` and leftovers from one run can disturb another.
Another team fixed this for the base branch in PR #173 (two commits, tests and test
support only): `f61dc1d3` "Keep Work Items test repositories owned through teardown"
and `e468b858` "Assert prepared definition lock results after Git exits". Their base is
older than this branch, so the change has to be ported, and this branch has about 21
more `.keep()` sites that need the same treatment.

## What to do

1. Port both commits (`git cherry-pick -x f61dc1d3 e468b858`; expect conflicts in
   `crates/project/src/work_items/action.rs`, `panel_history_change.rs`,
   `panel_history_snapshot.rs`, `crates/project/tests/work_items_commands.rs`,
   `tests/work_items_git.rs` and `SOURCES.tsv`). Resolve by keeping this branch's test
   logic and assertions and applying #173's ownership change to it. A reference
   resolution against an older state of this branch exists as commit `08cdf599`
   ("Local rehearsal only…", readable with `git show 08cdf599`); use it as a hint, not
   as an input. For `SOURCES.tsv` keep this branch's rows and recompute hashes at the
   end.
2. Convert every remaining test-only site that leaks a temp directory on this branch:
   `git grep -n '\.keep()' <base> -- desktop/crates/project desktop/apps/solidcraft/src desktop/crates/ui-egui`
   and any `into_path()`/`mem::forget`/hand-rolled `temp_dir().join(...)` created by a
   test and never removed (the review counted 21 `.keep()` in the project crate:
   `action.rs` 10, `contribution.rs` 2, `deliver.rs` 1, `git.rs` 1, `integrate.rs` 2,
   `panel_third.rs` 4, `test_support.rs` 1 — re-count; also check the host test
   fixtures under `apps/solidcraft/src/assistant_web/`). Each test owns its directory
   through a guard that lives until the last use, on success and on panic. Where a
   test deliberately keeps a directory for a child process or a later assertion, the
   guard must outlive that use — look at drop order (a `Panel`, `Git` handle, spawned
   child or worker thread that still uses the directory must be dropped/joined first).
3. Two remarks from our review of #173 to fix while porting:
   - `tests/common/mod.rs` (≈57–61): a failed cleanup on the normal path panics. On
     Windows an open handle or an antivirus scan can make a delete fail for a moment.
     Retry the removal briefly with backoff; if it still fails, report the leftover
     path on stderr and fail the test only where that is reliable (not on Windows).
     During unwinding keep the current behaviour (never mask the original panic).
   - `history_panel` returns a tuple `(Temp, Git, Panel, String)`; a tuple drops left
     to right. Return a small struct whose directory field is declared last (fields
     drop in declaration order), and adapt the callers.
4. This is tests and test support only. No production line changes: every hunk must be
   inside a `#[cfg(test)]` module, a `test-support`-gated item, `tests/`, or a `*_tests.rs`
   file. No assertion may be weakened or removed; no test deleted or ignored.

## Proof

- Before any change, on `<base>`: record the number of entries directly under the
  system temp directory (and under `$TMPDIR` if set) that the project tests create —
  run `cargo test -p intcad-project --features test-support` once and list what is new
  afterwards (names only, count). After your change: the same run leaves **zero** new
  entries. Do the same for the host suites you touched. Save both listings in the
  logs. (Other agents are running tests on this machine: identify your run's leftovers
  by their name pattern or by running with a private `TMPDIR` you create and remove —
  the private `TMPDIR` is the reliable way.)
- A deliberately failing probe (uncommitted, restored afterwards — say so in the log):
  make one converted test panic mid-way and show its directory is gone afterwards and
  the original panic message is what the run reports.
- `git diff <base>..HEAD --stat` plus a short per-file note in the report showing every
  hunk is test-only.

## Checks and handoff

Bash. `CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target
CARGO_BUILD_JOBS=4` (private to this checkout; never run `cargo clean`), cargo
`--manifest-path desktop/Cargo.toml --locked --offline`, no native `--target`. One host
suite per cargo invocation. Every recorded log starts with the SHA of a clean committed
tree (`test -z "$(git status --porcelain)"` before each recorded run), then the command,
output, and a last line `EXIT=<n>`; logs
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r21-*.log`. Run:
`-p intcad-project` default and `--features test-support`; host
`assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`, `new_project_`, `tickets_`; clippy
`-p intcad-project --tests -- -D warnings`; `python3 tests/test_product_attribution.py`;
`python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py "$PWD"`
(`stale=0 verbatim_changed=0`); `git diff --check <base>..HEAD`.
Report `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r21-report.md`:
conflicts and how each was resolved, the list of converted sites (file:line before →
after), drop-order decisions, the two review remarks, the leftover counts before/after,
the panic probe, anything you could not convert and why. Clean committed handoff.
Return only: status (DONE / DONE_WITH_CONCERNS / NEEDS_CONTEXT / BLOCKED), commits, a
one-line test summary, concerns.
