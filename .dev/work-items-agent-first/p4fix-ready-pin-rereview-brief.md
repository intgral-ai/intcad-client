# Scoped re-review brief — Assistant Work Items route, batch 2 (`839bb8a7..385ceb6b`), read-only, L3

You review committed code only. Do not edit, build, commit, push, start subagents, or touch any VM or GUI. Read with
`git -C /home/hyjing/Code/intgral/.worktrees/client-154-ready-pin show|diff|log` and `git show 385ceb6b:<path>`.
Context, floors and the first round: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-ready-pin-review-brief.md`.

## First-round findings (both Request changes) — verify each is resolved
- Task review: cause unproven (routine scan unloads only the WebView copy); main test forced `loaded=false` and pinned by
  hand; needed hand-off → first prompt → write → natural re-read → second callback in the same ACP turn; the packaged
  prompt named filtered tools (`tickets.rs:2137–2138,2247`).
- L3 Blocking: a mapped write arriving while readiness is 0 could queue behind an approval and run after recovery
  (`acp_client.rs:674–709,791–796`).

## What batch 2 found and changed
Root cause note (written before coding): `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin2-rootcause.md`.
In short: `set_host_agent` (`tickets.rs` ≈2394) had no production caller, so the Assistant's lease was built for a
**person** and `dispatch.rs` ≈795 refused every Assistant call with "not available in this window" (real windows on
Linux and Windows, R4). Commits `50c84b96`, `147965f9` (tests), `579da8b5`, `385ceb6b` (fix): the dispatch lease takes
the agent actor (`work_items_session.rs` ≈395–425, 582; `dispatch.rs` ≈657; `agent_chat/mod.rs` `work_actor_name`
preferring `host.agent`); pre-queue readiness/account check (`acp_client.rs` ≈689–708); the (key,id) memo kept as a
guard with last-key tracking (`tickets.rs` `refresh_readiness`); the prompt's ticket-state lines no longer name
`ticket_get`/`ticket_list` (`tickets.rs` ≈2246, 2272). Logs: `…/evidence/p4fix-readypin2-red-147965f9.log` (EXIT=1),
`…/evidence/p4fix-readypin2-green-385ceb6b.log` (EXIT=0, goal_tests 290, record 182, window_work 16, wasm).

## L3 focus (the actor change is security-relevant)
- Only a Work Items call that comes from **this window's built-in Assistant conversation bound to the goal** gets the
  agent actor; a person's own panel action stays a person; external agents / external MCP stay held (S1, #194); a
  signed-out window writes nothing; an account change revokes.
- The recorded actor label (commit trailer / activity) is truthful and stable; no Git terms or ids in normal UI text.
- The agent actor does not let the Assistant do what only a person may (accept, deliver, decide, close) — check the
  gate paths that branch on `is_agent()`/actor.
- The pre-queue check refuses before anything is captured, billed or written; dispatch- and write-time checks remain.
- Does the agent learn the bound goal without guessing an id (e.g. `work_item_list` on the bound session, or the
  hand-off prompt naming it)? If guessing is still likely, put it in Checklist or Simpler.
- Known and out of scope (will be issues): web goal status "Ready for your review" while a turn runs
  (`WorkItemsGoalFlow.tsx:82–83`, being fixed separately); the one-frame single-flight gap (`control.rs:1537`).

## Output (≤ 30 lines): **Blocking** / **Checklist** / **Simpler**, each with file:line at 385ceb6b and a one-line
reason (Blocking only for a broken floor, data loss/hiding, an untrue statement, a dead end, or the real-window failure
not fixed — reachable without Git tools or millisecond races). End with `Verdict: Approve` or `Verdict: Request changes`.
