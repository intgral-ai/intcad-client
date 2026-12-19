# Plan 3 Task 7 — Accept and deliver

Checkout: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch `feat/work-items-agent-first-p2t3`.

## Acceptance record

The shared review opens in the main area and shows the frozen candidate model and destination. App checks show their verdicts and available measurements. Manual rows are separate; every row must be checked before either acceptance action is enabled. A scan preserves ticks for the same review. A different candidate or destination invalidates the ticks.

`Accept and deliver` uses the existing delivery writer and event. The event retains `item`, `source_ref`, `source`, `target_ref`, `target`, `candidate`, `decision`, and the existing actor fields. Its `extra.acceptance` contains:

| Field | Recorded value |
| --- | --- |
| `reviewer`, `actor_provenance` | Signed-in person's label and the existing reported/unverified attribution |
| `review`, `candidate_tree` | Exact frozen review and the tree that was reviewed |
| `checked` | Exact set of manual requirements the person checked |
| `verdicts` | Per-requirement ID and verdict, separately recorded Decision reference for a reviewed waiver, and the app's check evidence when available; the ticked rows say `human_checked` |

The delivery commit keeps the frozen parents. Removing its single delivery receipt reconstructs the reviewed tree. The protected publication worker verifies the destination and exact receipt before reporting Recorded, and uses existing journal settlement, guarded reload, scoped notices, and Save/Save As/Quit ownership. An unverifiable result keeps a recovery hold.

`Accept now, deliver later` records the same acceptance evidence in a goal closure and leaves the destination unchanged. `Not yet` records the reason in the goal's activity and sends it only to the same live Assistant conversation when dispatch permits it. With dispatch held or no matching session, the page says the reason was recorded and the Assistant is stopped.

## Refusal and result coverage

| Condition | Verification |
| --- | --- |
| Missing, duplicate, or extra checks; app-measured row cannot be ticked | `panel_accept_delivery_binds_checks_to_review`; `acceptAndDeliverOnce` |
| Source or destination moved; checkout dirty | `panel_accept_delivery_refuses_a_moved_source_or_destination_and_a_dirty_checkout`; the browser resets ticks on a destination advance |
| Measured miss, unsupported check, open Decision | `panel_accept_delivery_refuses_automatic_misses_unsupported_checks_and_open_decisions` |
| Incomplete local task-ref scan | `panel_accept_delivery_refuses_a_warning_in_the_locked_task_ref_scan` |
| Ref moves between measurement and publication | Existing guarded delivery publication regression in `work_items_closure` |
| Worker disconnect; trying the old review again | `panel_accept_delivery_reconciles_interruption` |
| Save / Save As / Quit while an admitted publication owns the checkout | `panel_accept_delivery_reconciles_interruption`, W11/W12 goal regressions and `record_quit` |
| One receipt, receipt-only tree change, and no false delivery on either secondary action | `panel_accept_delivery_binds_checks_to_review`, `panel_accept_delivery_records_only_the_action_the_person_chose` |
| Non-route refusal precedence | `non_route_delivery_reports_missing_closure_before_gate_blockers` |

## Evidence

- RED `cb89151a`: the project assertions show legacy human delivery omitted acceptance evidence and ignored the broken-ref warning; the host refused the new review entry, and `acceptAndDeliverOnce` could not find it in the unchanged bundle (`p3-7-native-red.log`, `p3-7-browser-red.log`).
- GREEN: Task 7 implementation `b588d966`, verified with the Task 6 preview follow-up at clean `e8b7f1c027d05a78bed4232a7b7103330cdbcbf0`. Replay archives: `p3-7-browser-inputs-red.tar.gz` and `p3-7-browser-inputs-e8b7f1c0.tar.gz`. Each archive contains 67 fixture and locale files; RED used the unchanged bundle.
- Project acceptance (4), host acceptance (2), closure (29), W11/W12 goal regressions (207), Tickets (137), Work Items (207, one ignored), `record_quit` (3), and `window_work` (67) passed. These filters overlap.
- Project default mode: 745 passed, 27 ignored. Project with `test-support`: 754 passed, 27 ignored. All seven formal UI suites (119), MCP (14), strict project Clippy in both modes, wasm, bundle verification, attribution (15), and inventory (1,326 checked, zero stale) passed. All six browser fixtures passed in EN/ZH, three times each.
- Earlier verification caught a main-destination marker in the shared project snapshot and missing entries in the signed-out route fixture. The marker now travels in Tickets state beside the snapshot and the fixture covers the new routes. The final project-schema and signed-out tests passed.

The only whole-host run on `e8b7f1c0` (`p3-7-whole-host-final.log`) had **917 passed, one ignored, and three known failures** (exit 101), the same failures as the Task 6 baseline:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

## Simpler alternatives

Use the shared review page and existing `delivery` and `goal_closure` records rather than adding a separate acceptance journal or production route. The product owner chose the in-page detached preview with the existing renderer on 2026-12-13; the native 3D variant is deferred.

`p3-6-fix1-native-final.log` and the Task 7 preflight logs naming `207deb19` or `3eb7298d` are superseded. The former crossed a source change during the run; the latter name amended preflight commits. The clean combined verification above is the delivery evidence.

