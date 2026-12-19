# Fix batch 3 (L3) — tie the Work Items tools to the session that was offered them; prove it end to end; plain titles

ONE test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.
L3: change as little as possible, keep every call-time admission check.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools`, head
`a78f37db` (clean). Rules as in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-brief.md` (read
its "Where": build-env cargo from `desktop/`, attribution test, SOURCES rows). Read
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-fix2-brief.md` for what batches 1–2 did.
**Logs:** first line the full commit SHA, then `--- dirty: 0`, the test output, and the **last line `EXIT=<n>`** (exactly
that form; a log without it is rejected). RED on the `test:` commit, GREEN on the `fix:` commit, both from a clean tree:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools3-{red,green}-<short sha>.log`. Never amend a
commit a log names.

## Background
The installed built-in Assistant runs on the packaged direct-ACP route. Its tools are fixed once at `session/new`
(`desktop/crates/ui-egui/src/agent_chat/acp_client.rs` ≈581–625 `cad_bridge_tools`). Batch 2 added the 18 Work Items tools
under agent-safe names (`work_item_list`, …) when the Tickets block is present, and `host_bridge.rs::call_host_tool`
(≈388–425) maps a callback name back to `work_item.*` and runs the window's admission. Independent reviews of `a78f37db`:

- **Task review (Blocking):** no test proves the real chain in **one** session: `session/new` → hand-off binds the goal →
  the hand-off's **first prompt is sent on that same session** → the agent's `_intcad/cad/tool` callback with a mapped name
  arrives with that turn's pins → admitted. The catalog test records `session/new` with a shell stub; the call tests inject
  fresh turn state and call `serve_acp_cad` directly (`agent_chat/mod.rs` ≈3518–3543), bypassing the ACP callback, session id
  and first prompt.
- **L3 review (Blocking):** catalog and call authorization differ: `cad_bridge_tools` checks the Tickets block but never
  provenance (a signed-out chat lists the tools), and the reverse dispatcher never checks that the session was offered the
  tool (a chat created with Tickets off can call a mapped name once Tickets is on and a goal is bound); the inherited Mastra
  lane also accepts mapped names (`acp_client.rs` ≈580–652; `tickets.rs` ≈2090–2100; `agent_chat/mod.rs` ≈2582–2587,
  2779–2792; `host_bridge.rs` ≈388–422).
- **Task review (Checklist, floor):** the approval notice can show the raw `intcad-app_work_item_*` title in normal text
  (`agent_chat/mod.rs` ≈2985–2995, `Phrase::theirs(title)`); `dispatch.rs` has `approval_title(app, command)` for plain
  titles. The early bridge refusal (`dispatch.rs` ≈209–218 `unavailable_default`) is always English, even in a Chinese
  window.

## Do
1. **Session-bound allowlist + hand-off into a session that has the tools.**
   - At `session/new`, offer the mapped Work Items tools only when the Tickets block is present **and** the window has host
     provenance for the packaged lane at that moment (the same scope check `desktop_bridge_scope_check` that mints
     provenance). Remember the offered set **per ACP session**.
   - The reverse dispatcher refuses a mapped name the session was not offered (plain `WORK_NOT_AVAILABLE` words, nothing
     captured, no billing). The inherited (non-packaged) lane must not accept the packaged agent-safe names unless that lane
     offered them; keep its own `work_item.*` behaviour unchanged.
   - **Hand-off:** the hand-off requires an empty conversation, so before its first turn, if the current session was not
     offered the Work Items tools (opened signed out, or with Tickets off), start a **new** session (the same thing New chat
     does) and send the first prompt there. Otherwise keep the same session.
   - Tests through the real packaged ACP path (the existing harness that parses `_intcad/cad/tool` lines, `acp_client.rs`
     tests ≈1400–1420, and the packaged-route tests in `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`), not
     `serve_acp_cad` called directly and not fresh per-request state:
     (a) **same-session end to end:** signed in, Tickets on, New chat → Tickets › New goal → hand-off → the first prompt goes
     on the same session id → a callback `work_item_list` on that session/turn is admitted and returns the goal;
     (b) a session opened signed out lists no Work Items tools; after sign-in the hand-off starts a fresh session whose
     `session/new` lists them, and the first prompt goes there;
     (c) a session opened with Tickets off cannot call `work_item_list` after Tickets is turned on (plain refusal, nothing
     written), and a hand-off from it starts a fresh session.
2. **Plain words.** The approval notice / permission card for a Work Items tool shows the plain title from
   `approval_title` (EN and ZH), never `intcad-app_work_item_*` or `work_item.*`. The bridge's early refusal uses the
   window's language (pass the locale in when the bridge is built, or answer in the window); no raw text. Test both in a
   Chinese window.

## Floor
External MCP/agents get no Work Items tools; generic record writes stay held; signed out nothing is written; Assistant writes
land only on the bound goal's copy; close/deliver need app-measured passes or a person's exact-tree waiver; no Git terms,
ids, paths or raw errors in normal text.

## Return (≤ 12 lines)
Commits; RED/GREEN log paths with their last lines; what changed (file:line); `Simpler alternatives:`.
