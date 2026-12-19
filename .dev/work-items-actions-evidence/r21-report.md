# R21 report — Work Items tests own their temporary folders

- Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-botfix`
- Branch: `feat/work-items-r21`
- Base: `377ff580`; head: `574fd6ac`
- Status: **DONE_WITH_CONCERNS** (see Concerns; all required checks pass)

## What changed

Tests and test support only. Every hunk is inside `#[cfg(test)]`, a `#[cfg(test)]`-gated
item, a test-support module, `tests/`, or a `*_tests.rs` file. No production line changed.
No test was deleted or ignored; no assertion was removed or weakened.

`git diff 377ff580..HEAD --stat`:

```
 desktop/SOURCES.tsv                                |   4 +-
 desktop/apps/solidcraft/src/assistant_web.rs       |   4 +
 .../solidcraft/src/assistant_web/goal_tests.rs     |  61 +++---
 .../src/assistant_web/new_project_tests.rs         |  71 +++----
 .../solidcraft/src/assistant_web/test_support.rs   |  58 ++++++
 .../assistant_web/work_items_contribution_tests.rs |  17 +-
 .../src/assistant_web/work_items_read_tests.rs      |  17 +-
 .../src/assistant_web/work_items_record_tests.rs   |  75 +++----
 desktop/crates/project/src/project/tickets.rs      |   4 -
 desktop/crates/project/src/work_items/action.rs    | 227 +++++++--------------
 desktop/crates/project/src/work_items/check.rs     |   6 +-
 .../crates/project/src/work_items/contribution.rs  |  35 +---
 .../crates/project/src/work_items/deliver.rs       |  13 +-
 .../crates/project/src/work_items/git.rs            |  47 ++---
 .../crates/project/src/work_items/integrate.rs      |  19 +-
 .../crates/project/src/work_items/lock.rs           |  15 +-
 .../project/src/work_items/panel.rs                | 139 +++++--------
 .../project/src/work_items/panel_definition.rs     |  41 ++--
 .../crates/project/src/work_items/panel_goal.rs     |   5 -
 .../project/src/work_items/panel_history_change.rs |   4 -
 .../src/work_items/panel_history_snapshot.rs        |   3 -
 .../crates/project/src/work_items/panel_third.rs    |  28 +--
 .../crates/project/src/work_items/test_support.rs  |  70 +++----
 desktop/crates/project/tests/common/mod.rs         |  79 +++++++
 desktop/crates/project/tests/work_items_commands.rs | 131 +++++-------
 desktop/crates/project/tests/work_items_git.rs     | 121 +++--------
 desktop/crates/project/tests/work_items_goal.rs    |  14 +-
 27 files changed, 543 insertions(+), 765 deletions(-)
```

## Ported commits and conflict resolutions

Cherry-picked with `-x`:

1. `984c2a6c` Keep Work Items test repositories owned through teardown (source `f61dc1d3`)
2. `84a73c2b` Assert prepared definition lock results after Git exits (source `e468b858`)

`e468b858` applied cleanly (one hunk in `work_items/git.rs`).

`f61dc1d3` conflicts and resolutions:

- `desktop/SOURCES.tsv` — kept this branch's `crates/project/src/project/tickets.rs` row
  (the ported hunk only changed its working hash). Recomputed hashes at the end in the
  inventory-only commit.
- `desktop/crates/project/src/work_items/action.rs` — resolved by rerere; the resolution
  removes only the branch's hand-written `std::fs::remove_dir_all(root)` cleanup lines and
  keeps every test and assertion. `.keep()` sites were left for the per-file conversion.
- `desktop/crates/project/src/work_items/panel_history_change.rs` — kept this branch's whole
  block (including the extra `undo_prepare_and_publish_keep_their_spawn_budget` test and all
  spawn-budget assertions); removed only the ownership `remove_dir_all(root)` line.