## Review fix 1

- RED `72d4d164`: goal comparison could publish; the parked writer froze a candidate after an account switch; accept-later closed against unrecorded changes; and a recorded return did not replace the offer to review. The browser RED initially matched the shared “Review delivery” caption; the GREEN fixture uses the comparison destination picker itself. The native RED exercises the actual bypass. See `p3-7-fix1-*-red.log` and the archived fixture and locale inputs.
- `f35fafea` gives both goal entries the acceptance writer, shares requirement text and destination labels, checks the account before freezing, reuses closure admission, reports a write with unverified read-back as Uncertain, and projects a recorded return. A non-goal Work Item with a local task branch and a listed destination may still use the foundation comparison writer; the notice regressions exercise that path with tickets. In EN/ZH, alternates show the destination's design name and recorded version; copies with no observable distinction cannot be selected from the picker.
- Both project modes, strict project Clippy in both modes, all seven UI suites, MCP, and bundle verification passed. The full browser run passed the acceptance review in EN/ZH on all three runs; its only failing fixture was the deliberate Task 8 RED in `check-panel.mjs`.
- The initial host run found two regressions: a notice fixture mixed goal and ticket definitions across the same merge, and destination display reads consumed the injected history failure before the history scanner could classify it. `2de252af` fixes both. On the clean rerun, W11/W12 (211), `window_work` (67), delivery (49), restore (31), closure (11), recovery (59), and all 11 Work Items undo cases passed. The broad `undo` filter also picked up the known fullscreen/undo viewport failure (`p3-7-fix1-host-rerun.log`, exit 101).
- The acceptance picture still needs a native camera route and scene lifetime to support interaction. Reuse the detached preview component in Task 8 rather than adding a second viewer.
- The combined Task 8 revision `92f9540f` wires the shared detached preview into acceptance. All seven browser fixtures and bundle verification passed (`p3-8-browser-green.log`, `p3-8-static-green.log`).

## Review fix 2

- RED `33240501`: the detail still listed a destination for a child ticket, and the project writer published its inherited goal with a measured miss. See `p3-7-fix2-native-red.log` and `p3-7-fix2-writer-red.log`.
- GREEN preflight `7a501d2e`: the project writer follows `parent` links at the reviewed source and candidate and refuses a goal-owned item before publication. The panel suppresses its destination list. All six `panel_accept_delivery` project cases passed. The same path leaves standalone items eligible.
- The clean host rerun passed 262 tests; both project modes, MCP, and bundle verification passed. The project runs excluded the deliberate Task 9 native RED and the full browser run reached both deliberate Task 9 fixture failures; its other fixtures passed. See `p3-7-fix2-*-final.log`.
- Panel checklist (P3): Accept later checks the invoking checkout rather than a destination open in another copy. Closure does not write the destination; a later delivery still refuses a dirty target. No code change in this pass.

## Review fix 3

- **The floor:** a goal has one way to deliver — its acceptance page. The review found a new, parentless ticket made from a goal's own copy could carry the goal's work to the destination through the ordinary picker, because the earlier writer check followed `parent` links only.
- **The writer rule.** After the existing parent-link refusal (kept; it names the item and the goal), a non-acceptance delivery now also reads the write set the writer already computes (`checkout_write_set(target_tip, candidate_tree)`) and refuses when any Work Item definition in it is a goal in the candidate or in the destination tree. No link is followed and no history is walked: only the two trees are read (`delivery_goal_write`). A goal's definition the destination does not have yet is the goal's own work.
- **The kind guard is unconditional.** A candidate whose item is a goal is refused on the generic delivery path even without a panel review (the held `work_item.deliver` command); only the goal's own writer (`deliver_goal`, acceptance) passes its pins.
- **Plain words.** Both refusals are now typed (`DeliveryError::ItemInGoal`, `DeliveryError::GoalWorkNotAccepted`) and projected as `RefusalReason::item_in_goal` / `RefusalReason::goal_work`, so the panel shows the sentence and the next step in normal text: "This Work Item is part of the goal <name>." or "This change includes work of the goal <name> that has not been accepted.", then "Add it to the goal, then accept the goal." The name is the goal's title through a new title-safe display-name constructor (`PageError::refused_title`, `FileName::title`), which keeps the title's own words (separators included) and strips control and bidi characters. The collapsed details keep the writer's fuller sentence ("This ticket is part of the goal … Merge it into the goal, then accept the goal."). Normal text says **Add**, not "merge", because `every_situation_and_refusal_speaks_without_git_words` (page_error_summary) bans Git wording in every summary and next step; the handover's sentence was its plain intent, and the audit is the stricter rule.
- **Tests.** RED at clean `a977f190` (`p3-7-fix3-red-final3.log`, six pass / four fail, exit 101): a parentless ticket from a goal copy, a ticket re-parented away from its goal, and a goal through the generic delivery path all delivered before the fix, and the panel's goal-work refusal was not plain text. GREEN `bf73f18e` (product) with `89bb42ef` (the host history fixture records the same receipt the goal writer records for its frozen candidate directly on the destination, because the acceptance route needs a settable destination and would change that fixture's legacy goal-review branch; product tree unchanged).
  - `panel_accept_delivery_parentless_ticket_cannot_deliver_a_goal_copy` — refused, files and both refs unchanged.
  - `panel_accept_delivery_reparented_ticket_cannot_deliver_a_goal_copy` — refused after the parent link is removed, refs unchanged.
  - `panel_accept_delivery_goal_cannot_use_legacy_delivery` — refused with the acceptance-page message, refs unchanged.
  - `panel_accept_delivery_goal_work_refusal_is_plain_text` — the real panel comparison refuses and shows the summary and next step in normal text, with the details still holding the full sentence.
  - `panel_accept_delivery_standalone_ticket_still_delivers` — a ticket created from the destination still delivers; the receipt names the delivered task version.
  - `panel_accept_delivery_child_cannot_use_legacy_delivery` now also pins the child refusal sentence. Unit tests added with the fix pin both plain sentences in EN and ZH and the title display name.
