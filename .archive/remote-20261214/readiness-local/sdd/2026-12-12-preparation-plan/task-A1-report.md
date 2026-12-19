# A1 — DONE_WITH_CONCERNS

Local Client commit `96616891858f0b1c2e98f6f2f7f328d6887403b4` on `fix/v014-account-164`, clean before and after, parent `0c62231b0cfdf8442292baa37df50bf4f1a615cd`, tree `7b3063769370410b2798abaa14a5f4b1b4091395`. No push. Local `origin/develop` pointed to the parent. Docs checkout `857017d245d27d49e17c8446fd9b083a6fa38dad`: A1 brief, readiness design (expected behavior 1), workflow and desktop sign-in topic. Offline: no live upstream, PR or Wiki revision check.

## Result and self-review

The host previously discarded the distinction between missing configuration and inaccessible storage. In particular, losing the namespace lock prevents identity creation even with a configured build. The new view presents a read-only **Account** entry for configured storage failure. The panel suggests unlocking the credential store or closing other Intcad windows, then restarting. It queues no panel-open work and exposes no actions. An unconfigured desktop still has no entry. A readable tombstone with usable storage still offers finish-sign-out. A stray cancel can no longer replace a closed view with sign-in.

Files relative to `desktop/`:

- `apps/solidcraft/src/account.rs` — startup facts, closed presentation, cancellation guard, synthetic store and real file lock tests, delayed reply test.
- `crates/ui-egui/src/account/mod.rs` and `crates/ui-egui/src/account/panel.rs` — `SignInState::StorageUnavailable`, attention entry and explanation.
- `assets/locales/pending/account-entry.json` — en, zh, ar, he, ja, vi.
- `crates/ui-egui/tests/account_entry.rs` — real headless egui click at 700 px, localized accessibility/paint checks, absence of controls and host calls, unconfigured and cleanup comparisons.
- `SOURCES.tsv` — three derived Rust sources and two locally authored files (overlay and integration test); working hashes updated, frozen hashes retained.

Reviewed startup → `current_view` → port → title bar/panel, action refusals, authority and repaint behavior. No credential, authorization or recovery protocol edits. `restart_waiting` checks outstanding work; `startup_waiting` also includes unconsumed results. `start_identity_check` publishes a completed status for `poll_identity` unless retired. `cancel_restart` detaches and cancels the job. Existing timeout/refusal tests left the candidate without authority; the strengthened switch test released the old gated reply **after** a different synthetic login, then verified the displayed account, credential scope and commit authority still belonged to the new login. No stuck Windows recovery reproduced.

## Verification

Linux native Rust `1.99.1 (58cf8f9c3 2026-10-13)`, synthetic fixtures, no package. Cargo from `client-014-account/desktop` with this prefix:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3
```

| Check | Result |
| --- | --- |
| RED `cargo test --locked -p solidcraft --bin intcad -- account` | Exit 101, 167 passed, 5 failed. Four configured failures matched unconfigured `Idle`: `desktop_does_not_open_the_keyring_without_a_reviewed_origin_or_the_lock`, `configured_desktop_distinguishes_unreadable_storage_from_cleanup`, `configured_desktop_explains_account_lock_contention_without_opening_the_store`, `configured_desktop_explains_an_inaccessible_identity_directory`. `an_unreadable_sign_out_marker_fails_startup_closed` accepted stray cancel. |
| RED `cargo test --locked -p solidcraft --bin intcad -- configured_desktop an_unreadable_sign_out_marker a_retired_restart_reply_after_switch` | Exit 101, 4 failed as above; delayed switch reply passed. |
| RED `cargo test --locked -p solidcraft-ui-egui --test account_entry -- inaccessible_storage` | After adding the enum case, before rendering it: exit 101, 1 passed, `inaccessible_storage_keeps_a_read_only_account_entry` failed: `titlebar:account` is not on screen. |
| GREEN same focused egui command | Exit 0, 2 passed. |
| GREEN `cargo test --locked -p solidcraft --bin intcad -- account` | Exit 0, 172 passed, 0 failed (also after final edits). |
| GREEN `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | Exit 0, 82 account entry and 7 locale tests passed. |
| `cargo test --locked -p solidcraft --bin intcad --no-run` | Exit 0. |
| FAIL `cargo test --locked -p solidcraft --bin intcad` | Exit 101, 353 passed, 3 known failures below. |
| Client root `python3 -B tests/test_product_attribution.py` | Exit 0, 14 passed. |
| `desktop/` Python `csv.DictReader` + SHA-256 of all five changed inventory paths, checking dispositions | Exit 0, 5 passed. |
| Client root `git diff HEAD --check`, `git diff --cached --check`, `git diff 0c62231 HEAD --check` | Exit 0. |