- `desktop/crates/project/src/work_items/panel_history_snapshot.rs` — kept this branch's
  assertion `error.details().contains("single-parent")`; removed only the ownership
  `remove_dir_all(root)` line. #173's `error.contains(...)` spelling was not adopted.
- `desktop/crates/project/tests/work_items_commands.rs` — kept this branch's
  `#![allow(clippy::cloned_ref_to_slice_refs)]`, `settle_read`, `checked_out_delivery` and
  its extra delivery tests. Adopted the ported `project() -> (Temp, Session)` and
  `history_panel` guard; changed `checked_out_delivery` to return the owner as its last
  tuple element; converted the sibling `other` worktree to its own guard; deleted the
  hand-written removals inside that block.
- `desktop/crates/project/tests/work_items_git.rs` — kept this branch's
  `delivery_undone` refusal test (`Situation::from(&error).code() == "delivery_undone"`,
  "delivery was undone", "the refused review wrote nothing") instead of #173's
  "delivered before" variant; merged the branch's imports with `mod common`/`Temp`.
  The branch's still hand-rolled `temp_dir()` fixtures kept a local counter until their
  own conversion commit.

To keep the ported commit green while the remaining 21 `.keep()` sites were unconverted, the
ported `Temp` temporarily kept a `keep()` shim; `fd00ee5a` removes it after the last
conversion. That shim is test support and `mem::forget` appears nowhere at HEAD.

## Converted sites (base line → head line)

The 21 `.keep()` sites counted by the review, plus the additional branch-only sites:

| Base | Head | What now owns it |
|---|---|---|
| `action.rs:4968` | `action.rs:4968` | `scratch_project` returns `Temp`; 59 callers keep it (`_parent`) |
| `action.rs:5183` | `action.rs:5178` | snapshot-plain guard |
| `action.rs:5188` | `action.rs:5183` | snapshot-unborn guard |
| `action.rs:5211` | `action.rs:5206` | snapshot nested-build guard |
| `action.rs:5219` | `action.rs:5214` | snapshot-outside guard |
| `action.rs:6597` | `action.rs:6555` | snapshot-baseline guard |
| `action.rs:6648` | `action.rs:6604` | editor-state-outside guard |
| `action.rs:7100` | `action.rs:7044` | archive-outside guard |
| `action.rs:7333` | `action.rs:7268` | read-cap guard |
| `action.rs:7952` | `action.rs:7866` | per-label config guard |
| `contribution.rs:835` | `contribution.rs:835` | Fixture `parent` guard, last field |
| `contribution.rs:1343` | `contribution.rs:1327` | user directory guard |
| `deliver.rs:999` | `deliver.rs:999` | fixture owner last: `(PathBuf, Git, Confirm, Temp)` |
| `git.rs:2661` | `git.rs:2654` | old-Git floor guard |
| `integrate.rs:1323` | `integrate.rs:1323` | integration-owner-outside guard |
| `integrate.rs:1359` | `integrate.rs:1357` | admin-outside guard |
| `panel_third.rs:71` | `panel_third.rs:71` | `test_repo` owner last |
| `panel_third.rs:168` | `panel_third.rs:169` | third-outside guard |
| `panel_third.rs:187` | `panel_third.rs:186` | third-storage-outside guard |
| `panel_third.rs:224` | `panel_third.rs:220` | third-saved-outside guard |
| `tests/work_items_goal.rs` (Project root, manual Drop) | `tests/work_items_goal.rs:61` | `Temp` last field; manual Drop removed |
| `test_support.rs:49` | `test_support.rs:13` | `scratch_repo()` returns `Temp` |

Additional test-only temp folders that were hand-rolled/kept on this branch:

