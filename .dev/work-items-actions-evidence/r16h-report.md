# R16h — #145 / #172 follow-up: non-install busy paths and deliberate close

Branch `feat/work-items-desktop-actions`, worktree clean, local commits only. Base
`536362c0c7aaddeaa064a543cf825c676de7687a`. Handoff HEAD
`24aaa8fa3d6a0cb204a62ee61d9cd560bc8893dc`.

## Commits

- `ba6a43c` — tests-only: two new host tests for an unrelated busy path across an
  install and for an explicitly closed tab across a second install. No product change.
- `80bdb79` — test-only: the second-install save went to `Other.sc` and destroyed the
  bytes the later reopen must read; it now saves to a separate `Saved.sc`.
- `3ec8437` — test-only: the existing closed-A install test closed A with
  `documents::close` (an explicit close). It now creates the intended automatic close
  through install 1's real reload and a held pre-install read.
- `ca43924` — fix: `FileLoad::reload_paths` (Open/Recover only); stale capture and the
  global cancel are limited to reads the install owns; stale marks that ended without
  an admitted session are retired; admission clears only automatic closes, not a
  person's explicit close.
- `24aaa8f` — indexed working hashes for `file_load.rs`, `file_tree.rs`, `tickets.rs`
  only, frozen columns unchanged.

## RED on test-only `80bdb79`, product untouched

Logs contain the full SHA, command, output and `EXIT`:

- `r16h-red-an_unrelated_busy_path.log` — `EXIT=101`, 0.31 s. The invalid unrelated
  read never opens a session; after A's install reload and idle frames the test fails
  on the **stable pending guard** (`an unrelated busy path pinned the install guard on
  idle frames`), not a harness timeout.
- `r16h-red-a_second_install.log` — `EXIT=101`, 0.90 s. Install 2 through the real
  queue auto-reopens the tab the person closed during install 1's pending prompt
  (`install 2 auto-reopened the explicitly closed tab`).

The first RED run was at `ba6a43c`; the second-install fixture's save target was then
corrected in `80bdb79` and both tests were re-run clean at that test-only SHA.

## Green on clean `24aaa8f`

- `r16h-green-unrelated-busy.log`, `r16h-green-second-install-closed.log` — 1 passed each,
  `EXIT=0`.
- `r16h-green-goal-tests.log` — all `goal_tests::`, 91 passed, `EXIT=0`.
- `r16h-green-record-tests.log` — all `work_items_record_tests::`, 68 passed, `EXIT=0`.
- `r16h-green-reload.log` — 18 reload-related bin tests, `EXIT=0`.
- `r16h-green-locale.log` — `locale_ids` 7 + `web_text_order` 13 passed, `EXIT=0`.
- `r16h-green-wasm.log` — wasm `solidcraft-ui-egui` check, `EXIT=0` (20 pre-existing
  warnings).
- `r16h-full-host.log` — full bin host suite 499 passed, same 3 known baseline
  failures (`nav_bridge::tests::each_frame_...`, `msaa_tests::a_fresh_install_...`,
  `viewport_tests::fullscreen_bar_...`), `EXIT=101`. The 499 counts the two new tests.
- `r16h-final-hygiene.log` — `HASH_AUDIT=0 checked=51 stale=0`, `DIFFCHECK_EXIT=0`,
  empty status, 5 commits.

Commands were the brief's `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target
CARGO_BUILD_JOBS=4 cargo test --manifest-path desktop/Cargo.toml --locked --offline
-p solidcraft --bin intcad -- <filter>`, plus the locale and wasm commands recorded in
their logs.

## What was real and what was injected

- Real: the 12/14 x 8 x 4 changed `Box.sc` bytes, real file reads (the valid
  `Other.sc` open and the invalid `Broken.sc` read that never opens a session), the
  real production pending-reload pump, the real second admission queue
  (`test_apply_recovery_for_root`), the real reload that closes and reopens tabs, and
  real saves (`save_job`).
- Injected boundary only: `Recovery::PublicationCompleted` outcomes (relative paths)
  stand for a reconciled publication. The R16g after-compute result gate is test
  instrumentation; it holds a completed worker result, not a fake busy marker.
- Test support added: none this round; existing `test_hold_next_file_load_result` and
  `test_open_design` were sufficient.

## Findings disposition

1. **Busy non-installed path pinned the guard — FIXED.** `FileLoad::reload_paths()`
   reports only Open/Recover reads; `queue_reload_paths` marks stale and allows the
   global cancel only when every active read is such a read owned by this install's
   sessions or installed paths. `reload_after_delivery_entry` also retires a stale mark
   once it is no longer busy and has no admitted session. The test has an invalid
   unrelated read (no session ever) and a valid unrelated open queued in the same
   checkout; after settling A holds install bytes, the valid open keeps its own bytes,
   the guard clears on idle frames and saves work.
2. **Second install auto-reopened a deliberate close — FIXED.** `admit_reload_install`
   now removes `reload_automatic` and only those `reload_closed` entries that were
   automatic; an explicit close survives the admission, so the session-carrying second
   loop skips it. The test keeps a dirty Box prompt on install 1, closes clean
   `Other.sc`, admits install 2 through the real queue, and shows Other stays closed
   and unqueued, the Box prompt is renewed, saves stay blocked until Discard, then
   unblock; a later explicit reopen reads install 1's `Other.sc` bytes.
3. **Preserved reviewed behavior.** The held A + queued B old-result test, Keep,
   removal/Discard, loader and automatic-retry cases all pass in the 91 goal tests.
   The existing closed-A install test was changed only because it simulated an automatic
   close with an explicit `documents::close`; it now uses the real automatic close and
   passes on both the unmodified product and `24aaa8f`.
4. **No visibility shortcut.** Stale retirement depends on admitted sessions and real
   busy paths only; it does not clear because the Tickets panel is hidden. Settlement
   still refuses a stale new uid: the guard requires a differing uid *and* an empty
   stale set before it settles.

## Evidence limits / gaps

- One injected boundary remains: recovery outcomes, not a publication worker; no GUI or
  real-window claim. Windows ordering was not run.
- The cancel fix is exercised with unrelated design opens; inserts/exports are covered
  by the `reload_paths` kind filter design, but no export/insert case was run this round.
- `cargo test -p solidcraft-ui-egui --lib` cannot compile in this checkout because
  `account/tests.rs` and `agent_chat/predict_tests.rs` are absent (pre-existing;
  `r16h-ui-lib.log`). The controller's `-p solidcraft` suite does not use these lib
  test modules. Controller still runs the full suite.
