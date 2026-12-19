# Plan 3 Task 6 — Review decision options in the main area

Task 6 tests: `59eab977`. Implementation: `136d8334`. The branch also contains Task 4 review fix 2 (`24393497` → `aaeaa6e9`) and Task 5 review fix 1 (`7e276e3e` → `597d3199`); each has its own report section and evidence.

## What the person sees

**Review options** opens the same native decision from either the sidebar or the bound Assistant. A single main-area `WorkItemsReview` shell places the options side by side and keeps the primary action in the footer. It stays mounted while the inbox checks for changes. Each option shows the app's measured results where available, an explanation when a picture or a review is unavailable, and the exact requirements the person would excuse for the displayed design version.

The person supplies a reason before choosing. **Later** and **None of these** return to the goal without writing. A verified choice returns to the goal and posts one notice in the original bound conversation. The notice says that the choice was recorded and the Assistant will not continue automatically yet; production dispatch is still off.

## Native evidence and preview isolation

- `desktop/crates/project/src/work_items/panel_history_snapshot.rs:933`: read the exact open decision and its native frozen alternatives. Validate the candidate, its source and destination, and the option’s link to the decision. The gate computes the per-requirement results from the pinned bytes. The final bounded ref probe rejects a read that mixed revisions.
- `desktop/crates/project/src/work_items/panel_history_snapshot.rs:892` and `:983`: the delivered-snapshot and decision views use the same bounded model reader, including exact tree-entry and blob checks. `desktop/crates/project/src/work_items/panel_preview.rs:261` admits only supported self-contained designs and returns a detached scene and camera; no evaluated `Session` escapes. The fixed and rotated frames use the same picture renderer at `panel_preview.rs:78`.
- `desktop/crates/ui-egui/src/tickets/decision.rs:31`, `:118`, and `:127`: the preview owns its camera separately from the fixed picture and review. `desktop/crates/ui-egui/src/viewport.rs:601` receives only that camera and bounded orbit deltas. The preview actions cannot access the live document, selection, save pipeline, or conversation binding. Closing discards the preview camera and keeps the original review and draft; `desktop/packages/assistant-web/src/tickets/WorkItemsDecisionView.tsx:29` returns focus to the option’s preview button.
- `desktop/crates/ui-egui/src/tickets/work_items_inbox.rs:1029` routes the human choice through the same `apply_human` admission and worker at `:872`, with the decision, goal, requirement and review pins. The worker uses the store’s atomic pinned choice. The completion at `:478` signals the same bound conversation only after success. It sends no Assistant turn.

## RED

Clean `59eab977`: both native tests reached the missing main-area decision review. `decisionFromEitherSurface` reached its sidebar entry assertion against the unchanged bundle. The first native attempt was corrected to refresh the Tickets fixture after creating records; the final RED logs are `p3-6-red-final.log` and `p3-6-browser-red-final.log`.

## Verification

- `panel_decision_returns_to_goal_and_resumes_once`: Later changes no refs, an unreviewed or moved option cannot write, and the verified choice records the disclosed waiver and exactly one continuation notice.
- `panel_preview_keeps_dirty_document_and_binding`: the headless renderer captures different pictures before and after orbiting the pinned option while the live document bytes, file bytes, session, selection, camera and binding remain unchanged. Closing returns to the same review.
- `decisionFromEitherSurface`: both cards send the same request pins; options disclose checks and missing pictures; the reason and focus survive a routine scan. The test enters the preview, rotates by keyboard, closes it, and checks focus and draft restoration. The primary remains reachable at 1024×720 and submits by Enter.

The complete project suite on the first implementation revision caught an extra Tickets-only field in the shared project snapshot type. `136d8334` publishes the pending goal request alongside the snapshot in Tickets state, so other project snapshot clients keep their existing contract.

The replay inputs are `p3-6-browser-inputs-red-final.tar.gz` and `p3-6-browser-inputs-136d8334.tar.gz`. Headless checks do not replace Plan 4 real-window verification.

### GREEN — `136d8334dd2629a8ab5b3e543a9d712fe61615d8`