- `action.rs:5850` archived-publication fixture returns its owner last.
- `integrate.rs:1302` `conflicting_repo` returns its owner last.
- `panel.rs:3242` `work_items_repo` returns its owner last (22 callers).
- `panel_definition.rs:863` `requirement_project` returns its owner last (10 callers).
- `panel.rs:2782` identity-scope folder; `panel.rs:3454` `linked_worktree` owns its checkout.
- `lock.rs:419` linked-worktree copy.
- `tests/work_items_commands.rs:67` command project; `:1048`/`:4054` linked worktrees;
  `:1685` `HistoryPanel` struct (review remark 2).
- `tests/work_items_git.rs:706,731,1009,1437,1456,1479,1498,1609` aliases, outside folders,
  parent projects and the nested build folder; local `COUNTER` removed.
- Assistant host tests: `goal_tests.rs:79,237,1047,1343,1890`;
  `work_items_record_tests.rs:71,261,606,792,2698`;
  `work_items_read_tests.rs:51`;
  `work_items_contribution_tests.rs:66,189`;
  `new_project_tests.rs:27,485,876,950,1248,1381,1499,1616,1722,2677,2746,2810,2813`.
- `desktop/apps/solidcraft/src/assistant_web/test_support.rs` is the shared host-test guard
  (`#[cfg(test)]` module declared in `assistant_web.rs:1265`).

## Drop-order decisions

- Project struct fixtures put the guard **last**, after `Git`/`Panel`/`Confirm`/data:
  `contribution::Fixture` (`parent`), `tests::DeliveryChangeFixture` (`root`),
  `tests::HistoryPanel` (`root`), `tests/work_items_goal.rs::Project` (`root`).
- Fixtures that must keep a path for many callers return `(PathBuf, …, Temp)` with the owner
  last: delivery, definition, third-result, integration, command checked-out delivery,
  archived publication, panel repository. Callers bind the path copy first and the guard last.
- `scratch_project` keeps its guard first in the tuple, but callers bind `_parent` first, so
  Rust drops the later `Git`/panel locals before it; explicit `drop(parent)`/`drop(building)`
  only appears where the old test released the folder before reusing the name for the next case.
- Host structs keep `root: PathBuf` for the existing path code and add `root_owner: Temp` as
  the last field (`Goal`, `Contribution`, `ReadHost`, record `Host`, New Project `Host`).
  `Goal` also stores `worktree_owners: Vec<Temp>` so contribution worktrees survive until the
  worktree removal/prune in `Drop`.
- Guard drops during unwinding are best-effort and never replace the original panic.

## Review remarks

1. `tests/common/mod.rs` cleanup — `8b0671ec`. On the normal path the guard retries
   `remove_dir_all` five times with 25/50/100/200 ms backoff and treats `NotFound` as success.
   If it still fails it prints `failed to remove <path>: <error>` to stderr and panics only on
   non-Windows platforms; on Windows it reports and returns. During unwinding it performs one
   best-effort removal and never masks the original panic.
2. `history_panel` — `fd0cf8ea`. It now returns
   `struct HistoryPanel { git, panel, item, root: Temp }` with the directory field last;
   all nine callers bind the fields in that order. The tuple is gone.

## Proof

Private `TMPDIR` was created fresh for each run and removed afterwards, so other agents'
leftovers were never counted.

### Project tests

- Baseline at `377ff580`, `cargo test -p intcad-project --features test-support`
  (`r21-baseline-project-support.log`): before 0 entries → **20 new entries**, names:
  `intcad-wi-cmd-*` (11), `intcad-work-items-repo-*` (7), `intcad-wi-clone-*`,
  `intcad-wi-init-*`, `intcad-wi-remote-*`.
- At `1d27eac0` (`r21-after-project-support.log`) and at final `574fd6ac`
  (`r21-after-final-project-support.log`): **0 new entries**.
- Default feature set at `1d27eac0` (`r21-after-project-default.log`): **0 new entries**.
- Test results: lib `279 passed, 23 ignored`; integration binaries `13, 18, 80 (3 ignored),
  68, 17, 1 passed`; no failures.

### Host suites

