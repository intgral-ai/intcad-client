# Plan 3 Task 5 — answer requests from one inbox

Base `6b9e1c98`. The Task 3 and Task 4 review fixes landed separately before the Task 5 test commit `7543df4c`.

The goal panel and the bound Assistant conversation use the same native inbox and request card. Each confirmation applies to the one displayed revision. Editing the text, check type, value, units or design keeps a pending requirement pending and preserves its source quote. A completed edit shows **Edited**. A stale or repeated action changes no refs and starts no Assistant turn. Chat text is never used to build the inbox.

If confirmation saves the requirement but misses a goal's copy, the shared receipt says that the requirement is saved and a goal still needs updating. The request is reconstructed from the goal and requirement records, including after restart. **Update the goal’s requirement** carries the exact confirmed revision with no second confirmation. The routine scan disables actions while checking, preserving the mounted request and the person's unfinished answer.

## RED

- `p3-5-red.log`: the existing native confirmation recorded a skipped carry, but that requirement disappeared from the outstanding requests.
- `p3-5-browser-red.log`: `partialConfirmationUpdatesBothSurfaces` reached the sidebar assertion against the unchanged bundle and found no per-revision request cards.

## Implementation and verification

`6bc6ca56` adds the shared card and pinned native responses. `c6693bff` checks the card’s localized words in the shared inbox payload as well as the existing Tickets words; the first full goal run had assumed all Work Items text came from the Tickets catalog.

The native regression uses a checked-out goal to force a skipped carry, then verifies that a newly initialized window reconstructs both the remaining confirmation and the carry retry from the same records. It also checks the exact carried bytes, editing while still pending, source preservation, and refusal after sign-out. The browser regression shows the same remaining request in both surfaces, preserves focus and the draft during a routine scan, checks the selected design and unit conversion on edit, and confirms the edited revision. It also checks that transcript text cannot create a card or cause a send action.

The exact headless fixture and locale inputs are in `p3-5-browser-inputs-red.tar.gz` and `p3-5-browser-inputs-c6693bff.tar.gz`. The `p3-5-*-handoff.log` files identify the clean final SHA and each command’s exit status.

### GREEN — `c6693bffce4370e601f7369c91264785ded82e32`

- Native: partial confirmation 1; inbox 16; goals 197; record 190; Tickets 137; Work Items 207; `window_work` 67 passed. These filters overlap. Record and Work Items each report one ignored test.
- Browser: checkout, panel, record and requirement fixtures passed in EN and ZH on all three runs. Bundle verification passed.
- Seven formal UI suites: 119 passed. Project: 741 passed in default mode and 750 with `test-support`, 27 ignored in each. MCP: 14 passed. Both account/control guard checks passed.
- Strict project Clippy, wasm check, attribution (15 tests), inventory (1,326 files checked, zero stale), and diff check passed.

### Whole host

The single run on `c6693bff` reported 907 passed, 1 ignored, and the same 3 failures recorded at the Task 4 baseline (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

### Simpler alternatives

Compute carry retries from the linked records in the existing inbox and reuse the store’s carry operation with exact pins. Both surfaces use the same card and response route; no retry queue, stored cards, or second confirmation.

I8 is checked in `enablement-checklist.md`. No new ruling is needed; production dispatch remains held until Task 11.

## Review fix 1

- `7e276e3e` reached the native stale-Assistant-activation assertion and four named browser assertions against the unchanged bundle: description disclosure, stable scan layout, draft ownership, and the in-force editor’s missing refusal.
- `597d3199` applies the Tickets activation-token rule to the Assistant page. Both surfaces disclose the same description and design name. The list and in-force editor use one receipt renderer; a submission ID only closes the editor that sent that save. The exact carry retry stays available beside an in-force edit’s partial result. Routine scans retain the prior task and progress rows and mark them as being checked.
- Clean `597d3199`: partial confirmation 2, inbox 16, activation 7, goals 200, record 190, Tickets 137, formal UI 119. All six browser fixtures in EN/ZH, bundle, strict project Clippy, wasm, attribution and inventory passed. See `p3-5-fix1-*-final.log` and the matching browser input archives.

## Review fix 2

- RED `cc4044cb`: the unchanged bundle posted a second Save before the first receipt and replaced the goal-detail check summary during a routine scan.
- GREEN `3547edb8`: the same editor holds its first submission until a matching result, and the detail preserves its displayed checks and measurements while rechecking. Partial confirmation, shared inbox, seven UI suites, all browser fixtures in EN/ZH and bundle verification passed (`p3-5-fix2-*.log`).
