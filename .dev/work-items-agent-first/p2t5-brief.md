# Plan 2 Task 5 — one goal inbox and a native human-response contract

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3`, continue from **`6d8df481`** (Task 4 closed:
"FINAL P2T4 (fix 2): no open P1/P2"). Same environment and discipline as Tasks 3–4
(plan "Global Constraints"; tests committed first, RED on that clean commit; logs
`evidence/p2-5-<phase>.log`, tested SHA first, `EXIT=<n>` last). No push, CI, GUI,
intcad-e2e, other checkouts or subagents.

## What to build

Plan `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md`,
"Task 5": files, interfaces (`InboxSnapshot`, `GoalProgress`, `HumanRequest`,
`apply_human` native person-only), the five steps and the two named tests
(`window_work_inbox_shared_revision`, `window_work_requires_human`) including partial
confirmation, person choice, target change and sign-out. Plus the Global Constraints,
Review Focus 1, 2, 4, 5 and the Controller notes (Tickets entry shown by default).

This task is the contract Plan 3's panel will render (`2026-12-12-agent-first-plan-3-panel.md`
— read Tasks 3, 5 and 7 there (goal home and detail; confirm requirements and
synchronize human requests; accept and deliver with one confirmation) so the snapshot
carries what the panel needs; do not build Plan 3's UI here).

## Rules that bind this task

- Human-only: confirm, choose, set target, weaken/remove requirements, redirect, undo,
  recover. `apply_human` is reachable only from the trusted native panel; no chat tool,
  MCP method, control-channel method or page message can invoke it (prove with a test
  that each route is refused). Approval to run a tool is never a human waiver.
- A response carries the item identity and expected revision it was shown; a stale or
  repeated response is rejected and changes nothing; a target that moved after the
  person chose refuses rather than transferring the choice (Review Focus 2).
- Signed out: the inbox reads; every human action that writes records asks for sign-in
  and writes nothing (the panel's read-only rule; no assistant write). An action shown
  before a sign-out or account switch and clicked after it is refused.
- Requests are derived from current project records plus the live session; **no second
  persisted status**. Reads off the UI thread with a generation; a result for an old
  generation is dropped. Measurements, waivers and outstanding questions stay separate;
  a slow history or an unreadable decision is "unknown", never "satisfied" (Focus 4).
- An assistant must not ask the person a question the person has no control to answer
  (Focus 5): until Plan 3's controls exist, the route stays disabled; the snapshot can
  say whether a request is answerable here.
- Person-visible text: no Git terms, ids or raw errors outside collapsed details; new
  strings in the pending overlay with `SOURCES.tsv` updated; never hand-edit `dist/`.
- Keep it simple: reuse the foundation's page model, gate report and decision records;
  no new dependency, wire version or persisted format.

## Checks before you return

Both Task 5 filters RED then GREEN; `record_`, `assistant_ticket_writes`, `tickets_`,
goal tests; `t -p solidcraft-ui-egui --test billing_log --test account_entry --test
work_items_recovery_guard`; project crate both modes; `t -p solidcraft-mcp`; clippy
`intcad-project --tests -D warnings`; wasm; attribution + inventory if SOURCES changed;
whole host once (only the three long-known failures; #174/#193 named separately).
New `evidence/p2-5-report.md`: what each test proves, how human-only is enforced per
route, what Plan 3 must render.

Return only: status, commits, RED and GREEN in one line each, test summary, rulings
needed, concerns.