Baseline logs use the last code commit before the host edits; host files were unchanged from
the base at that point. After logs use `1d27eac0`; `574fd6ac` only touches `SOURCES.tsv`.

| Suite | Baseline leftovers | After leftovers | Tests after |
|---|---|---|---|
| `assistant_web::goal_tests` | 1 (`intcad-goal-second-*`) | **0** | 128 passed |
| `assistant_web::work_items_record_tests` | 2 (`intcad-record-identity[-ipc]-*`) | **0** | 94 passed, 1 ignored |
| `assistant_web::work_items_read_tests` | 0 | **0** | 10 passed |
| `new_project_` | 6 (`new-project-identity*`, `identity-*`, `detached-identity`, `no-git`) | **0** | 55 passed |
| `tickets_` | 1 (`intcad-record-identity-ipc-*`) | **0** | 85 passed |
| `assistant_web::work_items_contribution_tests` (touched, extra check) | not run | **0** | 10 passed |

The record baseline run once failed `a_failed_recovery_keeps_the_goal_hold_and_a_successful_one_clears_it`
at `work_items_record_tests.rs:228` while all other tests passed; the same suite at the same
code state then passed 94/94. It is a timing-sensitive recovery-hold test, unrelated to the
folder change, and the after logs are green.

Logs: `r21-host-goal-baseline.log`, `r21-host-record-baseline.log`,
`r21-host-read-baseline.log`, `r21-host-newproject-baseline.log`,
`r21-host-tickets-baseline.log`; after: the matching `*-after.log` files plus
`r21-host-contribution-after.log`.

### Panic probe

`r21-panic-probe.log` (deliberately uncommitted, restored with `git checkout --` immediately;
the log records this). One `panic!("R21 probe: the original panic message after the guard
exists")` was inserted after `scratch_project()` in
`work_items::action::tests::adoption_records_an_external_save_and_ignores_editor_artifacts`.
The run reports exactly that panic, `test result: FAILED`, and the private `TMPDIR` is empty:
`after-entries=0`, `adopt-external-leftovers=0`.

## Checks

All on clean committed trees; logs under `.dev/work-items-actions-evidence/`.

- `cargo test -p intcad-project` (default and `--features test-support`): green, see above.
- Host suites: green, zero leftovers, see above.
- `cargo clippy -p intcad-project --tests -- -D warnings`: `EXIT=0`
  (`r21-clippy-project.log`).
- `python3 tests/test_product_attribution.py`: 14 tests OK, `EXIT=0`
  (`r21-product-attribution.log`, `r21-product-attribution-final.log`).
- `inventory-audit.py "$PWD"` at final: `stale=0 verbatim_changed=0`, `EXIT=0`
  (`r21-inventory-audit-final.log`). Before the SOURCES commit it reported the two expected
  stale rows (`assistant_web.rs`, `project/tickets.rs`), which is why the hashes were
  recomputed.
- `git diff --check 377ff580..HEAD`: `EXIT=0` (`r21-diff-check-final.log`).

## Not converted, and why

- `apps/solidcraft/src/account.rs`, `apps/solidcraft/src/work_item_editor.rs`,
  `crates/project/src/path.rs`, `crates/project/src/project/mod.rs`: these tests remove their
  own scratch folders on success but are not Work Items test fixtures and are outside the
  `.keep()`/`temp_dir()` set this task names; left untouched to keep the change scoped.
- `apps/solidcraft/src/assistant_web/goal_tests.rs:3459`: `intcad-other-project-*.sc` is only a
  session file name; the test never creates it or its folder, so there is no directory to own.
- `work_items_contribution_tests` worktree folders: the directory is created by the
  contribution-start code under test after the request, so it is owned by
  `Contribution::drop` (which removes the worktrees and prunes on success and unwind), not by a
  pre-made guard.

## Per-file test-only note

- `assistant_web.rs:1265` adds a `#[cfg(test)]` module declaration; nothing else in the file
  changes.
