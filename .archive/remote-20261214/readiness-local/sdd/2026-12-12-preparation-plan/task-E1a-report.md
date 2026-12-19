# E1a — B1 test ownership on the local joint snapshot

Status: **DONE_WITH_CONCERNS**. The work is three local commits on `local/v014-joint-rehearsal` in `client-014-joint`, with a clean worktree. No upstream is configured, and nothing was pushed, run in CI or run in a GUI.

| Commit | SHA | Tree |
| --- | --- | --- |
| Merge of B1 | `b3d783819ba3aa963fefa9b949b0ef2a4c9313fe` | `83742498a6f57562c84a6ba134592f1293ddb897` |
| Pre-existing compile fix (test-only, outside the brief; see Concerns) | `3c4c836479f6691bb75c979b4123ac103613512e` | — |
| Test ownership adaptation (HEAD) | `08cdf599cb2faa85fda80816a893a408837aa6ad` | `060809761acc7d1cb125dfc3cb30ebf68a5356ae` |

## Inputs

- Joint snapshot `c5378f5dc35e6998ef21025a1062e8ed1c654cca` (tree `c5ae379e06706756e98f91b89c98917b4767fc53`). It combines #101 `76ad7a9`, #145 `298e46a` and the assistant branch `f405cce`.
- B1, Client PR #173, head `e468b85856dc6fd42768b32bb72ae141083ccacd`. Its base is `76ad7a912df28d42ea032ca170ccb263d8e332c0`, which is also the merge base.
- Brief `task-E1a-brief.md`, the B1 report and `progress.md` (ruling at line 28: apply only test ownership changes; do not override newer behavior).
- Linux x86-64. rustc and Cargo 1.99.1 from the pinned store path, Git 2.55.0, Python 3.14.7.

Paths below are relative to `desktop/` unless they start with `desktop/`.

## Merge and conflict decisions (`b3d7838`)

