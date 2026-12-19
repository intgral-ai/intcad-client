# Plan 3 Task 9 — manual work under the goal menu (no cancel: owner decision S4)

## Where

Same checkout and branch, continue from `92f9540f` (Tasks 1–8; Task 7's fix 1 is in its
scoped re-review and Task 8 in independent review — blocking findings reach you as
follow-ups). Environment and discipline as in `p3t1-brief.md`. Logs
`evidence/p3-9-<phase>.log`, each from a clean tree at the SHA on its first line. No push,
CI, GUI, intcad-e2e, other checkouts or subagents.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, **Task 9** (files;
interfaces; named tests; five steps), and the end sections — **S4 supersedes the task
text: no cancel** (no `goal_cancelled` event, no `ticket_work_items_cancel_goal`, no
admission block, no "cancelled" state, no pause/cancel entry; a person stops the
assistant and the goal shows "stopped" with "Let the assistant continue"); **S5 withdrawn**
(manual pages do go into the main-area `WorkItemsReview` shell); the Plan 2 carry-in for
Task 9 (an assistant-started conflicted integration leaves a durable checkpoint whose
handle lives only in the active lease, `work_items_session/dispatch.rs:984` — reconcile it
through the native comparison lifecycle so a goal switch or restart can resume or abandon
it). Panel design §6a "⋯ / 自己动手", §4.5, §4.8.

## What to build

- Under the goal's "⋯ / Do it myself" menu: description, add / edit requirement, my own
  copy, merge my copy in, history, restore one file, redirect the destination. Each opens
  in the main-area `WorkItemsReview` shell (primary bottom-right, explicit way back to the
  goal) and reuses the existing pinned workers — compare, delivery-change, third-result,
  contribution, restore, recovery. No second worker family.
- **Delivery is not in this menu**: Task 7's fix made acceptance the only way a goal is
  delivered; the comparison stays read-only.
- Older read-only views (legacy goals, S2) and all native guards stay; every manual IPC
  still goes through the native human guards (signed in, page activation, current
  account). Retained third-result edit and a current file that changes during a restore
  are covered (the plan's named test, renamed without "cancel": e.g.
  `panel_manual_actions_remain_distinct` + browser `manualActionsRemainAvailable`).
- Plain words only (EN + ZH; overlay + SOURCES); no branch names in pickers.
- Simple engineering: if a menu entry needs a new mechanism or stored state, return the
  simpler alternative first.

## Checks

The renamed named tests; `b check-panel.mjs check-contribution.mjs check-legacy-panel.mjs`
(all fixtures green); `t -p solidcraft --bin intcad work_items_contribution_tests`; the
delivery / undo / restore / closure / recovery groups; W11/W12; `window_work`; bundle
`--check`; seven UI suites; project both modes; MCP; clippy; wasm; attribution; inventory;
whole host once at the final commit. `evidence/p3-9-report.md`: each menu entry → worker
reused → guard → test; how the assistant's conflicted-integration checkpoint is resumed or
abandoned after a goal switch / restart.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