- `assistant_web/*_tests.rs` and `assistant_web/test_support.rs` are `#[cfg(test)]` modules.
- All `crates/project/src/work_items/*.rs` hunks start at or after the file's `#[cfg(test)]`
  test module (or are `#[cfg(test)]`-gated fixture methods such as `panel_third::test_repo`);
  `work_items/test_support.rs` is itself a `#[cfg(test)]` module.
- `crates/project/src/project/tickets.rs` hunks are inside `compound_write_tests`
  (`#[cfg(test)]` at 2731).
- `crates/project/tests/*` are integration test files.
- `SOURCES.tsv` changes only the working hash column of the two indexed files whose test-gated
  code changed; frozen hash, disposition and description are untouched.

## Handoff

Clean, committed tree: `git status --porcelain` empty at `574fd6ac`.

Commits since `377ff580` (in order):

```
984c2a6c Keep Work Items test repositories owned through teardown (#165)
84a73c2b Assert prepared definition lock results after Git exits (#165)
95ce76f9 Own the Work Items action test repositories through teardown
b1253d46 Own the Work Items contribution test folders through teardown
38a90c62 Own the Work Items delivery test checkout through teardown
98125c3a Own the Work Items Git test folders through teardown
3b0ff807 Own the Work Items integration test folders through teardown
4d9c270f Own the Work Items panel test folders through teardown
eb98963c Own the Work Items definition test project through teardown
202acab3 Own the Work Items third-result test folders through teardown
a8a2d296 Own the Work Items lock test folders through teardown
fbec756c Let the Work Items goal test guard own its scratch repository
7c5865d1 Let the Work Items history-change test guard own its scratch repository
ee8032bb Own the Work Items Git integration test folders through teardown
b9382e63 Own the Work Items command test worktree folders through teardown
fd00ee5a Retire the temporary Temp::keep shim
309f0ed3 Own the Assistant goal test folders through teardown
d7e33134 Own the Assistant record test folders through teardown
b885ac69 Own the Assistant read test host folder through teardown
fe55f091 Own the Assistant contribution test folders through teardown
d25932a8 Own the Assistant New Project test folders through teardown
8b0671ec Retry scratch-folder cleanup and report the real leftover path
fd0cf8ea Return the history panel fixture as a struct with its folder last
1d27eac0 Create the second project folders before Git runs in them
574fd6ac Recompute the source inventory hashes for the test-only change
```

`1d27eac0` is a follow-up fix for the two conversion commits (`ee8032bb`, `309f0ed3`): the new
`Temp` parents exist but the child project folder still has to be created before `git init`.
It lands before the inventory-only commit; `SOURCES.tsv` is still last and alone.

## Concerns

- `1d27eac0` sits after the review-remark commits rather than inside the conversion commits it
  repairs, so the requested order (port → per-file conversions → remarks → SOURCES) is only
  nearly met. It is a two-file, test-only fix and `SOURCES.tsv` remains last and alone.
- The record baseline had one flaky recovery-hold failure (rerun green); no after run failed.

---

# Fix round 1

Review at `574fd6ac` found two P2s and two P3s; all four are addressed, tests only.
Fix-round head: `98be0ab7` (branch `feat/work-items-r21`, clean).

## Commits

```
53144e38 Assert the outside-project save succeeded before recording nothing
a54eb707 Create the outside folder the save-as test writes into
a1a1ec4e Assert the save behind two write-nothing record tests ran
0d3df023 Share one test folder guard between project and host tests
adf4369d Document that a scratch guard must be bound and enforce it
54eb267d Bind test folder guards first so they drop last
98be0ab7 Recompute the source inventory hash for the shared test guard
```

`53144e38` is the intended tests-first RED commit; `a54eb707` makes it green.

## P2-1 — a converted test had stopped testing

`record_save_as_into_the_project_records_and_outside_records_nothing` never created
`outside_root`, so `file.save_as` failed ENOENT and the three “records nothing” checks passed
vacuously.

