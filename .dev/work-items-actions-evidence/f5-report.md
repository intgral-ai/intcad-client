# F5 — Work Items project, host and page joins

Checkout: `intcad-client-work-items-actions`; branch `feat/work-items-f5`; integrated base `56cb454f`.

| Item | Regression evidence | Change |
|---|---|---|
| 5 — First write admission | `f5-5-red.log`: all six parked cases changed candidate objects or project state before the fix. `f5-5-green-final.log`: Goals passed. | The account-free callback runs once inside each preparation and publication job, under its existing lock, before the first transaction write. A raw lock acquisition can initialize lock bookkeeping; the fixture seeds that before comparing project evidence. The preflight journal inspection no longer creates a journal directory. |
| 7 — Queued Save on Quit | `f5-7-red-native.log`, `f5-7-green.log` | A child test calls the real `eframe::App::on_exit` with two completed Saves and the first record still in the owner slot. Closing the desktop control session preserves those local records for the existing bounded drain. |
| 8 — Recover readback | `f5-8-red.log`, `f5-8-green.log` | A check can settle a named design with no journal left. It compares exact saved bytes to the current tree without writing an object or using the former two-second status-read cutoff. A failed file check keeps the retryable warning and reports the read failure. |
| 1 — Keep moved result | `f5-1-red.log`, `f5-1-browser-red.log`, `f5-1-green-native.log` | The project supplies archive decisions; successful Keep preserves the resolved archive and sends its target through native write settlement. The page displays the retained folder. |
| 2 — Design name | `f5-2-red.log`, `f5-2-green-final.log` | The saved-file capture refusal has its own non-retryable outcome; the existing safe-path inventory excludes the file from Record now. |
| 3 — Compare publish | `f5-3-red-host.log`, `f5-3-browser-red.log`, `f5-3-green-host.log` | The project distinguishes the pre-write refusal at the checked-out target. The page uses the host's sentence beside Publish, follows native action on real formal-delivery failures, and shows only Refresh for an unverified comparison publish. |
| 4 — Verified reread | `f5-4-red.log`, `f5-4-browser-red.log`, `f5-4-green-native.log` | The native counter advances with a successful Work Items read; unrelated state and header-only retry leave it unchanged. Definition and requirement forms correlate their receipt or a later verified read against the submitted draft. |
| 6 — Stale form | `f5-6-red.log`, `f5-6-browser-red.log`, `f5-6-replay-red.log`, `f5-6-replay-green.log` | A stale same-project activation returns a matched refusal for comment/create/edit/requirement. Held outcomes take precedence, including a refusal already displayed but not in a replay cache. Drafts survive the refusal and writes still require a verified activation. |

## New sentences

| Item | English | 中文 |
|---|---|---|
| 1 | The set-aside version is still on this computer at: | 留存的版本仍在这台电脑上，位置为： |
| 2 | The design was saved, but its name cannot be kept in version history because it would not open on every computer; save it under another name. | 设计已保存，但这个名称无法在所有电脑上打开，因此不能记入版本历史；请换个名称保存。 |
| 3 | This task is open in this window. Open a different copy of the design here before publishing. | 此任务已在此窗口中打开。请先在此窗口中打开设计的其他副本，再发布。 |

## Page fixture handoff

- `f5-fixture.patch` is relative to the Work Items actions fixture folder. It records an unchanged read counter for a reply-only push and advances it in the fixture's verified reread. The private `browser-f5` copy applied it over the `browser-trial11` baseline. The record, checkout, contribution, requirement and separate Work Items Tickets fixtures needed no F5 changes.
- The unchanged standalone `f4-browser.mjs` fails its C3 mock (which still supplies `recover` for the pre-write refusal) and C5 mock (which treats an unrelated push as a reread). `f5-f4-browser.patch` is relative to this evidence folder; the patched private copy passed. `r23-browser.mjs`, `f2-browser-activation.mjs`, the F5 scenarios, the patched shared fixtures, and bundle `--check` also passed.

## Native validation notes

The stricter recovery guard caught a comparison written outside the typed checkout helper during the first verification pass. The refusal now compares the admitted typed checkout against the owner's readable checkout, and the unmodified guard passes. The signed-out Save fixtures now initialize the journal directory during setup, since a read no longer creates it; their exact assertions on objects, refs, file bytes, and private state still pass.

## Commit map

| Item | Tests first | Main fix |
|---|---|---|
| 5 | `2b63dd4f` | `d20ed42c`, `a505b938` |
| 7 | `734865bf`, `1f28afed` | `4427f875` |
| 8 | `5bf72608` | `97bc4a84` |
| 1 | `8ac8f993` | `0dca2fe6`, `24ba4ffd` |
| 2 | `3c667aef` | `4041fc52`, `22b80002`; page wording wired in `e98fe2b6` |
| 3 | `05079685` | `e98fe2b6`, `2cd9d804` |
| 4 | `3985ac5f` | `e28103b1`, `705ed70b` |
| 6 | `1de7858c`, `06a28131` | `45998bb7`, `7e129a32` |

Bundle-only commit: `cca7cb81`. Verification fixes for typed checkout comparison, exhaustive error mapping, and signed-out Save fixture setup: `caa57ea7`.

## Final verification

Delivered range: `56cb454f..7ce7bf6f` on the clean local branch `feat/work-items-f5`. The last commit changes only `desktop/SOURCES.tsv`; all ten refreshed working hashes match the file bytes. `feat/work-items-desktop-actions` remains at `635513fa`. All 88 F5 logs have a valid committed SHA first and `EXIT=<n>` last.

| Check | Result and log |
|---|---|
| Focused host | `tickets_` 122 passed, `record_` 137 passed and 1 ignored, Goals 151 passed, Work Items record 123 passed and 1 ignored (`f5-verify-*.log`, `705ed70b`). Work Items read passed again after the stale replay fix: 13 passed (`f5-6-replay-green.log`, `7e129a32`). |
| Project | Both default and `test-support` passed at `7e129a32` (`f5-handoff-project*.log`). |
| UI guards | Locale IDs 8, notice wording 4, web text order 14, recovery guard 3; all passed (`f5-verify-*.log`, `705ed70b`). |
| Wasm and bundle | Both passed (`f5-handoff-wasm.log`, `f5-handoff-bundle.log`, `7e129a32`). |
| Browser | Four private F5 cases and all 18 shared-fixture runs passed at `7e129a32`. The R23, F2 activation and patched F4 standalone scripts passed (`f5-handoff-*.log`). The original F4 result is retained in `f5-final-f4-browser.log` (`EXIT=1`, C3 and C5). |
| Stress | Eight named tests × 50 runs, zero failures (`f5-verify-stress-final.log`, `705ed70b`). The subsequent replay fix was covered by the full Work Items read suite and the whole host. |
| Whole host | At `7e129a32`: 781 passed, 3 failed, 1 ignored (`f5-whole-host.log`), with the same failure names as the integrated base. |

The three baseline failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, #174 (`keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`) passed.
