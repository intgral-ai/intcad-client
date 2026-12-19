# Goal card status — batch 2 after the task review (same worktree/branch)

Same rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-goal-status-brief.md` (worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-goal-status`, branch `fix/work-items-goal-status-while-working`, head
`ec6f2e41`, **pushed as PR #273 — add commits, never amend**). Logs
`…/evidence/p4fix-goalstatus2-{red,green}-<short sha>.log` (first line SHA, `--- dirty: 0`, last line `EXIT=<n>`; RED runs
each new check by name). **The GREEN log must contain everything:** new checks 3×, all `check-*.mjs` work-items browser
checks once, `build.mjs --check`, attribution (`python3 -B tests/test_product_attribution.py` from the repo root), and if
you touch Rust: from `desktop/`, `direnv exec . build-env cargo test -p solidcraft goal_tests` + wasm check.

## Task review of ec6f2e41 (changes requested)
1. **Blocking — acceptance entry lost.** `WorkItemsView.tsx:668–695`, `WorkItemsGoalFlow.tsx:135–144`: the card's
   secondary **Review work** opens the goal detail, but the detail page renders no review button for the `progress`
   kind, so a gate-ready goal loses its acceptance entry (dead end).
2. **Blocking — "worked" is goal-level, not turn-level.** `WorkItemsGoalFlow.tsx:83–94`: an earlier integrated task or an
   applicable waiver lets a new running turn read "Ready for your review" before it produces anything; and gate-ready,
   taskless work that needs only manual confirmation (`project/.../gate.rs:315–333`) is hidden behind "working".
   Reviewer's simpler design: one progress row whose gated secondary review action also renders on goal detail, and
   **goal-scoped turn state** to tell active work from review readiness.

## Do
- **Turn state:** `goal.session` is set only when the goal is bound to this window's own Assistant conversation
  (`crates/ui-egui/src/tickets/work_items_inbox.rs` `scope`: `inbox_session(&live, &app.agent_chat.conversation)`), and
  the same page already knows whether that conversation's turn is running (the chat's busy/working state the composer
  and header use — find it in `App.tsx`/`host.ts`). Use: **running = `goal.session` set and the chat's turn running**.
  Drop the `worked` heuristic.
- Rows: running → the existing working row ("The assistant is working", or `workItemsHandoffBound` when the Assistant is
  unavailable), with **Review work** as the secondary action when `canOpenAcceptance`; not running → the existing
  precedence (`canOpenAcceptance` → "Ready for your review", …). If, with the same flag, an idle bound goal with nothing
  reviewable can plainly say it stopped (existing `workItemsGoalStopped` + the existing progress action) instead of
  "working", do it too — that closes issue #274 — otherwise leave it.
- **Goal detail** renders the same gated secondary review action for the working/progress row, so the acceptance page
  is reachable wherever the gate allows (item 1).
- Tests first (browser, real page with goal fixtures): (a) fresh bound goal, turn running → working, no review-ready;
  (b) goal with an earlier integrated task / waiver and a new running turn → working, not review-ready; (c) same goal,
  turn ended, gate ready → "Ready for your review"; (d) taskless gate-ready goal needing only manual confirmation, turn
  ended → review-ready; (e) from the working card, Review work → goal detail shows a working review action that opens
  acceptance when the gate allows; (f) unchanged rows keep their texts.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); where the turn state comes from; whether #274
is closed by it; `Simpler alternatives:`.
