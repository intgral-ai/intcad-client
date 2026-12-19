# Fix batch 3 — strings reach the installed window, plain neutral copy, gate-aware "Review delivery"

ONE small, test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-dead-ends`, branch `fix/work-items-goal-dead-ends`, head
`5e5c74de` (clean). Same build/test/bundle rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-goal-dead-ends-brief.md`
(read its "Where" section). Run `python3 -B tests/test_product_attribution.py` before returning; rebuild `dist/` only with
the build tool; update `desktop/SOURCES.tsv` / `inventory.json` for changed listed files.

## Review findings to close (independent review of `6e713414`)
1. **Strings never reach the installed window (Blocking).** The two new keys `ui.work_items_open_stale` and
   `ui.work_items_accept_review_blocked` (pending `work-items-goal.json`) are not in the native `page_strings()` list
   (`desktop/crates/ui-egui/src/tickets.rs` ≈5084 area, the table of `("workItems…", "ui.work_items_…")` pairs), so the page
   gets no text; `goal_tests` key-coverage (`desktop/apps/solidcraft/src/assistant_web/goal_tests.rs` ≈5757) fails for them.
   The browser fixture builds its own strings from JSON and hid this.
   Also: the refusal is no longer usually a stale list (batch 2 rereads the list after a hand-off), so make the open-refusal
   copy **neutral** — say the goal could not be opened and to refresh and try again, without claiming the list is out of
   date — and in Chinese call the panel **工单** (the window's label, `rail.tickets`), not "Tickets". Keep the blocked-review
   reason accurate for what blocks it (in progress vs. still reading), or use one neutral sentence if the page cannot tell.
2. **"Review delivery" offered where it cannot work (Blocking).** `6e713414` added Review delivery to every `openAssistant`
   state on the goal page (`desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx` ≈685–692), including
   returned/undone goals without delivery data and goals the gate says are not ready. Use one explicit, gate-aware rule on
   both surfaces (card ≈`WorkItemsGoalFlow.tsx` 65–70 and goal page): show the secondary Review action only when the
   goal's `acceptanceReady` (or closed) says acceptance can open.

## Do
`test:` commit — (a) a native test (or extend the existing key-coverage test) proving both keys are served to the page in
EN and ZH; (b) browser fixture assertions: a returned/undone goal and a not-acceptance-ready goal show **no** Review
delivery; an acceptance-ready no-session goal shows Open Assistant primary + Review secondary on both card and page; the
open refusal text is the neutral sentence. RED log → `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-deadends3-red-<short sha>.log`.
`fix:` commit — make them pass; GREEN on the committed SHA from a clean tree, including the full `goal_tests` and the
assistant-web fixtures you touched (3× each) → `…/p4fix-deadends3-green-<short sha>.log` (first line full SHA, last line
`EXIT=<n>`). Never amend a commit a log names.

## Return (≤ 10 lines)
Commits; RED/GREEN with log paths; final EN/ZH strings; checks; `Simpler alternatives:`.
