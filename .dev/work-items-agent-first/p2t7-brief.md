# Plan 2 Task 7 (simplified) — offer the exact Work Items tool list to the in-app Assistant

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3`, continue from the Task 6 head (given in the dispatch
message). Same environment and discipline as Tasks 3–6 (tests committed first, RED on that
clean commit; logs `evidence/p2-7-<phase>.log`, tested SHA first, `EXIT=<n>` last). No
push, CI, GUI, intcad-e2e, other checkouts or subagents.

## Scope — product owner decisions of 2026-12-13 supersede the plan text

Plan `…/2026-12-12-agent-first-plan-2-window-route.md`, "Task 7", **as changed by the
section "Product owner decisions 2026-12-13" at the end of that file**:

- **In-app Assistant only.** The tools are offered only to the Assistant inside the
  window (the live chat pump → `dispatch::start` from Task 6). **Do not build**: external
  MCP window attachment, a native identity for an external connection, any new
  `control_server.rs` route, or settlement on a second transport. External MCP, generic
  execute/batch, headless/CLI and signed-out stay exactly as they are: reads only, every
  record write held.
- Standing instruction: keep it simple; where a listed item needs disproportionate code,
  stop and return the simpler alternative ("Simpler alternatives:" line in your return).

What remains of Task 7:

1. **The exact tool list.** Only these `work_item.` suffixes are offered — reads `list`,
   `inspect`, `history`, `gate`, `open_decisions`; writes `create`, `comment`, `edit`,
   `link_requirement`, `open_decision`, `check`, `integrate`, `integrate_publish`,
   `integrate_cancel`, `close_goal`, `deliver_goal`; dedicated `save` (Task 4) and
   `start_contribution` (Task 6). One classification (`Read` / `ProjectWrite` / `Save` /
   `StartCopy`) derived from the existing `command::RECORD_COMMANDS` table — if a separate
   `work_items_tools::classify` would only restate that table, extend the table instead of
   adding a module. Anything not on the list is not offered and, if asked for, refused.
2. **Never accepted from the caller:** project, account, copy, source ref or destination.
   Rejected on the route: generic execute/batch writes, raw commits, manual recovery,
   migration, undo, direct delivery, human choices (confirm / choose / waive / set target —
   Task 5's native-only `apply_human`).
3. **Approval and billing:** the existing tool approval prompt per call; billing settled
   exactly once per admitted call through the original bridge journal (Task 4/6). If the
   in-app route has a paid-settlement path that Task 6 could not exercise end to end,
   exercise it here with the existing test billing port; no new billing capability.
4. **`window_work_tool_matrix`** (one table-driven test): every offered tool (signed in,
   test-ready window → typed outcome), every non-offered/held method, an unknown
   operation, batch, headless, external MCP and signed-out → refused; assert
   `generic_write_count == 0`. MCP side = the hold refusal (keep
   `crates/mcp/tests/ticket_write_hold.rs` and the hold list in step).
5. **Production stays off.** Real dispatch remains disabled until Plan 3 supplies the
   human controls (Plan 3 Task 11); test with the test-only ready window.

## Rules

Sign-in guard on every call (Task 6's live-pump test stays green); human-only actions
stay human-only; the assistant cannot weaken a requirement or clear a Decision (Task 6
fix 1); person-visible text plain (no Git terms, ids, paths, raw errors; overlay +
SOURCES); no new dependency, wire version or persisted format; do not tighten shared
project helpers for non-route callers.

## Checks

`window_work_tool_matrix` RED then GREEN; `t -p solidcraft-mcp --test ticket_write_hold`;
`window_work` filter and the live-pump check; Task 4/5 filters; `record_`,
`assistant_ticket_writes`, `tickets_`, `work_items_`; the seven formal UI suites; full
project crate both modes; clippy; wasm; bundle; attribution; inventory; whole host once.
New `evidence/p2-7-report.md` (short): the tool list as offered, where each rule is
enforced (`path:line`), what was deliberately not built.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
