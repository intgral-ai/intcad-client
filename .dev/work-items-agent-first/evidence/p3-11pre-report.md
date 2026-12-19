# Plan 3 enablement preconditions — report

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t11pre`, branch
`feat/work-items-p3-enablement-pre`, start `57446022`. No push, CI, GUI, intcad-e2e, other
checkouts or subagents. Production assistant dispatch stays off in this line; the generic
ticket-write hold and the external MCP hold are untouched.

## Items → commits → tests → checklist

1. **Writer recheck at the write boundary** (enablement checklist, boundary seat, writer line)
   - `9277c2b5` test: recheck the admitted writer before create, edit and delivery record
     (RED `p3-11pre-writer-red.log`: delivery created objects after revocation; a create
     recorded after its writer was revoked).
   - `1b42919b` fix: recheck the admitted writer at each record boundary; `1d342770` fix:
     cache the acceptance writer verdict (a later compile fix; the RED log names the
     test-scaffold commit).
   - Tests: `a_revoked_writer_cannot_create_delivery_objects` (`work_items_closure.rs`,
     objects and target unchanged), `the_window_writer_is_rechecked_before_create_and_edit_record`
     (`work_items_commands.rs`, refs and definition unchanged). GREEN `p3-11pre-writer-green.log`.
   - Scope: delivery checks before its first object; window create, edit, comment, check,
     link_requirement, open_decision and integrate carry the dispatch writer predicate and
     recheck it before they record. The four non-create/edit generic writes check immediately
     before their store write; integrate also checks under its worktree lock
     (`finish_review_authorized`).

2. **A's result stays A's; teardown ends the turn** (boundary seat, second line)
   - `ee6bf027` test: end the chat turn on account teardown and scope its result (RED
     `p3-11pre-turn-red.log`: the turn stayed alive).
   - `43e5b78e` test: keep a completed write under the account that admitted it (RED
     `p3-11pre-scope-red.log`: `{"ok":true,"recorded":true}` returned after the switch).
   - `91e7364b` fix: end the chat turn on account teardown and keep its result scoped to it;
     `f29b04c4` fix: end queued turns with the account session.
   - Tests: `account_teardown_ends_the_working_chat_turn`,
     `a_window_write_completed_after_an_account_switch_is_not_reported_to_the_new_account`.
     GREEN `p3-11pre-turn-green.log`.
   - The settlement/write exception now needs the admitting turn to be live and the live
     authority to be the one that admitted it; otherwise the write is reported as a refusal.

3. **Inspect's typed parse validation** (integration seat, inspect line)
   - `9f6b2621` test: refuse a malformed Work Item definition at the window inspect (RED
     `p3-11pre-inspect-red.log`: `ok:true` with a partial item and version).
   - `05526d29` fix: reuse the typed view at the window inspect.
   - Test: `window_work_inspect_refuses_a_malformed_typed_definition` (`INCOMPLETE_PROJECT`,
     no item/version). GREEN `p3-11pre-inspect-green.log`.

4. **Decision lookup reuse + combined budget** (integration seat, "Simpler" line)
   - `8ad5aa58` test: reuse the inbox inventory for the Decision lookup budget (RED
     `p3-11pre-decision-budget-red.log`: 50 goals, inbox 254, lookup 136, same-scope write 100;
     12 goals, inbox 100, lookup 58, write 60).
   - `a0edea74` fix: answer the Decision lookup from the goal-scope inventory; widen the write
     scope with `gate::open_decisions` instead of the hand-rolled second walk.
   - GREEN `p3-11pre-decision-budget-green.log`: 50 goals, lookup 77, write 100; 12 goals,
     lookup 37, write 60. The lookup now costs less than a same-scope write and stays under the
     plan's 250-spawn budget. The dispatch stages are ≤250.

5. **Held `work_item.deliver_goal`** (Task 7 fix-3 re-review line)
   - `ff0866d3` test: refuse a goal delivery outside the acceptance writer (RED
     `p3-11pre-deliver-refuse-red.log`: the human command delivered with `decision:approved`).
   - `cc2d7aaa` fix: deliver a goal only through its admitted native writer or its acceptance
     writer.
   - Test: `goal_delivery_outside_the_acceptance_writer_is_refused_for_every_caller`
     (human and agent through the command entry; refs, target and work tree unchanged;
     acceptance still delivers). GREEN `p3-11pre-deliver-refuse-green.log`.
   - The agent's measured-evidence delivery (design §3.2) remains through the admitted window
     writer; the command entry is refused because it carries no admission or acceptance pins.

## Tests and checks at the final commit (`cc132dd2`)

`897d57b4` ran the heavy suites; `cc132dd2` only removes one trailing blank line in a test
file, so those results carry over. The named tests and clippy were rerun at `cc132dd2`
(`p3-11pre-named-green.log`, `p3-11pre-clippy.log`).

- `p3-11pre-final-project.log` (`897d57b4`): `intcad-project` default and `--features test-support`
  pass; `p3-11pre-named-green.log` (`cc132dd2`) reruns every item test green.
- `p3-11pre-clippy.log` (`cc132dd2`): strict clippy `-p intcad-project --tests` (both feature
  modes) exits 0.
- `p3-11pre-final-solidcraft.log`: the whole host binary at `897d57b4` runs 933 tests:
  928 pass, 1 ignored, 4 fail by name:
  - `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
    (long-known nav bridge);
  - `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
    (long-known startup theme);
  - `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`
    (long-known fullscreen undo/redo);
  - `assistant_ticket_writes_tests::tickets_signed_out_tests::page_handler_and_message_classification_stay_in_sync`
    — one more than the three long-known: the page handler set contains
    `ticket_work_items_compare_choose` (added by `e8b7f1c0`, an ancestor of the start commit)
    and the test's message list does not. The files are untouched by this work.
- Group runs at `897d57b4` (`p3-11pre-final-host*.log`): `window_work` 69 pass, `goal_` 217
  pass, `work_items_` 211 pass (1 ignored), `tickets_` 137 pass + the pre-existing mismatch,
  `solidcraft-mcp` passes, `solidcraft-ui-egui --test window_work --features test-support`
  14 pass. The `window_work` integration test needs `test-support` to compile; without the
  feature it fails at the start commit too.
- Bundle `--check` and browser fixtures were not rerun: no page file changed.

## Evidence notes

- The 50-goal inbox scan in the Decision-budget fixture measures 254 Git spawns with a bound
  goal carrying a confirmed requirement and an open decision. The dedicated goals-only inbox
  test measures 221 and passes; the extra reads belong to the inbox stage, not to the Decision
  lookup, and were not reduced here.

## Simpler alternatives and rulings

- The four generic writes (comment, check, link_requirement, open_decision) recheck the writer
  immediately before their store call; create and edit check there and integrate also under its
  lock. To check all six under the project lock would mean new `*_checked` store methods or a
  carried per-write admission — a larger mechanism than the existing closure.
- Item 4: the Decision lookup no longer rescans; the dispatch and inbox still scan independently
  (221 + 100 at 50 goals). Sharing the inbox inventory with the dispatch worker would cut the
  combined cost but needs the inventory carried across workers and stale-input rules; not done.
- Item 5: `work_item.deliver_goal` is refused when neither a native writer nor acceptance pins
  are present. If the floor sentence "delivered only through its acceptance page" is meant to
  refuse the in-app Assistant's measured-evidence delivery too, that removes design §3.2 and the
  Plan 2/3 evidence journeys and needs its own task.
- Ruling needed: the 50-goal inbox at 254 spawns in the decision fixture against the 250 budget;
  whether the budget is per stage (current) or per combined interaction.

## Review fix 1 (after `cc132dd2`)

1. **One admission recheck at the shared record boundary.**
   - `341c9b5d` test: `window_record_writes_recheck_the_admitted_writer_at_the_shared_boundary`
     (create, edit, comment, check, link_requirement, open_decision) and
     `window_integration_rechecks_the_admitted_writer_before_it_writes` (clean and conflicting,
     plus a checkpoint case); RED `p3-11pre-fix1-red.log` (the create and the clean integration
     still recorded after the switch).
   - `a866944b` fix: the window wrapper installs its live writer predicate
     (`work_items::action::with_write_admission`); `action::commit_on_ref_expecting_held`
     rechecks it immediately before `tree_from` (the shared first object), and integration
     rechecks before the scratch merge, the checkpoint record, a resolved blob and `write-tree`.
     A window write with no window writer is refused instead of falling back to the generic
     command (`dispatch.rs`). The per-command admission checks are removed as redundant.
     GREEN `p3-11pre-fix1-green.log`. Tests assert no new objects and unchanged refs, and the
     conflicting checkpoint case asserts no checkpoint record.

2. **Malformed Decision is incomplete.**
   - `d6dc0ecb` test: `window_work_open_decisions_refuses_a_malformed_decision`; RED
     `p3-11pre-fix2-red.log` (the malformed Decision was returned as an open row).
   - `1770875c` fix: the inventory lookup parses each Decision and refuses the lookup as
     incomplete when it does not parse. GREEN `p3-11pre-fix2-green.log`.

3. **The delivery caller is named.** `9b9e75f2` + `71e1f91f`: `DeliveryCaller::HumanAcceptance
   { checked, shown, authorized }` or `AssistantEvidence { authorized }`; the public Rust writer
   takes the enum, so a human without acceptance pins cannot reach it. The held command entry
   refuses with the same plain sentence before it reads; the inbox fixture uses the Assistant
   evidence writer explicitly. GREEN `p3-11pre-fix3-green.log`.

Checks at `71e1f91f`: `p3-11pre-fix-final-project.log` (project both modes, `EXIT=0`),
`p3-11pre-fix-clippy.log` (both modes, `EXIT=0`), `p3-11pre-fix-host.log` (`window_work` 70,
`goal_` 218, `work_items_` 211 + 1 ignored, `EXIT=0`), `p3-11pre-fix-host2.log` (`tickets_` 137
+ the pre-existing `page_handler_and_message_classification_stay_in_sync` mismatch,
`solidcraft-ui-egui --test window_work --features test-support` 14, MCP 14, `EXIT=1`). The
pre-existing mismatch is unchanged and unrelated; the three long-known desktop failures are not
in these groups. `git diff --check` is clean.

## Review fix 2 (after `71e1f91f`)

1. **Every durable integration step rechecks.** `1cc29ee9` test (RED `p3-11pre-fix2-red.log`:
   the integration still produced a review after the switch); `2148ffd8` fix: `finish_review`
   no longer passes `|| true`; `finish_review_record` checks the shared admission before
   `write-tree`, the candidate commit, the frozen review file and the candidate ref, and the
   panel's own predicate (when one is passed) still runs. Test
   `window_integration_refuses_after_the_candidate_tree_is_written`: a switch after `write-tree`
   leaves no review, no candidate ref and unchanged refs.
2. **The Assistant can cancel a pending integration.** Same pair; `2148ffd8` adds the guarded
   `integrate_cancel` window writer (through `execute_window_write`) and rechecks at
   `Integration::cancel`; the pending id is cleared after a successful cancel. Test
   `window_integration_cancel_removes_the_checkpoint`: the checkpoint record is removed, refs
   unchanged, and the boundary consulted the writer.
3. **Delivery is Assistant-evidence or human acceptance only.** `2148ffd8`:
   `deliver_goal_checked` requires an agent actor and the installed window admission (no
   predicate argument, never `|| true`); `accept_and_deliver_goal` loads the exact stored review
   and passes `shown: Some`. Tests `a_person_cannot_use_the_assistant_evidence_writer` (refused,
   refs unchanged; acceptance still delivers) and `assistant_delivery_consults_its_admitted_writer`
   (the boundary saw the predicate). The inbox fixture now closes the goal, re-freezes the review
   from the closed tip and delivers through acceptance (`2a77b80b`).
4. **Fail closed on a thread hop.** `1cc29ee9` adds the window scope token on every `Git` handle
   (it survives clones and thread moves) and the per-thread boundary counter; `2148ffd8` makes a
   token whose scope ended a refusal instead of `Ok`. A non-window `Git` stays allowed, so held
   generic commands are unaffected. Tests: the boundary counter is asserted in the create / edit /
   comment / check / link / Decision / integrate / cancel tests and the Assistant delivery test;
   the action unit test
   `a_window_write_scope_still_checks_after_a_thread_hop_and_fails_closed_after_it_ends` proves a
   live scope is honored on another thread and a stale one refuses. `f4e9b9b9` makes the counter
   thread-local so parallel tests cannot race it.

Checks at `f4e9b9b9`: `p3-11pre-fix2-final-project.log` (`EXIT=0`), `p3-11pre-fix2-clippy.log`
(`EXIT=0`), `p3-11pre-fix2-green.log` (all named tests, `EXIT=0`), `p3-11pre-fix2-host.log`
(`window_work` 70, `goal_` 218, `work_items_` 211 + 1 ignored, ui-egui `window_work` 14, MCP 14;
`tickets_` 137 + the pre-existing `page_handler_and_message_classification_stay_in_sync`
mismatch, so `EXIT=1`). `git diff --check` clean.
