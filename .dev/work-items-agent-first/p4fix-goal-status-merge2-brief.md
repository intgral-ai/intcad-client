# Goal card status (#273) — take develop with #266, regenerate, re-verify (merge 2)

Same rules as `p4fix-goal-status-merge-brief.md` (worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-status`,
branch `fix/work-items-goal-status-while-working`, head `9a4d8a29`, pushed as PR #273 — never amend or rebase). PR #266 is
now merged into `origin/develop` (fetch first and record the develop SHA). #273 merges right after it.

1. `git fetch origin` then `git merge origin/develop` (merge commit). The final review of #266 found the only textual
   conflict is `desktop/SOURCES.tsv`; if `dist/assistant.js` or `inventory.json` conflict too, regenerate them **only** with
   `node desktop/packages/assistant-web/tools/build.mjs --write --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`.
   Recompute the `SOURCES.tsv` rows for every changed listed file from the merged tree (the attribution test tells you if a
   row is wrong; never hand-guess hashes). Any **source** conflict: stop and report, do not resolve it by guessing.
2. Semantic integration to check (read the code, then test): #266 changed the hand-off turn's lifecycle — a turn that
   follows its contribution copy keeps running (one verified `CopyTransition`); no continuation is scheduled for a followed
   copy; a continuation is never marked stalled while a turn runs or waits for the person. #273's
   `work_items_inbox.rs` `assistant_turn` (running includes a pending first turn; `waitingForPerson` from `waiting()`) and
   `WorkItemsGoalFlow.tsx` (stalled → Stopped/Continue) must still read the right state. If a #273 test assumed the old
   continuation behaviour, adapt it to the new truth and say exactly what changed.
3. One log `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-goalstatus-merge2-<short sha>.log` at the
   merge commit (or at the last commit if you had to adapt a test — then also a separate note why): first line SHA,
   `--- dirty: 0`, sub-steps `--- <name> EXIT=<n>`, last line `EXIT=<n>`: every
   `desktop/packages/assistant-web/tools/work-items-browser/check-*.mjs` once (incl. `check-goal-working-status` and
   `check-handoff-hold`), `build.mjs --check --mastra …`, attribution (`python3 -B tests/test_product_attribution.py`),
   and from `desktop/`: `direnv exec . build-env cargo test -p solidcraft goal_tests`, `… work_items_record_tests`,
   `… window_work`, the wasm check, and `git diff --check origin/develop...HEAD`.
No push, CI, GUI, other checkouts or subagents. Return ≤ 6 lines (merge commit, develop SHA, log path + last line, anything
adapted, `Simpler alternatives:`).
