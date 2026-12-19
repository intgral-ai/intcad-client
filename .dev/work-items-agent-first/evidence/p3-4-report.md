# Plan 3 Task 4 — record a goal and hand it to the Assistant

Base `a92eebd9`. The Task 3 review follow-up (`1671a32f` → `de502b07`) is reported separately in `p3-3-report.md`. Task 4 tests are `a0744c7b`, `93f18ac2`, and `07ae37f8`; implementation commits are `06c34678` and `6b9e1c98`.

## What the person sees

New goal asks what should be done, which project design, and optional person-entered requirements or a request to find them in documents. There is no Kind picker. The recorded design is named on the goal and ordered first among matching comparison previews. A person's requirements are immediately in force, live as standalone definitions, and are carried into the goal at their verified versions. The goal records its default destination once.

Hand to the assistant first verifies the saved goal and carries, then opens the selected design and the Assistant. The resulting conversation is bound to the goal and has one localized preset message. That message says that Work Items actions are unavailable and that any requested document extraction has not started. The goal card likewise says the conversation is open without claiming that work is underway. Task 11 still owns production dispatch and the enabled continuation action.

If the Assistant cannot open an empty conversation, the form says the goal and requirements are saved and offers **Open Assistant**. Recovery after an unverified write checks the same request. Writes use the admitted account; retry cannot carry that admission into another account. Closing the owning design tab releases its conversation binding. Closing a different tab does not release it.

The manual requirement editor uses standalone create, edit and carry. The goal's current requirement copy is carried through the existing typed store paths; when an edit is saved but a goal misses the carry, the panel says so. The embedded volume writer is confined to the legacy view.

## Evidence

- `p3-4-project-red.log` rejects the old behavior of accepting an unlisted design. `p3-4-native-red-final.log` reaches the absent trusted handoff and the stranded binding on clean `93f18ac2`; the first native probe's old-route fixture error was corrected in that tests-only commit.
- `p3-4-browser-red-final.log` reaches `newGoalHasNoKindPicker` against the unchanged bundle and finds no handoff button. The exact Red and Green fixture/locale inputs are archived beside the logs.
- `panel_delegate_records_two_requirements_before_chat` reads both standalone definitions, their exact carries, the selected design, and the recorded default destination before checking the single visible preset.
- `panel_delegate_retry_does_not_duplicate_goal` starts with an unrelated binding, records an intervening comment by a second person, then retries only the missing Assistant step and compares all refs. The changed-account, selected-design and owning-tab tests cover the other admission and lifecycle cases.
- `panel_delegate_standalone_requirement_reuses_the_record_and_carries_exact_edits` verifies a repeated create leaves identical refs, an edit carries its exact bytes, and carrying those bytes again does not create a commit.
- The first full project run caught the internal design inventory leaking into the serialized Tickets snapshot (`p3-4-project.log`). The discussion RED (`p3-4-discussion-red.log`) caught a comment being mistaken for a definition edit. `6b9e1c98` retains the existing snapshot keys, verifies the definition commit rather than the branch tip's author, and uses request tokens supported by embedded WebViews.

## Implementation decision

The native window retains admission and receipt state. The normal Work Items refs provide durable evidence: deterministic identities let the same request locate its own writes after an uncertain result. The shared create path publishes a new goal and the exact confirmed carries together once the standalone requirements are verified. The normal linkage, edit, and carry functions serve later requirement changes. No second goal store or migration is involved.

## Final revision checks

At clean `6b9e1c98`, the `p3-4-*-handoff.log` files record 5 native delegation and 2 project delegation passes; goals 196, record 190, Tickets 137, Work Items 207, `window_work` 67, formal UI 119, project 740/749, and MCP 14. Record and Work Items each include one ignored subprocess fixture; both project modes have 27 ignored fixtures. The phase-destination inheritance and stale redirect tests passed in `window_work`.

All four browser fixtures passed three times in EN and ZH, including a WebView without `crypto.randomUUID`. Bundle comparison, strict project Clippy, wasm, attribution (15), inventory (1,326 files with no stale hashes), and the separate #174 and #193 tests passed.

Browser input archives were checked byte-for-byte against their commits:

| Archive | SHA-256 |
| --- | --- |
| `p3-4-browser-inputs-93f18ac2.tar.gz` | `80a8a77ff33273b8f4bc2d122212c393d10e31fc4ef8d50f689d0e57f328a267` |
| `p3-4-browser-inputs-6b9e1c98.tar.gz` | `e3ffedd1e00ea81909bbd047e5c115469c63b3d7181b769c0569a1ec07c93d1b` |

Whole host ran once, on final `6b9e1c98` (`p3-4-whole-host-handoff.log`): **906 passed, 1 ignored, 3 known failures**, the same three as `a92eebd9`:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

## Review fix 1

Tests `f0921056`; fix `2c8eb0cb`. Recording now uses the definition form's matching receipt, including an unverified-record retry. The form and the goal card use the same independent Open Assistant action against the current goal revision. Removed the handoff map, its last-visible receipt, and its `Started` flag. A file open or connection in progress is transient; only a ready Assistant gets a binding and preset. A failed connection leaves the ordinary goal card available.

The original creation path already wrote the goal and its exact carries together; the fix keeps that transaction and reuses the same reserved requirement identities on a record retry. Requirements left unlinked after a failed goal write constrain nothing. Standalone additions can finish after a concurrent comment without accepting changed goal text or creating another requirement. Goal edits fold the ID, reference and revision into copyable details.

RED: clean `f0921056` reproduced a retry stuck after a legitimate goal edit, a standalone link blocked by a concurrent comment, and the visible revision in the unchanged bundle. GREEN: the current-goal retry, comment-safe link and folded editor details pass.

The two commits add **411 lines and remove 280** (408/277 excluding generated `dist/`). The native handoff module alone adds 162 and removes 183. Clean `2c8eb0cb`: delegation 5 native/3 project, goal 196, record 190, Tickets 137, Work Items 207, UI 119, project 741/750. All four browser fixtures in EN/ZH, bundle, Clippy, wasm, attribution and inventory pass. Logs and fixture archives are under `p3-4-fix1-*`.

## Review fix 2

- `24393497` reproduced both native failures (unresolved request lost on account switch and silent handoff when a conversation exists) and the Cancel regression in `check-definition-pending.mjs` against the unchanged bundle.
- `aaeaa6e9` reuses the definition receipt and retained editor. The original request and author survive until a read-only check proves that the goal was recorded or absent; a later write uses a fresh request. Both handoff entry points show the native conversation notice.
- On clean `aaeaa6e9`, host `panel_delegate` (7), project `panel_delegate` (3), the foundation's definition tests, goals (199), record (190), Tickets (137), formal UI (119), all five browser fixtures in EN/ZH, and bundle verification passed. See `p3-4-fix2-*-final.log` and the archived browser inputs.
- Task 6's full project pass checks the existing project snapshot contract. The pending request is now exposed beside that snapshot in Tickets state; the retained draft and read-only reconciliation behave the same.

