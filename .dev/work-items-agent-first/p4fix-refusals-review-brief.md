# Scoped review — built-in Assistant: plain refusals and the "New goal" pointer

Independent reviewer, read-only (`git show` / `git diff` / `git log` on committed content only) in
`/home/hyjing/Code/intgral/intcad-client` — branch `fix/work-items-assistant-plain-refusals`, worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-assistant-refusals`. Do not edit, build or run. No subagents.

## Problem being fixed (real window 2026-12-15, installed 0.1.4 from develop `9d647860`, Linux, signed out)
Asked in chat "Create a goal for this design: volume at most 20,000 cubic millimeters" with no goal handed over,
the built-in Assistant's tools were refused (held `ticket_save`; `measure` without the account) and its reply
quoted tool names and raw error text, said access would "work again" (false: the generic ticket tools are held by
design, owner decision S1/#194), and never named the real way to start a goal (Tickets › New goal → Hand to the
assistant). Constraint: do not change what the Assistant may do — guidance only.

## Review exactly
`git diff 8b59a2695d53f7d8bd0f69e6a5eda594b3ce74a9..3e70e38f` (commits `4fd9de70` test, `3e70e38f` fix). Logs:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-refusals-red-4fd9de70.log` (EXIT=1) and
`…/p4fix-refusals-green-3e70e38f.log` (EXIT=0).

## Check
1. The guidance really reaches every ordinary chat of the built-in agent (trace `hostOf` → session instructions),
   including a chat that later gets a handed-over goal, and does not leak into the next-step guess.
2. Wording: true, plain, no conflict with other standing instructions (e.g. the `intcad-context` skill, the
   hand-off preset message in `desktop/assets/locales/pending/work-items-definition.json`), and no instruction that
   could lead the agent to weaken a requirement or choose for the person. Known point to weigh: the UI labels are
   English only; in Chinese the window reads 工单 › 新目标 → 交给助手 (`rail.tickets`, `ui.work_items_goal_new`,
   `ui.work_items_handoff_submit`) — would the agent name a button that does not exist?
3. The test fails without the fix and checks the loaded instructions, not a copy; it is not shipped in the agent
   package.
4. `desktop/SOURCES.tsv`, `desktop/packaging/mastra/agent-source-intake.tsv` and the new paragraph in
   `AGENT-SOURCE-INTAKE.md` follow the repo's intake rules for a changed agent source (read those docs); say
   whether the release packaging (which builds `mastra-agent/` from these sources) needs anything else.

## Output (≤ 30 lines)
**Blocking** / **Checklist** / **Simpler** with commit + file:line + reason; one-line verdict.
