# Goal card status — closing fix (batch 3) after the scoped re-review

Same rules as `p4fix-goal-status-brief.md` and `p4fix-goal-status-fix2-brief.md` (worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-goal-status`, branch `fix/work-items-goal-status-while-working`, head
`a3048427`, pushed as PR #273 — add commits, never amend). Logs `…/evidence/p4fix-goalstatus3-{red,green}-<short sha>.log`;
GREEN contains: new/changed checks 3×, all 14 work-items browser checks once, `build.mjs --check`, attribution,
`goal_tests`, wasm check. Fix exactly the items below.

## Scoped re-review of a3048427 (changes requested)
1. **Wiring:** the host publishes `workItemsInbox.assistantRunning` (`work_items_inbox.rs:421`) but the card reads
   `goal.assistantRunning` (`WorkItemsGoalFlow.tsx:88`) — in the real app a running goal still reads "Ready for your
   review" or "Stopped". The browser fixtures put the flag on the goal, masking it. → Pass the inbox flag explicitly to
   the status selector, and make the browser check use the **host payload shape** (flag on the inbox, as the host sends
   it). Also make the manual-confirmation fixture realistic (not pending verdicts) as the reviewer noted.
2. **Awaiting approval:** `agent_chat/mod.rs:3063–3096`, `App.tsx:2796–2817`: `Busy` stays true during a permission
   prompt, so Tickets would say "The assistant is working" while Chat says it is waiting for the person. → While the
   bound conversation waits for the person's approval, the card must not claim the Assistant is working: reuse the
   chat's existing "waiting for you"-style words if they can be published to the Tickets words (no new string unless
   none fits; then pending overlay + `SOURCES.tsv`).
3. **Pending first turn:** `agent_chat/mod.rs:2259–2275`: a first hand-off binds before its turn starts, so `!Busy`
   cannot tell a pending start from a finished turn → it must not read "Stopped" or "Ready for your review" then. → Treat
   the existing pending first-turn state (the hand-off's first-turn wait on this branch's base) as "working".

Publish one host value with three states if that is simplest (e.g. `assistantTurn: 'running' | 'waiting_for_person' |
'idle'`, where running includes a pending first turn), and drive the card from it.

Tests first (RED on a clean commit): host-shape fixtures for running, pending first turn, awaiting approval, idle with
nothing reviewable, idle gate-ready; a native test (goal_tests style) that the published inbox value follows the chat
state through hand-off → first turn → permission prompt → turn end. Then the fix and GREEN.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
