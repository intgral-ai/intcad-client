# Goal card status (#273) — take develop with #268, regenerate, re-verify

Same rules as `p4fix-goal-status-brief.md` (worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-status`, branch
`fix/work-items-goal-status-while-working`, head `97500bb0`, pushed as PR #273 — never amend or rebase). PR #268 (hand-off
hold) is merged: `origin/develop` = `2a16c393`. #273 must merge after #266, which is still in progress; this step only
takes #268 now so the later merge is small.

1. `git fetch origin` then `git merge origin/develop` (merge commit). Expected conflicts only in generated files:
   `desktop/packages/assistant-web/dist/assistant.js`, `desktop/packages/assistant-web/inventory.json`,
   `desktop/SOURCES.tsv`. Resolve sources first (there should be no source conflict; if there is one, stop and report);
   then regenerate `dist/` and `inventory.json` **only** with
   `node desktop/packages/assistant-web/tools/build.mjs --write --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`,
   and recompute the `SOURCES.tsv` rows for changed listed files the way the repository's tooling/README says (never
   hand-guess hashes). Commit the merge.
2. Check semantic integration: #268 changed the hand-off lifecycle (one cancellable attempt; `goal_handoff` pending
   first turn; manual press busy during a live attempt). #273 reads the pending first turn as "running"
   (`work_items_inbox.rs` `assistant_turn`). Make sure it still compiles and behaves; if a #273 test used a manual open
   right after `delegate()`, switch it to #268's automatic-open helper (`auto_open_assistant_action`).
3. Log `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-goalstatus-merge-<short sha>.log` at the merge
   commit (first line SHA, `--- dirty: 0`, last line `EXIT=<n>`): every `tools/work-items-browser/check-*.mjs` once (incl.
   `check-goal-working-status` and `check-handoff-hold`), `build.mjs --check`, attribution
   (`python3 -B tests/test_product_attribution.py`), and from `desktop/`: `direnv exec . build-env cargo test -p solidcraft goal_tests`,
   `… work_items_record_tests`, `… window_work`, and the wasm check.
No push, CI, GUI, other checkouts or subagents. Return ≤ 6 lines (merge commit, log path + last line, anything adapted,
`Simpler alternatives:`).
