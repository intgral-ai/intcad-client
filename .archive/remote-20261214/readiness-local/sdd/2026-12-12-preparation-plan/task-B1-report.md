# B1 — Work Items scratch ownership (#165)

Status: **DONE** — local commit `f61dc1d365ff723a989b9b59a0378c46ab6cddb0`, tree `84b400edb5c5fd8aa657203cbdfd7a197227f39f`. Clean worktree; no push.

Client `fix/v014-scratch-165`, clean base `76ad7a912df28d42ea032ca170ccb263d8e332c0`. Docs `857017d245d27d49e17c8446fd9b083a6fa38dad`: task B1 brief and readiness design, “Source and responsibility” and “Expected behavior” §2. Linux x86-64, rustc and Cargo 1.99.1, Git 2.55.0.

## Files and self-review

Paths relative to `desktop/`:

- `crates/project/tests/common/mod.rs`: one non-cloneable `Temp` owns a freshly created directory. Exclusive creation prevents adopting an existing directory. Drop removes only that directory and propagates cleanup failures outside unwinding.
- `crates/project/src/work_items/test_support.rs`: `scratch_repo()` retains ownership during setup and returns the guard. Added exit and unwind regressions.
- Test-only sections of `crates/project/src/work_items/{action,check,git,lock,panel,panel_definition,panel_goal,panel_history_change,panel_history_snapshot}.rs` and `crates/project/src/project/tickets.rs`: retire manual root deletion, guard pin and linked fixtures, copy only the path for the VFS scope. Existing named bindings, including `deliver.rs`, retain the new guard until scope exit.
- `crates/project/tests/work_items_{commands,git,goal}.rs`: guard command/history, Git, goal and delivery fixtures, linked checkouts, preview scratch, initialization parent, remote and clone. The owning fields drop after Git and panel state. Reviewed child waits, handle lifetimes, loop exits and setup failures. `ticket_store.rs` already owns its workspace.
- `SOURCES.tsv`: only the working SHA-256 of `crates/project/src/project/tickets.rs` changed, verified against file bytes (`de352f422906611d35a0345bb31cbc6489a28c6feb02e925d22f979fae4d3496`). No production edits.

## Commands and evidence

From `/home/hyjing/Code/intgral/client-014-scratch/desktop`. `D` is a private directory created with `mktemp -d /tmp/opencode/b1-165.XXXXXXXX`. `find "$D" -mindepth 2` returned nothing after creating the five empty roots. Commands below show the effective environment; Cargo used the local locked dependency cache and an initially absent target for this checkout only.

```sh
export PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH
D=/tmp/opencode/b1-165.1f84aOWG
mkdir "$D"/{red,red-lib,green,green-lib,full}
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2 CARGO_TARGET_DIR="$PWD/target"
rustc --edition=2024 --test crates/project/src/work_items/test_support.rs -o "$D/test-red"
TMPDIR="$D/red" "$D/test-red" 2>&1 | tee "$D/red.log"
find "$D/red" -maxdepth 2 -name .git
TMPDIR="$D/red-lib" cargo test --locked -p intcad-project --lib work_items > "$D/red-lib.log" 2>&1
```

Before the fix, the standalone harness compiled and **both tests failed**: `scratch_repo_is_removed_on_scope_exit` and `scratch_repo_is_removed_on_unwind` each reported its own leaked path. The `find` check confirmed both `.git` directories. The `tee` pipeline returned 0; the failure evidence is the Rust test summary in `red.log`. The focused Cargo command was queued behind existing builds using `pidfd_open` before exec.

Focused red: exit 101, 71 passed, the same 2 failed, 6 ignored, 2 filtered. `find "$D/red-lib" -maxdepth 2 -name .git` confirmed **6 repositories** including the 2 from the new tests. `red.inventory` and `red-lib.inventory` record names and Git directory presence.

```sh
mkdir "$D"/{unwind-commands,unwind-goal,unwind-git}
find "$D"/{green,green-lib,full,unwind-*} -mindepth 1
rustc --edition=2024 --test crates/project/src/work_items/test_support.rs -o "$D/test-green"
TMPDIR="$D/green" "$D/test-green" > "$D/green.log" 2>&1
TMPDIR="$D/green-lib" cargo test --locked -p intcad-project --lib work_items > "$D/green-lib.log" 2>&1
TMPDIR="$D/full" cargo test --locked -p intcad-project > "$D/full.log" 2>&1
```

