# Fix batch 3 — scope the "start a goal" route to chats without a handed-over goal

ONE tiny, test-first wording fix. No earlier context. No subagents, no push, no CI, no GUI, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-assistant-refusals`, branch
`fix/work-items-assistant-plain-refusals`, head `0bbaacc6` (clean). Node test from
`desktop/packages/mastra-runtime`: `node --test test/instructions.test.mjs`. Before returning run
`python3 -B tests/test_product_attribution.py` at the worktree root (must pass) and keep `desktop/SOURCES.tsv`'s
row for `packages/mastra-runtime/agent/session.mjs` at the new file's SHA-256 (status `derived`); leave
`desktop/packaging/mastra/agent-source-intake.tsv` unchanged (it must stay identical to `develop`).

## Problem (from the scoped re-review)
`REFUSALS` in `desktop/packages/mastra-runtime/agent/session.mjs` (≈ line 123) now ends the goal rule with
"Nothing said in this chat creates a goal or continues it." That is false in a chat that a goal **has** been
handed over to: the product continues the goal in that bound chat
(`desktop/crates/ui-egui/src/agent_chat/mod.rs:2303–2318, 2350–2361`). The agent could then refuse to continue
work it should continue. The earlier explicit instruction to point the person to the route when asked to create
or track a goal was also lost.

## Do
1. `test:` commit — assert the goal rule (a) is limited to a chat with **no** handed-over goal (it must say so),
   (b) contains the instruction to point the person to the route when asked to create or track a goal and none
   has been handed over, and (c) no longer contains "continues it" or any wording that forbids continuing a
   handed-over goal. RED → `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-refusals3-red-<short sha>.log`
   (first line full SHA, last line `EXIT=<n>`).
2. `fix:` commit — rewrite only that rule, keeping the route, both languages' labels and the New chat → Open
   Assistant step exactly as they are, e.g.:
   "When no goal has been handed over to this chat and the person asks to create or track one: a Work Items goal
   is the person's to start — Tickets › New goal (工单 › 新目标), fill it in, then Hand to the assistant (交给助手).
   That saves the goal but cannot open the Assistant from a chat that already has messages, so then start a New
   chat (新对话) and press Open Assistant (打开助手) on the saved goal. Point them there; do not try to save it
   yourself."
   Update the SOURCES.tsv digest. GREEN on the committed SHA from a clean tree →
   `…/p4fix-refusals3-green-<short sha>.log`. Never amend a commit a log names.

## Return (≤ 8 lines)
Commits; RED/GREEN with log paths; the final rule verbatim; `Simpler alternatives:`.
