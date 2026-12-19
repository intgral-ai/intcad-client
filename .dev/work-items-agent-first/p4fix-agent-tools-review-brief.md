# Review brief — P1 fix: the built-in Assistant gets the Work Items tools before the hand-off (L3)

Read-only: `git show` / `git diff` / `git log` on committed content only in `/home/hyjing/Code/intgral/intcad-client`
(branch `fix/work-items-agent-tools`, worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`). Do not edit,
build or run. No subagents.

## Scope
`git diff af51f0dbac020d84b859613f4807af64eabcee07..4de4c0b3` (commits `bed7cb7b` test, `4de4c0b3` fix). Implementer brief:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-brief.md`. Logs (first line SHA, last line EXIT):
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools-red-bed7cb7.log` (1),
`…/p4fix-agenttools-green-4de4c0b.log` (0). Runtime evidence of the bug:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4diag-agent-tools.md`.

## The bug
In real windows (installed 0.1.4, signed in) the built-in agent's session lists MCP tools once (`listChanged:false`); New
chat creates the session before Tickets › New goal → Hand to the assistant binds the goal, and the hand-off starts a turn in
that same session. `host_tools()` offered `work_item.*` only when the window was ready for the bound goal at that instant
(and account epochs matched and provenance existed), so the goal's chat never had the Work Items tools; the agent fell back
to generic tools and edited the delivery design directly. Also the hand-off's first-turn readiness wait (8 s) expired on
Windows.

## The change
`host_bridge.rs`: `host_tools()` lists the catalog whenever `provenance.is_some()`; `call_host_tool()` no longer checks
readiness/account on the bridge side — only `provenance.is_none()` returns None — and forwards to the window. `mod.rs`
≈3566–3608: a forwarded work call before binding/readiness is captured and submitted so it gets the window's
`WORK_NOT_AVAILABLE` plain refusal. `mod.rs` ≈2273: first-turn wait 8 s → 60 s.

## Floor (any breach is Blocking)
External MCP and external agents get no Work Items tools (S1, #194); generic record writes stay held; signed out, neither the
Assistant nor the CLI writes; Assistant work is recorded only on the bound goal's copy; the Assistant never weakens/removes
requirements, never chooses for the person, never closes/delivers without app-measured passes or a person's exact-tree
waiver; no Git terms/ids/paths/raw errors in normal text.

## Output (≤ 30 lines)
**Blocking** / **Checklist** / **Simpler**, each with commit + file:line + reachable scenario; one-line verdict.
