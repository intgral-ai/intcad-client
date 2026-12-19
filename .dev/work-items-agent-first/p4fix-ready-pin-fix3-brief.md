# Assistant Work Items route — closing fixes after the scoped re-review (batches 3a then 3b)

Same rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-ready-pin-brief.md` and `…-fix2-brief.md`:
worktree `/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, head `385ceb6b`,
pushed as PR #266 — **add commits, never amend/rewrite**. Logs
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin3{a,b}-{red,green}-<short sha>.log`: first line
SHA, `--- dirty: 0`, last line `EXIT=<n>`; RED runs every new test by name on a clean commit. No push, CI, GUI, VMs, other
checkouts or subagents. Do **3a fully (tests → RED → fix → GREEN), then 3b fully**. Each GREEN: the batch's new tests,
`goal_tests`, `work_items_record_tests`, `window_work`, wasm check, attribution (from `desktop/`:
`direnv exec . build-env cargo test -p solidcraft <filter>`; window_work as your earlier logs ran it).

Floors: only the in-app built-in Assistant may act on Work Items this cycle (S1, external agents/MCP stay held); a
person's edit is never recorded as the Assistant's work; signed out nothing is written; plain words, no Git terms/ids in
normal UI text; the Assistant cannot accept, decide or deliver as a person.

## Batch 3a — two floor fixes (L3)
1. **Only the built-in Assistant gets the agent lease.** Re-review: non-built-in Mastra chats receive the same
   authenticated Work Items route (`agent_chat/mod.rs:1615–1652,3889–3895`, `agent_chat/host_bridge.rs:403–447`); the
   hand-off can bind an already-ready chat (`tickets/work_items_delegation.rs:410–418`), and `dispatch.rs:644–659` now
   grants it an agent lease. Require that the conversation is the running **built-in** Assistant (the packaged agent the
   app ships) both when binding the hand-off and when granting the lease; anything else is refused with the existing
   plain words, nothing captured, billed or written. Test: a non-built-in chat bound or calling → refused, no write.
2. **A person's edit during the Assistant's turn is never recorded under the Assistant's name.** Re-review:
   `agent_chat/mod.rs:4120–4126` hands the backend the window's current stamp every frame, and
   `agent_chat/acp_client.rs:710–720` pins a callback to the stamp at its arrival; so if the person edits the
   contribution copy while the Assistant is thinking, a later save callback (`save_job.rs:465–468,822–826`) records the
   whole design, person's edit included, as the Assistant's. Make the packaged lane's pin reflect only what the
   Assistant itself saw: e.g. set it at the turn's start and advance it only with the results of the Assistant's own
   CAD calls (as the inherited Mastra lane pins "the revision given to the agent"), or record the revision of the last
   person-originated edit and refuse a save whose turn began before it — pick the simpler correct one and say why. A
   refused save uses the existing "changed" plain words and writes nothing; the Assistant's own edits in its turn still
   save. Tests: person edits between turn start and the save callback → refused, nothing recorded; the Assistant's own
   edits then save → recorded with the agent actor.

## Batch 3b — make the route usable for a real model (small)
3. **Tell the Assistant which goal it is on.** `agent_chat/mod.rs:2279–2287` (hand-off) does not identify the bound goal
   and `project/command/work_items.rs:496–519` list returns the inventory unmarked, so a model guesses an id. Put the
   bound goal (its key, title and the id the Work Items tools take) in model-only context of the hand-off turn (not in
   the person's visible bubble), and/or mark the bound goal in the list result. Test: the first prompt / list carries it.
4. **No unoffered tools in the system note.** `agent_chat/acp_client.rs:587–599,637–641`: the packaged session's system
   note still directs the model to `goal_round`/`goal_close`, which that session is not offered. Make the note name only
   offered tools; test the `session/new` payload as well as `session/prompt`.
5. **One valid Assistant label.** `agent_chat/mod.rs:2253–2266`, `dispatch.rs:1305–1317`: the label is cleaned to 200
   bytes but contribution creation enforces 64 characters, so a long display name can make contribution creation fail
   (dead end). Pin one validated host-owned label at binding that satisfies the 64-character rule. Test with a long name.
6. **Natural hand-off test asserts more** (`goal_tests.rs:10459–10532`): the first receipt's parent and the recorded
   actor (the agent), and name the callbacks correctly (one write, one read).

## Return (≤ 12 lines)
For 3a and 3b: commits, RED/GREEN log paths with last lines, what changed (file:line); the design chosen for item 2 and
why; `Simpler alternatives:`.
