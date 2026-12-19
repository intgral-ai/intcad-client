# Plan 3 — goal home and detail (Task 3; owner decision S2)

Base `eb1d7414`. Tests-only `e58f9750`. Task 1 review follow-up landed separately in `c8ebac8a` and `0a901a79`. Goal home implementation: `f22caa29`. `5c293bc6` adds the setup CTA to the signed-out write matrix; `a92eebd9` shares the existing design-path identity comparison between the main-design button and its native route.

## Card state → primary action → evidence

| State | Primary action | Evidence |
| --- | --- | --- |
| Old-format goal | New goal; signed-out readers can still open the title | Native projection preserves the requirement title, does not invent a destination or present a migration request; `goalHomeAndFlow` checks the read-only card and the prefilled goal form without a kind picker. |
| Waiting for a requirement confirmation | Confirm requirements | `goalHomeAndFlow` puts this goal ahead of active goals and checks the navigation to its Requirements step. |
| Waiting for a decision | Decide | `window_work_stops_for_decision` verifies the decision blocker; `window_work_inbox_native_responses` verifies the shared `choose` request. The card opens the Checks step without a second request list. |
| Assistant working | View progress | `goalHomeAndFlow` checks the current named task and measured-requirement count. |
| Ready for human review | Review work | The recorded closure case is covered by `window_work_inbox_records_outcome_after_redirect`. The card also derives this state from completed work without an automatic requirement to check; it reuses the existing review entry. |
| Delivered | View result | `goalHomeAndFlow` checks that the goal is in the initially collapsed Completed group. The action uses existing result history. |
| Stopped, including after restart | Let the assistant continue | Native projection has no live session; browser verifies the card action. It opens progress; Task 3 does not start dispatch. |
| Delivery undone | Let the assistant continue | Native delivery/undo projection distinguishes the two outcomes; browser keeps the undone goal out of Completed. |
| Progress could not be verified | Try again | On a failed final probe, `window_work_inbox_records_outcome_after_redirect` checks that the old terminal outcome is absent. |

The one-way detail is Requirements → Tasks → Checks → Delivery; finished steps can be opened and later steps preview their purpose. Measured passes, waivers and included tasks are separate counts. `panel_goal_projection` distinguishes uncovered checks from unreadable evidence and verifies that a satisfied gate with zero confirmed requirements cannot authorize Assistant closure. Activity uses the history of this goal's records and displays the recorded author and time when present.

## Navigation and scope

- `editingCopyReturnsToMain` checks the copy banner, matching goal marker, plain labels and path-free IPC in both languages. The native test ignores a supplied path, rejects stale context and uses the normal file-open entry without saving or dropping an edited copy. This direct return is offered for a separately opened linked copy with a corresponding main design; Task 3 does not change a branch in place or guess a replacement file.
- Empty goal and no-project views are exercised in `goalHomeAndFlow`; project setup opens the normal native creation dialog.
- S2 does not migrate legacy records or infer approval; S4 does not add a cancelled state. `Let the assistant continue` shows the current progress at this stage. Tasks 4–9 still own the Assistant handoff, shared response cards and writes, comparison and acceptance screens, delivery result/undo and the full manual-work flow. New goal reuses the existing pinned form with its kind fixed to Goal.

## Evidence

- `p3-3-red.log`: missing legacy projection and `Uncovered` treated as unreadable. `p3-3-outcome-red.log`: a failed final probe still showed the old outcome.
- `p3-3-browser-red.log`: unchanged bundle at `e58f9750` reaches `goalHomeAndFlow` and `editingCopyReturnsToMain` named assertions, each in three headless fixture runs.
- `p3-3-tickets.log` and `p3-3-ui-final.log` caught the missing CTA entry in the signed-out fixture and the direct checkout-root comparison. The final `p3-3-*-handoff.log` files test `a92eebd9`. RED and final fixture/locale inputs are archived alongside the logs.

The final handoff passed all three runs of each browser fixture in both locales (`check-panel.mjs`, `check-checkout.mjs`, and `check-record.mjs`), bundle comparison, attribution and the source inventory. The final native checks also cover alphabetical event identities that would otherwise scramble a goal’s discussion and the same dirty copy remaining open when the main design is opened.

Clean `a92eebd9`: projection 4, goals 190, record 190, Tickets 137, Work Items 207, `window_work` 67, seven formal UI suites 119, project 738/747, and MCP 14 passed. The record and Work Items filters each include one ignored subprocess fixture; project modes have 27 ignored fixtures each. Strict project Clippy and wasm passed. The inbox took 64 Git spawns at 12 goals and 218 at 50. #174 and #193 passed separately.

The whole host ran once, on `a92eebd9`: **900 passed, one ignored, three known failures**:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

## Review fix 1

Tests `1671a32f`; fix `de502b07`. Task 4's tests-only commit `a0744c7b` is an ancestor, so the follow-up goal group excludes the three pending `panel_delegate` tests.

- Stopped and undone goals both offer **View progress**. One presentation decision controls the label, action and grouping; Task 11 can change the stopped action with its label.
- A routine scan keeps the last verified layout while current success and measurements are suppressed. The existing review stays mounted in one slot, and an expanded Completed group holds keyboard focus. A failed scan clears the outcome and its layout hint.
- Fetched-only goals remain visible and readable, with a plain notice explaining that the goal is not in this copy.
- Old-format requirement links are read independently of the gate. An unreadable definition or requirement does not enable write controls.
- A missing destination offers the signed-in person the existing pinned human destination response. It does not prescribe another read or choose a destination automatically.

`p3-3-fix1-red.log` shows the embedded facts were lost when the gate read failed. `p3-3-fix1-browser-red.log` reaches `goalHomeAndFlow` against the unchanged bundle and finds the false continuation action. Exact fixture and locale inputs are in the two `p3-3-fix1-browser-inputs-*.tar.gz` archives.

Clean `de502b07`: projection 5, goals 191, Tickets 137, Work Items 207 (one ignored fixture), and seven formal UI suites 119 passed. All three browser fixtures passed three times in EN and ZH. Bundle comparison, strict project Clippy, wasm, attribution (15), and inventory (1,326 files, zero stale) passed.

## Review fix 2

- `721a36e2` reproduced both issues against the unchanged bundle; `0d7870f9` preserves a read-only goal's open draft with Save disabled and explains an unavailable delivery destination without an empty picker.
- Clean `0d7870f9`: all four browser fixtures passed in EN/ZH, projection 5, goals 196, Tickets 137, UI 119, and bundle comparison passed (`p3-3-fix2-*.log`).
