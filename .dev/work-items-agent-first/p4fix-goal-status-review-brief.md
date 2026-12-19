# Task review brief — goal card status while the Assistant works (`9749ed57..ec6f2e41`), read-only

Review committed code only: `git -C /home/hyjing/Code/intgral/.worktrees/client-154-goal-status show|diff|log`,
`git show ec6f2e41:<path>`. No edits, builds, subagents, VMs or GUI.

## Context
IntCAD desktop CAD app; Tickets panel is a React WebView page (`desktop/packages/assistant-web/`). Real windows (Linux and
Windows, release rehearsal R4): after **Open Assistant** on a fresh goal (two requirements, no work), while the chat said
"Working…", the goal card read **"Ready for your review"** with primary **Review work** and "0/2 requirements met · 0/0
tasks included" — an untrue statement. Brief given to the implementer:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-goal-status-brief.md`.

## The fix
`desktop/packages/assistant-web/src/tickets/WorkItemsGoalFlow.tsx` ≈82–95: a goal with a bound Assistant session and
nothing produced (no outcome, no task, no confirmed requirement passed/waived) returns the existing working row
("The assistant is working" / `workItemsHandoffBound`) before `canOpenAcceptance`, with Review work as the secondary
action when the gate allows; once work exists a gate-ready goal still says "Ready for your review". The page gets no
turn-running flag, so a bound session stands for "working" (as the existing last branch already did). New browser check
`tools/work-items-browser/check-goal-working-status.mjs`; `dist/`, inventory, `SOURCES.tsv` rebuilt by the tool.
Logs: `…/evidence/p4fix-goalstatus-red-e3a43016.log` (EXIT=1), `…/evidence/p4fix-goalstatus-green-ec6f2e41.log` (new check
3×, EXIT=0), `…/evidence/p4fix-goalstatus-green-full-ec6f2e41.log` (controller: all 14 browser checks, build --check,
attribution, EXIT=0).
Known and accepted as P3 (pre-existing, will be an issue): a bound session whose turn ended with nothing produced still
reads "working".

## Check
Spec: does it remove the untrue "Ready for your review" in the observed case without changing other rows (delivered,
confirm, choose, stalled, undone, returned, recorded hand-off whose turn never started → Open Assistant, stopped)? Is
`worked` right — e.g. can an earlier round's integrated task or a waived requirement make a fresh working turn read
"Ready for your review" again, or can genuinely reviewable work be hidden behind "working"? Is Review work still offered
only where its acceptance page can open? Quality: simplest change, test meaningful (renders the real page with goal
fixtures), no hand edits of `dist/`.

## Output (≤ 25 lines): **Blocking** / **Checklist** / **Simpler** with file:line at ec6f2e41 and a one-line reason
(Blocking only for a broken floor, hidden data, an untrue statement, or a dead end). End with `Verdict:`.

---
## Scoped re-review (round 2: `ec6f2e41..a3048427`)
The task review above requested changes (Blocking: goal detail had no review action for the progress row → acceptance
entry lost; `worked` was goal-level, not turn-level). Round 2 brief: `p4fix-goal-status-fix2-brief.md`. Changes: the
`worked` heuristic is gone; the host publishes `assistantRunning` live at page publication
(`crates/ui-egui/src/tickets/work_items_inbox.rs` ≈25, ≈421, `agent_chat.state() == Busy`); `WorkItemsGoalFlow.tsx`
≈82–100: `session && assistantRunning` → working row with gated Review work secondary; idle bound goal with nothing
reviewable → "Stopped" + progress action (claims to close #274); otherwise the gate's review-ready row;
`WorkItemsView.tsx` ≈695 renders the gated review action on goal detail for the progress row. Logs:
`…/evidence/p4fix-goalstatus2-red-2fd8841a.log` (EXIT=1), `…/evidence/p4fix-goalstatus2-green-a3048427.log` (EXIT=0: new
check 3×, all 14 browser checks, build --check, attribution, goal_tests 284, wasm).
Verify both Blocking items are resolved, check `Busy` is the right "turn running" state (not set while e.g. waiting for
the person's approval or a permission prompt in a way that would mislabel; not stale when the chat changes and the page
is not republished), and that "Stopped" is true for an idle bound goal. Same output format.
