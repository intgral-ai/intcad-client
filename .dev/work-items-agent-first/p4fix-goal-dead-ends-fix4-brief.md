# Closing fix — keep the person's selection on reread; one outcome-aware Review rule on both surfaces

ONE tiny, test-first batch (two small items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other
checkouts. Same "Where" rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-goal-dead-ends-brief.md`
(worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-dead-ends`, branch `fix/work-items-goal-dead-ends`, head
`33f344e4`, clean; build-env cargo; build tool for `dist/`; fixtures run directly; attribution must pass; SOURCES rows).

## Findings (scoped re-review)
1. `5e5c74de`, `desktop/crates/project/src/work_items/panel.rs` ≈2059 (`finish_delegated_definition`): `self.read(Some(&item))`
   selects the new goal when the worker finishes, even if the person has meanwhile left the form or selected something
   else. Reread **with the current selection** (including none) so the list gains the goal without moving the person.
   The goal must still open when the person chooses it. Keep the pinned-comparison skip and the unknown-id check.
   Strengthen the test (`desktop/apps/solidcraft/src/assistant_web/goal_tests.rs` ≈829–834) to assert the **open response
   succeeds** (not only the final detail id), and add a case where the person selected another item before the worker
   finished: the selection stays.
2. `33f344e4`, `desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx` ≈689 vs `WorkItemsGoalFlow.tsx`
   (`describeGoal`/`canOpenAcceptance`): a **returned** goal can still be gate-ready (`panel_goal.rs` ≈217,
   `work_items_inbox.rs` ≈877); the goal page offers Review delivery while Goal Home suppresses it. Use **one** helper for
   the secondary Review action on both surfaces, decided the same way (gate readiness or closed, plus the same outcome
   rule), and add a fixture case: returned + gate-ready goal → card and page agree.

## Do
`test:` commit (RED log `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-deadends4-red-<short sha>.log`),
then `fix:` commit (GREEN `…/p4fix-deadends4-green-<short sha>.log`, including full `goal_tests` and the touched fixtures 3×;
first line full SHA, last line `EXIT=<n>`). Never amend a commit a log names.

## Return (≤ 8 lines)
Commits; RED/GREEN with log paths; the rule you chose for item 2; `Simpler alternatives:`.
