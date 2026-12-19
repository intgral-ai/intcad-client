# Plan 2 Task 7 (simplified) — independent task review

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`; nobody writes there). No builds, tests, edits, git
state changes, GitHub writes or subagents.

## Under review

Range **`f7d6ab11..c90aacd2`**: tests `d4fd48a1`, `230aa1af`; implementation `c90aacd2`
("route the in-app Work Items catalog through the window"). 11 files, ~400 lines:
`agent_chat/{host_bridge,mod}.rs`, `work_items_session/dispatch.rs`, `execution_guard.rs`,
`control.rs`, `project/src/command/mod.rs`, `mcp/src/{backend,server}.rs`, record tests,
overlay. Diff: `…/work-items-agent-first/evidence/review-p2t7.diff`. Brief:
`…/work-items-agent-first/p2t7-brief.md`; report `…/evidence/p2-7-report.md`.

Scope was simplified by the product owner (2026-12-13): the Work Items tools go **only to
the in-app Assistant**; external MCP stays reads-only with every record write held; no
external attachment, no second transport. Production dispatch stays off until Plan 3.
Standing instruction: simple engineering — also tell us where this change is more
complicated than it needs to be.

Controller verified: clean tree; 23 logs on SHAs; RED on 230aa1af (ready Assistant
advertised 0 of 18 tools) EXIT=101; GREEN at c90aacd2: `window_work_tool_matrix` (one
recorded comment and one settlement after approval, no admission after decline),
`window_work` 50, MCP hold 13, seven UI suites 119, project 737/746, clippy, wasm, bundle,
attribution, inventory; whole host 865 + exactly the 3 long-known. Implementer's note:
the shared approval card still shows "Always allow" (cannot bypass per-call approval;
already on the enablement checklist to hide).

## Check

1. Exactly the 18 tools are offered (reads list / inspect / history / gate /
   open_decisions; writes create / comment / edit / link_requirement / open_decision /
   check / integrate / integrate_publish / integrate_cancel / close_goal / deliver_goal;
   save; start_contribution); nothing else reaches the dedicated route; classification
   comes from `RECORD_COMMANDS`.
2. Nothing is accepted from the caller for project, account, copy, source ref or
   destination; human-only actions (confirm / choose / waive / set target), undo, manual
   recovery, migration, raw commits, direct delivery and generic execute/batch writes are
   refused on this route.
3. Per-call approval really is per call ("Always allow" cannot pre-approve a later Work
   Items write); settlement exactly once through the original bridge journal; decline →
   no admission, no charge.
4. What changed in `mcp/src/{backend,server}.rs` and `control.rs`: external MCP and the
   generic control door still hold every record write and expose no new write path; the
   MCP hold list matches the commands that exist.
5. Production: no path from a real chat request to a write in a release build today.
6. Task 6 guarantees intact (sign-in at the live pump, Decision protection, phase pin,
   scoped notices).
7. Simplicity: anything duplicated, any second mechanism next to an existing one, any
   code that only serves the dropped external-MCP scope.

Rating and output — the owner's bounded review rule: list separately
- **Floor / blocking**: assistant acting as the person or weakening a requirement, a
  signed-out write, the generic write lock or MCP hold opened, a false done/saved/delivered
  claim, or a production path opened;
- **Checklist**: everything else (including non-floor P2s on the production-disabled
  route), with `path:line`;
- **Simpler**: concrete simplifications, if any.

Under 20 lines, then exactly one line: `FINAL P2T7: no open floor P1/P2` or
`FINAL P2T7: floor P1/P2 remain — <list>`.