- Decision (1), preview with headless capture (1), delegation (7), goals (202), record (190), Tickets (137), Work Items (207), and `window_work` (67) passed. Record and Work Items report one ignored fixture each; the filters overlap.
- All six browser fixtures passed in EN and ZH on all three runs. Bundle, attribution (15), inventory (1,326 files checked, zero stale), and diff checks passed.
- Seven formal UI suites: 119 passed. Viewport: 2 passed; the known `fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working` failure reproduced.
- Project: 741 passed in default mode and 750 with `test-support`, 27 ignored in each. MCP (14), strict project Clippy, wasm, and both account/control guard checks passed.

The single whole-host run on the final commit (`p3-6-whole-host-handoff.log`) reported **912 passed, 1 ignored, 3 failed** (exit 101). The failed test names exactly match the Task 5 baseline:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

## Simpler alternatives

The existing detached snapshot scene and picture renderer can rotate the option by changing only its camera. A live document swap or a second document pipeline would risk unsaved work, selection and the conversation binding. Fixed pictures remain available where possible; they alone would omit the owner-approved orbit.

No new ruling is needed. Production dispatch remains held until Task 11.

## Review fix 1

- RED `7b2a806b`: preview commands drove the record/recovery lifecycle; an unreadable checkout blocked local exit; a stale requirement could still produce a ready option. The unchanged bundle also omitted the changed-requirement explanation (`p3-6-fix1-red.log`, `p3-6-fix1-browser-red.log`).
- GREEN `f18acbfb`: preview and exit messages go straight to the review owner; exit dismisses locally; frozen options with old requirement evidence cannot be chosen. The focused native groups, UI suites, all browser fixtures in EN/ZH, and bundle check passed. The long project run crossed into Task 7's tests-only commit and hit its deliberate RED assertions; the clean Task 7 project reruns are recorded in `p3-7-report.md`.

### Finding 3 — product-owner decision, 2026-12-13

The in-page detached preview replaces “open read-only in the 3D view” this cycle. The controller will track the deferred native 3D-view variant separately. There is no edit-a-copy action. Back preserves the typed reason; Later and None of these remain local exits.

Wheel zoom and pan reuse the existing camera and renderer. Drag updates are coalesced every 50 ms, and each picture stays visible until a new capture succeeds. Middle- or Shift-drag pans. Arrow keys rotate, `+`/`−` zoom, and `0` or **Reset view** restores the first picture. Relative limits keep the model in view.

RED `34487c53`: the old browser bundle did not send orbit before release and the native preview rejected zoom (`p3-6-fix1-aplus-browser-red.log`, `p3-6-fix1-aplus-native-red.log`).

GREEN `e8b7f1c0`: headless native capture verified orbit, zoom, pan and exact reset with unsaved edits, with no changes to the live design, camera, selection, dirty flag, saved bytes, or goal binding. The native preview actions and local dismissal also left pending recovery for the regular lifecycle. The browser verified movement before pointer release, retained images, wheel, middle-drag, Reset, visible picture and Back at 1024 × 720, and preserved the reason on return. All EN/ZH browser fixtures, `panel_decision`, `panel_preview`, record/recovery groups, formal UI suites, both project modes, and bundle verification passed on the combined final revision. See `p3-6-fix1-aplus-*-final.log` and `p3-7-report.md`.

## Review fix 2

- RED `5bd0a851`: the native check row omitted the changed-requirement verdict; the browser caught missing stale-check copy, pending-exit behavior, and lost drag movement (`p3-6-fix2-*-red.log`).
- GREEN `8aadeb22`: stale rows explain why the result no longer counts, drag motion flushes within the native message limits, and recording holds exits until the outcome arrives. `panel_decision`, `panel_preview`, and all seven UI suites passed.
- The full browser run passed the decision-preview fixture in EN/ZH and passed bundle verification. Its only failing fixture was the deliberate Task 8 RED in `check-panel.mjs`. All seven fixtures and bundle verification subsequently passed on combined `92f9540f` (`p3-8-browser-green.log`, `p3-8-static-green.log`). Exact fixture and locale inputs are archived with the logs.
