# Batch A — keyboard completion and a stalled continuation (2 items)

Read `p3-batch-common.md` first. Head: `50a9b3cb`. Logs: `evidence/p3-batchA-<phase>.log`.
(An earlier interrupted attempt left a reference patch at
`evidence/wip-final-fix2-tests-50a9b3cb.patch` — you may read it for ideas; do not apply it wholesale.)

1. **Tab / Enter must complete a choice and an undo.** The person in the blind test may use only the
   mouse wheel, Tab and Enter. Today the decision's option radio group is a single Tab stop
   (`desktop/packages/assistant-web/src/tickets/WorkItemsDecisionView.tsx:64`), and the undo choice is a
   dropdown that starts blank (`WorkItemsDeliveryChangeView.tsx:121,171`). Make every option its own Tab
   stop that Enter selects; the undo choice defaults to the only option when there is one, and with two
   each is a Tab stop that Enter selects. Browser test (`tools/work-items-browser/check-panel.mjs`):
   starting from the page (not a pre-focused control), with Tab and Enter only, choose the **second**
   option, and undo a delivery that has **two** possible earlier versions.
2. **A recorded choice must never stall silently.** After a choice is recorded, the app queues one
   continuation turn for the assistant; if it cannot be queued or times out waiting
   (`desktop/crates/ui-egui/src/tickets/work_items_inbox.rs:554`; `desktop/crates/ui-egui/src/agent_chat/mod.rs:2290,2331`),
   the person sees nothing. Reuse the existing state: the goal shows **Stopped** with its existing
   "Let the assistant continue" action plus one plain line that the assistant did not pick it up.
   Host test (`desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`): queue refused / timed out →
   Stopped + the action; pressing it starts exactly one continuation.

Checks after the fix: the browser fixtures you touched ×3 (`b check-panel.mjs`), bundle `--check`,
`t -p solidcraft --bin intcad goal_`, `t -p solidcraft-ui-egui --features test-support --test window_work`.