- Tests-first `53144e38`: added `assert!(outside.is_file(), "the save outside the project wrote
  its design")`, `assert!(!outside_host.app.session.is_dirty(), ...)`, and
  `assert!(... status ... !error)`. `r21-fix1-p21-red.log` (first line full SHA `53144e38…`)
  fails at `work_items_record_tests.rs:611` with "the save outside the project wrote its design".
- Fix `a54eb707`: `std::fs::create_dir(&outside_root).unwrap();` after taking the parent guard.
  `r21-fix1-p21-green.log` (first line `a54eb707…`) passes 1/1, `EXIT=0`.

### Sibling audit: removed `create_dir`/`write`/`copy`/`mkdir`

`git diff 377ff580..HEAD` contains **no** removed `fs::write`, `copy`, or `mkdir` line. Every
removed `create_dir`/`create_dir_all` was on a path whose guard creation now creates the same
directory (`tests/common/mod.rs` `Temp::new` does `std::fs::create_dir`). Two children need more
than the parent and are created explicitly:

| Base file:line | After |
|---|---|
| `goal_tests.rs:75` | `goal_tests.rs:79` `Temp::new("goal-host")` (creates the root) |
| `goal_tests.rs:1340` | `goal_tests.rs:1343` `Temp::new("goal-b")` |
| `new_project_tests.rs:27` | `new_project_tests.rs:27` `Temp::new(...)` |
| `new_project_tests.rs:483` | `new_project_tests.rs:480` `Temp::new("new-project-identity")` + `write` gitconfig |
| `new_project_tests.rs:875` | `:871` `Temp::new("new-project-identity-baseline")` + `write` |
| `new_project_tests.rs:950` | `:945` `Temp::new("identity-write-failure")` + `write` |
| `new_project_tests.rs:1723` | `:1717` `Temp::new("no-git")` |
| `new_project_tests.rs:2678` | `:2672` `Temp::new("identity-mode")` + `write` |
| `new_project_tests.rs:2748` | `:2741` `Temp::new("detached-identity")` + `write` |
| `new_project_tests.rs:2815` | `:2808` `Temp::new("broken-git-root")`; fake Git tree still `create_dir_all(fake.join("git"))` |
| `work_items_contribution_tests.rs:63` | `:66` `Temp::new("contribution-host")` |
| `work_items_contribution_tests.rs:186` | `:189` `Temp::new("contribution-custom")` |
| `work_items_read_tests.rs:53` | `:51` `Temp::new("read-host")` |
| `work_items_record_tests.rs:77` | `:71` `Temp::new("record-host-…")` |
| `work_items_record_tests.rs:268` | `:261` `Temp::new("record-second")` |
| `work_items_record_tests.rs:620` | `:606` parent guard + **new** `create_dir(&outside_root)` at `:608` |
| `work_items_record_tests.rs:807` | `:797` `Temp::new("record-identity")` + `write` gitconfig |
| `work_items_record_tests.rs:2719` | `:2705` `Temp::new("record-identity-ipc")` + `write` |
| `check.rs:793` | `check.rs:790` `Temp::new("check-pin")` |
| `panel.rs:2787` | `panel.rs:2782` `Temp::new("panel-identity-scope")` |
| `test_support.rs:27` | `test_support.rs:13` `Temp::new("repo")` (creates its own dir) |
| `tests/work_items_commands.rs:76` | `:67` `Temp::new("cmd")` |
| `tests/work_items_git.rs:32` | `:23` `Repo` guard `Temp::new(label)` |
| `tests/work_items_git.rs:757` | `:730` `Temp::new("legacy-outside")` |
| `tests/work_items_git.rs:1042` | `:1008` `Temp::new("third-outside")` |
| `tests/work_items_git.rs:1314` | `:1276` `Temp::new("init")` |
| `tests/work_items_git.rs:1480` | `:1436` `Temp::new("intcad-nested")` |
| `tests/work_items_git.rs:1505` | `:1455` `Temp::new("create-saved")` |
| `tests/work_items_git.rs:1534` | `:1478` `Temp::new("create-saved-cleanup")` |
| `tests/work_items_git.rs:1560` | `:1497` `Temp::new("baseline-outside")` |
| `tests/work_items_git.rs:1673` | `:1608` parent guard + **new** `create_dir(&building)` at `:1610` |
| `tests/work_items_goal.rs:67` | `:61` `Temp::new("goal")` |

