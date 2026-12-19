# R19 report — a dialog-reopened design must still reload after a write (#172)

Status: DONE_WITH_CONCERNS (no Windows/real-window run; two pre-existing checkout limits, below).

Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-botfix`, branch `feat/work-items-r19`, base
`4ff266ca1b1a9c8953ef24dafed019a28ece87a5` (`4ff266c`). Final HEAD
`2d32d7e177973f178732fccea3c91a40ac47ee28`; clean committed handoff, nothing pushed.

## Commits (milestones, tests first, inventory last)

| commit | contents |
|---|---|
| `1a92f420c284fbc8bbe77118314e1f262709e2d3` | tests-only: six host tests in `goal_tests.rs` plus two `test-support` accessors (`test_reload_closed`, `test_mark_reload_closed`) in `tickets.rs`. RED recorded on this tree (parent `4ff266c`; `goal_tests.rs` unchanged after this commit). |
| `ec76922e70b2a3e0d6ae94f21b3fd8cab82c5122` | fix: settle rule reordered; `reload_opened` clears the one reload's close/automatic markers when a design is opened again; `open_path` uses it. 3 files, +22/−7. |
| `2d32d7e177973f178732fccea3c91a40ac47ee28` | `desktop/SOURCES.tsv`: working hashes only for `crates/ui-egui/src/{documents,file_tree,tickets}.rs`. |

Total diff base..HEAD: 6 files (goal_tests, 3 ui-egui sources, tickets.rs test accessors,
SOURCES.tsv), `git diff --check` clean.

## Confirmed cause (RED before fixing)

The base tree skipped an admitted session whenever its path had the person's explicit-close
marker, *before* looking at whether that design was open with the admitted session:
`reload_settled_for_root` at base `tickets.rs:2110-2115`, so `settle_pending_reloads`
(`tickets.rs:2138`) removed A's pending entry on the next always-run frame. The marker itself
never cleared when the design was reopened through the file dialog: only
`file_tree::open_path` (`file_tree.rs:1681-1682`) and `reload_now` cleared it, while
`documents::open_tab`/`adopt` (the dialog/recent/control/drop route) did not. With B shown, the
pump never saw A's root, so the stale model stayed with no question/banner/guard.

RED tests on the tests-only commit (all fail for this cause, not compile errors):

- `a_dialog_reopened_design_still_reloads_after_a_write_while_another_project_is_shown`
  → `frame 0 on B dropped A's pending reload` (the observed Windows sequence).
- `a_dialog_reopened_design_reloads_when_it_is_the_shown_tab` → `the always-run settle dropped
  A's reload before the pump could run`. **Yes, the A-shown, settle-before-pump order also
  failed**, confirming requirement 3's order risk.
- `a_dialog_reopened_dirty_design_gets_the_existing_question_and_keeps_its_edits` → `the
  always-run settle dropped a dirty design's reload without asking`.
- `a_tab_closed_while_its_reload_is_pending_stays_closed_and_reopens_with_installed_bytes` →
  `the explicit-close marker outlived the reopen` (marker lifetime, not the settle skip).
- `an_open_admitted_session_is_not_settled_by_an_explicit_close_marker` → `the settle rule
  excused an open, stale design by its close marker` (direct rule test).
- `a_reload_runs_with_a_right_rail_panel_other_than_tickets_open` — **coverage, already
  passing on base** (requirement 4 holds; see below).

All six pass with the fix (`r19-tests-fix.log`).

## The rule now enforced

- `reload_settled_for_root`: an admitted session that is **still open** (`uid == admitted_uid`)
  keeps the pending reload — only its reload (a new session uid) or the person's explicit Keep
  settles it. The explicit-close marker is consulted **only when the tab is absent**; absence
  with an automatic (reload-caused) marker is still not success and stays guarded. Save/Save As
  into that checkout stay refused through `pending_reload_owns`, unchanged.
- Result is independent of settle/pump order: settle keeps the entry while the design is open;
  the pump reloads when the project is shown.
- Pending entries of projects that are not shown survive every frame; B is untouched.

## Lifetime of the explicit-close marker

- Set: `file_tree::forget_reload` (`file_tree.rs:1859-1867`) on a tab close, and
  `settle_removed` for a discarded removed design.
- Cleared: `reload_now` (a reload that closes its own tab), `open_path` (Files tree / drop /
  any tree activation), and now `reload_opened` called from `documents::open_tab` and
  `documents::adopt` — so reopening by the file dialog, recent/start page, control `doc.open`,
  drop or an opened tab clears it at the moment the session is installed. It no longer lasts
  for the path for the whole session.
