# Plan 2 close-out — whole-branch review

Base `8a012b44`; final candidate `aa37afbc`. Production Assistant dispatch remains disabled. The net branch diff is +816/−305 lines including tests, inventory, and the W13 merge.

| Item | Resolution and commit |
| --- | --- |
| I5 | `a62c960d` — one gate under the writer lock for each closure or delivery; `625e046e` exercises 12/50-goal spawn ceilings, and `6147e4cf` adds the typed blockers to the existing error disclosure matrix. |
| Simpler: direct start | `a62c960d` — removed the unused wrapper and second phase-destination lookup. |
| Simpler: contribution rebind | `a62c960d`, `b810e900` — tests now exercise the same post-open receipt check as the live path. |
| I1 | `a62c960d`, `aa37afbc` — the active binding belongs to one conversation until released; the approved copy already carries that conversation. Conversation ownership is native-only. |
| I2 | `a62c960d` — comment, edit, check, and opening a Decision use the same goal scope; unrelated item IDs are rejected. |
| I3 | `a62c960d` — Decision lookup includes related tickets and requirements from that scope. |
| I4 | `a62c960d` — inspect returns the definition and tip from the same load. |
| I6 | `a62c960d` — a one-second final ref probe discards an unverified scan and uses the existing incomplete state rather than a second history store. |
| Boundary 1 | `a62c960d`, `87e909a6` — the original writer is checked again at publication and save adoption; post-admission Git uncertainty remains unverified. |
| Boundary 2 | `a62c960d` — save notices use the existing design/account-scoped slot, including late recording results. |
| Boundary 3 | `a62c960d` — a known write outcome survives settlement failure with a separate recovery status; bridge logs use operation ID, capability, and fixed codes. |
| W13 | `547ecc84` — plain second-parent merge of `97cc178a09aa73592ce4eab6fd828a957b7bc4b6`; `desktop/SOURCES.tsv` was the only conflict and its union kept row order and recomputed hashes. `0558fe93` updates the CLI test fixtures to Plan 2's Actor and registered read APIs; the production write hold is unchanged. |

I7, I8, and the other Plan 3 items were not part of this batch.

## Tests

- Clean `625e046e` RED (`p2-9-route-red.log`): Decision lookup missed the linked requirement, and the 12-goal delivery exceeded 250 Git spawns.
- Clean `4dba0c35` RED (`p2-9-boundaries-red.log`): those two cases plus conversation ownership, saved-record revocation, save notice scoping, and preservation of a confirmed result after settlement failure; 61 passed, 6 failed.
- Clean `87e909a6` GREEN (`p2-9-*-final.log`): `window_work` 67, the live rebind suite 14, journey 8, goal tests 186, record 185 (one ignored), guards 58, Tickets 137, Work Items 202 (one ignored), seven formal UI suites 119. Task 4 save (16), Task 5 inbox (16), human response (2), budget (5), bundle, attribution (15), inventory (1,326 checked), and diff checks passed. Host code is unchanged between this run and `0558fe93`: the follow-up corrected only the W13 CLI test fixtures and corresponding source hash.
- Clean `0558fe93`: full CLI suite passed, including refusal of every classified record write without a project diff and successful classified reads, including `work_item.gate` and `work_item.open_decisions`.
- Combined 12-goal close/deliver: 102/171 Git spawns. At 50 goals: 141/210. All four are under 250. Inbox stayed at 64 and 218 spawns.
- Both full project modes passed on `6147e4cf` (737 default, 746 `test-support`, each with 27 ignored subprocess fixtures); MCP passed (14). `a8f47525` only collapses the child-ticket ancestry condition flagged by Clippy; it leaves the check order and short-circuit behavior unchanged.
- Clean `aa37afbc` passed strict project Clippy, wasm, desktop/CLI checks, CLI (9), bundle, attribution, inventory, and `git diff --check`. The whole host ran once: 891 passed, one ignored, three baseline failures. #174 and #193 passed.

The whole-host failures were `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`, `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`, and `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`. The ignored test is the existing `assistant_web::work_items_record_tests::record_after_ref_read_failure_child` subprocess fixture. The branch is clean.
