# Fix batch 2 — a goal created by the hand-off cannot be opened from Goal Home (root cause of the silent "Review work")

ONE small, test-first item. No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-dead-ends`, branch `fix/work-items-goal-dead-ends`, head
`6e713414` (clean). Read the repo `AGENTS.md` (root, `desktop/`). Rust tests from `desktop/` with
`direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no native `--target`). Before returning
run `python3 -B tests/test_product_attribution.py` at the worktree root (must pass); update `desktop/SOURCES.tsv` for
listed files you change. Never hand-edit `dist/`.

## Problem (independent review of `6e713414`, plus real windows)
Goal Home renders goals from a separate **inbox** scan, but opening a goal (`WorkItems::open`, refusal "the Work Items
selection is no longer current", `desktop/crates/ui-egui/src/tickets.rs` ≈4125–4154) requires the id in the **panel's
`discovered` list** (`desktop/crates/project/src/work_items/panel.rs` ≈2469–2477, 2503–2510, 2644–2686). Delegated creation
(Tickets › New goal → Hand to the assistant) updates the receipt and invalidates the inbox **without rereading that list**
(`desktop/crates/ui-egui/src/tickets/work_items_delegation.rs` ≈345–349). So the new goal is shown on Goal Home but
opening it (card click, "Review work", the goal page) is refused. In real windows the Linux app log showed
`tickets view refused: the Work Items selection is no longer current` five times right after a hand-off. A Refresh may
or may not fix it; a comparison can refuse both Open and Refresh.

## Do
1. `test:` commit — a native test (pick the existing suite that drives delegated creation and Goal Home open, e.g.
   `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs` or `work_items_record_tests.rs`; reuse its fixtures) that:
   records a goal through the delegated hand-off path, then opens that goal the way Goal Home does (same message the
   card posts/asks) **without** a manual refresh, and asserts it opens. Do not use a fixture shortcut that bypasses the
   panel's discovery. RED log → `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-deadends2-red-<short sha>.log`
   (first line full SHA, last line `EXIT=<n>`).
2. `fix:` commit — the smallest correct change: after a delegated creation is recorded, refresh the panel's discovered
   list the same way an ordinary create does (or make Open accept an id the current inbox scan lists for this checkout,
   if that is simpler and keeps the same safety checks). Do not weaken any pin/stale-selection check for ids that are
   unknown to both lists. GREEN on the committed SHA from a clean tree → `…/p4fix-deadends2-green-<short sha>.log`.
   Never amend a commit a log names.

## Return (≤ 10 lines)
Commits; RED/GREEN with log paths; which fix you chose and why; checks run; `Simpler alternatives:`.