- It excuses only an absent tab; requirement 5 preserved: a tab the person closed while its
  reload was pending is not reopened, and an explicit Keep still ends the guard.

## Requirement 4 finding

`tickets::tick` (`lib.rs:3578`, containing `pump_current_pending_reload`) is called inside
`cad_ui` after `right_rail::show` and is not gated by which panel is open (Tickets, Files,
Assistant, none). The only frame path that skips it is `home.open` (no design shown), where
there is no shown design to reload. The test with the Files panel open passes on base and with
the fix, so no always-run change was needed; the pump still only handles `root(app)`, the
shown project.

## Commands and results

All with `CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target
CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no native
`--target`; logs in this directory, first line the checkout SHA, last line `EXIT=<n>`.

- `r19-tests-red.log` — base `4ff266c` with the tests-only tree: five `FAILED` (causes above),
  test 4 `ok`; each `EXIT=101` except test 4 `EXIT=0`.
- `r19-tests-fix.log` — `1a92f42` + fix: all six `ok`, `EXIT=0`.
- `r19-reload-suite.log` — `-p solidcraft --bin intcad reload`: 22 passed, 0 failed, `EXIT=0`.
- `r19-final-goal-tests.log` — `assistant_web::goal_tests`: **110 passed, 0 failed**,
  `EXIT=0`.
- `r19-final-record-read.log` — `work_items_record_tests`: 89 passed, 1 ignored, `EXIT=0`;
  `work_items_read_tests`: 10 passed, `EXIT=0`.
- `r19-final-ui-egui.log` — `-p solidcraft-ui-egui --lib documents::` and `file_tree::`:
  `EXIT=101`, **pre-existing checkout limit**, not our change: `account/tests.rs` and
  `agent_chat/predict_tests.rs` are absent from this partial checkout (E0583, same as r16h);
  the ui-egui unit tests for `file_tree`/`documents` cannot be built here.
  `--test work_items_recovery_guard`: 1 passed, `EXIT=0`.
- `r19-final-wasm.log` — `cargo check -p solidcraft-ui-egui --target wasm32-unknown-unknown`:
  `EXIT=0` (21 pre-existing unused warnings).
- `r19-final-hygiene.log` — `git diff --check 4ff266c..HEAD`: `EXIT=0`; `git status` clean.
- `r19-final-inventory.log` — `inventory-audit.py`: `stale=0 verbatim_changed=0`, `EXIT=0`
  (rows=1319, checked=1316).

## Gaps and concerns

- No Windows or real-window run (not allowed this round); the host tests exercise handlers and
  frames, not the WebView window. The observed sequence is reproduced by handlers/frames only.
- `goal_tests.rs` is not indexed in `SOURCES.tsv`; only the three ui-egui sources are.
- The ui-egui lib unit tests for `file_tree`/`documents` remain unbuildable in this checkout
  (missing withheld test modules); covered instead through `goal_tests`/record/read and the
  recovery-guard integration test.
- `test_mark_reload_closed` is a test-only state injection for the direct settle-rule test; it
  sets exactly the marker `forget_reload` sets.
- Known unrelated account keychain-lock test (#174) did not fail in any run here.
- Nothing pushed/merged; no GUI/e2e/fixture edits.

---

# Fix round 1 — review P3s (route coverage, marker lifetime on re-point)

Status: DONE_WITH_CONCERNS (same gaps: no Windows/real-window run; retarget site has no
dedicated host test; ui-egui lib tests still unbuildable here). HEAD
`540bb1d8989498bf382a51c2aaf481cbcbb45fe0`, clean, nothing pushed.

## Commits

| commit | contents |
|---|---|
| `ee43bde34f19af39f62bdb9bb925691155b4b7bc` | tests-only: test 1 now opens B before A's close/reopen (so the dialog installs A through `documents::open_tab`, not `adopt`) and asserts `!test_reload_closed` right after the reopen; new Save As marker test. |
| `b4093f26a45796274d44277f67a89b2f8276f212` | fix: `reload_opened` after `adopt_save` (Save As onto a path) and in `retarget_paths` (Files-panel rename/move). |
| `540bb1d8989498bf382a51c2aaf481cbcbb45fe0` | `SOURCES.tsv` working hashes for `documents.rs` and `save_job.rs` only. |

## P3 test route — now under test, and the assertion bites

`a_dialog_reopened_design_still_reloads_after_a_write_while_another_project_is_shown` now opens
`open_second_project` first (B shown), then closes A's background tab and reopens it through
`open_path_async`; because B is a non-blank active design, `documents::adopt` takes
`open_tab` (`documents.rs:550-558` now), and the test asserts the close marker is gone
immediately after the reopen. The A-shown test still closes/reopens as the only tab, so the
`adopt` branch stays covered.

Proof the new assertion bites: `r19-fix1-route-proof.log` records an **uncommitted, temporary
removal of the `reload_opened` call from `open_tab`**, restored immediately afterwards (working
tree clean before the next command). With that call removed, the test fails at
`the close marker outlived the reopen through open_tab` (`EXIT=101`). On `2d32d7e` the test is
coverage (round-1 fix already clears there); the proof run is what ties it to `open_tab`.

## P3 marker lifetime — sites that re-point an open session

- `save_job.rs:262` `adopt_save` (Save As/background save result): after the session takes the
  saved path, `reload_opened` clears that path's close/automatic markers
  (`save_job.rs:259-269`). Native: Save As is a window-thread save and always runs here.
- `documents.rs:469-497` `retarget_paths` (a file/folder renamed or moved in the Files panel):
  the moved open sessions' new paths are cleared after the rewrite. Native: called from
  `file_tree.rs:1599,1613` (real rename/move handlers).
- `SolveApp::open_path` (`lib.rs:2840`) was **not** changed: it has no native production caller.
  Its only non-test callers are the wasm loader branch (`file_load.rs:319-332`, inside
  `#[cfg(target_arch = "wasm32")]`, where there are no pending reloads: wasm `tickets::tick`
  is a no-op at `tickets.rs:2352`); `prefs.rs:10441+` and `documents.rs:1483+` are inside
  `mod tests`. The native File → Open goes through `open_path_async`.