The two explicit children are the only cases where `Temp::new` owns the parent but the test
itself needs `parent/child`; both now create the child before use. The `intcad-other-project-*.sc`
path in `goal_tests.rs` is only a session name the test never writes, so no directory exists.

### Sibling audit: “nothing happened / refused” tests

Checked every converted test whose key assertion is negative/“nothing” and confirmed a positive
signal that the action ran, or added one:

- `record_save_as_into_the_project_records_and_outside_records_nothing` — added the save-success
  and file-exists assertions (P2-1).
- `record_third_result_editor_save_never_records` — added
  `!host.app.session.is_dirty()` (save succeeded) in `a1a1ec4e`.
- `a_record_retry_records_only_the_matching_save_and_open_design` — added
  `!host.app.session.is_dirty()` in `a1a1ec4e`; later asserts the matching retry records exactly
  `base + 1`.
- `record_failure_keeps_the_save_and_retry_records_after_the_other_change_is_removed` — already
  asserts `!is_dirty` and the typed `foreign_changes` reason; retry later records `base + 1`.
- `a_nonretryable_record_failure_is_not_offered_as_a_retry` — asserts the typed identity reason
  and the refused retry error, not only the unchanged count.
- `record_missing_identity_child` / identity IPC children — parent asserts the child printed
  “1 passed”; later the same host asserts `base + 1` after identity is supplied.
- `a_read_scan_does_not_create_private_state` / `Inspect writes nothing` — the inspect entry has
  two different pinned blobs and the record status is present; a later `record_now` records.
- `record_recovery_refusal_keeps_inspect_read_only_until_explicit_recovery` — the refused record
  reports a `NotRecorded` reason and a journal; explicit recovery then resolves it.
- `a signed-out page cannot record` — the error strings “sign in” are asserted for record-now and
  retry; the signed-in half then records `base + 1`.
- `work_items_commands.rs` `a refused mutation records no event` — each of the three mutations
  returns a typed “checked out / switch off the task branch” error before the empty event check;
  the linked worktree then receives the later attempted mutation.
- `contribution` refusal/open-error tests — each asserts the typed refusal text and page state,
  so the “nothing was written” checks follow a completed attempt.
- Host child-process tests under `new_project_` — the parent asserts the child output contains
  “1 passed” before any negative assertion.
- Goal second-project tests — the second project is created, opened and queried through the real
  page; assertions are on returned state, not only on absence.

## P2-2 — one cleanup behaviour

`0d3df023`. The host tests now include the project test-support module directly:

```rust
#[cfg(test)]
#[path = "../../../crates/project/tests/common/mod.rs"]
mod test_support;
```

`desktop/apps/solidcraft/src/assistant_web/test_support.rs` (the second implementation) is
deleted. Both project and host tests therefore use the same `Temp`: retry with backoff,
`NotFound` = success, stderr report and non-Windows-only failure on exhaustion, and a
best-effort removal during unwinding that never masks the original panic. No production code is
involved.

## P3-1 — guards bound first

`54eb267d`. The listed owner-last helpers now return the guard first and callers bind it first,
so reverse declaration order drops the folder last:

