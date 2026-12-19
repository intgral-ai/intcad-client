# Plan 2 — whole-branch final review (integration and delivery judgement)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3` at **`8a012b44`** (clean; nobody writes there). No
builds, tests, edits, git state changes, GitHub writes or subagents.

## What this branch is

Agent-first Work Items, Plan 1 (project layer; reviewed) + Plan 2 (window route):
- `f35365db` = Plan 1 + Plan 2 Tasks 1–2 (each independently reviewed).
- Tasks 3–8, each with one independent task review and scoped re-reviews, all closed
  with no open floor P1/P2: T3 `91887bb5` (foundation merge + bounded reads), T4
  `6d8df481` (assistant saves recorded under the admitted actor), T5 `8c360b71` (one goal
  inbox + native person-only responses), T6 `f7d6ab11` (project actions in the bound
  window, sign-in guard, live-pump refusal), T7 `c90aacd2` (exactly 18 in-app tools),
  T8 `2c1b72ad` (enablement checklist cleared, `window_work_end_to_end_*` for the
  design's §8 cases 1–7).
- Foundation merges: #145 final candidate and its real-window fix packages, last
  `43241f4d` (merge `8a012b44`). `git diff 43241f4d 8a012b44` (dist excluded) = what the
  agent branch adds on top of #145: 70 files, ~25k lines.

Product owner decisions that changed the plan (2026-12-13, in the plan file's last
section): in-app Assistant only this cycle (external MCP stays reads-only, every record
write held; no second transport); production dispatch stays off until Plan 3's human
controls exist; Tickets entry shown by default; simple engineering preferred.

Inputs: plan `…/work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md`
(Global Constraints, Review Focus 1–5, tasks, controller notes, owner decisions); design
`…/2026-12-11-agent-first-work-items-design.md` §§2–5, 8; task reports
`…/evidence/p2-{3,4,5,6,7,8}-report.md`; `…/enablement-checklist.md`;
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/final-review-deferred.md`
(known P3s and owner rulings — do not re-raise them).

Controller verified at 8a012b44: clean tree; 38 merge logs on SHAs; goal regressions
182, record_quit 3, journey 8, `window_work` 62, seven UI suites 119, project 737/746,
MCP 14, clippy, wasm, bundle, attribution, inventory, diff check; whole host 886 + exactly
the three long-known failures.

## Your job

Do **not** redo the task reviews. Judge the branch as a whole for handing it to Plan 3
(the panel) — your seat's focus is in the dispatch message. For every finding give
`path:line` at 8a012b44 and put it in one of three lists:

- **Blocking** — a floor is broken or a person is harmed without Git tools or a
  millisecond crash window: the assistant acts as the person or weakens an in-force
  requirement / clears a Decision; closes or delivers without app-measured passes or a
  human waiver for the exact tree; a signed-out write to tickets, goals or Work Items; the
  generic write lock or MCP hold opened; a production path from a real chat/MCP request to
  a write; a false saved / recorded / delivered / "nothing changed" statement; data lost
  or hidden; a dead end; Git terms or raw errors in normal text.
- **Before enablement** — real defects that only exist on the production-disabled route
  (Plan 3 Task 11 must not turn it on before they are fixed).
- **Notes / simpler** — everything else, including concrete simplifications (duplicate
  mechanisms, dead code from the dropped external-MCP scope, code that can be deleted).

Output under 25 lines, then exactly one line:
`FINAL PLAN 2 (<seat>): ready for Plan 3` or
`FINAL PLAN 2 (<seat>): not ready — <blocking list>`.
