# Batch B — acceptance dead ends and review placement (2 items)

Read `p3-batch-common.md` first. Head: the branch head the controller names. Logs: `evidence/p3-batchB-<phase>.log`.

1. **Acceptance dead ends.** (a) When the goal conflicts with the main design and an assistant
   conversation is bound, "Ask the assistant to bring in the main design's changes" queues a
   continuation and then also calls an older route that refuses because a conversation is bound
   (`desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx:529`;
   `desktop/crates/ui-egui/src/tickets/work_items_delegation.rs:246`) — remove that second call; the
   continuation is the action. (b) The single "Review work" entry is derived from child-task progress,
   so a goal completed by hand with no child tasks has no way to open acceptance, although the native
   gate allows it (`WorkItemsGoalFlow.tsx:57`; `desktop/crates/project/src/work_items/gate.rs:326`) —
   derive "Review work" from the native gate's answer (the goal can be accepted). Tests: browser — the
   conflict action posts only the continuation; a goal with no child tasks that the gate accepts shows
   "Review work".
2. **Review placement must reset with the page.** Opening any review widens the panel
   (`ticket_work_items_review_open` → native `review_open`); closing or resetting Tickets leaves it set
   and relies on React cleanup (`WorkItemsReview.tsx:17`; `desktop/crates/ui-egui/src/tickets.rs:317,870`).
   Clear `review_open` natively on page reset, close and reopen. Host test: open a review, close
   Tickets, reopen → ordinary width.

Checks after the fix: `b check-panel.mjs` ×3, bundle `--check`, `t -p solidcraft --bin intcad goal_`,
`t -p solidcraft --bin intcad tickets_`.