I ran `git merge --no-ff --no-commit e468b85` (the same as the brief's command, but stopping before the commit). There were content conflicts in four files: `SOURCES.tsv` (1 hunk), `crates/project/src/work_items/action.rs` (1), `crates/project/tests/work_items_commands.rs` (5) and `crates/project/tests/work_items_git.rs` (1).

The ort merge uses histogram diff. To get the same hunks with the base visible, I rebuilt the conflict views with `git merge-file --zdiff3 --diff-algorithm=histogram`. Outside the conflict hunks, the files match `git merge-tree --write-tree c5378f5 e468b85` (tree `dd18705`, the controller's simulation).

- **`action.rs`, `checked_out_publication_keeps_the_journal_when_a_guarded_ref_moves`:** Kept the joint snapshot's rollback expectations: `write-tree == commit_tree(base)` and `model.txt == "old\n"`. Dropped the manual `remove_dir_all(root)`, as B1 does.
- **`work_items_commands.rs`, header:** Kept the joint snapshot's `#![allow(clippy::cloned_ref_to_slice_refs)]`, followed by B1's `mod common; use common::Temp;`. Removing `COUNTER` merged cleanly.
- **`work_items_commands.rs`, `the_command_surface_creates_lists_comments_and_inspects` and `initialization_command_requires_the_confirmation_from_its_preview`:** Kept B1's `_path` guard binding and the joint snapshot's `signed_in("fixture")` host.
- **`work_items_commands.rs`, `panel_reads_stable_ids_and_rejects_a_former_worktree_context`:** Kept B1's `let owner = Temp::new("linked")` and the joint snapshot's `signed_in("fixture")`.
- **`work_items_commands.rs`, before `history_panel`:** Kept the joint snapshot's checked-out delivery fixture and its tests unchanged. Took B1's `history_panel() -> (Temp, …)` signature.
- **`work_items_git.rs`, imports:** Kept the joint snapshot's `BTreeSet` and `Path`/`PathBuf` imports, and added B1's `mod common; use common::Temp;`.
- **`SOURCES.tsv`:** The joint snapshot's 1318 rows are a superset of B1's 1310; no row exists only in B1. I kept the joint snapshot's `mod.rs` and `freeze.rs` rows. I refreshed the working SHA-256 of `crates/project/src/project/tickets.rs` to the merged bytes: `a5d4f8b96e7fbbfc33aaf911898496d501488bfd163db14d6d86a2395aac1df9` (still `derived`). No row changed from `verbatim` to `derived`, and no rows were added. `tests/common/mod.rs` has no row, as in B1.
- **Clean merges:** B1's callback fix in `git.rs`, `prepared_definition_transaction_holds_the_head_and_base_locks`, merged cleanly, so assertions still run after Git exits. So did B1's guard changes in `check.rs`, `lock.rs`, `panel*.rs`, `tickets.rs`, `test_support.rs`, `common/mod.rs` and `work_items_goal.rs`.

No test was deleted, and no expectation was changed.

**The merge commit does not build on its own.** Running `cargo test --no-run` produced 51 errors (`build-merge.log`):

- 20 calls to the removed `Temp::keep`;
- 8 places expecting the old `PathBuf` type from `scratch_repo`;
- 7 uses each of the removed `COUNTER` and `Ordering`;
- 2 `Temp::clone` calls;
- the pre-existing issues described below.

The commit message says so. Commit `08cdf59` fixes these.

## Pre-existing joint snapshot issues (not caused by B1)

1. **The Project lib tests did not compile at `c5378f5`.** #145 added `goal_review_budget_covers_windows_command_startup_and_reports_history`, which builds `panel_goal::Request` without `trailers`. `f405cce` added that field.

   Commit `3c4c836` adds `trailers: Actor::human("alice").unwrap().trailers()` to that one test literal, matching the sibling `panel_definition.rs:989`. `review()` only carries this field, so the budget assertions are unchanged. This was needed for any RED or GREEN run. I kept it as its own commit so it can be dropped or replaced.

2. **`f405cce` tests need `--features test-support`.** `tests/work_items_closure.rs` uses `set_test_before_delivery_publication`, and `tests/work_items_commands.rs` uses `git_spawn_count`/`reset_git_spawn_count`. Both are gated behind that feature.

   As a result, the brief's exact `cargo test --locked -p intcad-project` cannot compile those two targets, at `c5378f5` or at HEAD (`nofeature.log`: E0425 and E0432 only). RED and GREEN therefore used `--features test-support`. That feature is test-only and changes no code.

## RED

Evidence is in `D=/tmp/opencode/e1a.s9aG9Bxo`, created with `mktemp -d /tmp/opencode/e1a.XXXXXXXX`. Each run used its own empty subdirectory of `D`, checked with `find … -mindepth 1` beforehand.

The merge does not build, so RED ran before any adaptation: on a detached `c5378f5` plus the uncommitted one-line trailers patch (`red-trailers.patch`). Afterwards the file was restored and the branch checked out again.

```sh
# from desktop/
P="env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3"
$P TMPDIR=$D/build-red cargo test --locked -p intcad-project --features test-support --no-run
$P TMPDIR=$D/red       cargo test --locked -p intcad-project --features test-support
# forced setup unwind, as in B1: run each built test binary directly
TMPDIR=$D/red-unwind GIT_CONFIG_COUNT=invalid RUST_TEST_THREADS=3 <binary>
```

- **Normal run (exit 0, 625 passed, 26 ignored)** left 17 directories (`red.inventory`). All of them come from sites that B1 already fixes: `intcad-wi-cmd` ×10, `intcad-work-items-repo` ×4, `intcad-wi-remote`, `intcad-wi-clone` and `intcad-wi-init`.

  The later `.keep()` sites do not show up here, because on success they remove their directories by hand. They leak only when a test unwinds.

- **Forced unwind (every Git call fails; all 7 binaries exit 101)** left **385** directories (`red-unwind.inventory`):

  | Directories | Count |
  | --- | --- |
  | `intcad-wi-cmd` | 116 |
  | `intcad-work-items-repo` | 102 |
  | `intcad-work-items-<label>` from `Temp::new(…).keep()` and `scratch_project` | 84, including `contribution` ×26, `deliver-checked-out` ×2, `adopt-*`, `recover-*`, `snapshot-*`, `third-*`, `write-*` |
  | `intcad-wi-gate-*` | 43 |
  | `intcad-wi-closure-*` | 19 |
  | `intcad-goal-*` | 19 |
  | `intcad-wi-init` and `intcad-check-pin` | 1 each |

## Adaptation (`08cdf59`)

This commit is test code only, in `crates/project`: 17 files changed, +151/−382.

Every source-file hunk lies inside a `#[cfg(test)]` module, apart from the `#[cfg(test)] ThirdEdit::test_repo` helper. I checked the hunk start lines against each file's test-module start. No production code changed.

- **`Temp::keep` retired (all 20 sites).**
  - `action.rs`: `scratch_project`, `snapshot-plain`, `snapshot-unborn`, `snapshot-nested-build`, `snapshot-outside`, `snapshot-baseline`, `editor-state-outside`, `archive-outside`, `read-cap`, and the config directory.
  - `contribution.rs`: the `contribution` fixture and `contribution-user`.
  - `deliver.rs`: `deliver-checked-out`.
  - `git.rs`: `old-git-floor`.
  - `integrate.rs`: two outside folders.
  - `panel_third.rs`: `test_repo` and three outside folders.
- **Fixtures return or store the guard.** These now return `Temp` in place of the folder's `PathBuf`:
  - `scratch_project`, `archived_publication_fixture` (`action.rs`)
  - `envelope_project` (`check.rs`)
  - `fixture` (`deliver.rs`)
  - `conflicting_repo` (`integrate.rs`)
  - `requirement_project` (`panel_definition.rs`)
  - `work_items_repo` (`panel.rs`)
  - `project_fixture` (`store.rs`)
  - `ThirdEdit::test_repo` (`panel_third.rs`)
  - `window_contract_fixture`, `checked_out_delivery` (`work_items_commands.rs`)

  Four structs now store the guard as their last field (B1's drop-order convention), so it drops after the Git handle and store:
  - `contribution::tests::Fixture.parent`; its `Drop` still prunes worktrees first.
  - The `work_items_gate.rs` and `work_items_closure.rs` `Project` structs, whose `Drop` impls were removed.
- **Sibling folders moved into their own guard.**
  - `lock.rs`: the linked worktree.
  - `git.rs`: the newline-named worktree, now `owner/line\nbreak`.
  - `panel.rs`: `identity-scope`, and `linked_worktree`, which now returns `(Temp, PathBuf)`. `remove_worktree` still removes the folder and prunes.
  - `work_items_commands.rs`: the `checked-out-other` worktree, the provenance scratch, and the agent and person contribution folders.
  - `work_items_git.rs`: the seven former `COUNTER` paths (`project-alias`, `legacy-outside`, `third-outside`, `intcad-nested`, `create-saved`, `create-saved-cleanup`, `baseline-outside`) and `nested-build`.
- **Manual guard removals.**
  - At the end of a scope (before `}`, `continue;` or `return;`), the removal was deleted.
  - Where the test continues, it became `drop(guard)` so removal keeps its original point: 7 in `action.rs`, plus `building`, `repository`, `outside` and `nested-build`.
  - Guards that are no longer read are bound as `_name`, never `_`, so they live until scope exit.
  - Removals of sub-paths inside a guard were left as they were, for example `fixture.root` in `contribution.rs` and the `Stuck` folder.
- `Temp::clone` calls became `to_path_buf()`, and unused `PathBuf` imports were removed. The build has 0 warnings.

`grep '\.keep()'` in `crates/project` returns nothing. A scripted scan of every remaining `remove_dir_all` in the test regions found only paths inside guards.

## GREEN (on the committed `08cdf59`, clean tree)

- **`TMPDIR=$D/final cargo test --locked -p intcad-project --features test-support`:** exit 0. **627 passed, 0 failed, 26 ignored**: lib 302 (300 plus B1's 2 scratch tests), ticket_store 18, closure 19, commands 117, gate 43, Git 109, goal 19, doc tests 0. `find $D/final -mindepth 1` is empty, and so is the build TMPDIR.
- **Forced unwind on all 7 binaries (`GIT_CONFIG_COUNT=invalid`):** all exit 101 as intended. `$D/final-unwind` is **empty, versus 385 at RED**. No log contains `failed to remove`, and every injected panic is the Git config error.
- **Without the feature:**
  - `TMPDIR=$D/nofeature cargo test --locked -p intcad-project` exits 101 at compile time, failing only on the two feature-gated targets (see above). It ran no tests and left the TMPDIR empty.
  - `--lib --test ticket_store --test work_items_gate --test work_items_git --test work_items_goal` without the feature passes: 302, 18, 42, 109 and 19. Its TMPDIR is empty.
- **Checks:**
  - `git diff --check c5378f5 HEAD` and `git diff --check`: exit 0.
  - From the Client root, `python3 -B tests/test_product_attribution.py`: 14 tests OK.
  - `python3 -B desktop/tools/verify_vendor_notices.py --check`: OK, 27 notice files.
  - `python3 -I $D/sources_check.py desktop` checks every SOURCES.tsv row against the actual bytes, with the three root notice rows resolved to `desktop/assets/render/notices/`: 1318 rows, 0 problems. The checker also reports duplicate or missing rows, and `verbatim` rows whose source hash differs from the working hash when the source hash is not `-`.

    The same check passes on all three inputs. None of the files changed by the adaptation has a row, and `c5378f5..HEAD` touches only `crates/project` and `SOURCES.tsv`.

The earlier GREEN runs on the uncommitted tree gave the same results; they differed only by one comment. Their evidence is `green.log`/`green.inventory` and `green-unwind*`.

## Concerns and remaining gaps

- **Extra commit `3c4c836`** fixes a pre-existing combination break (#145 test plus the `f405cce` field). It is outside "test ownership only", and the controller should accept it, replace it or drop it. Without it, the Project lib tests do not compile on this snapshot.
- **The brief's exact command fails** because of `f405cce`'s feature gating. Anyone running this snapshot needs `--features test-support` (or a workspace run that turns on the feature through `apps/solidcraft`'s dev-dependency). This is not fixed here.
- **The merge commit `b3d7838` does not build on its own.** It is a traceable intermediate; `08cdf59` builds.
- **Out of scope, not changed:** these tests still create folders directly in the shared temporary directory and remove them by hand, so they leak only on panic:
  - `src/project/mod.rs:1075` (`name_test_parent`)
  - `src/path.rs:407`

  Neither uses Git, so the forced Git failure did not trigger them. `tests/ticket_store.rs` already owns its `Workspace`. Correction after review: `src/project/tickets.rs` does not leak, because its tests use B1's `scratch_repo()` guards.
- **`create_saved_reports_a_cleanup_failure_instead_of_hiding_it`** makes `Stuck` mode 0555 inside a callback. If an assertion fails before the test restores the mode, the guard cannot empty that folder during unwinding, and the leftover is silently ignored. The same limit applies to similar permission tests, such as the contribution `read_only` case, which restores the mode before asserting.
- **Not covered:** Linux only. Windows, Windows handle and lock timing, GUI, CI and an independent review were not run. This snapshot is a rehearsal and is not a release candidate.

## Resources

- `client-014-joint/target` (btrfs copy plus incremental builds, about 20 GiB) is kept, as instructed; I did not run `cargo clean`.
- `$D` holds logs, inventories, `red-trailers.patch` and `sources_check.py`. I removed only the recorded RED leftovers from my own `$D/red` and `$D/red-unwind`. Every directory under `$D` is now empty.
- No other worktree, branch or shared temporary directory was touched.