New test `a_save_as_onto_a_closed_designs_path_clears_the_close_marker_and_still_reloads`:
close Box (marker set) → open `Other.sc` → Save As onto Box's path → the marker must be gone;
a write to Box's project then reloads this admitted tab (new uid, installed bytes) with no
marker and Save allowed. On `2d32d7e` the reload/settle part already passes (round-1 settle
rule); the RED part was the marker assertion (`the close marker outlived the Save As that gave
this tab Box's path`, `EXIT=101`). With the fix the test passes.

The `retarget_paths` change has no dedicated host test (it would need a new test-support
accessor for a Files-panel rename); it is the same one-line clear at the second native re-point
site, and `documents.rs`'s own unit tests for rename/move are in the unavailable lib-test set.

## Tests (RED vs coverage, on the tests-only commit `ee43bde` = `2d32d7e` + tests)

- `a_dialog_reopened_design_..._another_project_is_shown`: **coverage** (route change; passes
  on `2d32d7e` because round 1 already clears in `open_tab`; its new-route strength is proven by
  the temporary-removal run above).
- `a_save_as_onto_a_closed_designs_path_clears_the_close_marker_and_still_reloads`: **RED**
  on the marker assertion; the settle/reload behaviour is coverage.
- All prior R19 tests unchanged and still pass.

## Commands and results (one cargo invocation per suite, sequential)

Logs `r19-fix1-*.log` in this directory; same env (`CARGO_TARGET_DIR=.dev/work-items-botfix-target`,
`CARGO_BUILD_JOBS=4`, `--locked --offline`, no native `--target`).

- `r19-fix1-tests-red.log` — `2d32d7e` + tests-only tree: test 1 `ok`, Save As test `FAILED`
  (marker) `EXIT=101`.
- `r19-fix1-route-proof.log` — temporary (uncommitted, restored) removal of `open_tab`'s
  `reload_opened`: test 1 `FAILED` (marker) `EXIT=101`.
- `r19-fix1-tests-green.log` — `ee43bde` + fix: both tests `ok`, `EXIT=0`.
- `r19-fix1-final-goal-tests.log` — goal_tests **111 passed, 0 failed**, `EXIT=0`.
- `r19-fix1-final-record.log` — work_items_record_tests 89 passed, 1 ignored, `EXIT=0`.
- `r19-fix1-final-read.log` — work_items_read_tests 10 passed, `EXIT=0`.
- `r19-fix1-final-guard.log` — `--test work_items_recovery_guard`: 1 passed, `EXIT=0`.
- `r19-fix1-final-wasm.log` — wasm `solidcraft-ui-egui` check, `EXIT=0` (21 pre-existing
  warnings).
- `r19-fix1-final-inventory.log` / `r19-fix1-final-hygiene.log` — inventory
  `stale=0 verbatim_changed=0`; `git diff --check 4ff266c..HEAD` `EXIT=0`; clean tree.

## Concerns

- Still no Windows or real-window run; the route is reproduced through the same handlers and
  frame order.
- `retarget_paths` is covered by reading/call sites and the Save As precedent, not by a host
  test.
- ui-egui lib unit tests remain unbuildable in this checkout (missing withheld test modules,
  unchanged from round 1).