- `action.rs` `archived_publication_fixture`: `(Temp, PathBuf, Git, String, Vec<u8>, Vec<u8>)`
- `deliver.rs` `fixture`: `(Temp, PathBuf, Git, Confirm)`
- `integrate.rs` `conflicting_repo`: `(Temp, PathBuf, Git)`
- `panel.rs` `work_items_repo`: `(Temp, PathBuf, Git, String)` and `linked_worktree`:
  `(Temp, PathBuf)`
- `panel_definition.rs` `requirement_project`: `(Temp, PathBuf, Git, String)`
- `panel_third.rs` `test_repo`: `(Temp, PathBuf, PathBuf, Git)`
- `tests/work_items_commands.rs` `checked_out_delivery`:
  `(Temp, PathBuf, Git, String, Confirm)`
- `history_panel` already returns the struct with `root` last.

The report's earlier “guard last” wording was backwards for tuples; this fix round states the
rule as “guard first, bound first” for tuples and “directory field last” for structs.

## P3-2 — stale cleanup artefacts and the binding rule

`adf4369d`.

- Deleted the empty `impl Drop for Host` in `new_project_tests.rs`.
- Deleted the stale “races `Drop`'s removal” comment in `tests/work_items_git.rs`.
- `Temp::new` now documents that the guard must be bound: `Temp::new(..).join(..)` drops the
  folder at the end of that statement.
- Added `scratch_directory_guards_are_bound_before_their_paths_are_used` in
  `tests/work_items_git.rs`: it walks `crates/project` and `apps/solidcraft/src`, ignores
  comment lines, and fails any non-comment line where `Temp::new(` is followed by `.join(` or
  `.to_path_buf()` before the statement's `;`. It passes at head and is part of the project
  integration suite.

## Fix-round checks (all first-line full SHA)

Every recorded log now starts with `git rev-parse HEAD` (full SHA), then the command, output
and a last line `EXIT=<n>`. All runs used a private `TMPDIR`, created and removed per run.

At head `98be0ab7d421e72965a7b3194a2ae44568617eed`:

- `r21-fix1-project-default.log`: `-p intcad-project`, `EXIT=0`, leftovers **0**
- `r21-fix1-project-support.log`: `-p intcad-project --features test-support`, `EXIT=0`,
  leftovers **0**; lib `279 passed, 23 ignored`; integration `13, 18, 80 (3 ignored), 69
  (the new hygiene test), 17, 1`
- `r21-fix1-host-goal.log`: 128 passed, `EXIT=0`, leftovers **0**
- `r21-fix1-host-record.log`: 94 passed, 1 ignored, `EXIT=0`, leftovers **0**
- `r21-fix1-host-read.log`: 10 passed, `EXIT=0`, leftovers **0**
- `r21-fix1-host-newproject.log`: 55 passed, `EXIT=0`, leftovers **0**
- `r21-fix1-host-tickets.log`: 85 passed, `EXIT=0`, leftovers **0**
- `r21-fix1-host-contribution.log`: 10 passed, `EXIT=0`, leftovers **0**
- `r21-fix1-clippy.log`: `-p intcad-project --tests -- -D warnings`, `EXIT=0`
- `r21-fix1-product-attribution.log`: 14 tests OK, `EXIT=0`
- `r21-fix1-inventory-audit.log`: `stale=0 verbatim_changed=0`, `EXIT=0`
- `r21-fix1-diff-check.log`: `git diff --check 377ff580..HEAD`, `EXIT=0`

`98be0ab7` is the inventory-only commit: only the working hash of
`apps/solidcraft/src/assistant_web.rs` moved because its test-gated include path changed.
Nothing else in `SOURCES.tsv` changed.

## Fix-round concerns

- `53144e38` is intentionally red (the tests-first evidence); it must not be the final state on
  its own, and `a54eb707` immediately makes it green.
- The fix commits are ordered P2-1 (red/green), sibling assertions, P2-2, P3-2, P3-1, then
  inventory. The two P3 commits are in the opposite order from the findings list; each is a
  single test-only concern and the inventory commit remains last and alone.
