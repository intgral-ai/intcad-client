# Fix batch 2 — complete and localise the "start a goal" route; keep the historical intake digest

You implement ONE small follow-up. No earlier context. Do only this, then return. No subagents, no push, no CI,
no GUI/e2e, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-assistant-refusals`, branch
`fix/work-items-assistant-plain-refusals`, head `3e70e38f` (clean). Read the repo's `AGENTS.md` (root and
`desktop/`). Node test: `node --test test/instructions.test.mjs` from `desktop/packages/mastra-runtime`. Run
`python3 -B tests/test_product_attribution.py` at the worktree root before returning (must pass).

## Background
Commit `3e70e38f` appended a `REFUSALS` block to the built-in agent's standing instructions in
`desktop/packages/mastra-runtime/agent/session.mjs` (`hostOf`, ≈ lines 111–147), tested by
`desktop/packages/mastra-runtime/test/instructions.test.mjs`. An independent review asked for:
1. **Complete route (Blocking).** "Hand to the assistant" saves the goal, but when the current chat already has a
   person's message the app refuses to open the Assistant for the goal and shows "The Assistant already has a
   conversation in progress; start a new conversation there to continue with this goal."
   (`desktop/crates/ui-egui/src/tickets/work_items_delegation.rs:410–435`, string
   `ui.work_items_handoff_conversation`). The agent is always speaking inside such a chat when it gives this
   advice, so the route it names must be: Tickets › New goal → fill it → Hand to the assistant; then start a
   **New chat** in the Assistant and press **Open Assistant** on the saved goal.
2. **Real UI labels in both languages (Blocking).** Name the buttons as the window shows them, English and Chinese
   (the reply language can differ from the UI language). From the locale files:
   `rail.tickets` "Tickets" / "工单"; `ui.work_items_goal_new` "New goal" / "新目标";
   `ui.work_items_handoff_submit` "Hand to the assistant" / "交给助手"; `ui.agent_chat_new` "New chat" / "新对话";
   `ui.work_items_handoff_open` "Open Assistant" / "打开助手". Verify each against
   `desktop/assets/locales/pending/*.json` and `desktop/assets/locales/{en,zh}.json` before using it.
3. **Keep the historical intake digest (Blocking).** In `desktop/packaging/mastra/agent-source-intake.tsv` the row
   for `agent/session.mjs` must keep its original intake digest (as before `3e70e38f`), following the precedent the
   intake doc describes (`desktop/packaging/mastra/AGENT-SOURCE-INTAKE.md` ≈ lines 34–35); `desktop/SOURCES.tsv`
   already records the current digest, `derived` status and attribution — keep it correct for the new content.
4. **Simpler (do it):** in the paragraph added to `AGENT-SOURCE-INTAKE.md` say "ordinary chats" instead of
   "every session"; add a test assertion that a next-step guess (`isNextStep`) does **not** get the block.

## Do
1. `test:` commit — extend the test for items 1, 2 and 4 (both languages' labels present; the New chat → Open
   Assistant step present; no block for a next-step guess). RED on that clean commit →
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-refusals2-red-<short sha>.log`
   (first line full SHA, last line `EXIT=<n>`).
2. `fix:` commit — update the `REFUSALS` text (short, plain, written to the model; keep the four existing rules),
   items 3 and 4's docs/rows, SOURCES digest for the new file content. GREEN on the committed SHA from a clean
   tree → `…/p4fix-refusals2-green-<short sha>.log`. Never amend a commit a log names.

## Return (≤ 10 lines)
Commits; RED/GREEN with log paths; the final `REFUSALS` text verbatim; the intake row before/after; `Simpler
alternatives:`.
