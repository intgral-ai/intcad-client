# Plan 3 Tasks 2 (simplified) + 3 — the goal home and one-way detail

## Where

Same checkout and branch, continue from `eb1d7414` (Task 1; its independent review runs
in parallel on committed SHAs — if it returns something blocking you will get it as a
follow-up). Environment and discipline as in `p3t1-brief.md` (tests first; RED on a clean
commit; browser RED = tests-only commit against the unchanged bundle reaching the named
assertion; never hand-edit `dist/`). Logs `evidence/p3-3-<phase>.log`. No push, CI, GUI,
intcad-e2e, other checkouts or subagents.

## Read

Plan `…/2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus 4,
**Task 3** (files, interfaces, named tests `panel_goal_projection_is_derived`, browser
`goalHomeAndFlow`, `editingCopyReturnsToMain`, the five steps), and the two end sections
("Product owner decisions 2026-12-13", "Carried in from the Plan 2 whole-branch review").
Panel design `/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§§4.2–4.4, 4.6, 4.10, 5, 6, 6a.

## What changes against the plan text (owner decisions — they supersede it)

- **Task 2 is not a task any more (S2).** No `migrate_embedded_requirement`, no migration
  IPC, no repair entry. An old-format goal (a requirement stored inside the goal, or no
  recorded delivery destination) is one more **state of the goal card** in Task 3:
  readable, read-only, one plain sentence that it was made with an earlier version, one
  action "New goal" (prefill title/description if that is a few lines). No inferred
  approval or destination; its facts stay visible (Review Focus 4). Where Task 3's text
  says "repair entry backed by Task 2", use this state instead. One test each: native
  (`panel_goal_projection_is_derived` covers it) and browser.
- **No "cancelled" (S4).** Task 3's "cancelled → no primary" and "delivered, undone and
  cancelled are distinct" become: delivered and undone are distinct; there is no cancelled
  state, no pause/cancel menu entry. Stopped → "Let the assistant continue".
- **In-app Assistant only (S1);** production dispatch stays off (Task 11).
- From the Plan 2 review (Tasks 3/7 notes): keep `Uncovered` separate from unreadable
  evidence; give the panel **one** readiness predicate; distinguish "checks passed" from
  "eligible for Assistant closure" (the confirmed-requirement minimum); the inbox must not
  expose an old terminal outcome as current when the scan was not verified
  (`tickets/work_items_inbox.rs:257` — checklist item; tick it). Incomplete reads never
  project a terminal success.

## Rules

Group by goal; pending human actions first; completed collapsed; **one primary action per
state**; the same request in chat and sidebar comes from the one inbox (Task 5 builds the
cards — do not build chat cards here); detail is one top-to-bottom flow (Requirements →
Tasks → Checks → Delivery). No Kind picker. State is derived from records + live session,
never stored. No Git terms, ids, paths, modes or raw errors in normal text, tooltips,
accessible names or status (EN + ZH; versions as who · when · what; overlay + SOURCES).
Signed out: read-only. Simple engineering: reuse the Plan 2 inbox snapshot and the
existing page model; where a listed item needs a second mechanism or new stored state,
return the simpler alternative ("Simpler alternatives:" line).

## Checks

`t -p solidcraft --bin intcad panel_goal_projection`; `b check-panel.mjs check-checkout.mjs`
(and `check-record.mjs` still green); bundle `--check`; the seven formal UI suites;
`goal`, `record_`, `tickets_`, `work_items_`, `window_work` groups; full project crate both
modes; MCP; clippy; wasm; attribution; inventory; whole host once **at the final commit**
(the three long-known failures by name; #174/#193 separately). `evidence/p3-3-report.md`:
each card state → primary action → test; what the home does not yet do (Tasks 4–9).

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