All exited 0. Empty starting roots. Standalone 2 passed; focused 73 passed, 6 ignored, 2 filtered. Full Project: **235 passed, 0 failed, 9 ignored** (subprocess fixtures). Unit 75, ticket store 18, commands 72, Git 53, goal 17, doc tests 0. No residual files or directories.

Forced setup-panic checks on the same three passing integration binaries:

```sh
TMPDIR="$D/unwind-commands" GIT_CONFIG_COUNT=invalid target/debug/deps/work_items_commands-b94da272f5a99933 --exact panel_delivery_undo_previews_without_writing_and_preserves_later_decisions > "$D/unwind-commands.log" 2>&1
TMPDIR="$D/unwind-goal" GIT_CONFIG_COUNT=invalid target/debug/deps/work_items_goal-ceaebe5dba071d3c --exact a_read_only_review_and_affirmative_confirmation_record_exact_evidence_once > "$D/unwind-goal.log" 2>&1
TMPDIR="$D/unwind-git" GIT_CONFIG_COUNT=invalid target/debug/deps/work_items_git-c724018ea22eef46 --exact named_branches_round_trip_over_a_standard_remote_without_forcing > "$D/unwind-git.log" 2>&1
find "$D"/{green,green-lib,full,unwind-commands,unwind-goal,unwind-git} -mindepth 1 -print | tee "$D/after.inventory"
```

Each injected case exited 101 as intended at Git initialization (`bogus count in GIT_CONFIG_COUNT`); all six roots were empty (`after.inventory` is zero bytes). The same named tests passed normally in `full.log`.

```sh
rustfmt --edition=2024 --check crates/project/src/work_items/test_support.rs crates/project/tests/common/mod.rs
git diff --cached --check
cargo clean --locked --target-dir "$PWD/target"
git diff 76ad7a9 HEAD --check
git status --porcelain=v2 --branch --ignored
find "$D" -mindepth 2
```

All exited 0. Removed the isolated build (Cargo reported 6.1 GiB), standalone binaries and only the eight recorded red-run repositories in the private roots. Final `find` returned nothing. Logs and inventories retained in `$D`; assigned checkout retained for the parent.

Concerns: none identified in scope. Linux-only verification; no GUI, cross-build, CI or external review performed.

## Fix round 1 — prepared transaction teardown

**DONE** — `e468b85856dc6fd42768b32bb72ae141083ccacd` on `f61dc1d`. Only `desktop/crates/project/src/work_items/git.rs`, in `prepared_definition_transaction_holds_the_head_and_base_locks`. A panic in the callback could bypass `child.wait_with_output()`. Both callbacks now record observations and return errors. Assertions run after the transaction returns, checking successful prepare, rejection of both Git operations, discarded publication, and no callback after the base moves.

From `client-014-scratch/desktop` on Linux, with the pinned toolchain:

```sh
D=/tmp/opencode/b1-165-r1.x6PmrMYX  # mktemp -d /tmp/opencode/b1-165-r1.XXXXXXXX
mkdir "$D/tmp"
find "$D/tmp" -mindepth 1 -print > "$D/before.inventory"
PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH TMPDIR="$D/tmp" CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2 cargo test --locked -p intcad-project --lib prepared_definition > "$D/prepared_definition.log" 2>&1
find "$D/tmp" -mindepth 1 -print > "$D/after.inventory"
wc -c "$D"/{before,after}.inventory
cmp "$D"/{before,after}.inventory
git diff f61dc1d HEAD --check
```

All exited 0. Both inventories were 0 bytes. Cargo output:

```text
test work_items::git::tests::prepared_definition_edit_prevents_a_current_worktree_switch ... ok
test work_items::panel_definition::tests::prepared_definition_publication_rechecks_a_linked_owner_after_candidate_creation ... ok
test work_items::git::tests::prepared_definition_transaction_holds_the_head_and_base_locks ... ok
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 78 filtered out; finished in 0.29s
```

`git status --porcelain=v2 --branch --ignored` showed only the retained ignored build at `client-014-scratch/target/` (3.4 GiB). Windows was not run.