- **Reruns at clean `89bb42ef`:** project acceptance 10; host `panel_accept_delivery`/delivery/closure/`window_work`/goal groups 263; project default and `test-support` all green; strict Clippy both modes; MCP; bundle `--check`; all headless browser fixtures EN/ZH three times. Logs: `p3-7-fix3-{project,host,project-all,project-support,clippy,clippy-test-support,mcp,bundle,browser}-green.log`. The earlier RED logs (`p3-7-fix3-red.log`, `-red-final.log`, `-red-final2.log`) are superseded: they name test commits whose wording or Clippy spelling was corrected before the fix.
- Panel checklist (Task 7 fix-2 re-review): re-parenting through the human edit command and delivering a top-level goal through `work_item.deliver` can no longer bypass the acceptance writer. Ticked in `enablement-checklist.md`.

## Review fix 4

- **New work never starts on a goal's copy.** `panel_definition::create_base` now returns no create pin when the checked-out tip's own tree carries a goal definition, and the native create route (`panel_definition::record`, `Request::Create`) refuses with `RefusalReason::NewWorkFromMain` — "New work starts from the main design." then "Switch to the main design, then create it." (EN + ZH in the audited closed set, so the page-error words test covers it). Only the tip's tree is read: no history and no link following (`checkout_goal`). This catches the goal's task branch, a contribution from it, and a goal child's branch — all carry the goal definition — including the re-review case where the destination already contains the same goal and the ticket carries only a newer model: the ticket cannot be created at all, so nothing is delivered. The write-set guard from fix 3 stays as defence in depth, and both existing refusals keep their plain text. The goal-linked child route (`WorkItems::create_as` with a `parent` link) bases on the goal's task tip and is untouched; a destination-based create still records.
- **The native create route has no UI caller once the branch is a goal copy:** `Panel::submit_definition` compares the page's pin with `create_base`, which is now absent, so the form is not offered; the registered route is still closed by the refusal above.
- RED `7dc078fd` (`p3-7-fix4-red.log`): creating a parentless ticket on the goal's own branch, a goal contribution copy and a goal child's branch all recorded. GREEN `8c696f76`: the same three are refused with refs and files unchanged, the destination still records, and the goal child's route still records. Reruns at `8c696f76`: full project default and `test-support`, strict Clippy both modes, host `panel_accept_delivery`/delivery/closure/`window_work`/goal groups (264), MCP, bundle `--check`, and all headless fixtures EN/ZH three times (`p3-7-fix4-*.log`).

## Review fix 5

- **The goal-copy test now uses the branch, not the tree.** Fix 4 read the checked-out tip's tree for any goal definition; after a goal's first delivery the destination tree holds that goal, so `create_base` vanished on the destination and "New goal" was disabled forever. `checkout_goal` now takes the checked-out reference: `refs/heads/task/<id>` tests item `<id>` at the tip (its kind, or the `parent` chain at the tip reaching a goal), and `refs/heads/work/<item>/…` tests `<item>` the same way. Any other branch — main, an alternate destination — is never a goal copy, whatever definitions its tree holds. Only tips are read; no history. The create refusal text and fix 3's write-set delivery guard are unchanged.
- **Tests.** RED `83cd52f5` (`p3-7-fix5-project-red.log`): after a delivered goal sits in `main`, `create_base` on main was absent and the test's destination create failed. GREEN `57446022`: on main `create_base` is Some, a second goal and a standalone ticket both record, while the goal's task branch, a goal contribution copy and a goal child's branch are still refused with refs and files unchanged; the goal child's goal-linked route still records. The browser fixture `aDeliveredGoalKeepsNewWorkAvailable` (delivered goal in the destination) keeps the page's "New goal" available; it passes on the unchanged bundle too because the page only needs `createBase`, so it guards the page wiring rather than the native regression.
- **Reruns at `57446022`:** full project default and `test-support`, strict Clippy both modes, host delivery/closure/`window_work`/goal groups (264), MCP, bundle `--check`, all headless fixtures EN/ZH ×3 (`p3-7-fix5-*.log`).