Full host failures (previously reported by coordinator; no baseline full-suite rerun):

- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme` — `main.rs:2436`, “Black is a dark theme”.
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` — epaint dropped 1 unapplied texture delta.
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working` — epaint dropped 40 unapplied texture deltas.

Private logs in `/tmp/opencode/`: `a1-164-host-red.log`, `a1-164-host-green.log`, `a1-164-host-final.log`, `a1-164-ui.log`, `a1-164-host-full.log`. Test executable SHA-256: host `2c7cb0c209518dc215f14f5a66f32c6637ae8f083c11eade79c1188b6372410a`, account entry `73c4c946507d4abeb9bba5b87df20ed7dcbb098f37e17bdf4b5c404a869147dc`, locale IDs `7d93c2e35daa4c8476bdfff9daec0cea223cb07af0e9f905ac02fc4f53c92d08`. After tests, moved the isolated `desktop/target` to the previously absent, ignored worktree-root `client-014-account/target/` (15 GiB retained, 0 reclaimed). No clean or worktree removal.

## Gaps

- **BLOCKED** Windows signed-in installer upgrade and hang investigation: release owner must provide an approved staging pair; offline tests do not qualify #164 recovery.
- **NOT_RUN** GUI/VM verification of this commit, real sign-in, CI, packaging, macOS and joint acceptance; coordinator/platform owners to schedule. No independent review or native-speaker validation in this subtask.
- **NOT_RUN** UI library unit suite: known missing test files (#64); integration harness used. Client owners retain the three full-host failures.

## Fix round 1

**DONE_WITH_CONCERNS** — Client `fix/v014-account-164`, local commit `f54e4c2c7f97329825a863b0f2291cb811e552c8` on `96616891858f0b1c2e98f6f2f7f328d6887403b4`. Clean worktree; ignored `target/` retained (15 GiB). No push.

`desktop/apps/solidcraft/src/account.rs` now preserves the setup error. A rejected identity domain maps to `IdentityError::NotConfigured`; the lifecycle constructor's actual error is retained. Only a storage setup failure (including namespace lock or journal failure) or an unreadable store with initialized identity gets storage guidance. Invalid configuration yields `AccountView::unavailable()` without an entry. The U+00A0 regression uses the desktop runtime, a readable synthetic store and a clear logout marker. It checks the same closed actions and lack of authority as the storage tests. Validators and credential, storage and authorization contracts were untouched. `desktop/SOURCES.tsv` retains `derived` and now records SHA-256 `d6fc032641c35f8782a20de1a8f3a2af9e1cc5d0ecea7a7a0be0f00cc1ec01a1`.

Linux, offline, in `client-014-account/desktop`, prefix for each Cargo command:

```sh
env PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH CARGO_TARGET_DIR=$PWD/../target CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 RUST_TEST_THREADS=3
```

| Check | Output |
| --- | --- |
| RED `cargo test --locked -p solidcraft --bin intcad -- rejected_identity_domain configured_desktop` | Exit 101, 3 passed, 1 failed. `rejected_identity_domain_does_not_suggest_unlocking_a_readable_store` received `StorageUnavailable` instead of unavailable/`Idle`. Lock contention, inaccessible identity directory and unreadable marker vs cleanup passed. |
| GREEN same command | Exit 0, 4 passed, 0 failed. |
| `cargo test --locked -p solidcraft --bin intcad -- account` | Exit 0, 173 passed, 0 failed. |
| `cargo test --locked -p solidcraft-ui-egui --test account_entry --test locale_ids` | Exit 0, 82 entry and 7 locale tests passed, 0 failed. |
| `cargo test --locked -p solidcraft --bin intcad` | Exit 101, 354 passed, 3 failed: same `msaa_tests`, `nav_bridge` and `viewport_tests` failures named above, with the same diagnostics. |
| Client root `python3 -B tests/test_product_attribution.py`, inventory SHA-256/disposition comparison, `git diff 9661689 HEAD --check` | Exit 0 each, 14 attribution tests passed, changed source row verified. |

Logs in worktree `target/a1-r1-{account,ui,host}.log`. The coordinator reported a Linux VM pass on **9661689** only. No GUI, CI, or package testing in this round. Windows signed-in upgrade remains blocked on the staging pair.
