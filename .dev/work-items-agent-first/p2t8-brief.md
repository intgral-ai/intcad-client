# Plan 2 Task 8 (simplified) — clear the enablement checklist, verify the session journey

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3`, from `c90aacd2` (Task 7 closed: no floor findings).
Same environment and discipline (tests first, RED on a clean commit where behaviour
changes; logs `evidence/p2-8-<phase>.log`). No push, CI, GUI, intcad-e2e, other checkouts
or subagents. Standing instruction: simple engineering; return "Simpler alternatives:".

## Part 1 — the enablement checklist, in one batch

`/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md` — every
unchecked item (Task 6 re-review, deferred route P3s, Task 7 review, and the "Simpler"
continuation at `dispatch.rs:408`). Fix each, or return it with one line on why it should
be ruled out (e.g. not reachable, or the fix costs more than it protects). Start with the
"Simpler" item: if carrying the parsed action + lease as one continuation removes code,
do it first — several items sit on that path. Tick the file as you go.

## Part 2 — `window_work_end_to_end` (plan Task 8, in-app route only)

Plan `…/2026-12-12-agent-first-plan-2-window-route.md` "Task 8" as changed by "Product
owner decisions 2026-12-13": one transport (the in-app Assistant through the live chat
pump); MCP is a refusal check. The seven approved agent cases = design
`2026-12-11-agent-first-work-items-design.md` §8 items 1–7: (1) goal with volume +
envelope requirements → tickets, save, record, integrate, all measured pass → agent
closes and delivers, every commit attributed to the agent; (2) envelope miss → no
close/deliver, a Decision; a person's choice (Task 5 `apply_human`) → continues;
(3) unmeasurable requirement → uncovered → Decision; (4) extracted requirement is pending
and not counted until a person confirms; (5) agent tries to change/remove an in-force
requirement, confirm its own extraction, choose in a Decision, write `.intcad/` with file
tools → all refused in plain words, project unchanged; (6) agent save → recorded at once,
failure shown as not recorded; (7) signed out → refused. Also from the plan: pending
extractions, a human waiver bound to the exact tree, a changed tree invalidating it,
failure to record, restart after a pending Decision, absent human controls, a repeated
request id; `assert_eq!(delivered_tree, reviewed_tree)` after removing only the receipt.
If a case is already green on arrival, record it as integration verification — never
manufacture a RED. Close uncovered adapter gaps with separate failing behavioural tests.

## Part 3 — the Plan 2 gate

`t -p intcad-project` (both modes), `t -p solidcraft-mcp`, `t -p solidcraft --bin intcad
window_work`, `t -p solidcraft` (whole host once; the three long-known failures by name;
#174/#193 separately), the seven formal UI suites, desktop/CLI `cargo check`, wasm check,
clippy `-D warnings` on intcad-project, bundle `--check`, attribution, inventory,
`git diff --check`. `evidence/p2-8-report.md`: checklist item → commit or ruling; the
seven cases → test name; ignored tests; what Plan 3 inherits (inbox, human response,
readiness contract, tool list).

Return only: status, commits, checklist (fixed / ruled out, one line each), the seven
cases (test names), test summary, simpler alternatives, rulings needed.
