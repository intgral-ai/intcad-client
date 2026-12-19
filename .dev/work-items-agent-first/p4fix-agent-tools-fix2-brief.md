# Fix batch 2 (L3) — give the **packaged** built-in Assistant (direct ACP route) the Work Items tools

ONE test-first batch (two coupled items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other
checkouts. L3: change as little as possible, keep every call-time admission check.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools`, head
`4de4c0b3` (clean). Same rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-brief.md`
(read it first: build-env cargo, attribution, SOURCES rows, RED/GREEN logs).

## Why batch 1 was not enough (independent task review)
The installed built-in Assistant does **not** use the MCP host bridge whose `host_tools()` batch 1 changed. It runs on the
**direct ACP packaged route** (`desktop/crates/ui-egui/src/agent_chat/mod.rs` ≈1531, 1608, 1677; `packaged_chat_route`
≈1725). Its tools are fixed once, at `session/new`, by
`params["_meta"]["intcad"]["cadBridge"] = {"version":1,"tools": acp::bridge_tools(self.tickets.is_some())}`
(`desktop/crates/ui-egui/src/agent_chat/acp_client.rs` ≈577–592; `acp.rs` ≈333–340 → generic
`solidcraft_mcp::tool_definitions()`), which never includes `work_item.*`. The agent side
(`desktop/packages/mastra-runtime/agent/cad.mjs` ≈44–80) accepts only names matching `^[a-z][a-z0-9_]{0,63}$` (so
`work_item.list` would be rejected), exposes each as `intcad-app_<name>`, and calls back the app with
`_intcad/cad/tool {sessionId, turn, name, arguments}`, which the app serves through `host_bridge::serve_acp_cad`
(≈430–477: a per-call backend with the turn's readiness/account pins, then MCP `tools/call`). Runtime evidence: the goal's
chat had 26 `intcad-app_*` tools and no Work Items tool (`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4diag-agent-tools.md`).

## Do
1. **Offer** — for a packaged CAD session (`self.cad.is_some()`, not a guessing session) with the Tickets block
   (`self.tickets.is_some()`), add the Work Items catalog (`work_items_session::dispatch::tool_catalog()`) to
   `cadBridge.tools`, each name mapped to an agent-safe form (`work_item.list` → `work_item_list`; check every mapped name
   matches `^[a-z][a-z0-9_]{0,63}$` and does not collide with a generic tool). Total stays ≤ 128.
2. **Call** — when `_intcad/cad/tool` arrives with a mapped name, translate it back to the exact `work_item.*` command
   before it reaches `serve_acp_cad` / `tools/call`, so it takes the **same** path as a host-bridge call (provenance from
   the turn's scope check, `call_host_tool`, window capture, `dispatch.rs` admission, readiness/account/document pins).
   Unknown or unmapped names keep today's behaviour. No other route changes; external agents and the MCP bridge for
   non-packaged agents are untouched (S1, #194).

Tests first (`test:` commit) through the **packaged ACP session path** (reuse the existing harness that parses
`_intcad/cad/tool` lines, e.g. `acp_client.rs` tests ≈1400–1420, and the packaged-route tests in
`desktop/apps/solidcraft/src/assistant_web/*_tests.rs`): (a) `session/new` for a packaged CAD session with Tickets lists the
mapped Work Items tools with valid names; without Tickets or for a guessing session it does not; (b) a mapped call before the
hand-off binds the goal is refused with the plain window refusal and writes nothing; (c) after bind + readiness, a mapped
read call (e.g. `work_item_list`) in the **same session** succeeds and a mapped write is admitted only on the goal's copy;
(d) a mapped call after sign-out writes nothing. RED log →
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools2-red-<short sha>.log`; `fix:` commit; GREEN
on the committed SHA from a clean tree incl. the batch-1 tests, tool matrix, `window_work`, goal hand-off tests →
`…/p4fix-agenttools2-green-<short sha>.log` (first line full SHA, last line `EXIT=<n>`). Never amend a commit a log names.
Also apply the task review's small cleanup: remove the now-unread bridge fields (`work_ready`, `work_account`,
`work_expected_account` in `host_bridge.rs` ≈198–207, 268 and their pass-through) if nothing reads them, keeping
`work_expected` (the request's readiness pin), and fix the comment at `mod.rs` ≈3562 ("for a bound goal" → also unbound).

## Floor
External MCP/agents get no Work Items tools; generic record writes stay held; signed out nothing is written; Assistant writes
land only on the bound goal's copy; close/deliver need app-measured passes or a person's exact-tree waiver.

## Return (≤ 12 lines)
Commits; RED/GREEN with log paths; the name mapping; why it reaches the same admission; `Simpler alternatives:`.
