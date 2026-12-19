# Plan 3 Task 1 — save outcomes and recovery

Base: `aa37afbc`. Handoff: `eb1d7414`. The production Assistant write route stays disabled.

## Refusal precedence

`937904f6` reproduces an agent's non-window delivery with neither a passing gate nor a closure. The call returned a gate refusal, rather than asking for the missing closure. `2a750d95` restores the non-window precedence and keeps the window route's typed gate blockers. Both callers use one gate under the writer lock. The full closure integration suite passed (21 tests). Strict ref reads remain on the enablement checklist: changing the reader also affects how the gate enumerates and verifies refs and warrants a dedicated regression.

## Save and browser evidence

- `p3-1-red.log`, `4004b1ae`: a disk failure had no panel status; confirmed file saves had no independent file outcome when recording failed or the reply went missing.
- `p3-1-browser-red.log`, `4004b1ae`: all three runs reached `saveFailureOffersOneAction` on the unchanged bundle in EN and ZH; it was possible to select both Retry and Record now.
- `panel_save_failure_explains_and_recovers`: checks on-disk bytes and unchanged history after record startup fails, then clicks the real native Retry route and checks the new version contains those same bytes exactly once.
- `panel_save_failure_reports_disk_failure_without_claiming_rollback`: makes the real destination unusable during the save, preserves the dirty edit, and checks that the panel calls the file outcome unverified and the version stage not attempted.
- `panel_save_failure_does_not_guess_after_record_worker_loss`: drops the worker's reply after it publishes and checks that a saved file and an unverified version are reported separately, with Recover available.
- `p3-1-browser-final.log`: headless Chromium checks Retry and Recover IPC, EN/ZH text, one primary recording action, collapsed and copyable diagnostics, sign-out suppression of recovery writes, and project banner versus goal card placement. The browser inputs (fixture, wrapper, catalog and bundle inventory) are archived for RED and final GREEN.
- `baseline_dialog_at_1024x720`: native rendering checks the identity action, visible refusal and scrollable technical details without a desktop session.
- `p3-1-setup-red.log`, `3c799d0d`: a New Project refusal printed the enclosing project path outside its disclosure. `d345b294` uses the same typed refusal with path-free EN/ZH wording, preserves the chosen inputs and keeps the original path in the existing copyable details.

## Nine situations and placement

The host classifies the existing typed errors. A failure from a goal read or review belongs on that goal's card; project-level failures belong in the top banner or the native setup dialog when setup is the relevant step.

| Situation | Where it appears and what to do |
| --- | --- |
| Another program is using the project | Project banner or the affected goal card; wait and retry, or use the existing recovery control when offered. |
| Changes made outside IntCAD | Project and record banner; inspect/recover, or retry the saved design once the other changes are resolved. |
| Missing, outdated or unrecognized version-history software | Project setup banner and native setup guide. |
| Saving and recording have different outcomes | Project save banner; say what is known about the file and the version separately, with native Retry/Recover/Refresh as appropriate. |
| Content moved | On the affected goal card or project banner; refresh and review again. |
| Project unusable | Project banner and setup. |
| Missing name and email | Project record banner or the affected card; the existing native identity dialog. |
| History unavailable or too slow | On the affected goal card for an item read, or the project banner for a project read; retry the read. |
| An earlier write was interrupted | Project recovery banner or affected goal action; use the existing recovery checks and archive choices. |

The save and recovery UI reuses `PageError`, the last-record slot, the account-scoped save notice, and the original journal. Copyable technical details use the same disclosure in failure and recovery views. No new on-disk state was added.

## Clean-SHA checks

The `p3-1-*-final.log` files name the full tested SHA first and the process exit status last. On `d345b294`, setup (1), save failures (3), baseline dialog (2), record (188), Tickets (137), Work Items (205), `window_work` (67), and the seven formal UI suites (119) passed. Record and Work Items each included the same ignored subprocess fixture. The bundle matched generated output, attribution passed (15), inventory checked 1,326 files with no stale hashes or changed verbatim sources, and the branch diff check passed.

Both project modes (738/747, each with 27 ignored subprocess fixtures), MCP (14), strict project Clippy and wasm passed. #174 and #193 each passed separately.

The single whole-host run on `d345b294` recorded 893 passed, one ignored, and four failures:

- Baseline: `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`.
- Baseline: `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`.
- Baseline: `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`.
- `assistant_web::goal_tests::an_unverified_notice_and_its_hold_outlive_a_newer_delivery` passed its native typed-state assertions but looked for the literal `{error.details}</pre>` in the source. `eb1d7414` removes the obsolete source-text assertions; the browser fixture already checks the collapsed disclosure, exact copy and Recover IPC against the generated bundle. The native hold assertions remain. `eb1d7414` changes only that test.

Clean `eb1d7414` reruns passed the complete goal group (186, including the hold regression), all three EN/ZH browser runs, and the diff check. The whole host was run only once, as requested. The branch is clean.

## Review fix 1

The independent review confirmed the original native warning/hold guarantee and identified five shipped-page gaps. The Task 3 tests-only checkpoint was committed separately before the review fixes.

Clean RED at `c8ebac8a`: `panel_save_failure` reproduced source-path attribution on Save As, known save refusals collapsed into “unverified”, and a Refresh action that could not establish the file outcome. `check-record.mjs` reached the Inspect assertion on the unchanged bundle (`p3-1-fix1-browser-red.log`).

Clean GREEN at `0a901a79`: five save tests and all three EN/ZH record browser runs passed. Save As uses the attempted destination in the existing record slot. Known no-write refusals keep their explanation and next step; uncertain saves direct the person to check the file on disk without offering a panel Refresh. Successful saves receive both sentences from native state. The changed-file disclosure and read-only inspection remain available alongside Retry and when signed out. Location identifiers and orphan draft identifiers are behind copyable details.

Tickets (137), seven UI suites (119), strict project Clippy, wasm, generated bundle, attribution, and inventory passed. The record and Work Items groups had 189 and 206 passes respectively, each with one ignored and one expected Task 3 RED: `window_work_inbox_records_outcome_after_redirect` retained an outcome after an injected failed final probe. The two new Task 3 browser fixtures also remained RED at their named assertions; they were run independently of the green record fixture.
